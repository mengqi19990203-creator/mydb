use crate::db::query::is_read_query;
use crate::db::sql_guard::ensure_create_table_or_view;
use crate::db::{DatabaseDriver, DatabaseSession};
use crate::models::{
    ColumnInfo, ColumnValue, ConnectionConfig, DatabaseObjects, ForeignKeyInfo, IndexInfo,
    QueryResult, ScopeTableColumns, TableInfo, TableRows, TableStructure,
};
use crate::ssh::SshTunnel;
use async_trait::async_trait;
use bigdecimal::BigDecimal;
use chrono::{NaiveDate, NaiveDateTime, NaiveTime};
use futures_util::TryStreamExt;
use serde_json::Value;
use sqlx::mysql::{MySqlArguments, MySqlConnectOptions, MySqlPoolOptions, MySqlRow, MySqlSslMode};
use sqlx::{Column, Connection, MySqlConnection, MySqlPool, Row, TypeInfo};
use std::collections::BTreeMap;
use std::collections::HashSet;
use std::time::Instant;
use tokio::sync::RwLock;

pub struct MySqlDriver {
    pool: MySqlPool,
    /// Current database for metadata and unqualified user SQL. Switching it
    /// does not reopen the connection.
    database: RwLock<String>,
    /// `oceanbase` when the connection targets OceanBase (MySQL mode).
    flavor: String,
    #[allow(dead_code)]
    tunnel: Option<SshTunnel>,
}

impl MySqlDriver {
    pub async fn connect(
        config: &ConnectionConfig,
        host: &str,
        port: u16,
        password: Option<&str>,
        tunnel: Option<SshTunnel>,
    ) -> Result<Self, String> {
        let ssl_mode = match config.ssl_mode.as_str() {
            "" | "disabled" => MySqlSslMode::Disabled,
            "preferred" => MySqlSslMode::Preferred,
            "required" => MySqlSslMode::Required,
            "verify-ca" => MySqlSslMode::VerifyCa,
            "verify-full" => MySqlSslMode::VerifyIdentity,
            other => return Err(format!("不支持的 SSL 模式: {other}")),
        };
        let needs_ca = matches!(config.ssl_mode.as_str(), "verify-ca" | "verify-full");
        if needs_ca && config.ssl_ca_path.trim().is_empty() {
            return Err("verify-ca / verify-full 必须选择 CA 证书文件".to_string());
        }
        let ca_path = config.ssl_ca_path.trim();
        if !ca_path.is_empty() && !std::path::Path::new(ca_path).is_file() {
            return Err(format!("CA 证书文件不存在: {ca_path}"));
        }
        let client_cert = config.ssl_client_cert_path.trim();
        let client_key = config.ssl_client_key_path.trim();
        if client_cert.is_empty() != client_key.is_empty() {
            return Err("客户端证书与私钥必须同时选择".to_string());
        }
        if !client_cert.is_empty() && !std::path::Path::new(client_cert).is_file() {
            return Err(format!("客户端证书文件不存在: {client_cert}"));
        }
        if !client_key.is_empty() && !std::path::Path::new(client_key).is_file() {
            return Err(format!("客户端私钥文件不存在: {client_key}"));
        }

        let database = if config.database.trim().is_empty() {
            "mysql".to_string()
        } else {
            config.database.trim().to_string()
        };

        let default_port = crate::flavor::default_port(&config.driver, &config.flavor).unwrap_or(3306);
        let mut options = MySqlConnectOptions::new()
            .host(host)
            .port(if port == 0 { default_port } else { port })
            .username(&config.username)
            .password(password.unwrap_or_default())
            .ssl_mode(ssl_mode)
            .database(&database);
        if !ca_path.is_empty() {
            options = options.ssl_ca(ca_path);
        }
        if !client_cert.is_empty() {
            options = options
                .ssl_client_cert(client_cert)
                .ssl_client_key(client_key);
        }

        let mut pool_options = MySqlPoolOptions::new().max_connections(5);
        if config.read_only {
            // The command layer already rejects writes; MySQL 5.6+ can also
            // mark every new session read-only. Best-effort for compatible
            // kernels that do not implement the statement.
            pool_options = pool_options.after_connect(|connection, _| {
                Box::pin(async move {
                    let _ = sqlx::query("SET SESSION TRANSACTION READ ONLY")
                        .execute(&mut *connection)
                        .await;
                    Ok::<(), sqlx::Error>(())
                })
            });
        }
        let pool = pool_options
            .connect_with(options)
            .await
            .map_err(|error| format!("连接 MySQL 失败: {error}"))?;

        Ok(Self {
            pool,
            database: RwLock::new(database),
            flavor: config.flavor.clone(),
            tunnel,
        })
    }

    async fn current_database(&self) -> String {
        self.database.read().await.clone()
    }

    /// Vendor-internal schemas that are not user data and should not show up
    /// in database pickers or global object metadata: OceanBase tenant schemas
    /// and TiDB monitoring / inspection schemas.
    fn vendor_schema(&self, name: &str) -> bool {
        let lower = name.to_ascii_lowercase();
        match self.flavor.as_str() {
            "oceanbase" => matches!(lower.as_str(), "oceanbase" | "__recyclebin"),
            "tidb" => matches!(lower.as_str(), "metrics_schema" | "inspection_schema"),
            _ => false,
        }
    }

    fn hidden_schema(&self, name: &str) -> bool {
        self.vendor_schema(name)
    }

    /// Schemas that must never be created or dropped from the app. Vendor
    /// schemas are protected on top of the MySQL set.
    fn protected_schema(&self, name: &str) -> bool {
        self.vendor_schema(name)
            || matches!(
                name.to_ascii_lowercase().as_str(),
                "information_schema" | "mysql" | "performance_schema" | "sys"
            )
    }

    /// On a failed dump query, probe each column expression once so the error
    /// can name the column instead of only the server function error.
    pub(crate) async fn identify_dump_failure(
        &self,
        table: &str,
        columns: &[String],
        oceanbase: bool,
    ) -> Option<(String, String)> {
        let database = self.current_database().await;
        let metadata = self.list_columns(table).await.ok()?;
        for name in columns {
            let expression = metadata
                .iter()
                .find(|column| &column.name == name)
                .map(|column| mysql_dump_expression(column, oceanbase).0)
                .unwrap_or_else(|| quote_identifier(name));
            let sql = format!(
                "SELECT {expression} FROM {} LIMIT 1",
                qualified_identifier(&database, table)
            );
            if let Err(error) = sqlx::raw_sql(sqlx::AssertSqlSafe(sql))
                .fetch_optional(&self.pool)
                .await
            {
                return Some((name.clone(), error.to_string()));
            }
        }
        None
    }

    async fn fetch_cell_hex(
        &self,
        sql: &str,
        keys: &[ColumnValue],
        offset: u64,
        length: u64,
    ) -> Result<Option<String>, sqlx::Error> {
        let mut query = sqlx::query(sqlx::AssertSqlSafe(sql.to_string()));
        let position = i64::try_from(offset.saturating_add(1)).unwrap_or(i64::MAX);
        let take = i64::try_from(length).unwrap_or(i64::MAX);
        query = query.bind(position).bind(take);
        for key in keys {
            if !key.value.is_null() {
                query = bind_json_mysql(query, &key.value);
            }
        }
        let row = query.fetch_optional(&self.pool).await?;
        let Some(row) = row else {
            return Ok(None);
        };
        // A NULL cell and an empty one are both reported as an empty string;
        // `None` is reserved for "no matching row".
        let hex: Option<String> = row.try_get(0)?;
        Ok(Some(hex.unwrap_or_default()))
    }
}

async fn execute_on_connection(
    connection: &mut MySqlConnection,
    sql: &str,
    max_rows: usize,
) -> Result<QueryResult, String> {
    let started = Instant::now();
    let sql = sql.trim();
    if sql.is_empty() {
        return Err("SQL 不能为空".to_string());
    }

    if is_read_query("mysql", sql) {
        // Stream rows instead of materializing the whole result: the UI only
        // shows `max_rows`, so a large table must not cost memory
        // proportional to its row count. Drain the stream afterwards so the
        // pooled connection is clean for the next statement.
        let mut stream = sqlx::raw_sql(sqlx::AssertSqlSafe(sql)).fetch(&mut *connection);
        let mut columns: Vec<String> = Vec::new();
        let mut values: Vec<Vec<Value>> = Vec::with_capacity(max_rows.min(256));
        let mut truncated = false;
        while let Some(row) = stream
            .try_next()
            .await
            .map_err(|error| format!("查询失败: {error}"))?
        {
            if columns.is_empty() && row.len() > 0 {
                columns = row
                    .columns()
                    .iter()
                    .map(|column| column.name().to_string())
                    .collect();
            }
            if values.len() < max_rows {
                values.push(
                    (0..row.len())
                        .map(|index| value_to_json(&row, index))
                        .collect(),
                );
            } else {
                truncated = true;
            }
        }

        Ok(QueryResult {
            columns,
            rows: values,
            rows_affected: 0,
            elapsed_ms: started.elapsed().as_millis() as u64,
            truncated,
            is_query: true,
        })
    } else {
        let result = sqlx::raw_sql(sqlx::AssertSqlSafe(sql))
            .execute(&mut *connection)
            .await
            .map_err(|error| format!("执行失败: {error}"))?;

        Ok(QueryResult {
            columns: Vec::new(),
            rows: Vec::new(),
            rows_affected: result.rows_affected(),
            elapsed_ms: started.elapsed().as_millis() as u64,
            truncated: false,
            is_query: false,
        })
    }
}

struct MySqlSession {
    connection: sqlx::pool::PoolConnection<sqlx::MySql>,
}

#[async_trait]
impl DatabaseSession for MySqlSession {
    async fn begin(&mut self) -> Result<(), String> {
        sqlx::raw_sql("START TRANSACTION")
            .execute(&mut *self.connection)
            .await
            .map_err(|error| format!("开启事务失败: {error}"))?;
        Ok(())
    }

    async fn execute(&mut self, sql: &str, max_rows: usize) -> Result<QueryResult, String> {
        execute_on_connection(&mut self.connection, sql, max_rows).await
    }

    async fn commit(&mut self) -> Result<(), String> {
        sqlx::raw_sql("COMMIT")
            .execute(&mut *self.connection)
            .await
            .map_err(|error| format!("提交事务失败: {error}"))?;
        Ok(())
    }

