use super::mongo::{client_for, collection_stats};
use super::redis::redis_connection;
use super::{driver_for, AppState};
use crate::db::DatabaseDriver;
use crate::models::{
    ConnectionConfig, InfoField, InfoSection, MongoCollectionStats, ObjectInfo, QueryResult,
    ServerInfo,
};
use crate::redis_client::{self, RedisKeyInfo};
use crate::storage;
use mongodb::bson::{doc, Bson, Document};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, State};

fn generated_at() -> String {
    chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

fn text(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        Value::Bool(value) => value.to_string(),
        other => other.to_string(),
    }
}

fn cell(result: &QueryResult, row: usize, column: usize) -> String {
    result
        .rows
        .get(row)
        .and_then(|values| values.get(column))
        .map(text)
        .unwrap_or_default()
}

fn number_cell(result: &QueryResult, row: usize, column: usize) -> Option<u64> {
    cell(result, row, column).trim().parse().ok()
}

fn dash(value: &str) -> String {
    let value = value.trim();
    if value.is_empty() {
        "—".to_string()
    } else {
        value.to_string()
    }
}

fn field(label: &str, value: impl Into<String>) -> InfoField {
    InfoField {
        label: label.to_string(),
        value: value.into(),
        kind: None,
        hint: None,
    }
}

fn field_kind(label: &str, value: impl Into<String>, kind: &str) -> InfoField {
    InfoField {
        label: label.to_string(),
        value: value.into(),
        kind: Some(kind.to_string()),
        hint: None,
    }
}

fn field_hint(label: &str, value: impl Into<String>, kind: &str, hint: &str) -> InfoField {
    InfoField {
        label: label.to_string(),
        value: value.into(),
        kind: Some(kind.to_string()),
        hint: Some(hint.to_string()),
    }
}

fn bytes_field(label: &str, value: Option<u64>) -> Option<InfoField> {
    value.map(|value| field_kind(label, value.to_string(), "bytes"))
}

fn count_field(label: &str, value: Option<u64>) -> Option<InfoField> {
    value.map(|value| field_kind(label, value.to_string(), "count"))
}

fn duration_field(label: &str, value: Option<u64>) -> Option<InfoField> {
    value.map(|value| field_kind(label, value.to_string(), "duration"))
}

fn percent_field(label: &str, value: Option<f64>) -> Option<InfoField> {
    value.map(|value| field(label, format!("{value:.1}%")))
}

fn format_bytes(value: u64) -> String {
    if value < 1024 {
        format!("{value} B")
    } else if value < 1024 * 1024 {
        format!("{:.1} KB", value as f64 / 1024.0)
    } else if value < 1024 * 1024 * 1024 {
        format!("{:.1} MB", value as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.2} GB", value as f64 / (1024.0 * 1024.0 * 1024.0))
    }
}

fn section(id: &str, title: &str, fields: Vec<InfoField>) -> InfoSection {
    InfoSection {
        id: id.to_string(),
        title: title.to_string(),
        fields,
        error: None,
        note: None,
    }
}

fn section_with_note(id: &str, title: &str, fields: Vec<InfoField>, note: &str) -> InfoSection {
    let mut value = section(id, title, fields);
    value.note = Some(note.to_string());
    value
}

fn error_section(id: &str, title: &str, error: impl Into<String>) -> InfoSection {
    InfoSection {
        id: id.to_string(),
        title: title.to_string(),
        fields: Vec::new(),
        error: Some(error.into()),
        note: None,
    }
}

