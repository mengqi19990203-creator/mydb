use super::{AppState, connection_read_only};
use crate::redis_client::{
    self, RedisCommandResult, RedisConnection, RedisDatabases, RedisKeyDetail, RedisMode,
    RedisScanResult, RedisSlowlogEntry,
};
use crate::storage;
use tauri::{AppHandle, State};

const READ_COMMANDS: &[&str] = &[
    "GET",
    "MGET",
    "STRLEN",
    "EXISTS",
    "TYPE",
    "TTL",
    "PTTL",
    "KEYS",
    "SCAN",
    "HGET",
    "HMGET",
    "HGETALL",
    "HKEYS",
    "HVALS",
    "HLEN",
    "HEXISTS",
    "LRANGE",
    "LLEN",
    "LINDEX",
    "SMEMBERS",
    "SCARD",
    "SISMEMBER",
    "SRANDMEMBER",
    "ZRANGE",
    "ZREVRANGE",
    "ZRANGEBYSCORE",
    "ZCARD",
    "ZSCORE",
    "ZRANK",
    "ZCOUNT",
    "XLEN",
    "XRANGE",
    "XREVRANGE",
    "XINFO",
    "PING",
    "ECHO",
    "DBSIZE",
    "INFO",
    "TIME",
    "COMMAND",
    "MEMORY",
    "OBJECT",
    "SLOWLOG",
];

fn ensure_read_only_redis(command: &str) -> Result<(), String> {
    let mut tokens = command.split_whitespace();
    let first = tokens
        .next()
        .unwrap_or("")
        .trim_matches('"')
        .trim_matches('\'')
        .to_ascii_uppercase();
    let second = tokens
        .next()
        .unwrap_or("")
        .trim_matches('"')
        .trim_matches('\'')
        .to_ascii_uppercase();
    // SLOWLOG is read-only for GET / LEN / HELP only; RESET mutates the
    // slowlog and must stay blocked on read-only connections.
    if first == "SLOWLOG" {
        return match second.as_str() {
            "" | "GET" | "LEN" | "HELP" => Ok(()),
            _ => Err(format!("只读模式不允许 Redis 写命令：SLOWLOG {second}")),
        };
    }
    if READ_COMMANDS.contains(&first.as_str()) {
        Ok(())
    } else {
        Err(format!("只读模式不允许 Redis 写命令：{first}"))
    }
}

pub(crate) async fn redis_connection(
    app: &AppHandle,
    state: &AppState,
    connection_id: &str,
) -> Result<RedisConnection, String> {
    {
        let clients = state.redis_clients.lock().await;
        if let Some(connection) = clients.get(connection_id) {
            return Ok(connection.clone());
        }
    }

    let connections = storage::load_connections(app)?;
    let config = connections
        .iter()
        .find(|item| item.id == connection_id)
        .ok_or_else(|| format!("连接不存在: {connection_id}"))?;

    if config.driver != "redis" {
        return Err("当前连接不是 Redis".to_string());
    }

    let password = super::password_for(state, config, "db").await?;
    let mode = redis_client::connection_mode(config)?;
    let mut connection = if mode == RedisMode::Standalone {
        // SSH tunnels expose a single local endpoint, which only fits a
        // standalone server; cluster / sentinel connect to their seed list.
        let (host, port, tunnel) =
            super::connection_target(state, config, None, None).await?;
        let connection =
            redis_client::open(config, password.as_deref(), Some((&host, port))).await?;
        if let Some(tunnel) = tunnel {
            state
                .redis_tunnels
                .lock()
                .await
                .insert(connection_id.to_string(), tunnel);
        }
        connection
    } else {
        if config.ssh_enabled {
            return Err("Redis Cluster / Sentinel 不支持 SSH 隧道，请直连节点".to_string());
        }
        redis_client::open(config, password.as_deref(), None).await?
    };
    let desired = match state
        .redis_databases
        .lock()
        .await
        .get(connection_id)
        .copied()
    {
        Some(database) => database,
        None => redis_client::database_index(config)?,
    };
    let database = redis_client::ensure_database(&mut connection, desired).await?;
    state
        .redis_clients
        .lock()
        .await
        .insert(connection_id.to_string(), connection.clone());
    state
        .redis_databases
        .lock()
        .await
        .insert(connection_id.to_string(), database);
    Ok(connection)
}