    async fn rollback(&mut self) -> Result<(), String> {
        sqlx::raw_sql("ROLLBACK")
            .execute(&mut *self.connection)
            .await
            .map_err(|error| format!("回滚事务失败: {error}"))?;
        Ok(())
    }

    async fn backend_id(&mut self) -> Result<Option<i64>, String> {
        let id: i64 = sqlx::query_scalar("SELECT CONNECTION_ID()")
            .fetch_one(&mut *self.connection)
            .await
            .map_err(|error| format!("读取连接 ID 失败: {error}"))?;
        Ok(Some(id))
    }
}

#[async_trait]
impl DatabaseDriver for MySqlDriver {
    async fn test_connection(&self) -> Result<(), String> {
        sqlx::query("SELECT 1")
            .execute(&self.pool)
            .await
            .map_err(|error| format!("连接测试失败: {error}"))?;
        Ok(())
    }

    async fn list_databases(&self) -> Result<Vec<String>, String> {
        let rows: Vec<String> = sqlx::query_scalar(
            "SELECT schema_name FROM information_schema.schemata ORDER BY schema_name",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|error| format!("读取数据库列表失败: {error}"))?;
        Ok(rows
            .into_iter()
            .filter(|name| !self.hidden_schema(name))
            .collect())
    }

    async fn context(&self) -> (Option<String>, Option<String>) {
        (Some(self.current_database().await), None)
    }

    async fn list_tables(&self) -> Result<Vec<TableInfo>, String> {
        let database = self.current_database().await;

        let rows = sqlx::query(
            "SELECT table_name, table_type \
             FROM information_schema.tables \
             WHERE table_schema = ? \
             ORDER BY table_type, table_name",
        )
        .bind(&database)
        .fetch_all(&self.pool)
        .await
        .map_err(|error| format!("读取表列表失败: {error}"))?;

        let mut objects: Vec<TableInfo> = rows
            .into_iter()
            .map(|row| {
                let name: String = row.try_get(0).unwrap_or_default();
                let raw_kind: String = row.try_get(1).unwrap_or_default();
                let kind = if raw_kind.eq_ignore_ascii_case("VIEW")
                    || raw_kind.eq_ignore_ascii_case("SYSTEM VIEW")
                {
                    "view"
                } else if raw_kind.eq_ignore_ascii_case("SEQUENCE") {
                    "sequence"
                } else {
                    "table"
                };
                TableInfo {
                    name,
                    kind: kind.to_string(),
                }
            })
            .collect();

        if let Ok(routines) = sqlx::query(
            "SELECT routine_name, routine_type \
             FROM information_schema.routines \
             WHERE routine_schema = ? \
             ORDER BY routine_type, routine_name",
        )
        .bind(&database)
        .fetch_all(&self.pool)
        .await
        {
            objects.extend(routines.into_iter().map(|row| {
                let name: String = row.try_get(0).unwrap_or_default();
                let raw_kind: String = row.try_get(1).unwrap_or_default();
                TableInfo {
                    name,
                    kind: if raw_kind.eq_ignore_ascii_case("PROCEDURE") {
                        "procedure".to_string()
                    } else {
                        "function".to_string()
                    },
                }
            }));
        }

        if let Ok(triggers) = sqlx::query(
            "SELECT DISTINCT trigger_name FROM information_schema.triggers \
             WHERE trigger_schema = ? \
             ORDER BY trigger_name",
        )
        .bind(&database)
        .fetch_all(&self.pool)
        .await
        {
            objects.extend(triggers.into_iter().map(|row| TableInfo {
                name: row.try_get(0).unwrap_or_default(),
                kind: "trigger".to_string(),
            }));
        }

        if let Ok(events) = sqlx::query(
            "SELECT event_name FROM information_schema.events \
             WHERE event_schema = ? \
             ORDER BY event_name",
        )
        .bind(&database)
        .fetch_all(&self.pool)
        .await
        {
            objects.extend(events.into_iter().map(|row| TableInfo {
                name: row.try_get(0).unwrap_or_default(),
                kind: "event".to_string(),
            }));
        }

        Ok(objects)
    }

    async fn list_database_objects(&self) -> Result<Vec<DatabaseObjects>, String> {
        let mut map: BTreeMap<String, Vec<TableInfo>> = BTreeMap::new();

        let relations = sqlx::query(
            "SELECT table_schema, table_name, table_type \
             FROM information_schema.tables \
             ORDER BY table_schema, table_type, table_name",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|error| format!("读取全部数据库对象失败: {error}"))?;

        for row in relations {
            let database: String = row.try_get(0).unwrap_or_default();
            let name: String = row.try_get(1).unwrap_or_default();
            let raw_kind: String = row.try_get(2).unwrap_or_default();
            let kind = if raw_kind.eq_ignore_ascii_case("VIEW")
                || raw_kind.eq_ignore_ascii_case("SYSTEM VIEW")
            {
                "view"
            } else if raw_kind.eq_ignore_ascii_case("SEQUENCE") {
                "sequence"
            } else {
                "table"
            };
            map.entry(database).or_default().push(TableInfo {
                name,
                kind: kind.to_string(),
            });
        }

        if let Ok(routines) = sqlx::query(
            "SELECT routine_schema, routine_name, routine_type \
             FROM information_schema.routines \
             ORDER BY routine_schema, routine_type, routine_name",
        )
        .fetch_all(&self.pool)
        .await
        {
            for row in routines {
                let database: String = row.try_get(0).unwrap_or_default();
                let name: String = row.try_get(1).unwrap_or_default();
                let raw_kind: String = row.try_get(2).unwrap_or_default();
                map.entry(database).or_default().push(TableInfo {
                    name,
                    kind: if raw_kind.eq_ignore_ascii_case("PROCEDURE") {
                        "procedure".to_string()
                    } else {
                        "function".to_string()
                    },
                });
            }
        }

        if let Ok(triggers) = sqlx::query(
            "SELECT DISTINCT trigger_schema, trigger_name \
             FROM information_schema.triggers \
             ORDER BY trigger_schema, trigger_name",
        )
        .fetch_all(&self.pool)
        .await
        {
            for row in triggers {
                let database: String = row.try_get(0).unwrap_or_default();
                map.entry(database).or_default().push(TableInfo {
                    name: row.try_get(1).unwrap_or_default(),
                    kind: "trigger".to_string(),
                });
            }
        }

        if let Ok(events) = sqlx::query(
            "SELECT event_schema, event_name \
             FROM information_schema.events \
             ORDER BY event_schema, event_name",
        )
        .fetch_all(&self.pool)
        .await
        {
            for row in events {
                let database: String = row.try_get(0).unwrap_or_default();
                map.entry(database).or_default().push(TableInfo {
                    name: row.try_get(1).unwrap_or_default(),
                    kind: "event".to_string(),
                });
            }
        }

        map.retain(|database, _| !self.hidden_schema(database));
        Ok(map
            .into_iter()
            .map(|(database, objects)| DatabaseObjects { database, objects })
            .collect())
    }

    async fn switch_database(&self, database: &str) -> Result<(), String> {
        let database = database.trim();
        if database.is_empty() {
            return Err("数据库名不能为空".to_string());
        }

        let exists: Option<String> = sqlx::query_scalar(
            "SELECT schema_name FROM information_schema.schemata \
             WHERE schema_name = ?",
        )
        .bind(database)
        .fetch_optional(&self.pool)
        .await
        .map_err(|error| format!("校验数据库失败: {error}"))?;

        if exists.is_none() {
            return Err(format!("数据库不存在: {database}"));
        }

        *self.database.write().await = database.to_string();
        Ok(())
    }

    async fn list_foreign_keys(&self, table: &str) -> Result<Vec<ForeignKeyInfo>, String> {
        let database = self.current_database().await;
        mysql_foreign_keys(&self.pool, &database, table).await
    }

    async fn index_table(&self, index_name: &str) -> Result<Option<String>, String> {
        let database = self.current_database().await;
        sqlx::query_scalar(
            "SELECT table_name FROM information_schema.statistics \
             WHERE table_schema = ? AND index_name = ? LIMIT 1",
        )
        .bind(&database)
        .bind(index_name)
        .fetch_optional(&self.pool)
        .await
        .map_err(|error| format!("读取索引所属表失败: {error}"))
    }

    async fn execute(&self, sql: &str, max_rows: usize) -> Result<QueryResult, String> {
        // Pin one pooled connection so `USE` and the user's SQL share a
        // session; switching databases no longer reconnects the pool.
        let database = self.current_database().await;
        let mut connection = self
            .pool
            .acquire()
            .await
            .map_err(|error| format!("获取数据库连接失败: {error}"))?;
        let use_database = format!("USE {}", quote_identifier(&database));
        sqlx::raw_sql(sqlx::AssertSqlSafe(use_database))
            .execute(&mut *connection)
            .await
            .map_err(|error| format!("切换当前数据库失败: {error}"))?;

        execute_on_connection(&mut connection, sql, max_rows).await
    }

    async fn open_session(&self) -> Result<Box<dyn DatabaseSession>, String> {
        let database = self.current_database().await;
        let mut connection = self
            .pool
            .acquire()
            .await
            .map_err(|error| format!("获取数据库连接失败: {error}"))?;
        let use_database = format!("USE {}", quote_identifier(&database));
        sqlx::raw_sql(sqlx::AssertSqlSafe(use_database))
            .execute(&mut *connection)
            .await
            .map_err(|error| format!("切换当前数据库失败: {error}"))?;
        Ok(Box::new(MySqlSession { connection }))
    }

    async fn cancel_backend_query(&self, backend_id: i64) -> Result<bool, String> {
        // KILL QUERY ends only the statement; the session itself stays open.
        // Do not escalate to KILL <id>: that would drop the connection and
        // any open transaction.
        let sql = format!("KILL QUERY {backend_id}");
        // KILL is a control command; PolarDB-X only accepts it through the
        // text protocol, where prepared statements are limited to DML.
        match sqlx::raw_sql(sqlx::AssertSqlSafe(sql))
            .execute(&self.pool)
            .await
        {
            Ok(_) => Ok(true),
            Err(error) => Err(format!(
                "取消查询失败（可能需要 PROCESS 权限，或语句已结束）: {error}"
            )),
        }
    }