fn sqlite_quote(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

fn mysql_literal(value: &str) -> String {
    value.replace('\\', "\\\\").replace('\'', "''")
}

fn postgres_literal(value: &str) -> String {
    crate::db::postgres_string_literal(value)
}

fn postgres_regclass(schema: &str, name: &str) -> String {
    let qualified = format!(
        "\"{}\".\"{}\"",
        schema.replace('"', "\"\""),
        name.replace('"', "\"\"")
    );
    format!("{}::regclass", postgres_literal(&qualified))
}

fn tls_label(config: &ConnectionConfig) -> String {
    match config.ssl_mode.trim().to_ascii_lowercase().as_str() {
        "" | "disabled" => "未启用".to_string(),
        "preferred" => "优先启用".to_string(),
        other => format!("已启用（{other}）"),
    }
}

fn ssh_label(config: &ConnectionConfig) -> String {
    if config.ssh_enabled {
        "已启用".to_string()
    } else {
        "未启用".to_string()
    }
}

fn target_for(config: &ConnectionConfig) -> String {
    match config.driver.as_str() {
        "sqlite" => config.file.clone(),
        "mongodb" if config.mongo_uri_mode && !config.mongo_uri.trim().is_empty() => {
            config.mongo_uri.clone()
        }
        _ => {
            let host = config.host.trim();
            let host = if host.is_empty() { "127.0.0.1" } else { host };
            format!("{host}:{}", config.port)
        }
    }
}

/// Protocol-compatible vendors reuse a driver; report the flavor for display.
fn display_driver(config: &ConnectionConfig) -> String {
    if config.flavor.is_empty() {
        config.driver.clone()
    } else {
        config.flavor.clone()
    }
}

fn scope_label(database: &str, schema: Option<&str>) -> String {
    match (database.trim(), schema.map(str::trim).filter(|s| !s.is_empty())) {
        ("", _) => "—".to_string(),
        (database, Some(schema)) => format!("{database} · {schema}"),
        (database, None) => database.to_string(),
    }
}

// ---------------------------------------------------------------------------
// SQLite
// ---------------------------------------------------------------------------

async fn pragma_value(driver: &Arc<dyn DatabaseDriver>, sql: &str) -> Result<String, String> {
    let result = driver.execute(sql, 1).await?;
    Ok(cell(&result, 0, 0))
}

async fn sqlite_server_sections(
    driver: &Arc<dyn DatabaseDriver>,
    config: &ConnectionConfig,
    file_size: Option<u64>,
) -> Vec<InfoSection> {
    let mut fields = vec![field("驱动", "SQLite")];
    let mut errors = Vec::new();

    match pragma_value(driver, "SELECT sqlite_version()").await {
        Ok(version) => fields.push(field("版本", version)),
        Err(error) => errors.push(format!("读取版本失败：{error}")),
    }
    fields.push(field("文件路径", config.file.clone()));
    match file_size {
        Some(size) => fields.push(field_kind("文件大小", size.to_string(), "bytes")),
        None => fields.push(field_kind("文件大小", "文件不存在", "status")),
    }

    for (label, sql, kind) in [
        ("journal mode", "PRAGMA journal_mode", "text"),
        ("encoding", "PRAGMA encoding", "text"),
        ("page size", "PRAGMA page_size", "count"),
        ("page count", "PRAGMA page_count", "count"),
        ("user_version", "PRAGMA user_version", "count"),
        ("auto_vacuum", "PRAGMA auto_vacuum", "text"),
    ] {
        match pragma_value(driver, sql).await {
            Ok(value) if !value.trim().is_empty() => {
                fields.push(field_kind(label, value, kind));
            }
            Ok(_) => {}
            Err(error) => errors.push(format!("{label}：{error}")),
        }
    }

    let mut server_section = section("server", "服务器", fields);
    if !errors.is_empty() {
        server_section.error = Some(errors.join("；"));
    }
    if file_size.is_none() {
        server_section.note = Some("数据库文件不可用，请检查连接配置。".to_string());
    }

    let objects = match driver
        .execute(
            "SELECT type, COUNT(*) FROM sqlite_master \
             WHERE type IN ('table', 'view', 'index', 'trigger') \
               AND name NOT LIKE 'sqlite_%' \
             GROUP BY type",
            20,
        )
        .await
    {
        Ok(result) => {
            let mut counts: HashMap<String, u64> = HashMap::new();
            for row in 0..result.rows.len() {
                if let Some(count) = number_cell(&result, row, 1) {
                    counts.insert(cell(&result, row, 0), count);
                }
            }
            let mut fields = vec![
                field_kind(
                    "表",
                    counts.get("table").copied().unwrap_or(0).to_string(),
                    "count",
                ),
                field_kind(
                    "视图",
                    counts.get("view").copied().unwrap_or(0).to_string(),
                    "count",
                ),
                field_kind(
                    "索引",
                    counts.get("index").copied().unwrap_or(0).to_string(),
                    "count",
                ),
                field_kind(
                    "触发器",
                    counts.get("trigger").copied().unwrap_or(0).to_string(),
                    "count",
                ),
            ];
            if counts.is_empty() {
                fields.push(field("提示", "数据库中没有用户对象"));
            }
            vec![section("objects", "对象统计", fields)]
        }
        Err(error) => vec![error_section("objects", "对象统计", error)],
    };

    let mut sections = vec![server_section];
    sections.extend(objects);
    sections
}

async fn sqlite_object_sections(
    driver: &Arc<dyn DatabaseDriver>,
    kind: &str,
    name: &str,
) -> Vec<InfoSection> {
    let quoted = sqlite_quote(name);
    let is_view = kind == "view";
    let object_label = if is_view { "视图" } else { "表" };
    let mut fields = vec![
        field("对象类型", object_label),
        field("范围", "main"),
    ];
    let mut errors = Vec::new();

    if !is_view {
        match tokio::time::timeout(
            Duration::from_secs(4),
            driver.execute(&format!("SELECT COUNT(*) FROM {quoted}"), 1),
        )
        .await
        {
            Err(_) => fields.push(field_kind("行数", "统计超时", "status")),
            Ok(Err(error)) => errors.push(format!("读取行数失败：{error}")),
            Ok(Ok(result)) => {
                fields.push(field_hint(
                    "行数（精确）",
                    cell(&result, 0, 0),
                    "count",
                    "SQLite COUNT(*)，超过 4 秒会中止",
                ));
            }
        }
    }

    match driver
        .execute(&format!("PRAGMA table_info({quoted})"), 1_000)
        .await
    {
        Ok(result) => fields.push(field_kind(
            "字段数",
            result.rows.len().to_string(),
            "count",
        )),
        Err(error) => errors.push(format!("读取字段失败：{error}")),
    }

    if !is_view {
        match driver
            .execute(&format!("PRAGMA index_list({quoted})"), 1_000)
            .await
        {
            Ok(result) => fields.push(field_kind(
                "索引数",
                result.rows.len().to_string(),
                "count",
            )),
            Err(error) => errors.push(format!("读取索引失败：{error}")),
        }
        match driver
            .execute(&format!("PRAGMA foreign_key_list({quoted})"), 1_000)
            .await
        {
            Ok(result) => fields.push(field_kind(
                "外键数",
                result.rows.len().to_string(),
                "count",
            )),
            Err(error) => errors.push(format!("读取外键失败：{error}")),
        }
    }

    let mut object_section = section("object", "对象", fields);
    if !errors.is_empty() {
        object_section.error = Some(errors.join("；"));
    }
    if !is_view {
        object_section.note =
            Some("SQLite 不支持表级数据 / 索引大小；连接文件大小请查看信息页。".to_string());
    }

    let ddl_section = match driver.object_ddl(kind, name).await {
        Ok(ddl) => {
            let length = ddl.chars().count();
            section_with_note(
                "ddl",
                "DDL",
                vec![
                    field_kind("DDL 长度", length.to_string(), "count"),
                    field_kind(
                        "是否有 DDL",
                        if ddl.trim().is_empty() { "否" } else { "是" },
                        "status",
                    ),
                ],
                "完整 DDL 请在表结构页查看。",
            )
        }
        Err(error) => error_section("ddl", "DDL", error),
    };

    vec![object_section, ddl_section]
}

// ---------------------------------------------------------------------------
// MySQL / PostgreSQL
// ---------------------------------------------------------------------------

async fn sql_server_sections(
    driver: &Arc<dyn DatabaseDriver>,
    config: &ConnectionConfig,
    driver_kind: &str,
) -> Result<(String, Vec<InfoSection>), String> {
    let snapshot =
        super::server::collect_server_snapshot(driver, driver_kind, &config.flavor).await?;
    let mut sections = Vec::new();

    let oceanbase = config.driver == "mysql" && config.flavor == "oceanbase";
    let driver_label = if oceanbase {
        "OCEANBASE".to_string()
    } else {
        driver_kind.to_ascii_uppercase()
    };
    let mut server_fields = vec![
        field("驱动", driver_label),
        field("版本", dash(&snapshot.version)),
        field("当前用户", dash(&snapshot.current_user)),
        field("当前库", dash(&snapshot.current_database)),
    ];
    // A connection saved as plain MySQL may still point at OceanBase; say so
    // without overriding the configured driver label.
    if driver_kind == "mysql"
        && !oceanbase
        && snapshot.version.to_ascii_lowercase().contains("oceanbase")
    {
        server_fields.push(field("服务器类型", "OceanBase（MySQL 兼容模式）"));
    }
    if driver_kind == "postgres" {
        server_fields.push(field(
            "当前模式",
            dash(snapshot.current_schema.as_deref().unwrap_or("")),
        ));
    }
    if let Some(value) = duration_field("运行时长", snapshot.uptime_seconds) {
        server_fields.push(value);
    }
    server_fields.push(field("TLS", tls_label(config)));
    server_fields.push(field("SSH 隧道", ssh_label(config)));
    sections.push(section("server", "服务器", server_fields));

    let mut connection_fields = Vec::new();
    if let Some(value) = count_field("当前连接数", snapshot.connections) {
        connection_fields.push(value);
    }
    if driver_kind == "mysql" {
        if let Some(value) = count_field("运行中线程", snapshot.running_threads) {
            connection_fields.push(value);
        }
    }
    if let Some(value) = count_field("最大连接数", snapshot.max_connections) {
        connection_fields.push(value);
    }
    if let (Some(current), Some(max)) = (snapshot.connections, snapshot.max_connections) {
        if max > 0 {
            connection_fields.push(field(
                "连接使用率",
                format!("{:.1}%", current as f64 / max as f64 * 100.0),
            ));
        }
    }
    if driver_kind == "mysql" {
        if let Some(value) = count_field("累计查询数", snapshot.total_queries) {
            connection_fields.push(value);
        }
        if let Some(value) = count_field("慢查询数", snapshot.slow_queries) {
            connection_fields.push(value);
        }
    }
    if driver_kind == "postgres" {
        if let Some(value) = count_field("活动会话", snapshot.active_sessions) {
            connection_fields.push(value);
        }
        if let Some(value) = count_field("空闲会话", snapshot.idle_sessions) {
            connection_fields.push(value);
        }
    }
    if let Some(value) = percent_field("缓存命中率", snapshot.cache_hit_percent) {
        connection_fields.push(value);
    }
    if connection_fields.is_empty() {
        sections.push(error_section(
            "connections",
            "连接与查询",
            "当前账号无权读取服务器状态",
        ));
    } else {
        sections.push(section("connections", "连接与查询", connection_fields));
    }

    let mut storage_fields = Vec::new();
    if driver_kind == "mysql" {
        if let Some(value) = bytes_field("数据大小", snapshot.data_size_bytes) {
            storage_fields.push(value);
        }
        if let Some(value) = bytes_field("索引大小", snapshot.index_size_bytes) {
            storage_fields.push(value);
        }
    }
    if let Some(value) = bytes_field("总大小", snapshot.database_size_bytes) {
        storage_fields.push(value);
    }
    if let Some(value) = count_field("表数量", snapshot.table_count) {
        storage_fields.push(value);
    }
    if storage_fields.is_empty() {
        sections.push(error_section(
            "storage",
            "存储",
            "当前账号无权读取数据库大小或表数量",
        ));
    } else {
        sections.push(section("storage", "存储", storage_fields));
    }

    if !snapshot.top_tables.is_empty() {
        let fields = snapshot
            .top_tables
            .iter()
            .enumerate()
            .map(|(index, table)| {
                field(
                    &format!("{}. {}", index + 1, table.name),
                    format!(
                        "{} · 数据 {} · 索引 {}",
                        format_bytes(table.total_bytes),
                        format_bytes(table.data_bytes),
                        format_bytes(table.index_bytes)
                    ),
                )
            })
            .collect();
        sections.push(section_with_note(
            "top-tables",
            "最大的 5 张表",
            fields,
            "行数与大小为统计信息估算值，可能因统计信息过期而偏差。",
        ));
    }

    let scope = if driver_kind == "postgres" {
        scope_label(
            &snapshot.current_database,
            snapshot.current_schema.as_deref(),
        )
    } else {
        scope_label(&snapshot.current_database, None)
    };
    Ok((scope, sections))
}

async fn mysql_object_sections(
    driver: &Arc<dyn DatabaseDriver>,
    kind: &str,
    name: &str,
) -> Result<(String, Vec<InfoSection>), String> {
    let (database, _) = driver.context().await;
    let database = database.unwrap_or_default();
    let scope = scope_label(&database, None);
    let database_expr = if database.trim().is_empty() {
        "DATABASE()".to_string()
    } else {
        format!("'{}'", mysql_literal(database.trim()))
    };
    let name_literal = mysql_literal(name);
    let result = driver
        .execute(
            &format!(
                "SELECT table_type, engine, table_rows, data_length, index_length, \
                        table_collation, table_comment, create_time \
                 FROM information_schema.tables \
                 WHERE table_schema = {database_expr} AND table_name = '{name_literal}' \
                 LIMIT 1"
            ),
            1,
        )
        .await
        .map_err(|error| format!("读取表信息失败：{error}"))?;
    if result.rows.is_empty() {
        return Err(format!("对象不存在或不在当前库：{name}"));
    }

    let table_type = cell(&result, 0, 0);
    let is_view = table_type.eq_ignore_ascii_case("VIEW");
    let kind_label = if is_view {
        "视图"
    } else if kind == "matview" {
        "物化视图"
    } else {
        "表"
    };
    let data_bytes = number_cell(&result, 0, 3);
    let index_bytes = number_cell(&result, 0, 4);
    let mut fields = vec![
        field("对象类型", kind_label),
        field("范围", scope.clone()),
    ];
    if !is_view {
        if let Some(value) = count_field("估算行数", number_cell(&result, 0, 2)) {
            let mut value = value;
            value.hint = Some("来自 information_schema.TABLE_ROWS，非精确值".to_string());
            fields.push(value);
        }
        if let Some(value) = bytes_field("数据大小", data_bytes) {
            fields.push(value);
        }
        if let Some(value) = bytes_field("索引大小", index_bytes) {
            fields.push(value);
        }
        if let (Some(data), Some(index)) = (data_bytes, index_bytes) {
            fields.push(field_kind("总大小", data.saturating_add(index).to_string(), "bytes"));
        }
        let engine = cell(&result, 0, 1);
        if !engine.trim().is_empty() {
            fields.push(field("引擎", engine));
        }
        let collation = cell(&result, 0, 5);
        if !collation.trim().is_empty() {
            fields.push(field("排序规则", collation));
        }
        let created = cell(&result, 0, 7);
        if !created.trim().is_empty() {
            fields.push(field("创建时间", created));
        }
    }
    let comment = cell(&result, 0, 6);
    if !comment.trim().is_empty() {
        fields.push(field("注释", comment));
    }

    let mut object_section = section("object", "对象", fields);
    if is_view {
        object_section.note = Some("视图不显示行数与数据 / 索引大小。".to_string());
    } else {
        object_section.note = Some("行数与大小为估算值，可能因统计信息过期而偏差。".to_string());
    }

    let counts = driver
        .execute(
            &format!(
                "SELECT \
                   (SELECT COUNT(*) FROM information_schema.columns \
                     WHERE table_schema = {database_expr} AND table_name = '{name_literal}'), \
                   (SELECT COUNT(DISTINCT index_name) FROM information_schema.statistics \
                     WHERE table_schema = {database_expr} AND table_name = '{name_literal}'), \
                   (SELECT COUNT(*) FROM information_schema.key_column_usage \
                     WHERE table_schema = {database_expr} AND table_name = '{name_literal}' \
                       AND referenced_table_name IS NOT NULL)"
            ),
            1,
        )
        .await;
    let structure_section = match counts {
        Ok(counts) => section(
            "structure",
            "结构",
            vec![
                field_kind("字段数", cell(&counts, 0, 0), "count"),
                field_kind("索引数", cell(&counts, 0, 1), "count"),
                field_kind("外键数", cell(&counts, 0, 2), "count"),
            ],
        ),
        Err(error) => error_section("structure", "结构", error),
    };

    let ddl_section = match driver.object_ddl(kind, name).await {
        Ok(ddl) => ddl_section(&ddl),
        Err(error) => error_section("ddl", "DDL", error),
    };

    Ok((scope, vec![object_section, structure_section, ddl_section]))
}

async fn postgres_object_sections(
    driver: &Arc<dyn DatabaseDriver>,
    kind: &str,
    name: &str,
) -> Result<(String, Vec<InfoSection>), String> {
    let (database, schema) = driver.context().await;
    let database = database.unwrap_or_default();
    let schema = schema.unwrap_or_else(|| "public".to_string());
    let scope = scope_label(&database, Some(&schema));
    let schema_literal = postgres_literal(schema.trim());
    let name_literal = postgres_literal(name);
    let regclass = postgres_regclass(schema.trim(), name);

    let result = driver
        .execute(
            &format!(
                "SELECT c.relkind::text, c.reltuples::bigint, \
                        pg_total_relation_size(c.oid), pg_table_size(c.oid), \
                        pg_indexes_size(c.oid), pg_get_userbyid(c.relowner), \
                        COALESCE(obj_description(c.oid), '') \
                 FROM pg_class c \
                 JOIN pg_namespace n ON n.oid = c.relnamespace \
                 WHERE n.nspname = {schema_literal} AND c.relname = {name_literal} \
                 LIMIT 1"
            ),
            1,
        )
        .await
        .map_err(|error| format!("读取对象信息失败：{error}"))?;
    if result.rows.is_empty() {
        return Err(format!("对象不存在或不在当前模式：{name}"));
    }

    let relkind = cell(&result, 0, 0);
    let is_view = relkind == "v" || relkind == "m";
    let kind_label = match relkind.as_str() {
        "v" => "视图",
        "m" => "物化视图",
        _ if kind == "matview" => "物化视图",
        _ => "表",
    };
    let mut fields = vec![
        field("对象类型", kind_label),
        field("范围", scope.clone()),
        field("属主", dash(&cell(&result, 0, 5))),
    ];
    if !is_view {
        if let Some(value) = count_field("估算行数", number_cell(&result, 0, 1)) {
            let mut value = value;
            value.hint = Some("来自 pg_class.reltuples，非精确值".to_string());
            fields.push(value);
        }
        if let Some(value) = bytes_field("数据大小", number_cell(&result, 0, 3)) {
            fields.push(value);
        }
        if let Some(value) = bytes_field("索引大小", number_cell(&result, 0, 4)) {
            fields.push(value);
        }
        if let Some(value) = bytes_field("总大小", number_cell(&result, 0, 2)) {
            fields.push(value);
        }
    }
    let comment = cell(&result, 0, 6);
    if !comment.trim().is_empty() {
        fields.push(field("注释", comment));
    }

    let mut object_section = section("object", "对象", fields);
    if is_view {
        object_section.note = Some("视图 / 物化视图不显示行数与数据 / 索引大小。".to_string());
    } else {
        object_section.note = Some("行数与大小为估算值，可能因统计信息过期而偏差。".to_string());
        if let Ok(stats) = driver
            .execute(
                &format!(
                    "SELECT COALESCE(last_vacuum::text, ''), COALESCE(last_analyze::text, '') \
                     FROM pg_stat_user_tables \
                     WHERE schemaname = {schema_literal} AND relname = {name_literal}"
                ),
                1,
            )
            .await
        {
            if !stats.rows.is_empty() {
                let vacuum = cell(&stats, 0, 0);
                if !vacuum.trim().is_empty() {
                    object_section.fields.push(field("最后 vacuum", vacuum));
                }
                let analyze = cell(&stats, 0, 1);
                if !analyze.trim().is_empty() {
                    object_section.fields.push(field("最后 analyze", analyze));
                }
            }
        }
    }

    let counts = driver
        .execute(
            &format!(
                "SELECT \
                   (SELECT COUNT(*) FROM pg_attribute \
                     WHERE attrelid = {regclass} AND attnum > 0 AND NOT attisdropped), \
                   (SELECT COUNT(*) FROM pg_index WHERE indrelid = {regclass}), \
                   (SELECT COUNT(*) FROM pg_constraint \
                     WHERE conrelid = {regclass} AND contype = 'f')"
            ),
            1,
        )
        .await;
    let structure_section = match counts {
        Ok(counts) => section(
            "structure",
            "结构",
            vec![
                field_kind("字段数", cell(&counts, 0, 0), "count"),
                field_kind("索引数", cell(&counts, 0, 1), "count"),
                field_kind("外键数", cell(&counts, 0, 2), "count"),
            ],
        ),
        Err(error) => error_section("structure", "结构", error),
    };

    let ddl_section = match driver.object_ddl(kind, name).await {
        Ok(ddl) => ddl_section(&ddl),
        Err(error) => error_section("ddl", "DDL", error),
    };

    Ok((
        scope,
        vec![object_section, structure_section, ddl_section],
    ))
}

fn ddl_section(ddl: &str) -> InfoSection {
    section_with_note(
        "ddl",
        "DDL",
        vec![
            field_kind("DDL 长度", ddl.chars().count().to_string(), "count"),
            field_kind(
                "是否有 DDL",
                if ddl.trim().is_empty() { "否" } else { "是" },
                "status",
            ),
        ],
        "完整 DDL 请在表结构页查看。",
    )
}

// ---------------------------------------------------------------------------
// Redis
// ---------------------------------------------------------------------------

fn parse_redis_info(text: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((key, value)) = line.split_once(':') {
            map.entry(key.trim().to_string())
                .or_insert_with(|| value.trim().to_string());
        }
    }
    map
}