#[tauri::command]
pub async fn redis_ping(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
) -> Result<String, String> {
    let mut connection = redis_connection(&app, &state, &connection_id).await?;
    redis_client::ping(&mut connection).await
}

#[tauri::command]
pub async fn redis_databases(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
) -> Result<RedisDatabases, String> {
    let mut connection = redis_connection(&app, &state, &connection_id).await?;
    redis_client::list_databases(&mut connection).await
}

#[tauri::command]
pub async fn redis_select_database(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
    database: i64,
) -> Result<i64, String> {
    let mut connection = redis_connection(&app, &state, &connection_id).await?;
    let selected = redis_client::switch_database(&mut connection, database).await?;
    state
        .redis_databases
        .lock()
        .await
        .insert(connection_id, selected);
    Ok(selected)
}

#[tauri::command]
pub async fn redis_scan_keys(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
    pattern: Option<String>,
    limit: Option<u32>,
    cursor: Option<u64>,
) -> Result<RedisScanResult, String> {
    let mut connection = redis_connection(&app, &state, &connection_id).await?;
    redis_client::scan_keys(&mut connection, pattern.as_deref(), limit, cursor).await
}

#[tauri::command]
pub async fn redis_key_detail(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
    key: String,
) -> Result<RedisKeyDetail, String> {
    let mut connection = redis_connection(&app, &state, &connection_id).await?;
    redis_client::key_detail(&mut connection, &key).await
}

#[tauri::command]
pub async fn redis_delete_key(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
    key: String,
) -> Result<u64, String> {
    if connection_read_only(&app, &connection_id)? {
        return Err("当前连接为只读模式，已阻止写入".to_string());
    }
    let mut connection = redis_connection(&app, &state, &connection_id).await?;
    redis_client::delete_key(&mut connection, &key).await
}

#[tauri::command]
pub async fn redis_set_ttl(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
    key: String,
    ttl_seconds: Option<i64>,
) -> Result<i64, String> {
    if connection_read_only(&app, &connection_id)? {
        return Err("当前连接为只读模式，已阻止写入".to_string());
    }
    let mut connection = redis_connection(&app, &state, &connection_id).await?;
    redis_client::set_ttl(&mut connection, &key, ttl_seconds).await
}

#[tauri::command]
pub async fn redis_rename_key(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
    key: String,
    new_key: String,
    overwrite: bool,
) -> Result<(), String> {
    if connection_read_only(&app, &connection_id)? {
        return Err("当前连接为只读模式，已阻止写入".to_string());
    }
    let mut connection = redis_connection(&app, &state, &connection_id).await?;
    redis_client::rename_key(&mut connection, &key, &new_key, overwrite).await
}

#[tauri::command]
pub async fn redis_set_string(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
    key: String,
    value: String,
) -> Result<(), String> {
    if connection_read_only(&app, &connection_id)? {
        return Err("当前连接为只读模式，已阻止写入".to_string());
    }
    let mut connection = redis_connection(&app, &state, &connection_id).await?;
    redis_client::set_string(&mut connection, &key, &value).await
}

#[tauri::command]
pub async fn redis_hash_set(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
    key: String,
    field: String,
    value: String,
) -> Result<u64, String> {
    if connection_read_only(&app, &connection_id)? {
        return Err("当前连接为只读模式，已阻止写入".to_string());
    }
    let mut connection = redis_connection(&app, &state, &connection_id).await?;
    redis_client::hash_set(&mut connection, &key, &field, &value).await
}

#[tauri::command]
pub async fn redis_hash_delete_field(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
    key: String,
    field: String,
) -> Result<u64, String> {
    if connection_read_only(&app, &connection_id)? {
        return Err("当前连接为只读模式，已阻止写入".to_string());
    }
    let mut connection = redis_connection(&app, &state, &connection_id).await?;
    redis_client::hash_delete_field(&mut connection, &key, &field).await
}