    async fn list_columns(&self, table: &str) -> Result<Vec<ColumnInfo>, String> {
        let database = self.current_database().await;
        let rows = sqlx::query(
            "SELECT column_name, column_type, is_nullable, column_key, extra, column_default, column_comment \
             FROM information_schema.columns \
             WHERE table_schema = ? AND table_name = ? \
             ORDER BY ordinal_position",
        )
        .bind(&database)
        .bind(table)
        .fetch_all(&self.pool)
        .await
        .map_err(|error| format!("读取字段信息失败: {error}"))?;

        Ok(rows
            .into_iter()
            .map(|row| {
                let name: String = row.try_get(0).unwrap_or_default();
                let data_type: String = row.try_get(1).unwrap_or_default();
                let nullable: String = row.try_get(2).unwrap_or_default();
                let column_key: String = row.try_get(3).unwrap_or_default();
                let extra: String = row.try_get(4).unwrap_or_default();
                let default_value: Option<String> = row.try_get(5).ok().flatten();
                let comment: Option<String> = row.try_get(6).ok().flatten();

                ColumnInfo {
                    name,
                    data_type,
                    nullable: nullable.eq_ignore_ascii_case("YES"),
                    primary_key: column_key.eq_ignore_ascii_case("PRI"),
                    auto_increment: extra.to_ascii_lowercase().contains("auto_increment"),
                    default_value,
                    comment: comment.filter(|value| !value.trim().is_empty()),
                }
            })
            .collect())
    }

    async fn scope_columns(&self) -> Result<Vec<ScopeTableColumns>, String> {
        let database = self.current_database().await;
        let rows = sqlx::query(
            "SELECT c.table_name, t.table_type, c.column_name, c.column_type, \
                    c.is_nullable, c.column_key, c.extra, c.column_default \
             FROM information_schema.columns c \
             JOIN information_schema.tables t \
               ON t.table_schema = c.table_schema AND t.table_name = c.table_name \
             WHERE c.table_schema = ? AND t.table_type IN ('BASE TABLE', 'VIEW') \
             ORDER BY c.table_name, c.ordinal_position",
        )
        .bind(&database)
        .fetch_all(&self.pool)
        .await
        .map_err(|error| format!("读取补全元数据失败: {error}"))?;

        let mut grouped: BTreeMap<String, (String, Vec<ColumnInfo>)> = BTreeMap::new();
        for row in rows {
            let table_name: String = row.try_get(0).unwrap_or_default();
            let table_type: String = row.try_get(1).unwrap_or_default();
            let kind = if table_type.eq_ignore_ascii_case("VIEW") {
                "view"
            } else {
                "table"
            };
            let nullable: String = row.try_get(4).unwrap_or_default();
            let column_key: String = row.try_get(5).unwrap_or_default();
            let extra: String = row.try_get(6).unwrap_or_default();
            let default_value: Option<String> = row.try_get(7).ok().flatten();
            let column = ColumnInfo {
                name: row.try_get(2).unwrap_or_default(),
                data_type: row.try_get(3).unwrap_or_default(),
                nullable: nullable.eq_ignore_ascii_case("YES"),
                primary_key: column_key.eq_ignore_ascii_case("PRI"),
                auto_increment: extra.to_ascii_lowercase().contains("auto_increment"),
                default_value,
                comment: None,
            };
            grouped
                .entry(table_name)
                .or_insert_with(|| (kind.to_string(), Vec::new()))
                .1
                .push(column);
        }

        Ok(grouped
            .into_iter()
            .map(|(name, (kind, columns))| ScopeTableColumns {
                name,
                kind,
                columns,
            })
            .collect())
    }

    async fn table_structure(&self, table: &str) -> Result<TableStructure, String> {
        let database = self.current_database().await;
        let columns = self.list_columns(table).await?;
        let indexes = mysql_indexes(&self.pool, &database, table).await?;
        let foreign_keys = mysql_foreign_keys(&self.pool, &database, table).await?;

        let ddl_sql = format!(
            "SHOW CREATE TABLE {}",
            qualified_identifier(&database, table)
        );
        // SHOW statements are not reliably supported by the prepared
        // statement protocol (notably MariaDB); use the simple protocol.
        let rows = sqlx::raw_sql(sqlx::AssertSqlSafe(ddl_sql))
            .fetch_all(&self.pool)
            .await
            .map_err(|error| format!("读取 DDL 失败（数据库 {database} · 表 {table}）: {error}"))?;
        let ddl = rows
            .first()
            .and_then(|row| row_text(row, 1))
            .unwrap_or_default();

        Ok(TableStructure {
            columns,
            indexes,
            foreign_keys,
            ddl,
        })
    }

    async fn execute_transaction(&self, statements: &[String]) -> Result<u64, String> {
        if statements.is_empty() {
            return Ok(0);
        }
        let database = self.current_database().await;
        let mut connection = self
            .pool
            .acquire()
            .await
            .map_err(|error| format!("获取数据库连接失败: {error}"))?;
        let use_database = format!("USE {}", quote_identifier(&database));
        sqlx::raw_sql(sqlx::AssertSqlSafe(use_database))
            .execute(&mut *connection)
            .await
            .map_err(|error| format!("切换当前数据库失败: {error}"))?;

        let mut transaction = connection
            .begin()
            .await
            .map_err(|error| format!("开启事务失败: {error}"))?;
        let mut count = 0u64;
        for (index, statement) in statements.iter().enumerate() {
            sqlx::raw_sql(sqlx::AssertSqlSafe(statement.as_str()))
                .execute(&mut *transaction)
                .await
                .map_err(|error| {
                    format!("第 {} 条语句执行失败（事务已回滚）: {error}", index + 1)
                })?;
            count += 1;
        }
        transaction
            .commit()
            .await
            .map_err(|error| format!("提交事务失败: {error}"))?;
        Ok(count)
    }

    async fn read_rows(
        &self,
        table: &str,
        limit: u64,
        offset: u64,
        filter: Option<&str>,
        order_by: Option<&str>,
        order_dir: Option<&str>,
    ) -> Result<TableRows, String> {
        let database = self.current_database().await;
        let columns = self.list_columns(table).await?;
        let identifier = qualified_identifier(&database, table);
        let filter = filter.map(str::trim).filter(|value| !value.is_empty());
        if filter.is_some_and(|value| value.contains(';')) {
            return Err("WHERE 条件不能包含分号".to_string());
        }
        let where_clause = filter
            .map(|value| format!(" WHERE {value}"))
            .unwrap_or_default();

        let count_sql = format!("SELECT COUNT(*) FROM {identifier}{where_clause}");
        let total: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(count_sql))
            .fetch_one(&self.pool)
            .await
            .map_err(|error| format!("读取总行数失败: {error}"))?;

        let order_clause = if let Some(column) = order_by {
            if !columns.iter().any(|item| item.name == column) {
                return Err(format!("排序字段不存在: {column}"));
            }
            let direction = if order_dir
                .map(|value| value.eq_ignore_ascii_case("desc"))
                .unwrap_or(false)
            {
                "DESC"
            } else {
                "ASC"
            };
            format!(" ORDER BY {} {direction}", quote_identifier(column))
        } else {
            String::new()
        };

        let sql =
            format!("SELECT * FROM {identifier}{where_clause}{order_clause} LIMIT ? OFFSET ?");
        let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(limit as i64)
            .bind(offset as i64)
            .fetch_all(&self.pool)
            .await
            .map_err(|error| format!("读取表数据失败: {error}"))?;

        let values = rows
            .iter()
            .map(|row| {
                (0..row.len())
                    .map(|index| value_to_json(row, index))
                    .collect()
            })
            .collect();