fn info_u64(info: &HashMap<String, String>, key: &str) -> Option<u64> {
    info.get(key)?.trim().parse().ok()
}

fn info_str<'a>(info: &'a HashMap<String, String>, key: &str) -> &'a str {
    info.get(key).map(String::as_str).unwrap_or("")
}

fn redis_sections_from_info(
    info: &HashMap<String, String>,
    databases: Result<Vec<redis_client::RedisDatabaseInfo>, String>,
    current_database: i64,
) -> Vec<InfoSection> {
    let mut sections = Vec::new();

    let mut server_fields = vec![
        field("驱动", "Redis"),
        field("版本", dash(info_str(info, "redis_version"))),
        field(
            "运行模式",
            {
                let mode = info_str(info, "redis_mode");
                if mode.is_empty() {
                    "standalone".to_string()
                } else {
                    mode.to_string()
                }
            },
        ),
    ];
    if !info_str(info, "os").is_empty() {
        server_fields.push(field("操作系统", info_str(info, "os")));
    }
    if let Some(value) = duration_field("运行时长", info_u64(info, "uptime_in_seconds")) {
        server_fields.push(value);
    }
    if !info_str(info, "tcp_port").is_empty() {
        server_fields.push(field("TCP 端口", info_str(info, "tcp_port")));
    }
    if !info_str(info, "process_id").is_empty() {
        server_fields.push(field("进程 ID", info_str(info, "process_id")));
    }
    sections.push(section("server", "服务器", server_fields));

    let mut clients_fields = Vec::new();
    if let Some(value) = count_field("已连接客户端", info_u64(info, "connected_clients")) {
        clients_fields.push(value);
    }
    if let Some(value) = count_field("阻塞客户端", info_u64(info, "blocked_clients")) {
        clients_fields.push(value);
    }
    if let Some(value) = count_field("最大客户端数", info_u64(info, "maxclients")) {
        clients_fields.push(value);
    }
    if !clients_fields.is_empty() {
        sections.push(section("clients", "客户端", clients_fields));
    }

    let mut memory_fields = Vec::new();
    if let Some(value) = info_u64(info, "used_memory") {
        let hint = info_str(info, "used_memory_human");
        memory_fields.push(if hint.is_empty() {
            field_kind("已用内存", value.to_string(), "bytes")
        } else {
            field_hint("已用内存", value.to_string(), "bytes", hint)
        });
    }
    if let Some(value) = info_u64(info, "used_memory_rss") {
        memory_fields.push(field_kind("常驻内存 RSS", value.to_string(), "bytes"));
    }
    let maxmemory = info_u64(info, "maxmemory").unwrap_or(0);
    if maxmemory > 0 {
        memory_fields.push(field_kind("内存上限", maxmemory.to_string(), "bytes"));
    } else {
        memory_fields.push(field("内存上限", "未限制"));
    }
    if !info_str(info, "mem_fragmentation_ratio").is_empty() {
        memory_fields.push(field(
            "内存碎片率",
            info_str(info, "mem_fragmentation_ratio"),
        ));
    }
    if !memory_fields.is_empty() {
        sections.push(section("memory", "内存", memory_fields));
    }

    let mut persistence_fields = Vec::new();
    if !info_str(info, "rdb_last_bgsave_status").is_empty() {
        persistence_fields.push(field_kind(
            "RDB 状态",
            info_str(info, "rdb_last_bgsave_status"),
            "status",
        ));
    }
    if !info_str(info, "aof_enabled").is_empty() {
        persistence_fields.push(field_kind(
            "AOF 状态",
            if info_str(info, "aof_enabled") == "1" {
                "已开启"
            } else {
                "未开启"
            },
            "status",
        ));
    }
    if !persistence_fields.is_empty() {
        sections.push(section("persistence", "持久化", persistence_fields));
    }

    let mut replication_fields = Vec::new();
    if !info_str(info, "role").is_empty() {
        replication_fields.push(field("角色", info_str(info, "role")));
    }
    if let Some(value) = count_field("已连接副本", info_u64(info, "connected_slaves")) {
        replication_fields.push(value);
    }
    if !replication_fields.is_empty() {
        sections.push(section("replication", "复制", replication_fields));
    }

    let cluster_enabled = info_str(info, "cluster_enabled") == "1";
    sections.push(section(
        "cluster",
        "集群",
        vec![field_kind(
            "Cluster 状态",
            if cluster_enabled { "已启用" } else { "未启用" },
            "status",
        )],
    ));

    let mut keyspace_fields = vec![field(
        "当前逻辑库",
        format!("db{:02}", current_database.max(0)),
    )];
    match databases {
        Ok(databases) => {
            let current = databases
                .iter()
                .find(|entry| entry.index == current_database);
            if let Some(keys) = current.and_then(|entry| entry.keys) {
                keyspace_fields.push(field_kind("当前逻辑库键数", keys.to_string(), "count"));
            }
            let mut listed = 0usize;
            for database in &databases {
                if let Some(keys) = database.keys {
                    if listed >= 56 {
                        break;
                    }
                    listed += 1;
                    keyspace_fields.push(field_kind(
                        &format!("db{:02}", database.index),
                        keys.to_string(),
                        "count",
                    ));
                }
            }
            let note = if listed == 0 {
                "当前实例没有键"
            } else if listed >= 56 {
                "仅显示前 56 个逻辑库；键数量来自 INFO keyspace，可能包含过期键"
            } else {
                "键数量来自 INFO keyspace，可能包含过期键"
            };
            sections.push(section_with_note(
                "keyspace",
                "键空间",
                keyspace_fields,
                note,
            ));
        }
        Err(error) => {
            let mut value = error_section("keyspace", "键空间", error);
            value.fields = keyspace_fields;
            sections.push(value);
        }
    }

    sections
}

