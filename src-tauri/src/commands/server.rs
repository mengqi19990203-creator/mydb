use super::{AppState, driver_for, ensure_writable};
use crate::models::{
    ServerMetric, ServerOverview, ServerProcess, ServerTopTable, ServerUser, ServerUserDetail,
};
use crate::storage;
use serde_json::Value;
use std::sync::Arc;
use std::time::Instant;
use tauri::{AppHandle, State};

fn text(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        Value::Bool(value) => value.to_string(),
        other => other.to_string(),
    }
}

fn bool_label(value: &str) -> String {
    match value.trim().to_ascii_lowercase().as_str() {
        "t" | "true" | "yes" | "y" | "1" => "是".to_string(),
        "f" | "false" | "no" | "n" | "0" | "" => "否".to_string(),
        other => other.to_string(),
    }
}

fn cell(result: &crate::models::QueryResult, row: usize, column: usize) -> String {
    result
        .rows
        .get(row)
        .and_then(|values| values.get(column))
        .map(text)
        .unwrap_or_default()
}

fn number_cell(result: &crate::models::QueryResult, row: usize, column: usize) -> Option<u64> {
    cell(result, row, column).trim().parse().ok()
}

fn driver_for_connection(app: &AppHandle, connection_id: &str) -> Result<String, String> {
    let config = storage::load_connections(app)?
        .into_iter()
        .find(|item| item.id == connection_id)
        .ok_or_else(|| "连接不存在".to_string())?;
    match config.driver.as_str() {
        "mysql" | "postgres" => Ok(config.driver),
        _ => Err("当前驱动不支持服务器活动面板".to_string()),
    }
}

fn flavor_for_connection(app: &AppHandle, connection_id: &str) -> String {
    storage::load_connections(app)
        .ok()
        .and_then(|connections| {
            connections
                .into_iter()
                .find(|item| item.id == connection_id)
        })
        .map(|config| config.flavor)
        .unwrap_or_default()
}

fn percent(numerator: f64, denominator: f64) -> Option<f64> {
    if denominator > 0.0 {
        Some((numerator / denominator * 1000.0).round() / 10.0)
    } else {
        None
    }
}

fn escape_sql_literal(value: &str) -> String {
    value.replace('\\', "\\\\").replace('\'', "''")
}

fn escape_postgres_literal(value: &str) -> String {
    value.replace('\'', "''")
}

/// SHOW GRANTS on old MySQL versions could include an identified password
/// hash. The panel is read-only and must never expose hashes.
fn sanitize_grant(line: &str) -> Option<String> {
    let upper = line.to_ascii_uppercase();
    if upper.contains("IDENTIFIED BY PASSWORD") {
        if let Some(index) = upper.find("IDENTIFIED BY PASSWORD") {
            let mut sanitized = line[..index].to_string();
            sanitized.push_str("IDENTIFIED BY PASSWORD '<已隐藏>'");
            return Some(sanitized);
        }
    }
    Some(line.to_string())
}

/// Raw server metrics shared by the server activity dialog and the right
/// dock info panel. Collecting never advances the QPS sample state; callers
/// decide whether the sample is a real refresh.
#[derive(Debug, Clone)]
pub(crate) struct ServerSnapshot {
    pub driver: String,
    pub version: String,
    pub current_user: String,
    pub current_database: String,
    pub current_schema: Option<String>,
    pub uptime_seconds: Option<u64>,
    pub connections: Option<u64>,
    pub running_threads: Option<u64>,
    pub total_queries: Option<u64>,
    pub slow_queries: Option<u64>,
    pub max_connections: Option<u64>,
    pub cache_hit_percent: Option<f64>,
    pub data_size_bytes: Option<u64>,
    pub index_size_bytes: Option<u64>,
    pub database_size_bytes: Option<u64>,
    pub table_count: Option<u64>,
    pub top_tables: Vec<ServerTopTable>,
    pub active_sessions: Option<u64>,
    pub idle_sessions: Option<u64>,
    pub qps_counter: Option<u64>,
    pub sampled_at: String,
}