        Ok(TableRows {
            columns,
            rows: values,
            total: total.max(0) as u64,
            offset,
            limit,
        })
    }

    async fn export_rows(
        &self,
        table: &str,
        limit: Option<u64>,
        sink: &mut (dyn FnMut(Vec<Value>) -> Result<(), String> + Send),
    ) -> Result<u64, String> {
        let database = self.current_database().await;
        let mut sql = format!("SELECT * FROM {}", qualified_identifier(&database, table));
        if let Some(limit) = limit {
            sql.push_str(&format!(" LIMIT {limit}"));
        }
        let mut stream = sqlx::query(sqlx::AssertSqlSafe(sql)).fetch(&self.pool);
        let mut count = 0u64;
        while let Some(row) = stream
            .try_next()
            .await
            .map_err(|error| format!("导出查询失败: {error}"))?
        {
            let values = (0..row.len())
                .map(|index| value_to_json(&row, index))
                .collect();
            sink(values)?;
            count += 1;
        }
        Ok(count)
    }

    async fn read_rows_sorted(
        &self,
        table: &str,
        limit: u64,
        offset: u64,
        filter: Option<&str>,
        sorts: &[crate::models::TableSort],
    ) -> Result<TableRows, String> {
        let database = self.current_database().await;
        let columns = self.list_columns(table).await?;
        let identifier = qualified_identifier(&database, table);
        let filter = filter.map(str::trim).filter(|value| !value.is_empty());
        if filter.is_some_and(|value| value.contains(';')) {
            return Err("WHERE 条件不能包含分号".to_string());
        }
        let where_clause = filter
            .map(|value| format!(" WHERE {value}"))
            .unwrap_or_default();
        let count_sql = format!("SELECT COUNT(*) FROM {identifier}{where_clause}");
        let total: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(count_sql))
            .fetch_one(&self.pool)
            .await
            .map_err(|error| format!("读取总行数失败: {error}"))?;

        let mut order_columns: Vec<(String, String)> = Vec::new();
        for sort in sorts {
            if !columns.iter().any(|column| column.name == sort.column) {
                return Err(format!("排序字段不存在: {}", sort.column));
            }
            if order_columns
                .iter()
                .any(|(column, _)| column == &sort.column)
            {
                continue;
            }
            order_columns.push((
                sort.column.clone(),
                if sort.direction.eq_ignore_ascii_case("desc") {
                    "DESC".to_string()
                } else {
                    "ASC".to_string()
                },
            ));
        }
        if !order_columns.is_empty() {
            for column in columns.iter().filter(|column| column.primary_key) {
                if !order_columns.iter().any(|(name, _)| name == &column.name) {
                    order_columns.push((column.name.clone(), "ASC".to_string()));
                }
            }
        }
        let order_clause = if order_columns.is_empty() {
            String::new()
        } else {
            format!(
                " ORDER BY {}",
                order_columns
                    .iter()
                    .map(|(column, direction)| {
                        format!("{} {direction}", quote_identifier(column))
                    })
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        };
        let sql =
            format!("SELECT * FROM {identifier}{where_clause}{order_clause} LIMIT ? OFFSET ?");
        let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(limit as i64)
            .bind(offset as i64)
            .fetch_all(&self.pool)
            .await
            .map_err(|error| format!("读取表数据失败: {error}"))?;
        let values = rows
            .iter()
            .map(|row| {
                (0..row.len())
                    .map(|index| value_to_json(row, index))
                    .collect()
            })
            .collect();
        Ok(TableRows {
            columns,
            rows: values,
            total: total.max(0) as u64,
            offset,
            limit,
        })
    }

    async fn apply_table_changes(
        &self,
        table: &str,
        changes: &[crate::models::PendingTableChange],
    ) -> Result<usize, String> {
        let database = self.current_database().await;
        let table_ref = qualified_identifier(&database, table);
        let mut transaction = self
            .pool
            .begin()
            .await
            .map_err(|error| format!("开启批量事务失败: {error}"))?;
        let mut applied = 0usize;
        for (index, change) in changes.iter().enumerate() {
            let label = format!("第 {} 项（{}）", index + 1, change.kind);
            let result: Result<u64, String> = match change.kind.as_str() {
                "delete" => {
                    if change.keys.is_empty() {
                        Err("删除缺少主键条件".to_string())
                    } else {
                        let where_clause = change
                            .keys
                            .iter()
                            .map(|key| {
                                if key.value.is_null() {
                                    format!("{} IS NULL", quote_identifier(&key.column))
                                } else {
                                    format!("{} = ?", quote_identifier(&key.column))
                                }
                            })
                            .collect::<Vec<_>>()
                            .join(" AND ");
                        let sql = format!(
                            "DELETE FROM {table_ref} WHERE {where_clause}{}",
                            if change.single_row { " LIMIT 1" } else { "" }
                        );
                        let mut query = sqlx::query(sqlx::AssertSqlSafe(sql));
                        for key in &change.keys {
                            if !key.value.is_null() {
                                query = bind_json_mysql(query, &key.value);
                            }
                        }
                        query
                            .execute(&mut *transaction)
                            .await
                            .map(|result| result.rows_affected())
                            .map_err(|error| format!("删除失败: {error}"))
                    }
                }
                "update" => {
                    if change.keys.is_empty() {
                        Err("更新缺少主键条件".to_string())
                    } else if change.changes.is_empty() {
                        Err("更新没有字段变更".to_string())
                    } else {
                        let set_clause = change
                            .changes
                            .iter()
                            .map(|item| format!("{} = ?", quote_identifier(&item.column)))
                            .collect::<Vec<_>>()
                            .join(", ");
                        let where_clause = change
                            .keys
                            .iter()
                            .map(|key| {
                                if key.value.is_null() {
                                    format!("{} IS NULL", quote_identifier(&key.column))
                                } else {
                                    format!("{} = ?", quote_identifier(&key.column))
                                }
                            })
                            .collect::<Vec<_>>()
                            .join(" AND ");
                        let sql = format!(
                            "UPDATE {table_ref} SET {set_clause} WHERE {where_clause}{}",
                            if change.single_row { " LIMIT 1" } else { "" }
                        );
                        let mut query = sqlx::query(sqlx::AssertSqlSafe(sql));
                        for item in &change.changes {
                            query = bind_json_mysql(query, &item.value);
                        }
                        for key in &change.keys {
                            if !key.value.is_null() {
                                query = bind_json_mysql(query, &key.value);
                            }
                        }
                        query
                            .execute(&mut *transaction)
                            .await
                            .map(|result| result.rows_affected())
                            .map_err(|error| format!("更新失败: {error}"))
                    }
                }
                "insert" => {
                    let sql = if change.values.is_empty() {
                        format!("INSERT INTO {table_ref} () VALUES ()")
                    } else {
                        let fields = change
                            .values
                            .iter()
                            .map(|item| quote_identifier(&item.column))
                            .collect::<Vec<_>>()
                            .join(", ");
                        let placeholders = vec!["?"; change.values.len()].join(", ");
                        format!("INSERT INTO {table_ref} ({fields}) VALUES ({placeholders})")
                    };
                    let mut query = sqlx::query(sqlx::AssertSqlSafe(sql));
                    for item in &change.values {
                        query = bind_json_mysql(query, &item.value);
                    }
                    query
                        .execute(&mut *transaction)
                        .await
                        .map(|result| result.rows_affected())
                        .map_err(|error| format!("新增失败: {error}"))
                }
                other => Err(format!("未知变更类型: {other}")),
            };
            match result {
                Ok(rows) => {
                    let needs_one = matches!(change.kind.as_str(), "delete" | "update");
                    if needs_one && rows != 1 {
                        let _ = transaction.rollback().await;
                        return Err(format!(
                            "{label} 目标行已不存在或已变化（影响 {rows} 行），已回滚"
                        ));
                    }
                    applied += 1;
                }
                Err(error) => {
                    let _ = transaction.rollback().await;
                    return Err(format!("{label} {error}，已回滚"));
                }
            }
        }
        transaction
            .commit()
            .await
            .map_err(|error| format!("提交批量事务失败: {error}"))?;
        Ok(applied)
    }

    async fn dump_insert_plan(&self, table: &str) -> Result<(Vec<String>, String), String> {
        let database = self.current_database().await;
        // `EXTRA` is not exposed by every MySQL-compatible server; fall back to
        // `GENERATION_EXPRESSION` and, failing that, treat no column as
        // generated instead of blocking the whole export.
        let generated: HashSet<String> = match sqlx::query_scalar(
            "SELECT column_name FROM information_schema.columns \
             WHERE table_schema = ? AND table_name = ? \
               AND UPPER(extra) LIKE '%GENERATED%'",
        )
        .bind(&database)
        .bind(table)
        .fetch_all(&self.pool)
        .await
        {
            Ok(names) => names,
            Err(_) => sqlx::query_scalar(
                "SELECT column_name FROM information_schema.columns \
                 WHERE table_schema = ? AND table_name = ? \
                   AND generation_expression <> ''",
            )
            .bind(&database)
            .bind(table)
            .fetch_all(&self.pool)
            .await
            .unwrap_or_default(),
        }
        .into_iter()
        .collect();
        let columns = self
            .list_columns(table)
            .await?
            .into_iter()
            .filter(|column| !generated.contains(&column.name))
            .map(|column| column.name)
            .collect();
        Ok((columns, String::new()))
    }

    async fn stream_sql_literal_rows(
        &self,
        table: &str,
        columns: &[String],
        sink: &mut (dyn FnMut(Vec<Option<String>>) -> Result<(), String> + Send),
    ) -> Result<u64, String> {
        if columns.is_empty() {
            return Ok(0);
        }
        let database = self.current_database().await;
        let metadata = self.list_columns(table).await?;
        let oceanbase = self.flavor == "oceanbase";
        let (expressions, modes): (Vec<String>, Vec<DumpLiteral>) = columns
            .iter()
            .map(|name| {
                metadata
                    .iter()
                    .find(|column| &column.name == name)
                    .map(|column| mysql_dump_expression(column, oceanbase))
                    .unwrap_or_else(|| {
                        if oceanbase {
                            (quote_identifier(name), DumpLiteral::Text)
                        } else {
                            (
                                format!("QUOTE({})", quote_identifier(name)),
                                DumpLiteral::Sql,
                            )
                        }
                    })
            })
            .unzip();
        let expressions = expressions.join(", ");
        let sql = format!(
            "SELECT {expressions} FROM {}",
            qualified_identifier(&database, table)
        );
        // The text protocol keeps CAST(... AS UNSIGNED) and the other dump
        // expressions as their textual form; the binary protocol would return
        // BIT as raw numeric bytes and corrupt the generated literal.
        let mut stream = sqlx::raw_sql(sqlx::AssertSqlSafe(sql)).fetch(&self.pool);
        let mut count = 0u64;
        loop {
            let next = stream.try_next().await;
            let row = match next {
                Ok(row) => row,
                Err(error) => {
                    let detail = if count == 0 {
                        match self
                            .identify_dump_failure(table, columns, oceanbase)
                            .await
                        {
                            Some((column, cause)) => {
                                format!("列「{column}」生成字面量失败: {cause}（原错误: {error}）")
                            }
                            None => error.to_string(),
                        }
                    } else {
                        error.to_string()
                    };
                    return Err(format!("读取表 {table} 的数据失败: {detail}"));
                }
            };
            let Some(row) = row else {
                break;
            };
            let values = (0..columns.len())
                .map(|index| {
                    // The expressions above always return text (or NULL), so
                    // decode without the declared-type compatibility check;
                    // CAST(... AS UNSIGNED) reports a numeric type.
                    row.try_get_unchecked::<Option<String>, _>(index)
                        .ok()
                        .flatten()
                        .map(|text| match modes[index] {
                            DumpLiteral::Sql => text,
                            DumpLiteral::Text => mysql_quote_literal(&text),
                            DumpLiteral::Hex => format!("X'{text}'"),
                        })
                })
                .collect::<Vec<_>>();
            sink(values)?;
            count += 1;
        }
        Ok(count)
    }

    async fn dump_object_drop(&self, kind: &str, name: &str) -> Result<String, String> {
        let keyword = match kind {
            "table" => "TABLE",
            "view" => "VIEW",
            "procedure" => "PROCEDURE",
            "function" => "FUNCTION",
            "trigger" => "TRIGGER",
            "event" => "EVENT",
            "sequence" => "SEQUENCE",
            _ => return Err(format!("MySQL 不支持删除该对象类型: {kind}")),
        };
        Ok(format!(
            "DROP {keyword} IF EXISTS {};",
            quote_identifier(name)
        ))
    }

    async fn update_row(
        &self,
        table: &str,
        keys: &[ColumnValue],
        changes: &[ColumnValue],
        single_row: bool,
    ) -> Result<u64, String> {
        if keys.is_empty() {
            return Err("该表没有可用的行标识，无法安全编辑".to_string());
        }
        if changes.is_empty() {
            return Ok(0);
        }

        let schema = self.current_database().await;
        let set_clause = changes
            .iter()
            .map(|item| format!("{} = ?", quote_identifier(&item.column)))
            .collect::<Vec<_>>()
            .join(", ");
        let key_clause = keys
            .iter()
            .map(|item| {
                if item.value.is_null() {
                    format!("{} IS NULL", quote_identifier(&item.column))
                } else {
                    format!("{} = ?", quote_identifier(&item.column))
                }
            })
            .collect::<Vec<_>>()
            .join(" AND ");
        let sql = format!(
            "UPDATE {} SET {set_clause} WHERE {key_clause}{}",
            qualified_identifier(&schema, table),
            if single_row { " LIMIT 1" } else { "" }
        );

        let mut query = sqlx::query(sqlx::AssertSqlSafe(sql));
        for change in changes {
            query = bind_json_mysql(query, &change.value);
        }
        for key in keys {
            if !key.value.is_null() {
                query = bind_json_mysql(query, &key.value);
            }
        }

        let result = query
            .execute(&self.pool)
            .await
            .map_err(|error| {
                // Some MySQL-compatible kernels (older OceanBase, distributed
                // engines such as TDSQL / PolarDB-X) reject LIMIT on UPDATE.
                // Only tables without a primary key need it here.
                if single_row && syntax_error(&error) {
                    format!(
                        "更新行失败: {error}（{} 可能不支持带 LIMIT 的 UPDATE，\
                         该表没有主键，请先添加主键后再编辑）",
                        crate::flavor::label("mysql", &self.flavor)
                    )
                } else {
                    format!("更新行失败: {error}")
                }
            })?;

        Ok(result.rows_affected())
    }

    async fn insert_row(&self, table: &str, values: &[ColumnValue]) -> Result<u64, String> {
        let database = self.current_database().await;
        let identifier = qualified_identifier(&database, table);
        let sql = if values.is_empty() {
            format!("INSERT INTO {identifier} () VALUES ()")
        } else {
            let fields = values
                .iter()
                .map(|item| quote_identifier(&item.column))
                .collect::<Vec<_>>()
                .join(", ");
            let placeholders = vec!["?"; values.len()].join(", ");
            format!("INSERT INTO {identifier} ({fields}) VALUES ({placeholders})")
        };

        let mut query = sqlx::query(sqlx::AssertSqlSafe(sql));
        for value in values {
            query = bind_json_mysql(query, &value.value);
        }

        let result = query
            .execute(&self.pool)
            .await
            .map_err(|error| format!("插入行失败: {error}"))?;

        Ok(result.rows_affected())
    }

    async fn delete_row(
        &self,
        table: &str,
        keys: &[ColumnValue],
        single_row: bool,
    ) -> Result<u64, String> {
        if keys.is_empty() {
            return Err("该表没有可用的行标识，无法安全删除".to_string());
        }

        let schema = self.current_database().await;
        let where_clause = keys
            .iter()
            .map(|item| {
                if item.value.is_null() {
                    format!("{} IS NULL", quote_identifier(&item.column))
                } else {
                    format!("{} = ?", quote_identifier(&item.column))
                }
            })
            .collect::<Vec<_>>()
            .join(" AND ");
        let sql = format!(
            "DELETE FROM {} WHERE {where_clause}{}",
            qualified_identifier(&schema, table),
            if single_row { " LIMIT 1" } else { "" }
        );

        let mut query = sqlx::query(sqlx::AssertSqlSafe(sql));
        for key in keys {
            if !key.value.is_null() {
                query = bind_json_mysql(query, &key.value);
            }
        }

        let result = query
            .execute(&self.pool)
            .await
            .map_err(|error| {
                if single_row && syntax_error(&error) {
                    format!(
                        "删除行失败: {error}（{} 可能不支持带 LIMIT 的 DELETE，\
                         该表没有主键，请先添加主键后再删除）",
                        crate::flavor::label("mysql", &self.flavor)
                    )
                } else {
                    format!("删除行失败: {error}")
                }
            })?;

        Ok(result.rows_affected())
    }

    async fn read_cell_hex(
        &self,
        table: &str,
        column: &str,
        _data_type: &str,
        keys: &[ColumnValue],
        offset: u64,
        length: u64,
    ) -> Result<String, String> {
        if keys.is_empty() {
            return Err("读取原始字节需要主键条件".to_string());
        }
        let database = self.current_database().await;
        let table_ref = qualified_identifier(&database, table);
        let where_clause = keys
            .iter()
            .map(|key| {
                if key.value.is_null() {
                    format!("{} IS NULL", quote_identifier(&key.column))
                } else {
                    format!("{} = ?", quote_identifier(&key.column))
                }
            })
            .collect::<Vec<_>>()
            .join(" AND ");
        let column_name = quote_identifier(column);
        let sql = format!(
            "SELECT HEX(SUBSTRING(CAST({column_name} AS BINARY), ?, ?)) FROM {table_ref} WHERE {where_clause} LIMIT 1"
        );
        let hex = match self
            .fetch_cell_hex(&sql, keys, offset, length)
            .await
        {
            Ok(hex) => hex,
            // Some MySQL-compatible servers (e.g. OceanBase) may not support
            // CAST AS BINARY; read the bytes without the cast instead.
            Err(error) if self.flavor == "oceanbase" => {
                let fallback = format!(
                    "SELECT HEX(SUBSTRING({column_name}, ?, ?)) FROM {table_ref} WHERE {where_clause} LIMIT 1"
                );
                self.fetch_cell_hex(&fallback, keys, offset, length)
                    .await
                    .map_err(|fallback_error| {
                        format!(
                            "读取单元格字节失败（列 {column}）: {error}；回退读取也失败: {fallback_error}"
                        )
                    })?
            }
            Err(error) => {
                return Err(format!("读取单元格字节失败（列 {column}）: {error}"));
            }
        };
        let Some(hex) = hex else {
            return Err("找不到匹配的行".to_string());
        };
        if hex.is_empty() {
            return Err("该字段为 NULL 或没有可读取的字节".to_string());
        }
        Ok(hex)
    }

    async fn object_ddl(&self, kind: &str, name: &str) -> Result<String, String> {
        let database = self.current_database().await;
        let qualified = qualified_identifier(&database, name);
        let (query, value_index) = match kind {
            "table" => (format!("SHOW CREATE TABLE {qualified}"), 1),
            "view" => (format!("SHOW CREATE VIEW {qualified}"), 1),
            "procedure" => (format!("SHOW CREATE PROCEDURE {qualified}"), 2),
            "function" => (format!("SHOW CREATE FUNCTION {qualified}"), 2),
            "trigger" => (format!("SHOW CREATE TRIGGER {qualified}"), 2),
            "event" => (format!("SHOW CREATE EVENT {qualified}"), 3),
            "sequence" => (format!("SHOW CREATE SEQUENCE {qualified}"), 1),
            _ => return Err("MySQL 不支持读取该对象类型的 DDL".to_string()),
        };

        let rows = match sqlx::raw_sql(sqlx::AssertSqlSafe(query))
            .fetch_all(&self.pool)
            .await
        {
            Ok(rows) => rows,
            Err(error) => {
                if kind == "event" {
                    return mysql_event_ddl(&self.pool, &database, name)
                        .await
                        .map_err(|fallback| {
                            format!(
                                "读取 DDL 失败（数据库 {database} · {name}）: {error}；\
                                 回退读取事件定义也失败: {fallback}"
                            )
                        });
                }
                return Err(format!(
                    "读取 DDL 失败（数据库 {database} · {name}）: {error}"
                ));
            }
        };

        rows.first()
            .and_then(|row| row_text(row, value_index))
            .filter(|value| !value.trim().is_empty())
            .ok_or_else(|| format!("没有可用的 DDL（数据库 {database} · {name}）"))
    }

    async fn create_database(
        &self,
        name: &str,
        charset: Option<&str>,
        collation: Option<&str>,
    ) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("数据库名称不能为空".to_string());
        }
        if self.protected_schema(name) {
            return Err("不能创建或覆盖系统数据库".to_string());
        }
        let charset = charset.unwrap_or("utf8mb4").trim().to_ascii_lowercase();
        if !schema_token(&charset) {
            return Err("字符集只能包含字母、数字和下划线".to_string());
        }
        // Ask the server instead of a fixed list: OceanBase supports charsets
        // (e.g. gb18030) that the classic MySQL whitelist misses, and support
        // differs by version. Fall back to the MySQL set if the view is absent.
        match sqlx::query_scalar::<_, String>(
            "SELECT character_set_name FROM information_schema.character_sets \
             WHERE character_set_name = ? LIMIT 1",
        )
        .bind(&charset)
        .fetch_optional(&self.pool)
        .await
        {
            Ok(Some(_)) => {}
            Ok(None) => return Err(format!("服务器不支持字符集: {charset}")),
            Err(_) => {
                const CHARSETS: &[&str] = &[
                    "utf8mb4", "utf8", "utf8mb3", "latin1", "gbk", "big5", "binary",
                ];
                if !CHARSETS.contains(&charset.as_str()) {
                    return Err("不支持的字符集".to_string());
                }
            }
        }
        let mut sql = format!(
            "CREATE DATABASE {} CHARACTER SET {charset}",
            quote_identifier(name)
        );
        if let Some(collation) = collation.map(str::trim).filter(|value| !value.is_empty()) {
            if !schema_token(collation) {
                return Err("排序规则只能包含字母、数字和下划线".to_string());
            }
            match sqlx::query_scalar::<_, String>(
                "SELECT character_set_name FROM information_schema.collations \
                 WHERE collation_name = ? LIMIT 1",
            )
            .bind(collation)
            .fetch_optional(&self.pool)
            .await
            {
                Ok(Some(collation_charset)) => {
                    if !collation_charset.eq_ignore_ascii_case(&charset) {
                        return Err(format!(
                            "排序规则 {collation} 属于字符集 {collation_charset}，\
                             与所选字符集 {charset} 不匹配"
                        ));
                    }
                }
                Ok(None) => return Err(format!("服务器不支持排序规则: {collation}")),
                // Compatible servers may not expose the view; let the server
                // validate the collation in that case.
                Err(_) => {}
            }
            sql.push_str(&format!(" COLLATE {collation}"));
        }
        sqlx::raw_sql(sqlx::AssertSqlSafe(sql))
            .execute(&self.pool)
            .await
            .map_err(|error| format!("创建数据库失败: {error}"))?;
        Ok(())
    }

    async fn drop_database(&self, name: &str) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("数据库名称不能为空".to_string());
        }
        if self.protected_schema(name) {
            return Err("不能删除系统数据库".to_string());
        }
        if self.current_database().await == name {
            self.switch_database("mysql").await?;
        }
        let sql = format!("DROP DATABASE {}", quote_identifier(name));
        sqlx::raw_sql(sqlx::AssertSqlSafe(sql))
            .execute(&self.pool)
            .await
            .map_err(|error| format!("删除数据库失败: {error}"))?;
        Ok(())
    }

    async fn save_object_definition(
        &self,
        kind: &str,
        name: &str,
        definition: &str,
    ) -> Result<(), String> {
        if kind != "view" {
            return Err("MySQL 仅支持在应用内修改视图定义".to_string());
        }
        // Refuse to overwrite a view that was dropped or renamed since the
        // dialog was opened.
        let _ = self.object_ddl("view", name).await?;
        let definition = definition.trim().trim_end_matches(';').trim();
        let upper = definition.to_ascii_uppercase();
        if !upper.starts_with("CREATE ") {
            return Err("视图定义必须以 CREATE ... VIEW 开头".to_string());
        }
        let sql = if upper.starts_with("CREATE OR REPLACE ") {
            definition.to_string()
        } else {
            format!(
                "CREATE OR REPLACE {}",
                definition["CREATE ".len()..].trim_start()
            )
        };
        self.execute(&sql, 1).await.map(|_| ())
    }

    async fn duplicate_table(&self, source: &str, target: &str) -> Result<(), String> {
        let database = self.current_database().await;
        let source = qualified_identifier(&database, source);
        let target = qualified_identifier(&database, target);

        sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            "CREATE TABLE {target} LIKE {source}"
        )))
        .execute(&self.pool)
        .await
        .map_err(|error| format!("创建表失败: {error}"))?;

        let copy_sql = format!("INSERT INTO {target} SELECT * FROM {source}");
        if let Err(error) = sqlx::raw_sql(sqlx::AssertSqlSafe(copy_sql))
            .execute(&self.pool)
            .await
        {
            let _ = sqlx::raw_sql(sqlx::AssertSqlSafe(format!("DROP TABLE {target}")))
                .execute(&self.pool)
                .await;
            return Err(format!("复制数据失败: {error}"));
        }
        Ok(())
    }

    async fn duplicate_view(&self, source: &str, target_name: &str) -> Result<(), String> {
        let ddl = self.object_ddl("view", source).await?;
        let ddl = super::driver::strip_mysql_definer(&ddl);
        let database = self.current_database().await;
        let replacement = qualified_identifier(&database, target_name);
        let ddl = super::driver::rename_ddl_object(&ddl, &replacement)?;
        // SHOW CREATE VIEW is server-provided text; a single CREATE VIEW only.
        ensure_create_table_or_view(&ddl, "mysql")?;
        sqlx::raw_sql(sqlx::AssertSqlSafe(ddl))
            .execute(&self.pool)
            .await
            .map_err(|error| format!("创建视图失败: {error}"))?;
        Ok(())
    }

    async fn snapshot_view(
        &self,
        source: &str,
        target: &str,
        with_data: bool,
    ) -> Result<(), String> {
        let database = self.current_database().await;
        let source = qualified_identifier(&database, source);
        let target = qualified_identifier(&database, target);
        let filter = if with_data { "" } else { " WHERE 0" };
        let sql = format!("CREATE TABLE {target} AS SELECT * FROM {source}{filter}");
        sqlx::raw_sql(sqlx::AssertSqlSafe(sql))
            .execute(&self.pool)
            .await
            .map_err(|error| format!("快照视图失败: {error}"))?;
        Ok(())
    }

    async fn rename_object(&self, kind: &str, name: &str, new_name: &str) -> Result<(), String> {
        if kind != "table" && kind != "view" {
            return Err("MySQL 仅支持重命名表或视图".to_string());
        }
        let database = self.current_database().await;
        let sql = format!(
            "RENAME TABLE {} TO {}",
            qualified_identifier(&database, name),
            qualified_identifier(&database, new_name)
        );
        sqlx::raw_sql(sqlx::AssertSqlSafe(sql))
            .execute(&self.pool)
            .await
            .map_err(|error| format!("重命名失败: {error}"))?;
        Ok(())
    }

    async fn drop_object(&self, kind: &str, name: &str) -> Result<(), String> {
        let keyword = match kind {
            "table" => "TABLE",
            "view" => "VIEW",
            "procedure" => "PROCEDURE",
            "function" => "FUNCTION",
            "trigger" => "TRIGGER",
            "event" => "EVENT",
            "sequence" => "SEQUENCE",
            _ => return Err("MySQL 不支持删除该对象类型".to_string()),
        };
        let database = self.current_database().await;
        let sql = format!("DROP {keyword} {}", qualified_identifier(&database, name));
        sqlx::raw_sql(sqlx::AssertSqlSafe(sql))
            .execute(&self.pool)
            .await
            .map_err(|error| format!("删除对象失败: {error}"))?;
        Ok(())
    }
}