async fn redis_server_sections(
    app: &AppHandle,
    state: &State<'_, AppState>,
    connection_id: &str,
    config: &ConnectionConfig,
) -> Result<(String, Vec<InfoSection>), String> {
    let mut connection = redis_connection(app, state.inner(), connection_id).await?;
    let current_database = state
        .redis_databases
        .lock()
        .await
        .get(connection_id)
        .copied()
        .unwrap_or_else(|| config.database.trim().parse().unwrap_or(0));
    let scope = format!("db{:02}", current_database.max(0));

    let info_text = redis_client::server_info(&mut connection).await;
    match info_text {
        Err(error) => Ok((
            scope,
            vec![error_section(
                "server",
                "服务器",
                format!("Redis 未返回 INFO：{error}"),
            )],
        )),
        Ok(info_text) => {
            let mut info = parse_redis_info(&info_text);
            // INFO reports the node mode; show the topology the user chose so
            // Sentinel masters are not labelled as standalone.
            let mode = config.redis_mode.trim();
            if !mode.is_empty() && mode != "standalone" {
                info.insert("redis_mode".to_string(), mode.to_string());
            }
            if mode == "cluster" {
                info.insert("cluster_enabled".to_string(), "1".to_string());
            }
            let databases = redis_client::list_databases(&mut connection)
                .await
                .map(|databases| databases.databases);
            Ok((
                scope,
                redis_sections_from_info(&info, databases, current_database),
            ))
        }
    }
}