#[tauri::command]
pub async fn redis_list_push(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
    key: String,
    value: String,
    left: bool,
) -> Result<u64, String> {
    if connection_read_only(&app, &connection_id)? {
        return Err("当前连接为只读模式，已阻止写入".to_string());
    }
    let mut connection = redis_connection(&app, &state, &connection_id).await?;
    redis_client::list_push(&mut connection, &key, &value, left).await
}

#[tauri::command]
pub async fn redis_list_set(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
    key: String,
    index: i64,
    value: String,
) -> Result<(), String> {
    if connection_read_only(&app, &connection_id)? {
        return Err("当前连接为只读模式，已阻止写入".to_string());
    }
    let mut connection = redis_connection(&app, &state, &connection_id).await?;
    redis_client::list_set(&mut connection, &key, index, &value).await
}

#[tauri::command]
pub async fn redis_list_remove(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
    key: String,
    value: String,
) -> Result<u64, String> {
    if connection_read_only(&app, &connection_id)? {
        return Err("当前连接为只读模式，已阻止写入".to_string());
    }
    let mut connection = redis_connection(&app, &state, &connection_id).await?;
    redis_client::list_remove(&mut connection, &key, &value).await
}

#[tauri::command]
pub async fn redis_set_add(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
    key: String,
    member: String,
) -> Result<u64, String> {
    if connection_read_only(&app, &connection_id)? {
        return Err("当前连接为只读模式，已阻止写入".to_string());
    }
    let mut connection = redis_connection(&app, &state, &connection_id).await?;
    redis_client::set_add(&mut connection, &key, &member).await
}

#[tauri::command]
pub async fn redis_set_remove(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
    key: String,
    member: String,
) -> Result<u64, String> {
    if connection_read_only(&app, &connection_id)? {
        return Err("当前连接为只读模式，已阻止写入".to_string());
    }
    let mut connection = redis_connection(&app, &state, &connection_id).await?;
    redis_client::set_remove(&mut connection, &key, &member).await
}

#[tauri::command]
pub async fn redis_zset_set(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
    key: String,
    member: String,
    score: f64,
) -> Result<u64, String> {
    if connection_read_only(&app, &connection_id)? {
        return Err("当前连接为只读模式，已阻止写入".to_string());
    }
    let mut connection = redis_connection(&app, &state, &connection_id).await?;
    redis_client::zset_set(&mut connection, &key, &member, score).await
}

#[tauri::command]
pub async fn redis_zset_remove(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
    key: String,
    member: String,
) -> Result<u64, String> {
    if connection_read_only(&app, &connection_id)? {
        return Err("当前连接为只读模式，已阻止写入".to_string());
    }
    let mut connection = redis_connection(&app, &state, &connection_id).await?;
    redis_client::zset_remove(&mut connection, &key, &member).await
}

#[tauri::command]
pub async fn redis_command(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
    command: String,
) -> Result<RedisCommandResult, String> {
    if connection_read_only(&app, &connection_id)? {
        ensure_read_only_redis(&command)?;
    }
    let mut connection = redis_connection(&app, &state, &connection_id).await?;
    redis_client::run_command(&mut connection, &command).await
}

#[tauri::command]
pub async fn redis_slowlog_get(
    app: AppHandle,
    state: State<'_, AppState>,
    connection_id: String,
    count: usize,
) -> Result<Vec<RedisSlowlogEntry>, String> {
    let mut connection = redis_connection(&app, &state, &connection_id).await?;
    redis_client::slowlog_get(&mut connection, count).await
}

#[cfg(test)]
mod tests {
    use super::ensure_read_only_redis;

    #[test]
    fn read_only_allows_slowlog_reads_but_not_reset() {
        assert!(ensure_read_only_redis("SLOWLOG GET 10").is_ok());
        assert!(ensure_read_only_redis("slowlog len").is_ok());
        assert!(ensure_read_only_redis("SLOWLOG HELP").is_ok());
        assert!(ensure_read_only_redis("SLOWLOG RESET").is_err());
    }
}