async fn mysql_indexes(
    pool: &MySqlPool,
    database: &str,
    table: &str,
) -> Result<Vec<IndexInfo>, String> {
    let rows = sqlx::query(
        "SELECT index_name, CAST(non_unique AS SIGNED) AS non_unique, column_name \
         FROM information_schema.statistics \
         WHERE table_schema = ? AND table_name = ? \
         ORDER BY index_name, seq_in_index",
    )
    .bind(database)
    .bind(table)
    .fetch_all(pool)
    .await
    .map_err(|error| format!("读取索引失败: {error}"))?;

    let mut indexes: BTreeMap<String, IndexInfo> = BTreeMap::new();
    // MySQL 8 functional index parts have a NULL column_name. The expression
    // cannot be reproduced as a plain column, so drop the whole index instead
    // of emitting invalid CREATE INDEX SQL during schema sync.
    let mut functional: HashSet<String> = HashSet::new();
    for row in rows {
        let name: String = row.try_get(0).unwrap_or_default();
        let non_unique: i64 = row.try_get(1).unwrap_or(1);
        let column: Option<String> = row.try_get(2).unwrap_or(None);

        let entry = indexes.entry(name.clone()).or_insert_with(|| IndexInfo {
            primary: name.eq_ignore_ascii_case("PRIMARY"),
            name: name.clone(),
            columns: Vec::new(),
            unique: non_unique == 0,
        });
        match column {
            Some(column) => entry.columns.push(column),
            None => {
                functional.insert(name);
            }
        }
    }

    Ok(indexes
        .into_iter()
        .filter(|(name, _)| !functional.contains(name))
        .map(|(_, index)| index)
        .collect())
}