fn redis_object_sections(info: &RedisKeyInfo, scope: &str) -> Vec<InfoSection> {
    if info.key_type == "none" {
        return vec![error_section(
            "object",
            "对象",
            format!("键不存在：{}", info.key),
        )];
    }
    let ttl = match info.ttl {
        -1 => "永久".to_string(),
        value if value < 0 => "已过期".to_string(),
        value => format!("{value} 秒"),
    };
    let mut fields = vec![
        field("键名", info.key.clone()),
        field("类型", info.key_type.clone()),
        field("逻辑库", scope.to_string()),
        field("TTL", ttl),
    ];
    if let Some(encoding) = &info.encoding {
        fields.push(field("编码", encoding.clone()));
    }
    if let Some(length) = info.length {
        fields.push(field_kind("元素数量", length.to_string(), "count"));
    }
    if let Some(memory) = info.memory_bytes {
        fields.push(field_kind("内存占用", memory.to_string(), "bytes"));
    }
    vec![section_with_note(
        "object",
        "对象",
        fields,
        "不显示键值内容；键详情请在 Redis 工作区查看。",
    )]
}

// ---------------------------------------------------------------------------
// MongoDB
// ---------------------------------------------------------------------------

fn bson_u64(value: Option<&Bson>) -> Option<u64> {
    match value? {
        Bson::Int32(value) => u64::try_from(*value).ok(),
        Bson::Int64(value) => u64::try_from(*value).ok(),
        Bson::Double(value) => (*value >= 0.0).then_some(*value as u64),
        _ => None,
    }
}