pub(crate) async fn collect_server_snapshot(
    driver: &Arc<dyn crate::db::DatabaseDriver>,
    driver_kind: &str,
    flavor: &str,
) -> Result<ServerSnapshot, String> {
    let sampled_at = chrono::Local::now().format("%H:%M:%S").to_string();

    if driver_kind == "mysql" {
        let basic = driver
            .execute(
                "SELECT VERSION() AS version, USER() AS user, DATABASE() AS db",
                10,
            )
            .await?;
        let mut uptime_seconds: Option<u64> = None;
        let mut connections: Option<u64> = None;
        let mut running_threads: Option<u64> = None;
        let mut total_queries: Option<u64> = None;
        let mut slow_queries: Option<u64> = None;
        let mut cache_hit_percent = None;

        if let Ok(status) = driver
            .execute(
                "SHOW GLOBAL STATUS WHERE Variable_name IN \
                 ('Uptime','Threads_connected','Threads_running','Questions', \
                  'Slow_queries','Innodb_buffer_pool_read_requests', \
                  'Innodb_buffer_pool_reads')",
                100,
            )
            .await
        {
            let mut buffer_requests = None;
            let mut buffer_reads = None;
            for row in 0..status.rows.len() {
                let label = cell(&status, row, 0);
                let value = cell(&status, row, 1);
                match label.as_str() {
                    "Uptime" => uptime_seconds = value.parse().ok(),
                    "Threads_connected" => connections = value.parse().ok(),
                    "Threads_running" => running_threads = value.parse().ok(),
                    "Questions" => total_queries = value.parse().ok(),
                    "Slow_queries" => slow_queries = value.parse().ok(),
                    "Innodb_buffer_pool_read_requests" => {
                        buffer_requests = value.parse::<f64>().ok();
                    }
                    "Innodb_buffer_pool_reads" => {
                        buffer_reads = value.parse::<f64>().ok();
                    }
                    _ => {}
                }
            }
            if let (Some(requests), Some(reads)) = (buffer_requests, buffer_reads) {
                cache_hit_percent = percent(requests - reads, requests);
            }
        }

        let max_connections = driver
            .execute(
                "SHOW GLOBAL VARIABLES WHERE Variable_name = 'max_connections'",
                10,
            )
            .await
            .ok()
            .and_then(|result| number_cell(&result, 0, 1));

        let size = driver
            .execute(
                "SELECT COALESCE(SUM(data_length), 0) AS data_bytes, \
                        COALESCE(SUM(index_length), 0) AS index_bytes, \
                        COUNT(*) AS table_count \
                 FROM information_schema.tables \
                 WHERE table_schema = DATABASE() AND table_type = 'BASE TABLE'",
                10,
            )
            .await
            .ok();
        let data_size_bytes = size.as_ref().and_then(|result| number_cell(result, 0, 0));
        let index_size_bytes = size.as_ref().and_then(|result| number_cell(result, 0, 1));
        let table_count = size.as_ref().and_then(|result| number_cell(result, 0, 2));
        let database_size_bytes = match (data_size_bytes, index_size_bytes) {
            (Some(data), Some(index)) => Some(data.saturating_add(index)),
            _ => None,
        };

        let top_tables = driver
            .execute(
                "SELECT table_name, data_length, index_length \
                 FROM information_schema.tables \
                 WHERE table_schema = DATABASE() AND table_type = 'BASE TABLE' \
                 ORDER BY (data_length + index_length) DESC LIMIT 5",
                10,
            )
            .await
            .map(|result| {
                (0..result.rows.len())
                    .map(|row| {
                        let data_bytes = number_cell(&result, row, 1).unwrap_or(0);
                        let index_bytes = number_cell(&result, row, 2).unwrap_or(0);
                        ServerTopTable {
                            name: cell(&result, row, 0),
                            total_bytes: data_bytes + index_bytes,
                            data_bytes,
                            index_bytes,
                        }
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();

        return Ok(ServerSnapshot {
            driver: driver_kind.to_string(),
            version: cell(&basic, 0, 0),
            current_user: cell(&basic, 0, 1),
            current_database: cell(&basic, 0, 2),
            current_schema: None,
            uptime_seconds,
            connections,
            running_threads,
            total_queries,
            slow_queries,
            max_connections,
            cache_hit_percent,
            data_size_bytes,
            index_size_bytes,
            database_size_bytes,
            table_count,
            top_tables,
            active_sessions: running_threads,
            idle_sessions: None,
            qps_counter: total_queries,
            sampled_at,
        });
    }

    let basic = driver
        .execute(
            "SELECT version() AS version, current_user AS user, current_database() AS db, \
                    EXTRACT(EPOCH FROM (now() - pg_postmaster_start_time()))::bigint AS uptime, \
                    current_setting('max_connections')::bigint AS max_connections, \
                    (SELECT count(*) FROM pg_stat_activity) AS connections, \
                    (SELECT count(*) FROM pg_stat_activity WHERE state = 'active') AS active, \
                    (SELECT count(*) FROM pg_stat_activity WHERE state = 'idle') AS idle, \
                    current_schema() AS schema",
            10,
        )
        .await?;
    let uptime_seconds = number_cell(&basic, 0, 3);
    let max_connections = number_cell(&basic, 0, 4);
    let connections = number_cell(&basic, 0, 5);
    let active_sessions = number_cell(&basic, 0, 6);
    let idle_sessions = number_cell(&basic, 0, 7);
    let current_schema = {
        let value = cell(&basic, 0, 8);
        (!value.is_empty()).then_some(value)
    };

    let mut qps_counter: Option<u64> = None;
    let mut database_size_bytes = None;
    let mut cache_hit_percent = None;
    if let Ok(stats) = driver
        .execute(
            "SELECT pg_database_size(current_database()) AS bytes, \
                    COALESCE(blks_hit, 0) AS hit, COALESCE(blks_read, 0) AS read, \
                    COALESCE(xact_commit, 0) + COALESCE(xact_rollback, 0) AS xacts \
             FROM pg_stat_database WHERE datname = current_database()",
            10,
        )
        .await
    {
        database_size_bytes = number_cell(&stats, 0, 0);
        let hit = number_cell(&stats, 0, 1).map(|value| value as f64);
        let read = number_cell(&stats, 0, 2).map(|value| value as f64);
        if let (Some(hit), Some(read)) = (hit, read) {
            cache_hit_percent = percent(hit, hit + read);
        }
        qps_counter = number_cell(&stats, 0, 3);
    }

    let vendor_schemas = crate::db::postgres::vendor_system_schemas(flavor);
    let schema_filter = if vendor_schemas.is_empty() {
        String::new()
    } else {
        let names = vendor_schemas
            .iter()
            .map(|name| format!("'{name}'"))
            .collect::<Vec<_>>()
            .join(",");
        format!(" AND n.nspname NOT IN ({names})")
    };

    let table_count = driver
        .execute(
            &format!(
                "SELECT count(*) FROM pg_class c \
                 JOIN pg_namespace n ON n.oid = c.relnamespace \
                 WHERE c.relkind IN ('r', 'p') \
                   AND n.nspname NOT IN ('pg_catalog', 'information_schema'){schema_filter}"
            ),
            10,
        )
        .await
        .ok()
        .and_then(|result| number_cell(&result, 0, 0));

    let top_tables = driver
        .execute(
            &format!(
                "SELECT c.relname, pg_total_relation_size(c.oid), \
                        pg_table_size(c.oid), pg_indexes_size(c.oid) \
                 FROM pg_class c \
                 JOIN pg_namespace n ON n.oid = c.relnamespace \
                 WHERE c.relkind IN ('r', 'p') \
                   AND n.nspname NOT IN ('pg_catalog', 'information_schema'){schema_filter} \
                 ORDER BY pg_total_relation_size(c.oid) DESC LIMIT 5"
            ),
            10,
        )
        .await
        .map(|result| {
            (0..result.rows.len())
                .map(|row| ServerTopTable {
                    name: cell(&result, row, 0),
                    total_bytes: number_cell(&result, row, 1).unwrap_or(0),
                    data_bytes: number_cell(&result, row, 2).unwrap_or(0),
                    index_bytes: number_cell(&result, row, 3).unwrap_or(0),
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    Ok(ServerSnapshot {
        driver: driver_kind.to_string(),
        version: cell(&basic, 0, 0),
        current_user: cell(&basic, 0, 1),
        current_database: cell(&basic, 0, 2),
        current_schema,
        uptime_seconds,
        connections,
        running_threads: active_sessions,
        total_queries: None,
        slow_queries: None,
        max_connections,
        cache_hit_percent,
        data_size_bytes: database_size_bytes,
        index_size_bytes: None,
        database_size_bytes,
        table_count,
        top_tables,
        active_sessions,
        idle_sessions,
        qps_counter,
        sampled_at,
    })
}

#[tauri::command]
pub async fn server_overview(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
) -> Result<ServerOverview, String> {
    let driver_kind = driver_for_connection(&app, &connection_id)?;
    let driver = driver_for(&app, &state, &connection_id).await?;
    let flavor = flavor_for_connection(&app, &connection_id);
    let snapshot = collect_server_snapshot(&driver, &driver_kind, &flavor).await?;

    let mut metrics = Vec::new();
    if snapshot.driver == "mysql" {
        for (present, label) in [
            (snapshot.uptime_seconds, "运行时长（秒）"),
            (snapshot.connections, "当前连接数"),
            (snapshot.running_threads, "运行中线程"),
            (snapshot.total_queries, "累计查询数"),
            (snapshot.slow_queries, "慢查询数"),
        ] {
            if let Some(value) = present {
                metrics.push(ServerMetric {
                    label: label.to_string(),
                    value: value.to_string(),
                });
            }
        }
    } else {
        metrics.push(ServerMetric {
            label: "运行时长（秒）".to_string(),
            value: snapshot
                .uptime_seconds
                .map(|value| value.to_string())
                .unwrap_or_default(),
        });
        metrics.push(ServerMetric {
            label: "当前连接数".to_string(),
            value: snapshot
                .connections
                .map(|value| value.to_string())
                .unwrap_or_default(),
        });
    }

    let connection_usage_percent = match (snapshot.connections, snapshot.max_connections) {
        (Some(current), Some(max)) => percent(current as f64, max as f64),
        _ => None,
    };

    let now = Instant::now();
    let previous = state
        .server_samples
        .lock()
        .await
        .get(&connection_id)
        .copied();
    let qps = previous.and_then(|(at, count)| {
        let seconds = now.duration_since(at).as_secs_f64();
        let current = snapshot.qps_counter?;
        if seconds >= 0.5 && current >= count {
            Some(((current - count) as f64 / seconds * 10.0).round() / 10.0)
        } else {
            None
        }
    });
    if let Some(current) = snapshot.qps_counter {
        state
            .server_samples
            .lock()
            .await
            .insert(connection_id.clone(), (now, current));
    }

    Ok(ServerOverview {
        driver: snapshot.driver,
        version: snapshot.version,
        current_user: snapshot.current_user,
        current_database: snapshot.current_database,
        metrics,
        sampled_at: snapshot.sampled_at,
        max_connections: snapshot.max_connections,
        connection_usage_percent,
        database_size_bytes: snapshot.database_size_bytes,
        table_count: snapshot.table_count,
        qps,
        cache_hit_percent: snapshot.cache_hit_percent,
        active_sessions: snapshot.active_sessions,
        idle_sessions: snapshot.idle_sessions,
        top_tables: snapshot.top_tables,
    })
}

#[tauri::command]
pub async fn server_users(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
) -> Result<Vec<ServerUser>, String> {
    let driver_kind = driver_for_connection(&app, &connection_id)?;
    let driver = driver_for(&app, &state, &connection_id).await?;

    if driver_kind == "mysql" {
        let rich = driver
            .execute(
                "SELECT User, Host, plugin, account_locked, password_expired, \
                        password_last_changed \
                 FROM mysql.user ORDER BY User, Host LIMIT 500",
                500,
            )
            .await;
        let result = match rich {
            Ok(result) => result,
            Err(_) => driver
                .execute(
                    "SELECT User, Host FROM mysql.user ORDER BY User, Host LIMIT 500",
                    500,
                )
                .await
                .map_err(|error| format!("当前账号无权查看用户列表: {error}"))?,
        };
        return Ok((0..result.rows.len())
            .map(|row| {
                let mut attributes = Vec::new();
                if result.columns.len() > 2 {
                    attributes.push(ServerMetric {
                        label: "插件".to_string(),
                        value: cell(&result, row, 2),
                    });
                }
                if result.columns.len() > 3 {
                    attributes.push(ServerMetric {
                        label: "账号锁定".to_string(),
                        value: bool_label(&cell(&result, row, 3)),
                    });
                }
                if result.columns.len() > 4 {
                    attributes.push(ServerMetric {
                        label: "密码过期".to_string(),
                        value: bool_label(&cell(&result, row, 4)),
                    });
                }
                if result.columns.len() > 5 {
                    attributes.push(ServerMetric {
                        label: "密码最后修改".to_string(),
                        value: cell(&result, row, 5),
                    });
                }
                ServerUser {
                    name: cell(&result, row, 0),
                    host: cell(&result, row, 1),
                    attributes,
                }
            })
            .collect());
    }

    let result = driver
        .execute(
            "SELECT rolname, rolsuper, rolcanlogin, rolcreatedb, rolcreaterole, \
                    rolconnlimit, rolvaliduntil::text, \
                    has_database_privilege(rolname, current_database(), 'CONNECT'), \
                    has_database_privilege(rolname, current_database(), 'CREATE'), \
                    has_database_privilege(rolname, current_database(), 'TEMPORARY') \
             FROM pg_roles ORDER BY rolname LIMIT 500",
            500,
        )
        .await
        .map_err(|error| format!("当前账号无权查看角色列表: {error}"))?;
    Ok((0..result.rows.len())
        .map(|row| ServerUser {
            name: cell(&result, row, 0),
            host: String::new(),
            attributes: vec![
                ServerMetric {
                    label: "超级用户".to_string(),
                    value: bool_label(&cell(&result, row, 1)),
                },
                ServerMetric {
                    label: "可登录".to_string(),
                    value: bool_label(&cell(&result, row, 2)),
                },
                ServerMetric {
                    label: "可建库".to_string(),
                    value: bool_label(&cell(&result, row, 3)),
                },
                ServerMetric {
                    label: "可建角色".to_string(),
                    value: bool_label(&cell(&result, row, 4)),
                },
                ServerMetric {
                    label: "连接限制".to_string(),
                    value: cell(&result, row, 5),
                },
                ServerMetric {
                    label: "有效期".to_string(),
                    value: cell(&result, row, 6),
                },
                ServerMetric {
                    label: "当前库 CONNECT".to_string(),
                    value: bool_label(&cell(&result, row, 7)),
                },
                ServerMetric {
                    label: "当前库 CREATE".to_string(),
                    value: bool_label(&cell(&result, row, 8)),
                },
                ServerMetric {
                    label: "当前库 TEMPORARY".to_string(),
                    value: bool_label(&cell(&result, row, 9)),
                },
            ],
        })
        .collect())
}

#[tauri::command]
pub async fn server_user_grants(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
    name: String,
    host: String,
) -> Result<ServerUserDetail, String> {
    let driver_kind = driver_for_connection(&app, &connection_id)?;
    let driver = driver_for(&app, &state, &connection_id).await?;
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err("用户 / 角色名称不能为空".to_string());
    }

    if driver_kind == "mysql" {
        let oceanbase = flavor_for_connection(&app, &connection_id) == "oceanbase";
        let account_name = escape_sql_literal(&name);
        let account_host = escape_sql_literal(if host.trim().is_empty() { "%" } else { &host });
        let bare = format!("SHOW GRANTS FOR '{account_name}'");
        let at_host = format!("SHOW GRANTS FOR '{account_name}'@'{account_host}'");
        // OceanBase accounts are `user@tenant`, not `user` + Host; try the
        // bare form first there and keep the other form as a fallback.
        let (primary, fallback) = if oceanbase {
            (bare, at_host)
        } else {
            (at_host, bare)
        };
        let result = match driver.execute(&primary, 200).await {
            Ok(result) => result,
            Err(first) => driver
                .execute(&fallback, 200)
                .await
                .map_err(|_| format!("读取授权失败: {first}"))?,
        };
        let grants = (0..result.rows.len())
            .filter_map(|row| sanitize_grant(&cell(&result, row, 0)))
            .collect();
        let mut notes = vec![
            "只读查看；授权与回收请使用 SQL 或专用工具。".to_string(),
            "不显示密码散列或认证字符串。".to_string(),
        ];
        if oceanbase {
            notes.push("OceanBase 账号形如「用户名@租户」，不区分 Host。".to_string());
        }
        return Ok(ServerUserDetail {
            name,
            host: if oceanbase {
                String::new()
            } else {
                host.trim().to_string()
            },
            grants,
            memberships: Vec::new(),
            privileges: Vec::new(),
            notes,
        });
    }

    let role = escape_postgres_literal(&name);
    let memberships = driver
        .execute(
            &format!(
                "SELECT g.rolname FROM pg_auth_members m \
                 JOIN pg_roles r ON r.oid = m.member \
                 JOIN pg_roles g ON g.oid = m.roleid \
                 WHERE r.rolname = '{role}' ORDER BY g.rolname LIMIT 200"
            ),
            200,
        )
        .await
        .map(|result| {
            (0..result.rows.len())
                .map(|row| cell(&result, row, 0))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let privileges = driver
        .execute(
            &format!(
                "SELECT has_database_privilege('{role}', current_database(), 'CONNECT'), \
                        has_database_privilege('{role}', current_database(), 'CREATE'), \
                        has_database_privilege('{role}', current_database(), 'TEMPORARY')"
            ),
            10,
        )
        .await
        .map(|result| {
            vec![
                ServerMetric {
                    label: "CONNECT".to_string(),
                    value: bool_label(&cell(&result, 0, 0)),
                },
                ServerMetric {
                    label: "CREATE".to_string(),
                    value: bool_label(&cell(&result, 0, 1)),
                },
                ServerMetric {
                    label: "TEMPORARY".to_string(),
                    value: bool_label(&cell(&result, 0, 2)),
                },
            ]
        })
        .unwrap_or_default();

    Ok(ServerUserDetail {
        name,
        host: String::new(),
        grants: Vec::new(),
        memberships,
        privileges,
        notes: vec![
            "只读查看；授权与回收请使用 SQL 或专用工具。".to_string(),
            "角色成员关系最多显示 200 条，权限只检查当前数据库。".to_string(),
        ],
    })
}

#[tauri::command]
pub async fn server_processes(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
) -> Result<Vec<ServerProcess>, String> {
    let driver_kind = driver_for_connection(&app, &connection_id)?;
    let driver = driver_for(&app, &state, &connection_id).await?;
    if driver_kind == "mysql" {
        // Some MySQL-compatible servers only implement the short form, and
        // OceanBase adds Tenant / Ip / Port columns, so map by column name.
        let result = match driver.execute("SHOW FULL PROCESSLIST", 500).await {
            Ok(result) => result,
            Err(_) => driver.execute("SHOW PROCESSLIST", 500).await?,
        };
        let index = |name: &str| {
            result
                .columns
                .iter()
                .position(|column| column.eq_ignore_ascii_case(name))
        };
        let (id, user, database, command, time, state, info) = (
            index("Id"),
            index("User"),
            index("db"),
            index("Command"),
            index("Time"),
            index("State"),
            index("Info"),
        );
        let value = |row: usize, column: Option<usize>| {
            column.map(|column| cell(&result, row, column)).unwrap_or_default()
        };
        return Ok((0..result.rows.len())
            .map(|row| ServerProcess {
                id: value(row, id),
                user: value(row, user),
                database: value(row, database),
                state: format!("{} {}", value(row, command), value(row, state))
                    .trim()
                    .to_string(),
                time_seconds: value(row, time).parse().unwrap_or(0),
                info: value(row, info),
            })
            .collect());
    }

    let result = driver
        .execute(
            "SELECT pid, usename, datname, state, \
                    EXTRACT(EPOCH FROM (now() - query_start))::bigint AS seconds, query \
             FROM pg_stat_activity \
             WHERE pid <> pg_backend_pid() \
             ORDER BY query_start NULLS LAST",
            500,
        )
        .await?;
    Ok((0..result.rows.len())
        .map(|row| ServerProcess {
            id: cell(&result, row, 0),
            user: cell(&result, row, 1),
            database: cell(&result, row, 2),
            state: cell(&result, row, 3),
            time_seconds: cell(&result, row, 4).parse().unwrap_or(0),
            info: cell(&result, row, 5),
        })
        .collect())
}

#[tauri::command]
pub async fn terminate_server_process(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
    process_id: String,
) -> Result<(), String> {
    ensure_writable(&app, &connection_id)?;
    let driver_kind = driver_for_connection(&app, &connection_id)?;
    let pid: i64 = process_id
        .trim()
        .parse()
        .map_err(|_| "进程 / 会话 ID 必须是整数".to_string())?;
    let driver = driver_for(&app, &state, &connection_id).await?;
    let sql = if driver_kind == "mysql" {
        format!("KILL {pid}")
    } else {
        format!("SELECT pg_terminate_backend({pid})")
    };
    driver.execute(&sql, 1).await?;
    Ok(())
}