async fn mysql_foreign_keys(
    pool: &MySqlPool,
    database: &str,
    table: &str,
) -> Result<Vec<ForeignKeyInfo>, String> {
    let rows = sqlx::query(
        "SELECT k.constraint_name, k.column_name, k.referenced_table_name, \
                k.referenced_column_name, r.update_rule, r.delete_rule \
         FROM information_schema.key_column_usage k \
         JOIN information_schema.referential_constraints r \
           ON r.constraint_schema = k.constraint_schema \
          AND r.constraint_name = k.constraint_name \
         WHERE k.table_schema = ? AND k.table_name = ? \
           AND k.referenced_table_name IS NOT NULL \
         ORDER BY k.constraint_name, k.ordinal_position",
    )
    .bind(database)
    .bind(table)
    .fetch_all(pool)
    .await
    .map_err(|error| format!("读取外键失败: {error}"))?;

    let mut foreign_keys: BTreeMap<String, ForeignKeyInfo> = BTreeMap::new();
    for row in rows {
        let name: String = row.try_get(0).unwrap_or_default();
        let column: String = row.try_get(1).unwrap_or_default();
        let referenced_table: String = row.try_get(2).unwrap_or_default();
        let referenced_column: Option<String> = row.try_get(3).ok();
        let on_update: String = row.try_get(4).unwrap_or_default();
        let on_delete: String = row.try_get(5).unwrap_or_default();

        let entry = foreign_keys
            .entry(name.clone())
            .or_insert_with(|| ForeignKeyInfo {
                name,
                columns: Vec::new(),
                referenced_table,
                referenced_columns: Vec::new(),
                on_delete,
                on_update,
            });
        entry.columns.push(column);
        if let Some(referenced_column) = referenced_column {
            entry.referenced_columns.push(referenced_column);
        }
    }

    Ok(foreign_keys.into_values().collect())
}

fn quote_identifier(name: &str) -> String {
    format!("`{}`", name.replace('`', "``"))
}

/// Charset / collation tokens that are interpolated into DDL.
fn schema_token(value: &str) -> bool {
    !value.is_empty()
        && value
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '_')
}

/// How a dump expression's result becomes a SQL literal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DumpLiteral {
    /// The expression already yields the literal text (or SQL NULL).
    Sql,
    /// Raw text that still needs quoting/escaping in Rust.
    Text,
    /// Hex text that still needs to be wrapped as `X'...'` in Rust.
    Hex,
}

fn mysql_dump_expression(column: &ColumnInfo, oceanbase: bool) -> (String, DumpLiteral) {
    let name = quote_identifier(&column.name);
    let data_type = column.data_type.trim().to_ascii_lowercase();
    let base = data_type
        .split(|character: char| character == '(' || character.is_whitespace())
        .next()
        .unwrap_or("");
    if base == "bit" {
        return (format!("CAST({name} AS UNSIGNED)"), DumpLiteral::Sql);
    }
    if matches!(
        base,
        "binary"
            | "varbinary"
            | "blob"
            | "tinyblob"
            | "mediumblob"
            | "longblob"
            | "geometry"
            | "point"
            | "linestring"
            | "polygon"
            | "multipoint"
            | "multilinestring"
            | "multipolygon"
            | "geometrycollection"
    ) {
        // OceanBase avoids CONCAT here; the hex text is wrapped in Rust.
        return if oceanbase {
            (format!("HEX({name})"), DumpLiteral::Hex)
        } else {
            (
                format!("CONCAT(\"X'\", HEX({name}), \"'\")"),
                DumpLiteral::Sql,
            )
        };
    }
    if matches!(
        base,
        "tinyint"
            | "smallint"
            | "mediumint"
            | "int"
            | "integer"
            | "bigint"
            | "decimal"
            | "numeric"
            | "float"
            | "double"
            | "real"
            | "year"
            | "bool"
            | "boolean"
    ) {
        return (format!("CAST({name} AS CHAR)"), DumpLiteral::Sql);
    }
    if oceanbase {
        // QUOTE() is not part of the compatibility surface we rely on for
        // OceanBase. Plain text columns are selected as-is and escaped in
        // Rust; every other type goes through CAST AS CHAR.
        if matches!(
            base,
            "char" | "varchar" | "tinytext" | "text" | "mediumtext" | "longtext" | "enum" | "set"
        ) {
            return (name, DumpLiteral::Text);
        }
        return (format!("CAST({name} AS CHAR)"), DumpLiteral::Sql);
    }
    (format!("QUOTE({name})"), DumpLiteral::Sql)
}