fn bson_str(document: &Document, key: &str) -> String {
    document
        .get_str(key)
        .map(str::to_string)
        .unwrap_or_default()
}

fn bson_f64(value: Option<&Bson>) -> Option<f64> {
    match value? {
        Bson::Int32(value) => Some(*value as f64),
        Bson::Int64(value) => Some(*value as f64),
        Bson::Double(value) => Some(*value),
        _ => None,
    }
}

fn mongo_permission_error(action: &str, error: &str) -> String {
    let lower = error.to_ascii_lowercase();
    if lower.contains("not authorized")
        || lower.contains("unauthorized")
        || lower.contains("requires authentication")
        || lower.contains("permission")
    {
        format!("{action}：{error}（当前账号可能没有该操作权限）")
    } else {
        format!("{action}：{error}")
    }
}

async fn mongo_command(
    database: &mongodb::Database,
    command: Document,
    timeout_seconds: u64,
) -> Result<Document, String> {
    tokio::time::timeout(
        Duration::from_secs(timeout_seconds),
        database.run_command(command),
    )
    .await
    .map_err(|_| format!("MongoDB 命令超时（{timeout_seconds} 秒）"))?
    .map_err(|error| error.to_string())
}

async fn mongo_server_sections(
    app: &AppHandle,
    state: &State<'_, AppState>,
    connection_id: &str,
    config: &ConnectionConfig,
    scope: &str,
) -> Result<(String, Vec<InfoSection>), String> {
    let client = client_for(app, state.inner(), connection_id).await?;
    let database = if scope.trim().is_empty() {
        config.database.trim().to_string()
    } else {
        scope.trim().to_string()
    };
    let admin = client.database("admin");
    let build = mongo_command(&admin, doc! { "buildInfo": 1 }, 10).await;
    let status = mongo_command(&admin, doc! { "serverStatus": 1 }, 10).await;
    let hello = mongo_command(&admin, doc! { "hello": 1 }, 10).await;

    let mut sections = Vec::new();

    let mut server_fields = vec![field("驱动", "MongoDB")];
    let mut server_errors = Vec::new();
    match &build {
        Ok(document) => server_fields.push(field("版本", dash(&bson_str(document, "version")))),
        Err(error) => server_errors.push(mongo_permission_error("读取版本失败", error)),
    }
    match &status {
        Ok(document) => {
            if let Some(value) = duration_field("运行时长", bson_u64(document.get("uptime"))) {
                server_fields.push(value);
            }
        }
        Err(error) => server_errors.push(mongo_permission_error("读取服务器状态失败", error)),
    }
    server_fields.push(field(
        "当前数据库",
        if database.is_empty() {
            "—".to_string()
        } else {
            database.clone()
        },
    ));
    let mut server_section = section("server", "服务器", server_fields);
    if !server_errors.is_empty() {
        server_section.error = Some(server_errors.join("；"));
    }
    sections.push(server_section);

    let connections_section = match &status {
        Ok(document) => {
            let connections = document.get_document("connections").ok();
            let mut fields = Vec::new();
            if let Some(connections) = connections {
                if let Some(value) = count_field(
                    "当前连接数",
                    bson_u64(connections.get("current")),
                ) {
                    fields.push(value);
                }
                if let Some(value) = count_field(
                    "可用连接数",
                    bson_u64(connections.get("available")),
                ) {
                    fields.push(value);
                }
            }
            if fields.is_empty() {
                error_section("connections", "连接", "当前账号无权读取连接统计")
            } else {
                section("connections", "连接", fields)
            }
        }
        Err(error) => error_section(
            "connections",
            "连接",
            mongo_permission_error("读取连接统计失败", error),
        ),
    };
    sections.push(connections_section);

    let storage_section = if database.is_empty() {
        error_section("storage", "存储", "尚未选择 MongoDB 数据库")
    } else {
        match mongo_command(&client.database(&database), doc! { "dbStats": 1 }, 10).await {
            Ok(stats) => {
                let mut fields = Vec::new();
                if let Some(value) = count_field("集合数", bson_u64(stats.get("collections"))) {
                    fields.push(value);
                }
                if let Some(value) = count_field("对象数", bson_u64(stats.get("objects"))) {
                    fields.push(value);
                }
                if let Some(value) = bytes_field("数据大小", bson_u64(stats.get("dataSize"))) {
                    fields.push(value);
                }
                if let Some(value) = bytes_field("存储大小", bson_u64(stats.get("storageSize"))) {
                    fields.push(value);
                }
                if let Some(value) = bytes_field("索引总大小", bson_u64(stats.get("indexSize"))) {
                    fields.push(value);
                }
                if let Some(avg) = bson_f64(stats.get("avgObjSize")) {
                    fields.push(field_kind(
                        "平均对象大小",
                        (avg.round().max(0.0) as u64).to_string(),
                        "bytes",
                    ));
                }
                if fields.is_empty() {
                    error_section("storage", "存储", "当前账号无权读取数据库统计")
                } else {
                    section("storage", "存储", fields)
                }
            }
            Err(error) => error_section(
                "storage",
                "存储",
                mongo_permission_error("读取数据库统计失败", &error),
            ),
        }
    };
    sections.push(storage_section);

    let replication_section = match &hello {
        Ok(document) => {
            let set_name = bson_str(document, "setName");
            let msg = bson_str(document, "msg");
            let primary = document.get_bool("isWritablePrimary").unwrap_or(false);
            let mut fields = vec![
                field(
                    "副本集",
                    if set_name.is_empty() {
                        "未启用".to_string()
                    } else {
                        set_name.clone()
                    },
                ),
                field("分片模式", if msg == "isdbgrid" { "是" } else { "否" }),
            ];
            if !set_name.is_empty() {
                fields.push(field("当前节点", if primary { "主节点" } else { "从节点" }));
            }
            section("replication", "复制与分片", fields)
        }
        Err(error) => error_section(
            "replication",
            "复制与分片",
            mongo_permission_error("读取副本集状态失败", error),
        ),
    };
    sections.push(replication_section);

    let scope = if database.is_empty() {
        "—".to_string()
    } else {
        database
    };
    Ok((scope, sections))
}

fn mongo_object_sections(stats: &MongoCollectionStats) -> Vec<InfoSection> {
    let kind_label = match stats.kind.as_str() {
        "view" => "视图",
        "timeseries" => "时间序列集合",
        _ => "集合",
    };
    let mut fields = vec![
        field("命名空间", stats.namespace.clone()),
        field("集合类型", kind_label),
    ];
    if let Some(value) = count_field("文档数", stats.count) {
        fields.push(value);
    }
    if let Some(value) = bytes_field("数据大小", stats.size) {
        fields.push(value);
    }
    if let Some(value) = bytes_field("存储大小", stats.storage_size) {
        fields.push(value);
    }
    if let Some(avg) = stats.avg_obj_size {
        fields.push(field_kind(
            "平均对象大小",
            (avg.round().max(0.0) as u64).to_string(),
            "bytes",
        ));
    }
    if let Some(value) = count_field("索引数", stats.nindexes.map(u64::from)) {
        fields.push(value);
    }
    if let Some(value) = bytes_field("索引总大小", stats.total_index_size) {
        fields.push(value);
    }
    if stats.capped {
        fields.push(field_kind("固定集合", "是", "status"));
    }
    if let Some(read_only) = stats.read_only {
        fields.push(field_kind(
            "只读集合",
            if read_only { "是" } else { "否" },
            "status",
        ));
    }

    let mut sections = vec![section_with_note(
        "object",
        "对象",
        fields,
        "文档内容不进入对象信息；请在集合网格或 JSON 对话框中查看。",
    )];

    if !stats.index_sizes.is_empty() {
        let fields = stats
            .index_sizes
            .iter()
            .map(|index| field_kind(&index.name, index.size.to_string(), "bytes"))
            .collect();
        sections.push(section_with_note(
            "indexes",
            "索引",
            fields,
            "仅显示容量最大的 50 个索引。",
        ));
    }

    let mut option_fields = Vec::new();
    if let Some(timeseries) = &stats.timeseries {
        option_fields.push(field(
            "时间字段",
            dash(timeseries.time_field.as_deref().unwrap_or("")),
        ));
        option_fields.push(field(
            "元数据字段",
            dash(timeseries.meta_field.as_deref().unwrap_or("")),
        ));
        if let Some(granularity) = &timeseries.granularity {
            option_fields.push(field("粒度", granularity.clone()));
        }
    }
    option_fields.push(field_kind(
        "校验器",
        if stats.validator.is_some() {
            "有"
        } else {
            "无"
        },
        "status",
    ));
    sections.push(section("options", "选项", option_fields));

    sections
}

// ---------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn server_info(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
    scope: Option<String>,
) -> Result<ServerInfo, String> {
    let config = storage::load_connections(&app)?
        .into_iter()
        .find(|item| item.id == connection_id)
        .ok_or_else(|| "连接不存在".to_string())?;
    let driver = config.driver.clone();
    let passed_scope = scope.unwrap_or_default().trim().to_string();

    let (scope, sections) = match driver.as_str() {
        "sqlite" => {
            // Read the file metadata before `driver_for` opens the connection:
            // SQLite creates missing files on connect, which would hide a
            // moved / deleted database from the info panel.
            let file_size = std::fs::metadata(&config.file)
                .ok()
                .map(|metadata| metadata.len());
            let driver = driver_for(&app, &state, &connection_id).await?;
            let sections = sqlite_server_sections(&driver, &config, file_size).await;
            ("main".to_string(), sections)
        }
        "mysql" | "postgres" => {
            let connection_driver = driver_for(&app, &state, &connection_id).await?;
            sql_server_sections(&connection_driver, &config, &driver).await?
        }
        "redis" => redis_server_sections(&app, &state, &connection_id, &config).await?,
        "mongodb" => {
            mongo_server_sections(&app, &state, &connection_id, &config, &passed_scope).await?
        }
        other => return Err(format!("暂不支持读取该驱动的服务器信息：{other}")),
    };

    let target = target_for(&config);
    let connection_name = config.name.clone();
    Ok(ServerInfo {
        driver: display_driver(&config),
        connection_name,
        target,
        scope,
        read_only: config.read_only,
        generated_at: generated_at(),
        sections,
    })
}