/// Client-side equivalent of MySQL's `QUOTE()` for text values.
fn mysql_quote_literal(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('\'');
    for character in value.chars() {
        match character {
            '\0' => out.push_str("\\0"),
            '\'' => out.push_str("\\'"),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\u{1a}' => out.push_str("\\Z"),
            _ => out.push(character),
        }
    }
    out.push('\'');
    out
}

fn qualified_identifier(database: &str, name: &str) -> String {
    format!("{}.{}", quote_identifier(database), quote_identifier(name))
}

/// Interval units accepted by `CREATE EVENT ... ON SCHEDULE EVERY n unit`.
const MYSQL_EVENT_INTERVAL_FIELDS: &[&str] = &[
    "YEAR",
    "QUARTER",
    "MONTH",
    "WEEK",
    "DAY",
    "HOUR",
    "MINUTE",
    "SECOND",
    "YEAR_MONTH",
    "DAY_HOUR",
    "DAY_MINUTE",
    "DAY_SECOND",
    "HOUR_MINUTE",
    "HOUR_SECOND",
    "MINUTE_SECOND",
];

/// `interval_value` / `interval_field` are server metadata that get spliced
/// into the generated `CREATE EVENT` without quotes. A hostile or broken
/// server could return `1; DROP TABLE victim; --`, so only a plain unsigned
/// integer and one of the documented interval units are accepted; anything
/// else fails the export instead of being written to the dump.
fn mysql_event_schedule_interval(value: &str, field: &str) -> Result<String, String> {
    let value = value.trim();
    let field = field.trim().to_ascii_uppercase();
    if value.is_empty() || field.is_empty() {
        return Ok("EVERY 1 DAY".to_string());
    }
    if value.len() > 20 || value.parse::<u64>().is_err() {
        return Err(format!("事件调度间隔数值无效，无法安全导出: {value}"));
    }
    if !MYSQL_EVENT_INTERVAL_FIELDS.contains(&field.as_str()) {
        return Err(format!("事件调度间隔单位无效，无法安全导出: {field}"));
    }
    Ok(format!("EVERY {value} {field}"))
}

/// OceanBase (and some compatible servers) do not implement
/// `SHOW CREATE EVENT`; rebuild an approximate DDL from information_schema.
async fn mysql_event_ddl(pool: &MySqlPool, database: &str, name: &str) -> Result<String, String> {
    let row = sqlx::query(
        "SELECT event_definition, event_type, execute_at, interval_value, \
                interval_field, starts, ends, status, on_completion, event_comment \
         FROM information_schema.events \
         WHERE event_schema = ? AND event_name = ? LIMIT 1",
    )
    .bind(database)
    .bind(name)
    .fetch_optional(pool)
    .await
    .map_err(|error| format!("读取事件定义失败: {error}"))?
    .ok_or_else(|| format!("事件不存在: {name}"))?;

    let text = |index: usize| row_text(&row, index).unwrap_or_default();
    // Escape backslashes before quotes: under the default sql_mode a `\'`
    // inside the generated literal would otherwise end the string early.
    let literal = |value: &str| value.replace('\\', "\\\\").replace('\'', "''");
    let schedule = if text(1).eq_ignore_ascii_case("ONE TIME") {
        let at = text(2);
        if at.is_empty() {
            "AT CURRENT_TIMESTAMP".to_string()
        } else {
            format!("AT '{}'", literal(&at))
        }
    } else {
        let value = text(3);
        let field = text(4);
        if value.is_empty() || field.is_empty() {
            "EVERY 1 DAY".to_string()
        } else {
            let mut clause = mysql_event_schedule_interval(&value, &field)?;
            let starts = text(5);
            if !starts.is_empty() {
                clause.push_str(&format!(" STARTS '{}'", literal(&starts)));
            }
            let ends = text(6);
            if !ends.is_empty() {
                clause.push_str(&format!(" ENDS '{}'", literal(&ends)));
            }
            clause
        }
    };
    let completion = if text(8).eq_ignore_ascii_case("PRESERVE") {
        " ON COMPLETION PRESERVE"
    } else {
        ""
    };
    let status = if text(7).eq_ignore_ascii_case("DISABLED") {
        "DISABLE"
    } else {
        "ENABLE"
    };

    let mut ddl = String::from(
        "-- 近似 DDL：服务器不支持 SHOW CREATE EVENT，以下由 information_schema.events 拼装\n",
    );
    ddl.push_str(&format!(
        "CREATE EVENT {}\n  ON SCHEDULE {schedule}{completion}\n  {status}\n",
        quote_identifier(name)
    ));
    let comment = text(9);
    if !comment.is_empty() {
        ddl.push_str(&format!("  COMMENT '{}'\n", literal(&comment)));
    }
    ddl.push_str(&format!("  DO {}\n", text(0)));
    Ok(ddl)
}

/// SHOW CREATE results can arrive as TEXT or BLOB and may use the server's
/// connection charset; fall back to a lossy UTF-8 conversion so DDL never
/// disappears because of a strict decode.
fn row_text(row: &MySqlRow, index: usize) -> Option<String> {
    if let Ok(Some(value)) = row.try_get::<Option<String>, _>(index) {
        return Some(value);
    }
    if let Ok(Some(bytes)) = row.try_get::<Option<Vec<u8>>, _>(index) {
        return Some(String::from_utf8_lossy(&bytes).to_string());
    }
    None
}

fn bind_json_mysql<'q>(
    query: sqlx::query::Query<'q, sqlx::MySql, MySqlArguments>,
    value: &'q Value,
) -> sqlx::query::Query<'q, sqlx::MySql, MySqlArguments> {
    match value {
        Value::Null => query.bind(Option::<String>::None),
        Value::Bool(value) => query.bind(*value),
        Value::Number(number) => {
            if let Some(value) = number.as_i64() {
                query.bind(value)
            } else if let Some(value) = number.as_f64() {
                query.bind(value)
            } else {
                query.bind(number.to_string())
            }
        }
        Value::String(value) => query.bind(value.as_str()),
        other => query.bind(other.to_string()),
    }
}

/// Whether a server error looks like a rejected syntax / unsupported feature.
fn syntax_error(error: &sqlx::Error) -> bool {
    let text = error.to_string().to_ascii_lowercase();
    text.contains("syntax")
        || text.contains("unsupported")
        || text.contains("not support")
        || text.contains("does not support")
        || text.contains("doesn't support")
        || text.contains("不支持")
}

/// Last-resort temporal decoding for rows that are not plain text.
fn decode_temporal_fallback(row: &MySqlRow, index: usize) -> Value {
    if let Ok(Some(value)) = row.try_get::<Option<NaiveDate>, _>(index) {
        return Value::String(value.to_string());
    }
    if let Ok(Some(value)) = row.try_get::<Option<NaiveDateTime>, _>(index) {
        return Value::String(value.to_string());
    }
    row.try_get::<Option<NaiveTime>, _>(index)
        .ok()
        .flatten()
        .map(|value| Value::String(value.to_string()))
        .unwrap_or(Value::Null)
}

fn temporal_to_json(row: &MySqlRow, index: usize, type_name: &str) -> Value {
    if let Ok(Some(bytes)) = row.try_get_unchecked::<Option<&[u8]>, _>(index) {
        // Text-protocol rows are already the server's text form.
        if !bytes.is_empty() && bytes.iter().all(|byte| byte.is_ascii_graphic() || *byte == b' ') {
            if let Ok(text) = std::str::from_utf8(bytes) {
                return Value::String(text.to_string());
            }
        }
        // Binary-protocol rows carry the packed MYSQL_TIME payload (the
        // length prefix is already stripped by sqlx).
        if let Some(text) = packed_temporal(bytes, type_name) {
            return Value::String(text);
        }
    }
    decode_temporal_fallback(row, index)
}

/// Format a packed binary-protocol temporal value as MySQL would print it.
fn packed_temporal(bytes: &[u8], type_name: &str) -> Option<String> {
    fn date(bytes: &[u8]) -> String {
        format!(
            "{:04}-{:02}-{:02}",
            u16::from_le_bytes([bytes[0], bytes[1]]),
            bytes[2],
            bytes[3]
        )
    }
    match type_name {
        "DATE" => match bytes.len() {
            0 => Some("0000-00-00".to_string()),
            4 => Some(date(bytes)),
            _ => None,
        },
        "DATETIME" | "TIMESTAMP" => match bytes.len() {
            0 => Some("0000-00-00 00:00:00".to_string()),
            4 => Some(format!("{} 00:00:00", date(bytes))),
            7 | 11 => {
                let mut text = format!(
                    "{} {:02}:{:02}:{:02}",
                    date(bytes),
                    bytes[4],
                    bytes[5],
                    bytes[6]
                );
                if bytes.len() == 11 {
                    let micros =
                        u32::from_le_bytes([bytes[7], bytes[8], bytes[9], bytes[10]]);
                    if micros != 0 {
                        text.push_str(&format!(".{micros:06}"));
                    }
                }
                Some(text)
            }
            _ => None,
        },
        "TIME" => match bytes.len() {
            0 => Some("00:00:00".to_string()),
            8 | 12 => {
                let negative = bytes[0] == 1;
                let days = u32::from_le_bytes([bytes[1], bytes[2], bytes[3], bytes[4]]);
                let hours = days * 24 + u32::from(bytes[5]);
                let mut text = format!(
                    "{}{hours:02}:{:02}:{:02}",
                    if negative { "-" } else { "" },
                    bytes[6],
                    bytes[7]
                );
                if bytes.len() == 12 {
                    let micros =
                        u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
                    if micros != 0 {
                        text.push_str(&format!(".{micros:06}"));
                    }
                }
                Some(text)
            }
            _ => None,
        },
        _ => None,
    }
}