#[tauri::command]
pub async fn object_info(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
    kind: String,
    name: String,
    scope: Option<String>,
) -> Result<ObjectInfo, String> {
    let config = storage::load_connections(&app)?
        .into_iter()
        .find(|item| item.id == connection_id)
        .ok_or_else(|| "连接不存在".to_string())?;
    let driver = config.driver.clone();
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err("对象名称不能为空".to_string());
    }
    let kind = kind.trim().to_ascii_lowercase();
    let passed_scope = scope.unwrap_or_default().trim().to_string();

    let (scope_label, sections) = match driver.as_str() {
        "sqlite" => {
            let driver = driver_for(&app, &state, &connection_id).await?;
            (
                "main".to_string(),
                sqlite_object_sections(&driver, &kind, &name).await,
            )
        }
        "mysql" => {
            let driver = driver_for(&app, &state, &connection_id).await?;
            mysql_object_sections(&driver, &kind, &name).await?
        }
        "postgres" => {
            let driver = driver_for(&app, &state, &connection_id).await?;
            postgres_object_sections(&driver, &kind, &name).await?
        }
        "redis" => {
            let mut connection =
                redis_connection(&app, state.inner(), &connection_id).await?;
            let info = redis_client::key_info(&mut connection, &name).await?;
            let scope = if passed_scope.is_empty() {
                state
                    .redis_databases
                    .lock()
                    .await
                    .get(&connection_id)
                    .copied()
                    .map(|database| format!("db{database:02}"))
                    .unwrap_or_else(|| "db00".to_string())
            } else {
                passed_scope
            };
            (scope.clone(), redis_object_sections(&info, &scope))
        }
        "mongodb" => {
            let database = if passed_scope.is_empty() {
                config.database.trim().to_string()
            } else {
                passed_scope
            };
            if database.is_empty() {
                return Err("请先选择 MongoDB 数据库".to_string());
            }
            let stats = collection_stats(&app, state.inner(), &connection_id, &database, &name)
                .await?;
            (database, mongo_object_sections(&stats))
        }
        other => return Err(format!("暂不支持读取该驱动的对象信息：{other}")),
    };

    Ok(ObjectInfo {
        driver: display_driver(&config),
        kind,
        name,
        scope: scope_label,
        generated_at: generated_at(),
        sections,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{DatabaseDriver, SqliteDriver};

    fn sqlite_config(file: &str) -> ConnectionConfig {
        ConnectionConfig {
            name: "demo".to_string(),
            driver: "sqlite".to_string(),
            file: file.to_string(),
            ..Default::default()
        }
    }

    #[test]
    fn parses_redis_info_and_builds_sections() {
        let info = parse_redis_info(
            "# Server\r\nredis_version:7.2.4\r\nredis_mode:standalone\r\n\
             uptime_in_seconds:120\r\nconnected_clients:3\r\nused_memory:1024\r\n\
             maxmemory:0\r\nrole:master\r\ncluster_enabled:0\r\n",
        );
        assert_eq!(info.get("redis_version").map(String::as_str), Some("7.2.4"));
        let sections = redis_sections_from_info(
            &info,
            Ok(vec![redis_client::RedisDatabaseInfo {
                index: 0,
                keys: Some(5),
            }]),
            0,
        );
        let server = sections
            .iter()
            .find(|section| section.id == "server")
            .expect("server section");
        assert!(server
            .fields
            .iter()
            .any(|field| field.label == "版本" && field.value == "7.2.4"));
        let keyspace = sections
            .iter()
            .find(|section| section.id == "keyspace")
            .expect("keyspace section");
        assert!(keyspace
            .fields
            .iter()
            .any(|field| field.label == "当前逻辑库键数" && field.value == "5"));
        assert!(keyspace
            .fields
            .iter()
            .any(|field| field.label == "db00" && field.kind.as_deref() == Some("count")));
    }

    #[tokio::test]
    async fn sqlite_server_and_object_sections_report_counts() {
        let dir = tempfile::tempdir().expect("temp dir");
        let file = dir.path().join("info.db");
        let raw = SqliteDriver::connect(file.to_str().expect("utf-8 path"))
            .await
            .expect("connect");
        raw.execute(
            "CREATE TABLE users (id INTEGER PRIMARY KEY, name TEXT)",
            10,
        )
        .await
        .expect("create table");
        raw.execute("CREATE INDEX users_name ON users(name)", 10)
            .await
            .expect("create index");
        raw.execute("CREATE VIEW user_names AS SELECT name FROM users", 10)
            .await
            .expect("create view");
        let driver: Arc<dyn DatabaseDriver> = Arc::new(raw);
        let size = std::fs::metadata(&file).expect("metadata").len();
        let config = sqlite_config(file.to_str().expect("utf-8 path"));

        let server_sections = sqlite_server_sections(&driver, &config, Some(size)).await;
        let server = server_sections
            .iter()
            .find(|section| section.id == "server")
            .expect("server section");
        assert!(server
            .fields
            .iter()
            .any(|field| field.label == "版本" && !field.value.is_empty()));
        assert!(server
            .fields
            .iter()
            .any(|field| field.label == "page size"));
        let objects = server_sections
            .iter()
            .find(|section| section.id == "objects")
            .expect("objects section");
        assert!(objects
            .fields
            .iter()
            .any(|field| field.label == "表" && field.value == "1"));
        assert!(objects
            .fields
            .iter()
            .any(|field| field.label == "视图" && field.value == "1"));
        assert!(objects
            .fields
            .iter()
            .any(|field| field.label == "索引" && field.value == "1"));

        let table_sections = sqlite_object_sections(&driver, "table", "users").await;
        let object = &table_sections[0];
        assert!(object
            .fields
            .iter()
            .any(|field| field.label == "字段数" && field.value == "2"));
        assert!(object
            .fields
            .iter()
            .any(|field| field.label == "索引数" && field.value == "1"));
        assert!(table_sections
            .iter()
            .any(|section| section.id == "ddl" && section.error.is_none()));

        let view_sections = sqlite_object_sections(&driver, "view", "user_names").await;
        assert!(view_sections[0]
            .fields
            .iter()
            .any(|field| field.label == "对象类型" && field.value == "视图"));
        assert!(view_sections
            .iter()
            .any(|section| section.id == "ddl" && section.error.is_none()));
    }

    #[test]
    fn quotes_driver_identifiers_and_scopes() {
        assert_eq!(sqlite_quote("a\"b"), "\"a\"\"b\"");
        assert_eq!(mysql_literal("a'b"), "a''b");
        assert_eq!(
            postgres_regclass("public", "we\"ird"),
            "E'\"public\".\"we\"\"ird\"'::regclass"
        );
        assert_eq!(
            postgres_literal("a\\'; DROP TABLE t; --"),
            "E'a\\\\''; DROP TABLE t; --'"
        );
        assert_eq!(scope_label("db", Some("public")), "db · public");
        assert_eq!(scope_label("", None), "—");
    }
}