fn value_to_json(row: &MySqlRow, index: usize) -> Value {
    let type_name = row.column(index).type_info().name().to_ascii_uppercase();

    match type_name.as_str() {
        "BOOLEAN" => row
            .try_get::<Option<bool>, _>(index)
            .ok()
            .flatten()
            .map(Value::from)
            .unwrap_or(Value::Null),
        "TINYINT" | "SMALLINT" | "MEDIUMINT" | "INT" | "BIGINT" => row
            .try_get::<Option<i64>, _>(index)
            .ok()
            .flatten()
            .map(Value::from)
            .unwrap_or(Value::Null),
        "TINYINT UNSIGNED" | "SMALLINT UNSIGNED" | "MEDIUMINT UNSIGNED" | "INT UNSIGNED"
        | "BIGINT UNSIGNED" | "YEAR" => row
            .try_get::<Option<u64>, _>(index)
            .ok()
            .flatten()
            .map(Value::from)
            .unwrap_or(Value::Null),
        "FLOAT" | "DOUBLE" => row
            .try_get::<Option<f64>, _>(index)
            .ok()
            .flatten()
            .map(Value::from)
            .unwrap_or(Value::Null),
        "DECIMAL" => row
            .try_get::<Option<BigDecimal>, _>(index)
            .ok()
            .flatten()
            .map(|value| Value::String(value.to_string()))
            .unwrap_or(Value::Null),
        "CHAR" | "VARCHAR" | "TINYTEXT" | "TEXT" | "MEDIUMTEXT" | "LONGTEXT" | "ENUM" | "SET" => {
            row.try_get::<Option<String>, _>(index)
                .ok()
                .flatten()
                .map(Value::from)
                .unwrap_or(Value::Null)
        }
        // Temporal values arrive as text in the text protocol but as packed
        // binary structs in the binary protocol. Inspect the raw bytes first:
        // printable payload is the server text form (zero dates, TIME values
        // beyond 24 hours); otherwise decode the packed struct, because chrono
        // rejects exactly those valid MySQL values.
        "DATE" | "DATETIME" | "TIMESTAMP" | "TIME" => temporal_to_json(row, index, &type_name),
        "JSON" => row
            .try_get::<Option<serde_json::Value>, _>(index)
            .ok()
            .flatten()
            .unwrap_or(Value::Null),
        "BLOB" | "TINYBLOB" | "MEDIUMBLOB" | "LONGBLOB" | "BINARY" | "VARBINARY" | "GEOMETRY" => {
            row.try_get::<Option<Vec<u8>>, _>(index)
                .ok()
                .flatten()
                .map(|bytes| Value::String(format!("<BLOB {} bytes>", bytes.len())))
                .unwrap_or(Value::Null)
        }
        "BIT" => {
            if let Ok(Some(value)) = row.try_get::<Option<u64>, _>(index) {
                return Value::from(value);
            }
            row.try_get::<Option<Vec<u8>>, _>(index)
                .ok()
                .flatten()
                .map(|bytes| Value::String(format!("<BLOB {} bytes>", bytes.len())))
                .unwrap_or(Value::Null)
        }
        _ => {
            if let Ok(Some(value)) = row.try_get::<Option<i64>, _>(index) {
                return Value::from(value);
            }
            if let Ok(Some(value)) = row.try_get::<Option<u64>, _>(index) {
                return Value::from(value);
            }
            if let Ok(Some(value)) = row.try_get::<Option<f64>, _>(index) {
                return Value::from(value);
            }
            if let Ok(Some(value)) = row.try_get::<Option<String>, _>(index) {
                return Value::from(value);
            }
            Value::Null
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_identifiers_and_qualifies() {
        assert_eq!(quote_identifier("a`b"), "`a``b`");
        assert_eq!(qualified_identifier("my db", "t"), "`my db`.`t`");
    }

    #[test]
    fn builds_dump_literals_for_binary_numeric_and_text() {
        let column = |name: &str, data_type: &str| ColumnInfo {
            name: name.to_string(),
            data_type: data_type.to_string(),
            nullable: true,
            primary_key: false,
            auto_increment: false,
            default_value: None,
            comment: None,
        };
        assert_eq!(
            mysql_dump_expression(&column("payload", "longblob"), false),
            (
                "CONCAT(\"X'\", HEX(`payload`), \"'\")".to_string(),
                DumpLiteral::Sql,
            )
        );
        assert_eq!(
            mysql_dump_expression(&column("amount", "decimal(10,2)"), false),
            ("CAST(`amount` AS CHAR)".to_string(), DumpLiteral::Sql)
        );
        assert_eq!(
            mysql_dump_expression(&column("name", "varchar(255)"), false),
            ("QUOTE(`name`)".to_string(), DumpLiteral::Sql)
        );
        assert_eq!(
            mysql_dump_expression(&column("flags", "bit(8)"), false),
            ("CAST(`flags` AS UNSIGNED)".to_string(), DumpLiteral::Sql)
        );
    }

    #[test]
    fn oceanbase_dump_literals_avoid_quote() {
        let column = |name: &str, data_type: &str| ColumnInfo {
            name: name.to_string(),
            data_type: data_type.to_string(),
            nullable: true,
            primary_key: false,
            auto_increment: false,
            default_value: None,
            comment: None,
        };
        // Text columns are selected raw and escaped client-side.
        assert_eq!(
            mysql_dump_expression(&column("name", "varchar(255)"), true),
            ("`name`".to_string(), DumpLiteral::Text)
        );
        // Binary columns return hex text that Rust wraps as X'...'.
        assert_eq!(
            mysql_dump_expression(&column("payload", "longblob"), true),
            ("HEX(`payload`)".to_string(), DumpLiteral::Hex)
        );
        // Everything else uses basic CAST expressions only.
        for data_type in ["decimal(10,2)", "datetime", "json", "bit(8)"] {
            let (expression, mode) =
                mysql_dump_expression(&column("value", data_type), true);
            assert!(!expression.contains("QUOTE"), "{expression}");
            assert_eq!(mode, DumpLiteral::Sql, "{expression}");
        }
    }

    #[test]
    fn event_schedule_interval_rejects_injected_metadata() {
        // information_schema.events values are spliced into CREATE EVENT
        // unquoted; only a plain integer and a documented unit are allowed.
        assert_eq!(
            mysql_event_schedule_interval("5", "day").as_deref(),
            Ok("EVERY 5 DAY")
        );
        assert_eq!(
            mysql_event_schedule_interval(" 2 ", "HOUR_MINUTE").as_deref(),
            Ok("EVERY 2 HOUR_MINUTE")
        );
        assert_eq!(
            mysql_event_schedule_interval("", "DAY").as_deref(),
            Ok("EVERY 1 DAY")
        );
        for (value, field) in [
            ("1; DROP TABLE victim; --", "DAY"),
            ("1", "DAY; DROP TABLE victim; --"),
            ("1 DAY", "DAY"),
            ("-1", "DAY"),
            ("0x10", "DAY"),
            ("1", "FORTNIGHT"),
        ] {
            assert!(
                mysql_event_schedule_interval(value, field).is_err(),
                "{value} / {field} must be rejected"
            );
        }
    }

    #[test]
    fn quotes_text_literals_client_side() {
        assert_eq!(mysql_quote_literal("plain"), "'plain'");
        assert_eq!(
            mysql_quote_literal("it's\\a\nline\r\u{1a}"),
            "'it\\'s\\\\a\\nline\\r\\Z'"
        );
    }

    #[test]
    fn decodes_packed_binary_temporal_values() {
        // DATE / DATETIME 2024-01-02 and the zero date (empty payload).
        assert_eq!(
            packed_temporal(&[0xE8, 0x07, 1, 2], "DATE").as_deref(),
            Some("2024-01-02")
        );
        assert_eq!(
            packed_temporal(&[], "DATE").as_deref(),
            Some("0000-00-00")
        );
        assert_eq!(
            packed_temporal(&[0xE8, 0x07, 1, 2, 3, 4, 5], "DATETIME").as_deref(),
            Some("2024-01-02 03:04:05")
        );
        assert_eq!(
            packed_temporal(
                &[0xE8, 0x07, 1, 2, 3, 4, 5, 0x40, 0xE2, 0x01, 0x00],
                "DATETIME"
            )
            .as_deref(),
            Some("2024-01-02 03:04:05.123456")
        );
        // Negative TIME with days = 1, hours = 2.
        assert_eq!(
            packed_temporal(&[1, 1, 0, 0, 0, 2, 30, 45], "TIME").as_deref(),
            Some("-26:30:45")
        );
    }

    /// Live regression for MySQL/MariaDB. Skips unless `MYDB_TEST_MYSQL_HOST`
    /// is set. Set `MYDB_TEST_MYSQL_DB` / `MYDB_TEST_MYSQL_TABLE` to exercise
    /// a specific table, and either `MYDB_TEST_MYSQL_PASSWORD` or
    /// `MYDB_TEST_MYSQL_KEYCHAIN_ID` (the saved connection id) for auth.
    #[tokio::test]
    async fn live_structure_and_ddl() {
        let Ok(host) = std::env::var("MYDB_TEST_MYSQL_HOST") else {
            return;
        };
        let port: u16 = std::env::var("MYDB_TEST_MYSQL_PORT")
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(3306);
        let username = std::env::var("MYDB_TEST_MYSQL_USER").unwrap_or_else(|_| "root".to_string());
        let database =
            std::env::var("MYDB_TEST_MYSQL_CONFIG_DB").unwrap_or_else(|_| "mysql".to_string());
        let target_db = std::env::var("MYDB_TEST_MYSQL_DB").unwrap_or_else(|_| database.clone());
        let table = std::env::var("MYDB_TEST_MYSQL_TABLE").ok();

        let password = match std::env::var("MYDB_TEST_MYSQL_PASSWORD") {
            Ok(value) => Some(value),
            Err(_) => match std::env::var("MYDB_TEST_MYSQL_KEYCHAIN_ID") {
                Ok(connection_id) => {
                    keyring::Entry::new("mydb", &format!("connection:{connection_id}:db"))
                        .ok()
                        .and_then(|entry| entry.get_password().ok())
                }
                Err(_) => None,
            },
        };

        let config = ConnectionConfig {
            driver: "mysql".to_string(),
            host: host.clone(),
            port,
            username,
            database,
            ..Default::default()
        };
        let driver = MySqlDriver::connect(&config, &host, port, password.as_deref(), None)
            .await
            .expect("connect");
        driver
            .switch_database(&target_db)
            .await
            .expect("switch database");

        let table = match table {
            Some(table) => table,
            None => {
                let objects = driver.list_tables().await.expect("list tables");
                objects
                    .into_iter()
                    .find(|item| item.kind == "table")
                    .map(|item| item.name)
                    .expect("no table in target database")
            }
        };

        let structure = driver
            .table_structure(&table)
            .await
            .expect("table structure");
        assert!(!structure.columns.is_empty(), "structure has no columns");
        assert!(!structure.ddl.trim().is_empty(), "structure has no DDL");

        let ddl = driver
            .object_ddl("table", &table)
            .await
            .expect("object ddl");
        assert!(ddl.to_uppercase().contains("CREATE TABLE"));
    }
}
