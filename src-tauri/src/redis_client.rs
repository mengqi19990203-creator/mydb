// Slowlog entry parsing (RedisSlowlogEntry / parse_slowlog_* / slowlog_get)
// is derived from DBX (Apache-2.0), crates/dbx-driver-redis/src/lib.rs
// (get_slowlog). Adapted to mydb's redis crate types and connection cache.

use crate::models::ConnectionConfig;
use redis::aio::{ConnectionLike, MultiplexedConnection};
use redis::cluster::ClusterClient;
use redis::cluster_async::ClusterConnection;
use redis::sentinel::{Sentinel, SentinelNodeConnectionInfo};
use redis::{ConnectionAddr, ConnectionInfo, RedisConnectionInfo, TlsMode, Value};
use serde::Serialize;
use std::collections::HashMap;
use std::time::Instant;

const MAX_VALUE_BYTES: usize = 100_000;
const MAX_COLLECTION_ITEMS: usize = 500;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RedisKeyEntry {
    pub key: String,
    pub key_type: String,
    pub ttl: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RedisScanResult {
    pub keys: Vec<RedisKeyEntry>,
    pub scanned: usize,
    pub truncated: bool,
    /// Cursor for the next page; 0 means the scan is complete.
    pub cursor: u64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RedisHashEntry {
    pub field: String,
    pub value: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RedisListEntry {
    pub index: i64,
    pub value: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RedisZsetEntry {
    pub member: String,
    pub score: f64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RedisKeyDetail {
    pub key: String,
    pub key_type: String,
    pub ttl: i64,
    pub value: String,
    pub truncated: bool,
    pub hash: Vec<RedisHashEntry>,
    pub list_entries: Vec<RedisListEntry>,
    pub set_members: Vec<String>,
    pub zset_entries: Vec<RedisZsetEntry>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RedisKeyInfo {
    pub key: String,
    pub key_type: String,
    pub ttl: i64,
    pub encoding: Option<String>,
    pub memory_bytes: Option<u64>,
    pub length: Option<u64>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RedisCommandResult {
    pub output: String,
    pub elapsed_ms: u64,
    pub truncated: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RedisDatabaseInfo {
    pub index: i64,
    pub keys: Option<u64>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RedisDatabases {
    pub databases: Vec<RedisDatabaseInfo>,
    pub count: i64,
    pub cluster: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RedisSlowlogEntry {
    pub id: u64,
    pub timestamp: i64,
    pub duration_micros: u64,
    pub command: String,
    pub client_addr: Option<String>,
    pub client_name: Option<String>,
}

fn redis_error(context: &str, error: redis::RedisError) -> String {
    format!("{context}: {error}")
}

pub fn database_index(config: &ConnectionConfig) -> Result<i64, String> {
    let value = config.database.trim();
    if value.is_empty() {
        return Ok(0);
    }
    value
        .parse::<i64>()
        .map_err(|_| "Redis 数据库编号必须是整数".to_string())
        .and_then(|db| {
            if db < 0 {
                Err("Redis 数据库编号不能为负数".to_string())
            } else {
                Ok(db)
            }
        })
}

fn tls_enabled(config: &ConnectionConfig) -> Result<bool, String> {
    match config.ssl_mode.trim().to_ascii_lowercase().as_str() {
        "" | "disabled" => Ok(false),
        "required" | "preferred" => Ok(true),
        other => Err(format!("Redis 不支持的 SSL 模式: {other}")),
    }
}

/// Redis topology selected by `ConnectionConfig::redis_mode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RedisMode {
    Standalone,
    Cluster,
    Sentinel,
}

/// Validates and normalizes a `redis_mode` value for persistence.
pub fn normalize_mode(value: &str) -> Result<&'static str, String> {
    match value.trim().to_ascii_lowercase().as_str() {
        "" | "standalone" => Ok("standalone"),
        "cluster" => Ok("cluster"),
        "sentinel" => Ok("sentinel"),
        other => Err(format!("不支持的 Redis 连接方式: {other}")),
    }
}

pub fn connection_mode(config: &ConnectionConfig) -> Result<RedisMode, String> {
    Ok(match normalize_mode(&config.redis_mode)? {
        "cluster" => RedisMode::Cluster,
        "sentinel" => RedisMode::Sentinel,
        _ => RedisMode::Standalone,
    })
}

/// Parses `host:port` seed lists separated by whitespace, commas or
/// semicolons. Accepts `redis://` / `rediss://` prefixes, `user:pass@`
/// userinfo and trailing `/db`, plus bracketed IPv6 literals.
pub fn parse_nodes(raw: &str, default_port: u16) -> Result<Vec<(String, u16)>, String> {
    let mut nodes: Vec<(String, u16)> = Vec::new();
    for token in raw.split(|character: char| {
        character == ',' || character == ';' || character.is_whitespace()
    }) {
        let token = token.trim();
        if token.is_empty() {
            continue;
        }
        let token = token
            .strip_prefix("redis://")
            .or_else(|| token.strip_prefix("rediss://"))
            .unwrap_or(token);
        let token = token.split('/').next().unwrap_or(token);
        let token = token.rsplit_once('@').map_or(token, |(_, host)| host);
        let (host, port) = if let Some(rest) = token.strip_prefix('[') {
            let Some((host, tail)) = rest.split_once(']') else {
                return Err(format!(
                    "Redis 节点格式无效: {token}（IPv6 请写成 [地址]:端口）"
                ));
            };
            let port = match tail.strip_prefix(':') {
                Some(value) if !value.is_empty() => value
                    .parse::<u16>()
                    .map_err(|_| format!("Redis 节点端口无效: {token}"))?,
                _ => default_port,
            };
            (host.to_string(), port)
        } else if let Some((host, port)) = token.rsplit_once(':') {
            if host.contains(':') {
                return Err(format!(
                    "Redis 节点格式无效: {token}（IPv6 请写成 [地址]:端口）"
                ));
            }
            let port = if port.is_empty() {
                default_port
            } else {
                port.parse::<u16>()
                    .map_err(|_| format!("Redis 节点端口无效: {token}"))?
            };
            (host.to_string(), port)
        } else {
            (token.to_string(), default_port)
        };
        let host = host.trim().to_string();
        if host.is_empty() {
            return Err("Redis 节点主机不能为空".to_string());
        }
        if port == 0 {
            return Err(format!("Redis 节点端口无效: {token}"));
        }
        if !nodes.iter().any(|(item, item_port)| {
            *item == host && *item_port == port
        }) {
            nodes.push((host, port));
        }
    }
    if nodes.is_empty() {
        return Err("请至少填写一个 Redis 节点，格式为 host:port".to_string());
    }
    Ok(nodes)
}

/// Seed nodes for cluster / sentinel connections, falling back to the
/// legacy single host/port fields when the node list is empty.
pub fn config_nodes(config: &ConnectionConfig) -> Result<Vec<(String, u16)>, String> {
    if config.redis_nodes.trim().is_empty() {
        if config.host.trim().is_empty() {
            return Err("请至少填写一个 Redis 节点，格式为 host:port".to_string());
        }
        let port = if config.port == 0 { 6379 } else { config.port };
        return Ok(vec![(config.host.trim().to_string(), port)]);
    }
    parse_nodes(&config.redis_nodes, 6379)
}

fn tls_mode(enabled: bool) -> Option<TlsMode> {
    if enabled { Some(TlsMode::Secure) } else { None }
}

#[derive(Clone)]
pub(crate) struct RedisAuth {
    username: Option<String>,
    password: Option<String>,
    tls: bool,
}

impl RedisAuth {
    fn from_config(config: &ConnectionConfig, password: Option<&str>) -> Result<Self, String> {
        Ok(Self {
            username: Some(config.username.trim().to_string()).filter(|value| !value.is_empty()),
            password: password
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string),
            tls: tls_enabled(config)?,
        })
    }

    fn connection_info(&self, host: &str, port: u16) -> ConnectionInfo {
        let addr = if self.tls {
            ConnectionAddr::TcpTls {
                host: host.to_string(),
                port,
                insecure: false,
                tls_params: None,
            }
        } else {
            ConnectionAddr::Tcp(host.to_string(), port)
        };
        ConnectionInfo {
            addr,
            redis: RedisConnectionInfo {
                db: 0,
                username: self.username.clone(),
                password: self.password.clone(),
                ..Default::default()
            },
        }
    }
}

/// A cached Redis connection. Standalone and Sentinel connections use a
/// multiplexed single-node connection; Cluster connections route each command
/// by key slot.
#[derive(Clone)]
pub enum RedisConnection {
    Single(MultiplexedConnection),
    Cluster {
        connection: ClusterConnection,
        auth: RedisAuth,
    },
}

impl ConnectionLike for RedisConnection {
    fn req_packed_command<'a>(&'a mut self, cmd: &'a redis::Cmd) -> redis::RedisFuture<'a, Value> {
        match self {
            Self::Single(connection) => connection.req_packed_command(cmd),
            Self::Cluster { connection, .. } => connection.req_packed_command(cmd),
        }
    }

    fn req_packed_commands<'a>(
        &'a mut self,
        cmd: &'a redis::Pipeline,
        offset: usize,
        count: usize,
    ) -> redis::RedisFuture<'a, Vec<Value>> {
        match self {
            Self::Single(connection) => connection.req_packed_commands(cmd, offset, count),
            Self::Cluster { connection, .. } => {
                connection.req_packed_commands(cmd, offset, count)
            }
        }
    }

    fn get_db(&self) -> i64 {
        match self {
            Self::Single(connection) => connection.get_db(),
            Self::Cluster { .. } => 0,
        }
    }
}

async fn connect_single(
    auth: &RedisAuth,
    host: &str,
    port: u16,
) -> Result<MultiplexedConnection, String> {
    let client = redis::Client::open(auth.connection_info(host, port))
        .map_err(|error| redis_error("Redis 配置无效", error))?;
    let mut connection = client
        .get_multiplexed_async_connection()
        .await
        .map_err(|error| redis_error("Redis 连接失败", error))?;
    let pong: String = redis::cmd("PING")
        .query_async(&mut connection)
        .await
        .map_err(|error| redis_error("Redis 认证失败", error))?;
    if pong != "PONG" {
        return Err(format!("Redis 响应异常: {pong}"));
    }
    Ok(connection)
}

async fn connect_cluster(
    auth: &RedisAuth,
    nodes: &[(String, u16)],
) -> Result<ClusterConnection, String> {
    let initial_nodes: Vec<ConnectionInfo> = nodes
        .iter()
        .map(|(host, port)| auth.connection_info(host, *port))
        .collect();
    let mut builder = ClusterClient::builder(initial_nodes);
    if let Some(username) = &auth.username {
        builder = builder.username(username.clone());
    }
    if let Some(password) = &auth.password {
        builder = builder.password(password.clone());
    }
    if let Some(tls) = tls_mode(auth.tls) {
        builder = builder.tls(tls);
    }
    let client = builder
        .build()
        .map_err(|error| redis_error("Redis Cluster 配置无效", error))?;
    let mut connection = client
        .get_async_connection()
        .await
        .map_err(|error| redis_error("Redis Cluster 连接失败", error))?;
    let pong: String = redis::cmd("PING")
        .query_async(&mut connection)
        .await
        .map_err(|error| redis_error("Redis Cluster 认证失败", error))?;
    if pong != "PONG" {
        return Err(format!("Redis 响应异常: {pong}"));
    }
    Ok(connection)
}

async fn connect_sentinel(
    config: &ConnectionConfig,
    auth: &RedisAuth,
    nodes: &[(String, u16)],
) -> Result<MultiplexedConnection, String> {
    let master = config.redis_sentinel_master.trim();
    if master.is_empty() {
        return Err("Redis Sentinel 需要填写 Master 名称".to_string());
    }
    let sentinels: Vec<ConnectionInfo> = nodes
        .iter()
        .map(|(host, port)| auth.connection_info(host, *port))
        .collect();
    let mut sentinel = Sentinel::build(sentinels)
        .map_err(|error| redis_error("Redis Sentinel 配置无效", error))?;
    let node_info = SentinelNodeConnectionInfo {
        tls_mode: tls_mode(auth.tls),
        redis_connection_info: Some(RedisConnectionInfo {
            db: 0,
            username: auth.username.clone(),
            password: auth.password.clone(),
            ..Default::default()
        }),
    };
    let client = sentinel
        .async_master_for(master, Some(&node_info))
        .await
        .map_err(|error| redis_error("Redis Sentinel 查找 Master 失败", error))?;
    let mut connection = client
        .get_multiplexed_async_connection()
        .await
        .map_err(|error| redis_error("Redis 连接失败", error))?;
    let pong: String = redis::cmd("PING")
        .query_async(&mut connection)
        .await
        .map_err(|error| redis_error("Redis 认证失败", error))?;
    if pong != "PONG" {
        return Err(format!("Redis 响应异常: {pong}"));
    }
    Ok(connection)
}

/// Opens a connection according to the configured topology. `tunnel_target`
/// is only used for standalone connections (SSH tunnels expose one local
/// endpoint per connection).
pub async fn open(
    config: &ConnectionConfig,
    password: Option<&str>,
    tunnel_target: Option<(&str, u16)>,
) -> Result<RedisConnection, String> {
    let mode = connection_mode(config)?;
    let auth = RedisAuth::from_config(config, password)?;
    match mode {
        RedisMode::Standalone => {
            let (host, port) = tunnel_target.unwrap_or((config.host.as_str(), config.port));
            Ok(RedisConnection::Single(
                connect_single(&auth, host, port).await?,
            ))
        }
        RedisMode::Cluster => {
            if config.ssh_enabled {
                return Err("Redis Cluster 不支持 SSH 隧道，请直连集群节点".to_string());
            }
            let nodes = config_nodes(config)?;
            let connection = connect_cluster(&auth, &nodes).await?;
            Ok(RedisConnection::Cluster { connection, auth })
        }
        RedisMode::Sentinel => {
            if config.ssh_enabled {
                return Err("Redis Sentinel 不支持 SSH 隧道，请直连 Sentinel 节点".to_string());
            }
            let nodes = config_nodes(config)?;
            let connection = connect_sentinel(config, &auth, &nodes).await?;
            Ok(RedisConnection::Single(connection))
        }
    }
}

pub async fn test_connection(
    config: &ConnectionConfig,
    tunnel_target: Option<(&str, u16)>,
    password: Option<&str>,
) -> Result<(), String> {
    let mut connection = open(config, password, tunnel_target).await?;
    let database = database_index(config)?;
    ensure_database(&mut connection, database).await?;
    Ok(())
}

/// Returns raw `INFO` text for the server panel. The cluster client rewrites
/// `INFO` into a map (its response policy is per-node), which cannot be read
/// as a string, so read it from the first primary over a direct connection.
pub async fn server_info(connection: &mut RedisConnection) -> Result<String, String> {
    match connection {
        RedisConnection::Single(single) => redis::cmd("INFO")
            .query_async(single)
            .await
            .map_err(|error| redis_error("读取 Redis INFO 失败", error)),
        RedisConnection::Cluster { connection, auth } => {
            let masters = cluster_masters(connection).await?;
            let (host, port) = masters
                .first()
                .cloned()
                .ok_or_else(|| "Redis Cluster 未返回主节点地址".to_string())?;
            let mut node = connect_single(auth, &host, port).await?;
            redis::cmd("INFO")
                .query_async(&mut node)
                .await
                .map_err(|error| redis_error("读取 Redis INFO 失败", error))
        }
    }
}

pub async fn ping(connection: &mut impl ConnectionLike) -> Result<String, String> {
    redis::cmd("PING")
        .query_async(connection)
        .await
        .map_err(|error| redis_error("Redis PING 失败", error))
}

fn parse_keyspace(info: &str) -> HashMap<i64, u64> {
    let mut counts = HashMap::new();
    for line in info.lines() {
        let Some(rest) = line.strip_prefix("db") else {
            continue;
        };
        let Some((index, fields)) = rest.split_once(':') else {
            continue;
        };
        let Ok(index) = index.parse::<i64>() else {
            continue;
        };
        for field in fields.split(',') {
            if let Some(value) = field.strip_prefix("keys=") {
                if let Ok(count) = value.parse::<u64>() {
                    counts.insert(index, count);
                }
            }
        }
    }
    counts
}

fn parse_cluster_enabled(info: &str) -> bool {
    info.lines().any(|line| line.trim() == "cluster_enabled:1")
}

pub async fn cluster_enabled(connection: &mut impl ConnectionLike) -> bool {
    if let Ok(info) = redis::cmd("INFO")
        .arg("cluster")
        .query_async::<String>(connection)
        .await
    {
        return parse_cluster_enabled(&info);
    }
    if let Ok(info) = redis::cmd("CLUSTER")
        .arg("INFO")
        .query_async::<String>(connection)
        .await
    {
        return parse_cluster_enabled(&info);
    }
    false
}

pub async fn ensure_database(
    connection: &mut impl ConnectionLike,
    database: i64,
) -> Result<i64, String> {
    if database < 0 {
        return Err("Redis 数据库编号不能为负数".to_string());
    }
    if database == 0 {
        // New connections start on db0; nothing to apply.
        return Ok(0);
    }
    if cluster_enabled(connection).await {
        // Redis Cluster only has db0 and rejects SELECT.
        return Ok(0);
    }
    select_database(connection, database).await
}

/// Explicit user-requested database switch. Unlike `ensure_database`, this
/// always sends SELECT for standalone Redis, including switching back to db0.
pub async fn switch_database(
    connection: &mut impl ConnectionLike,
    database: i64,
) -> Result<i64, String> {
    if database < 0 {
        return Err("Redis 数据库编号不能为负数".to_string());
    }
    if cluster_enabled(connection).await {
        return Ok(0);
    }
    select_database(connection, database).await
}

pub async fn list_databases(
    connection: &mut RedisConnection,
) -> Result<RedisDatabases, String> {
    match connection {
        RedisConnection::Single(single) => list_databases_node(single).await,
        RedisConnection::Cluster { connection, .. } => {
            // Cluster has a single logical database. DBSIZE is aggregated
            // across all primaries by the cluster client, and INFO keyspace
            // only reports the randomly chosen node.
            let size: i64 = redis::cmd("DBSIZE")
                .query_async(connection)
                .await
                .map_err(|error| redis_error("读取 Redis Cluster 键数量失败", error))?;
            Ok(RedisDatabases {
                databases: vec![RedisDatabaseInfo {
                    index: 0,
                    keys: Some(size.max(0) as u64),
                }],
                count: 1,
                cluster: true,
            })
        }
    }
}

async fn list_databases_node(
    connection: &mut impl ConnectionLike,
) -> Result<RedisDatabases, String> {
    let cluster = cluster_enabled(connection).await;

    let keyspace = match redis::cmd("INFO")
        .arg("keyspace")
        .query_async::<String>(connection)
        .await
    {
        Ok(info) => parse_keyspace(&info),
        Err(_) => HashMap::new(),
    };

    if cluster {
        return Ok(RedisDatabases {
            databases: vec![RedisDatabaseInfo {
                index: 0,
                keys: keyspace.get(&0).copied(),
            }],
            count: 1,
            cluster: true,
        });
    }

    // CONFIG may be disabled on managed Redis; default to the Redis default.
    let count = match redis::cmd("CONFIG")
        .arg("GET")
        .arg("databases")
        .query_async::<Vec<String>>(connection)
        .await
    {
        Ok(values) => values
            .get(1)
            .and_then(|value| value.parse::<i64>().ok())
            .filter(|value| *value > 0)
            .unwrap_or(16),
        Err(_) => 16,
    }
    .clamp(1, 1024);

    let databases = (0..count)
        .map(|index| RedisDatabaseInfo {
            index,
            keys: keyspace.get(&index).copied(),
        })
        .collect();

    Ok(RedisDatabases {
        databases,
        count,
        cluster: false,
    })
}

pub async fn select_database(
    connection: &mut impl ConnectionLike,
    database: i64,
) -> Result<i64, String> {
    if database < 0 {
        return Err("Redis 数据库编号不能为负数".to_string());
    }
    let response: String = redis::cmd("SELECT")
        .arg(database)
        .query_async(connection)
        .await
        .map_err(|error| redis_error("切换 Redis 数据库失败", error))?;
    if !response.eq_ignore_ascii_case("OK") {
        return Err(format!("Redis SELECT 响应异常: {response}"));
    }
    Ok(database)
}

pub async fn scan_keys(
    connection: &mut RedisConnection,
    pattern: Option<&str>,
    limit: Option<u32>,
    start_cursor: Option<u64>,
) -> Result<RedisScanResult, String> {
    let pattern = pattern
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("*");
    let limit = limit.unwrap_or(500).clamp(1, 5000) as usize;

    match connection {
        RedisConnection::Single(single) => {
            scan_keys_node(single, pattern, limit, start_cursor).await
        }
        RedisConnection::Cluster { connection, auth } => {
            scan_keys_cluster(connection, auth, pattern, limit, start_cursor).await
        }
    }
}

async fn scan_keys_node(
    connection: &mut impl ConnectionLike,
    pattern: &str,
    limit: usize,
    start_cursor: Option<u64>,
) -> Result<RedisScanResult, String> {
    let mut cursor = start_cursor.unwrap_or(0);
    let mut raw_keys: Vec<Vec<u8>> = Vec::new();
    let mut scanned = 0usize;
    let mut truncated = false;

    loop {
        let (next, batch): (u64, Vec<Vec<u8>>) = redis::cmd("SCAN")
            .arg(cursor)
            .arg("MATCH")
            .arg(pattern)
            .arg("COUNT")
            .arg(200)
            .query_async(connection)
            .await
            .map_err(|error| redis_error("扫描 Redis 键失败", error))?;

        scanned += batch.len();
        raw_keys.extend(batch);
        cursor = next;

        if cursor == 0 {
            break;
        }
        if raw_keys.len() >= limit {
            truncated = true;
            break;
        }
    }

    // The last SCAN batch can cross the limit after the cursor has already
    // reached 0, so mirror the final truncation in `truncated`.
    let truncated = truncated || raw_keys.len() > limit;
    raw_keys.truncate(limit);
    let keys = key_entries_node(connection, &raw_keys).await?;

    Ok(RedisScanResult {
        keys,
        scanned,
        truncated,
        cursor,
    })
}

async fn key_entries_node(
    connection: &mut impl ConnectionLike,
    raw_keys: &[Vec<u8>],
) -> Result<Vec<RedisKeyEntry>, String> {
    if raw_keys.is_empty() {
        return Ok(Vec::new());
    }
    let mut type_pipe = redis::pipe();
    let mut ttl_pipe = redis::pipe();
    for key in raw_keys {
        type_pipe.cmd("TYPE").arg(key.as_slice());
        ttl_pipe.cmd("TTL").arg(key.as_slice());
    }

    let types: Vec<String> = type_pipe
        .query_async(connection)
        .await
        .map_err(|error| redis_error("读取 Redis 键类型失败", error))?;
    let ttls: Vec<i64> = ttl_pipe
        .query_async(connection)
        .await
        .map_err(|error| redis_error("读取 Redis TTL 失败", error))?;

    Ok(raw_keys
        .iter()
        .enumerate()
        .map(|(index, raw_key)| RedisKeyEntry {
            key: String::from_utf8_lossy(raw_key).to_string(),
            key_type: types
                .get(index)
                .cloned()
                .unwrap_or_else(|| "unknown".to_string()),
            ttl: ttls.get(index).copied().unwrap_or(-2),
        })
        .collect())
}

/// Extracts unique primary node addresses from `CLUSTER SLOTS`.
fn parse_cluster_slots(value: &Value) -> Vec<(String, u16)> {
    let mut masters: Vec<(String, u16)> = Vec::new();
    let Value::Array(ranges) = value else {
        return masters;
    };
    for range in ranges {
        let Value::Array(parts) = range else {
            continue;
        };
        let Some(Value::Array(master)) = parts.get(2) else {
            continue;
        };
        let host = match master.first() {
            Some(Value::BulkString(bytes)) => String::from_utf8_lossy(bytes).to_string(),
            Some(Value::SimpleString(text)) => text.clone(),
            _ => continue,
        };
        let port = match master.get(1) {
            Some(Value::Int(port)) if *port > 0 && *port <= u16::MAX as i64 => *port as u16,
            Some(Value::BulkString(bytes)) => {
                match String::from_utf8_lossy(bytes).parse::<u16>() {
                    Ok(port) => port,
                    Err(_) => continue,
                }
            }
            _ => continue,
        };
        let host = host.trim().to_string();
        // Empty host means the node did not announce an address; skip it and
        // let the remaining ranges provide scan targets.
        if host.is_empty() || port == 0 {
            continue;
        }
        if !masters
            .iter()
            .any(|(item, item_port)| *item == host && *item_port == port)
        {
            masters.push((host, port));
        }
    }
    masters
}

async fn cluster_masters(
    connection: &mut ClusterConnection,
) -> Result<Vec<(String, u16)>, String> {
    let slots: Value = redis::cmd("CLUSTER")
        .arg("SLOTS")
        .query_async(connection)
        .await
        .map_err(|error| redis_error("读取 Redis Cluster 拓扑失败", error))?;
    let masters = parse_cluster_slots(&slots);
    if masters.is_empty() {
        return Err(
            "Redis Cluster 未返回主节点地址（CLUSTER SLOTS 为空），请检查节点的 cluster-announce-ip"
                .to_string(),
        );
    }
    Ok(masters)
}

// Cluster SCAN must run on every primary: the cluster client routes bare SCAN
// to a random node, which would silently hide keys owned by other slots.
async fn scan_keys_cluster(
    connection: &mut ClusterConnection,
    auth: &RedisAuth,
    pattern: &str,
    limit: usize,
    _start_cursor: Option<u64>,
) -> Result<RedisScanResult, String> {
    let masters = cluster_masters(connection).await?;
    let master_count = masters.len();
    let mut raw_keys: Vec<Vec<u8>> = Vec::new();
    let mut scanned = 0usize;
    let mut truncated = false;

    'masters: for (index, (host, port)) in masters.iter().enumerate() {
        let mut node = connect_single(auth, host, *port).await?;
        let mut cursor = 0u64;
        loop {
            let (next, batch): (u64, Vec<Vec<u8>>) = redis::cmd("SCAN")
                .arg(cursor)
                .arg("MATCH")
                .arg(pattern)
                .arg("COUNT")
                .arg(200)
                .query_async(&mut node)
                .await
                .map_err(|error| redis_error("扫描 Redis 键失败", error))?;
            scanned += batch.len();
            raw_keys.extend(batch);
            cursor = next;
            if cursor == 0 {
                break;
            }
            if raw_keys.len() >= limit {
                truncated = true;
                break 'masters;
            }
        }
        if raw_keys.len() >= limit {
            // Stop after this node; keys on later primaries are not scanned.
            truncated = index + 1 < master_count;
            break;
        }
    }

    // A fully scanned last primary can still return more keys than the limit;
    // report that truncation instead of showing "all loaded".
    let truncated = truncated || raw_keys.len() > limit;
    raw_keys.truncate(limit);
    let mut keys = Vec::with_capacity(raw_keys.len());
    for raw_key in &raw_keys {
        let (key_type, ttl): (String, i64) = redis::pipe()
            .cmd("TYPE")
            .arg(raw_key.as_slice())
            .cmd("TTL")
            .arg(raw_key.as_slice())
            .query_async(connection)
            .await
            .map_err(|error| redis_error("读取 Redis 键类型失败", error))?;
        keys.push(RedisKeyEntry {
            key: String::from_utf8_lossy(raw_key).to_string(),
            key_type,
            ttl,
        });
    }

    Ok(RedisScanResult {
        keys,
        scanned,
        truncated,
        // A cluster scan always walks all primaries in one call; there is no
        // resumable cursor because per-node cursors cannot be combined.
        cursor: 0,
    })
}

fn join_items(items: Vec<String>, truncated: bool) -> (String, bool) {
    if items.is_empty() {
        return ("(空)".to_string(), truncated);
    }
    (items.join("\n"), truncated)
}

fn clamp_items(items: usize) -> bool {
    items > MAX_COLLECTION_ITEMS
}

pub async fn key_detail(
    connection: &mut impl ConnectionLike,
    key: &str,
) -> Result<RedisKeyDetail, String> {
    let key_bytes = key.as_bytes();
    let mut hash_entries: Vec<RedisHashEntry> = Vec::new();
    let mut list_entries: Vec<RedisListEntry> = Vec::new();
    let mut set_members: Vec<String> = Vec::new();
    let mut zset_entries: Vec<RedisZsetEntry> = Vec::new();
    let key_type: String = redis::cmd("TYPE")
        .arg(key_bytes)
        .query_async(connection)
        .await
        .map_err(|error| redis_error("读取 Redis 键类型失败", error))?;
    let ttl: i64 = redis::cmd("TTL")
        .arg(key_bytes)
        .query_async(connection)
        .await
        .map_err(|error| redis_error("读取 Redis TTL 失败", error))?;

    let (value, truncated) = match key_type.as_str() {
        "string" => {
            let length: i64 = redis::cmd("STRLEN")
                .arg(key_bytes)
                .query_async(connection)
                .await
                .map_err(|error| redis_error("读取 Redis 字符串长度失败", error))?;
            let truncated = length as usize > MAX_VALUE_BYTES;
            let bytes: Vec<u8> = if truncated {
                redis::cmd("GETRANGE")
                    .arg(key_bytes)
                    .arg(0)
                    .arg(MAX_VALUE_BYTES as i64 - 1)
                    .query_async(connection)
                    .await
                    .map_err(|error| redis_error("读取 Redis 字符串失败", error))?
            } else {
                redis::cmd("GET")
                    .arg(key_bytes)
                    .query_async(connection)
                    .await
                    .map_err(|error| redis_error("读取 Redis 字符串失败", error))?
            };
            (String::from_utf8_lossy(&bytes).to_string(), truncated)
        }
        "hash" => {
            let length: i64 = redis::cmd("HLEN")
                .arg(key_bytes)
                .query_async(connection)
                .await
                .map_err(|error| redis_error("读取 Redis Hash 长度失败", error))?;
            let fields: Vec<(Vec<u8>, Vec<u8>)> = redis::cmd("HGETALL")
                .arg(key_bytes)
                .query_async(connection)
                .await
                .map_err(|error| redis_error("读取 Redis Hash 失败", error))?;
            let truncated = clamp_items(fields.len());
            let items = fields
                .into_iter()
                .take(MAX_COLLECTION_ITEMS)
                .map(|(field, field_value)| {
                    let field = String::from_utf8_lossy(&field).to_string();
                    let field_value = String::from_utf8_lossy(&field_value).to_string();
                    hash_entries.push(RedisHashEntry {
                        field: field.clone(),
                        value: field_value.clone(),
                    });
                    format!("{field}: {field_value}")
                })
                .collect::<Vec<_>>();
            let (value, _) = join_items(items, truncated);
            (format!("共 {length} 个字段\n{value}"), truncated)
        }
        "list" => {
            let length: i64 = redis::cmd("LLEN")
                .arg(key_bytes)
                .query_async(connection)
                .await
                .map_err(|error| redis_error("读取 Redis List 长度失败", error))?;
            let values: Vec<Vec<u8>> = redis::cmd("LRANGE")
                .arg(key_bytes)
                .arg(0)
                .arg(MAX_COLLECTION_ITEMS as i64 - 1)
                .query_async(connection)
                .await
                .map_err(|error| redis_error("读取 Redis List 失败", error))?;
            let truncated = length as usize > values.len();
            let items = values
                .into_iter()
                .enumerate()
                .map(|(index, value)| {
                    let value = String::from_utf8_lossy(&value).to_string();
                    list_entries.push(RedisListEntry {
                        index: index as i64,
                        value: value.clone(),
                    });
                    format!("{index}) {value}")
                })
                .collect::<Vec<_>>();
            let (value, _) = join_items(items, truncated);
            (format!("共 {length} 个元素\n{value}"), truncated)
        }
        "set" => {
            let length: i64 = redis::cmd("SCARD")
                .arg(key_bytes)
                .query_async(connection)
                .await
                .map_err(|error| redis_error("读取 Redis Set 长度失败", error))?;
            let mut values: Vec<Vec<u8>> = redis::cmd("SMEMBERS")
                .arg(key_bytes)
                .query_async(connection)
                .await
                .map_err(|error| redis_error("读取 Redis Set 失败", error))?;
            values.sort();
            let truncated = values.len() > MAX_COLLECTION_ITEMS;
            let items = values
                .into_iter()
                .take(MAX_COLLECTION_ITEMS)
                .map(|value| {
                    let value = String::from_utf8_lossy(&value).to_string();
                    set_members.push(value.clone());
                    format!("• {value}")
                })
                .collect::<Vec<_>>();
            let (value, _) = join_items(items, truncated);
            (format!("共 {length} 个成员\n{value}"), truncated)
        }
        "zset" => {
            let length: i64 = redis::cmd("ZCARD")
                .arg(key_bytes)
                .query_async(connection)
                .await
                .map_err(|error| redis_error("读取 Redis ZSet 长度失败", error))?;
            let values: Vec<(Vec<u8>, f64)> = redis::cmd("ZRANGE")
                .arg(key_bytes)
                .arg(0)
                .arg(MAX_COLLECTION_ITEMS as i64 - 1)
                .arg("WITHSCORES")
                .query_async(connection)
                .await
                .map_err(|error| redis_error("读取 Redis ZSet 失败", error))?;
            let truncated = length as usize > values.len();
            let items = values
                .into_iter()
                .map(|(member, score)| {
                    let member = String::from_utf8_lossy(&member).to_string();
                    zset_entries.push(RedisZsetEntry {
                        member: member.clone(),
                        score,
                    });
                    format!("{score}\t{member}")
                })
                .collect::<Vec<_>>();
            let (value, _) = join_items(items, truncated);
            (format!("共 {length} 个成员\n{value}"), truncated)
        }
        "stream" => {
            let length: i64 = redis::cmd("XLEN")
                .arg(key_bytes)
                .query_async(connection)
                .await
                .map_err(|error| redis_error("读取 Redis Stream 长度失败", error))?;
            let value: redis::Value = redis::cmd("XRANGE")
                .arg(key_bytes)
                .arg("-")
                .arg("+")
                .arg("COUNT")
                .arg(200)
                .query_async(connection)
                .await
                .map_err(|error| redis_error("读取 Redis Stream 失败", error))?;
            let output = format_value(&value);
            (format!("共 {length} 条记录\n{output}"), length > 200)
        }
        "none" => ("(键不存在)".to_string(), false),
        other => (format!("暂不支持展示类型: {other}"), false),
    };

    Ok(RedisKeyDetail {
        key: key.to_string(),
        key_type,
        ttl,
        value,
        truncated,
        hash: hash_entries,
        list_entries,
        set_members,
        zset_entries,
    })
}

/// Read-only key metadata for the right dock object panel. Unlike
/// `key_detail`, it never reads the value bytes.
pub async fn key_info(
    connection: &mut impl ConnectionLike,
    key: &str,
) -> Result<RedisKeyInfo, String> {
    let key_bytes = key.as_bytes();
    let key_type: String = redis::cmd("TYPE")
        .arg(key_bytes)
        .query_async(connection)
        .await
        .map_err(|error| redis_error("读取 Redis 键类型失败", error))?;
    let ttl: i64 = redis::cmd("TTL")
        .arg(key_bytes)
        .query_async(connection)
        .await
        .map_err(|error| redis_error("读取 Redis TTL 失败", error))?;
    let encoding = redis::cmd("OBJECT")
        .arg("ENCODING")
        .arg(key_bytes)
        .query_async::<String>(connection)
        .await
        .ok();
    let memory_bytes = redis::cmd("MEMORY")
        .arg("USAGE")
        .arg(key_bytes)
        .query_async::<Option<u64>>(connection)
        .await
        .ok()
        .flatten();
    let length = match key_type.as_str() {
        "string" => redis::cmd("STRLEN")
            .arg(key_bytes)
            .query_async::<u64>(connection)
            .await
            .ok(),
        "hash" => redis::cmd("HLEN")
            .arg(key_bytes)
            .query_async::<u64>(connection)
            .await
            .ok(),
        "list" => redis::cmd("LLEN")
            .arg(key_bytes)
            .query_async::<u64>(connection)
            .await
            .ok(),
        "set" => redis::cmd("SCARD")
            .arg(key_bytes)
            .query_async::<u64>(connection)
            .await
            .ok(),
        "zset" => redis::cmd("ZCARD")
            .arg(key_bytes)
            .query_async::<u64>(connection)
            .await
            .ok(),
        "stream" => redis::cmd("XLEN")
            .arg(key_bytes)
            .query_async::<u64>(connection)
            .await
            .ok(),
        _ => None,
    };

    Ok(RedisKeyInfo {
        key: key.to_string(),
        key_type,
        ttl,
        encoding,
        memory_bytes,
        length,
    })
}

pub async fn delete_key(connection: &mut impl ConnectionLike, key: &str) -> Result<u64, String> {
    redis::cmd("DEL")
        .arg(key.as_bytes())
        .query_async(connection)
        .await
        .map_err(|error| redis_error("删除 Redis 键失败", error))
}

pub async fn set_ttl(
    connection: &mut impl ConnectionLike,
    key: &str,
    ttl_seconds: Option<i64>,
) -> Result<i64, String> {
    match ttl_seconds {
        None => redis::cmd("PERSIST")
            .arg(key.as_bytes())
            .query_async(connection)
            .await
            .map_err(|error| redis_error("设置 Redis 永久键失败", error)),
        Some(seconds) => {
            if seconds < 0 {
                return Err("TTL 必须是非负整数".to_string());
            }
            redis::cmd("EXPIRE")
                .arg(key.as_bytes())
                .arg(seconds)
                .query_async(connection)
                .await
                .map_err(|error| redis_error("设置 Redis TTL 失败", error))
        }
    }
}

pub async fn rename_key(
    connection: &mut impl ConnectionLike,
    key: &str,
    new_key: &str,
    overwrite: bool,
) -> Result<(), String> {
    let new_key = new_key.trim();
    if new_key.is_empty() {
        return Err("新键名不能为空".to_string());
    }
    if new_key == key {
        return Ok(());
    }
    let exists: i64 = redis::cmd("EXISTS")
        .arg(new_key.as_bytes())
        .query_async(connection)
        .await
        .map_err(|error| redis_error("检查目标键失败", error))?;
    if exists > 0 && !overwrite {
        return Err("目标键已存在".to_string());
    }
    let command = if overwrite { "RENAME" } else { "RENAMENX" };
    let renamed: i64 = redis::cmd(command)
        .arg(key.as_bytes())
        .arg(new_key.as_bytes())
        .query_async(connection)
        .await
        .map_err(|error| redis_error("重命名 Redis 键失败", error))?;
    if renamed == 0 {
        return Err("目标键已存在，未覆盖".to_string());
    }
    Ok(())
}

pub async fn set_string(
    connection: &mut impl ConnectionLike,
    key: &str,
    value: &str,
) -> Result<(), String> {
    let result: Result<(), _> = redis::cmd("SET")
        .arg(key.as_bytes())
        .arg(value.as_bytes())
        .arg("KEEPTTL")
        .query_async(connection)
        .await;
    if result.is_ok() {
        return Ok(());
    }
    // Redis < 6 has no KEEPTTL; preserve the TTL manually when possible.
    let ttl: i64 = redis::cmd("TTL")
        .arg(key.as_bytes())
        .query_async(connection)
        .await
        .unwrap_or(-1);
    redis::cmd("SET")
        .arg(key.as_bytes())
        .arg(value.as_bytes())
        .query_async::<()>(connection)
        .await
        .map_err(|error| redis_error("保存 Redis 字符串失败", error))?;
    if ttl > 0 {
        let _: Result<i64, _> = redis::cmd("EXPIRE")
            .arg(key.as_bytes())
            .arg(ttl)
            .query_async(connection)
            .await;
    }
    Ok(())
}

pub async fn hash_set(
    connection: &mut impl ConnectionLike,
    key: &str,
    field: &str,
    value: &str,
) -> Result<u64, String> {
    if field.is_empty() {
        return Err("Hash 字段名不能为空".to_string());
    }
    redis::cmd("HSET")
        .arg(key.as_bytes())
        .arg(field.as_bytes())
        .arg(value.as_bytes())
        .query_async(connection)
        .await
        .map_err(|error| redis_error("写入 Redis Hash 字段失败", error))
}

pub async fn hash_delete_field(
    connection: &mut impl ConnectionLike,
    key: &str,
    field: &str,
) -> Result<u64, String> {
    if field.is_empty() {
        return Err("Hash 字段名不能为空".to_string());
    }
    redis::cmd("HDEL")
        .arg(key.as_bytes())
        .arg(field.as_bytes())
        .query_async(connection)
        .await
        .map_err(|error| redis_error("删除 Redis Hash 字段失败", error))
}

pub async fn list_push(
    connection: &mut impl ConnectionLike,
    key: &str,
    value: &str,
    left: bool,
) -> Result<u64, String> {
    redis::cmd(if left { "LPUSH" } else { "RPUSH" })
        .arg(key.as_bytes())
        .arg(value.as_bytes())
        .query_async(connection)
        .await
        .map_err(|error| redis_error("写入 Redis List 失败", error))
}

pub async fn list_set(
    connection: &mut impl ConnectionLike,
    key: &str,
    index: i64,
    value: &str,
) -> Result<(), String> {
    redis::cmd("LSET")
        .arg(key.as_bytes())
        .arg(index)
        .arg(value.as_bytes())
        .query_async::<()>(connection)
        .await
        .map_err(|error| redis_error("修改 Redis List 元素失败", error))
}

pub async fn list_remove(
    connection: &mut impl ConnectionLike,
    key: &str,
    value: &str,
) -> Result<u64, String> {
    redis::cmd("LREM")
        .arg(key.as_bytes())
        .arg(1)
        .arg(value.as_bytes())
        .query_async(connection)
        .await
        .map_err(|error| redis_error("删除 Redis List 元素失败", error))
}

pub async fn set_add(
    connection: &mut impl ConnectionLike,
    key: &str,
    member: &str,
) -> Result<u64, String> {
    redis::cmd("SADD")
        .arg(key.as_bytes())
        .arg(member.as_bytes())
        .query_async(connection)
        .await
        .map_err(|error| redis_error("写入 Redis Set 失败", error))
}

pub async fn set_remove(
    connection: &mut impl ConnectionLike,
    key: &str,
    member: &str,
) -> Result<u64, String> {
    redis::cmd("SREM")
        .arg(key.as_bytes())
        .arg(member.as_bytes())
        .query_async(connection)
        .await
        .map_err(|error| redis_error("删除 Redis Set 成员失败", error))
}

pub async fn zset_set(
    connection: &mut impl ConnectionLike,
    key: &str,
    member: &str,
    score: f64,
) -> Result<u64, String> {
    if !score.is_finite() {
        return Err("ZSet score 必须是有限数字".to_string());
    }
    redis::cmd("ZADD")
        .arg(key.as_bytes())
        .arg(score)
        .arg(member.as_bytes())
        .query_async(connection)
        .await
        .map_err(|error| redis_error("写入 Redis ZSet 失败", error))
}

pub async fn zset_remove(
    connection: &mut impl ConnectionLike,
    key: &str,
    member: &str,
) -> Result<u64, String> {
    redis::cmd("ZREM")
        .arg(key.as_bytes())
        .arg(member.as_bytes())
        .query_async(connection)
        .await
        .map_err(|error| redis_error("删除 Redis ZSet 成员失败", error))
}

pub fn parse_command(input: &str) -> Result<Vec<String>, String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    let mut in_argument = false;
    let mut chars = input.chars();

    while let Some(character) = chars.next() {
        match quote {
            Some(active_quote) => {
                if character == active_quote {
                    quote = None;
                } else if character == '\\' && active_quote == '"' {
                    if let Some(next) = chars.next() {
                        current.push(next);
                    }
                } else {
                    current.push(character);
                }
            }
            None => {
                if character.is_whitespace() {
                    if in_argument {
                        args.push(std::mem::take(&mut current));
                        in_argument = false;
                    }
                } else if character == '"' || character == '\'' {
                    quote = Some(character);
                    in_argument = true;
                } else if character == '\\' {
                    if let Some(next) = chars.next() {
                        current.push(next);
                    }
                    in_argument = true;
                } else {
                    current.push(character);
                    in_argument = true;
                }
            }
        }
    }

    if quote.is_some() {
        return Err("命令中的引号未闭合".to_string());
    }
    if in_argument {
        args.push(current);
    }
    if args.is_empty() {
        return Err("请输入 Redis 命令".to_string());
    }

    Ok(args)
}

fn truncate_value(text: String) -> (String, bool) {
    if text.chars().count() > MAX_VALUE_BYTES {
        (text.chars().take(MAX_VALUE_BYTES).collect::<String>(), true)
    } else {
        (text, false)
    }
}

fn format_value(value: &redis::Value) -> String {
    match value {
        redis::Value::Nil => "(nil)".to_string(),
        redis::Value::Int(value) => value.to_string(),
        redis::Value::BulkString(bytes) => String::from_utf8_lossy(bytes).to_string(),
        redis::Value::SimpleString(value) => value.clone(),
        redis::Value::Okay => "OK".to_string(),
        redis::Value::Double(value) => value.to_string(),
        redis::Value::Boolean(value) => value.to_string(),
        redis::Value::BigNumber(value) => value.to_string(),
        redis::Value::VerbatimString { text, .. } => text.clone(),
        redis::Value::ServerError(error) => format!("(error) {error:?}"),
        redis::Value::Array(values) => values
            .iter()
            .take(MAX_COLLECTION_ITEMS)
            .enumerate()
            .map(|(index, item)| format!("{}) {}", index + 1, format_value(item)))
            .collect::<Vec<_>>()
            .join("\n"),
        redis::Value::Set(values) => values
            .iter()
            .take(MAX_COLLECTION_ITEMS)
            .map(|item| format!("• {}", format_value(item)))
            .collect::<Vec<_>>()
            .join("\n"),
        redis::Value::Map(pairs) => pairs
            .iter()
            .take(MAX_COLLECTION_ITEMS)
            .map(|(key, value)| format!("{} => {}", format_value(key), format_value(value)))
            .collect::<Vec<_>>()
            .join("\n"),
        redis::Value::Attribute { data, .. } => format_value(data),
        redis::Value::Push { data, .. } => values_to_text(data),
    }
}

fn values_to_text(values: &[redis::Value]) -> String {
    values
        .iter()
        .take(MAX_COLLECTION_ITEMS)
        .enumerate()
        .map(|(index, item)| format!("{}) {}", index + 1, format_value(item)))
        .collect::<Vec<_>>()
        .join("\n")
}

pub async fn run_command(
    connection: &mut impl ConnectionLike,
    input: &str,
) -> Result<RedisCommandResult, String> {
    let args = parse_command(input)?;
    let mut command = redis::cmd(&args[0]);
    for argument in &args[1..] {
        command.arg(argument);
    }

    let started = Instant::now();
    let value: redis::Value = command
        .query_async(connection)
        .await
        .map_err(|error| redis_error("Redis 命令失败", error))?;
    let output = format_value(&value);
    let (output, truncated) = truncate_value(output);

    Ok(RedisCommandResult {
        output,
        elapsed_ms: started.elapsed().as_millis() as u64,
        truncated,
    })
}

pub async fn slowlog_get(
    connection: &mut impl ConnectionLike,
    count: usize,
) -> Result<Vec<RedisSlowlogEntry>, String> {
    let count = count.clamp(1, 10_000);
    let value: redis::Value = redis::cmd("SLOWLOG")
        .arg("GET")
        .arg(count as u64)
        .query_async(connection)
        .await
        .map_err(|error| redis_error("Redis 慢日志获取失败", error))?;
    Ok(parse_slowlog_entries(&value))
}

fn slowlog_integer(value: &redis::Value) -> Option<i64> {
    match value {
        redis::Value::Int(number) => Some(*number),
        redis::Value::BulkString(bytes) => {
            std::str::from_utf8(bytes).ok()?.trim().parse().ok()
        }
        redis::Value::SimpleString(text) => text.trim().parse().ok(),
        _ => None,
    }
}

fn slowlog_text(value: &redis::Value) -> Option<String> {
    match value {
        redis::Value::BulkString(bytes) => Some(String::from_utf8_lossy(bytes).into_owned()),
        redis::Value::SimpleString(text) => Some(text.clone()),
        redis::Value::Int(number) => Some(number.to_string()),
        redis::Value::Double(number) => Some(number.to_string()),
        redis::Value::Boolean(flag) => Some(if *flag { "1" } else { "0" }.to_string()),
        _ => None,
    }
}

fn slowlog_client_field(value: Option<&redis::Value>) -> Option<String> {
    match value {
        None | Some(redis::Value::Nil) => None,
        Some(value) => slowlog_text(value).filter(|text| !text.is_empty()),
    }
}

fn parse_slowlog_entry(value: &redis::Value) -> Option<RedisSlowlogEntry> {
    let redis::Value::Array(fields) = value else {
        return None;
    };
    if fields.len() < 4 {
        return None;
    }
    let id = u64::try_from(slowlog_integer(&fields[0])?).ok()?;
    let timestamp = slowlog_integer(&fields[1])?;
    let duration_micros = u64::try_from(slowlog_integer(&fields[2])?).ok()?;
    let redis::Value::Array(arguments) = &fields[3] else {
        return None;
    };
    let command = arguments
        .iter()
        .map(|argument| slowlog_text(argument).unwrap_or_default())
        .collect::<Vec<_>>()
        .join(" ");
    Some(RedisSlowlogEntry {
        id,
        timestamp,
        duration_micros,
        command,
        client_addr: slowlog_client_field(fields.get(4)),
        client_name: slowlog_client_field(fields.get(5)),
    })
}

fn parse_slowlog_entries(value: &redis::Value) -> Vec<RedisSlowlogEntry> {
    match value {
        redis::Value::Array(entries) => entries
            .iter()
            .filter_map(parse_slowlog_entry)
            .collect(),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        format_value, normalize_mode, parse_cluster_enabled, parse_cluster_slots, parse_command,
        parse_keyspace, parse_nodes, parse_slowlog_entries, tls_enabled, RedisSlowlogEntry,
    };

    #[test]
    fn tls_mode_rejects_unknown_values() {
        let mut config = crate::models::ConnectionConfig::default();
        config.ssl_mode = "disabled".to_string();
        assert!(!tls_enabled(&config).expect("disabled"));
        config.ssl_mode = "Required".to_string();
        assert!(tls_enabled(&config).expect("required"));
        for value in ["require", "verify-full", "true"] {
            config.ssl_mode = value.to_string();
            assert!(tls_enabled(&config).is_err(), "{value} must be rejected");
        }
    }

    #[test]
    fn parses_quoted_command_arguments() {
        let args = parse_command(r#"SET user:1 "张 三" 'hello world'"#).unwrap();
        assert_eq!(args, vec!["SET", "user:1", "张 三", "hello world"]);
    }

    #[test]
    fn rejects_unclosed_quotes() {
        assert!(parse_command(r#"SET key "value"#).is_err());
        assert!(parse_command("   ").is_err());
    }

    #[test]
    fn parses_keyspace_counts() {
        let counts =
            parse_keyspace("db0:keys=12,expires=2,avg_ttl=0\r\ndb3:keys=1,expires=0,avg_ttl=0\r\n");
        assert_eq!(counts.get(&0), Some(&12));
        assert_eq!(counts.get(&3), Some(&1));
        assert_eq!(counts.get(&9), None);
    }

    #[test]
    fn detects_cluster_mode() {
        assert!(parse_cluster_enabled(
            "# Cluster\r\ncluster_enabled:1\r\ncluster_state:ok\r\n"
        ));
        assert!(!parse_cluster_enabled("cluster_enabled:0\r\n"));
        assert!(!parse_cluster_enabled("# Keyspace\r\ndb0:keys=1\r\n"));
    }

    #[test]
    fn formats_scalar_and_array_values() {
        assert_eq!(format_value(&redis::Value::Okay), "OK");
        assert_eq!(format_value(&redis::Value::Nil), "(nil)");
        assert_eq!(format_value(&redis::Value::Int(42)), "42");
        let array = redis::Value::Array(vec![
            redis::Value::BulkString(b"one".to_vec()),
            redis::Value::BulkString(b"two".to_vec()),
        ]);
        assert_eq!(format_value(&array), "1) one\n2) two");
    }

    fn slowlog_entry(
        id: redis::Value,
        timestamp: redis::Value,
        duration: redis::Value,
        command: redis::Value,
        client_addr: Option<redis::Value>,
        client_name: Option<redis::Value>,
    ) -> redis::Value {
        let mut fields = vec![id, timestamp, duration, command];
        if let Some(value) = client_addr {
            fields.push(value);
        }
        if let Some(value) = client_name {
            fields.push(value);
        }
        redis::Value::Array(fields)
    }

    #[test]
    fn parses_slowlog_entries() {
        let entries = parse_slowlog_entries(&redis::Value::Array(vec![
            slowlog_entry(
                redis::Value::Int(7),
                redis::Value::Int(1_765_000_000),
                redis::Value::Int(1_234),
                redis::Value::Array(vec![
                    redis::Value::BulkString(b"SET".to_vec()),
                    redis::Value::BulkString("用户:1".as_bytes().to_vec()),
                    redis::Value::BulkString(b"value".to_vec()),
                ]),
                Some(redis::Value::BulkString(b"127.0.0.1:5000".to_vec())),
                Some(redis::Value::BulkString(b"worker".to_vec())),
            ),
            slowlog_entry(
                redis::Value::BulkString(b"3".to_vec()),
                redis::Value::BulkString(b"1765000001".to_vec()),
                redis::Value::BulkString(b"250".to_vec()),
                redis::Value::Array(vec![
                    redis::Value::BulkString(b"GET".to_vec()),
                    redis::Value::BulkString(b"key".to_vec()),
                ]),
                None,
                None,
            ),
        ]));
        assert_eq!(entries.len(), 2);
        assert_eq!(
            entries[0],
            RedisSlowlogEntry {
                id: 7,
                timestamp: 1_765_000_000,
                duration_micros: 1_234,
                command: "SET 用户:1 value".to_string(),
                client_addr: Some("127.0.0.1:5000".to_string()),
                client_name: Some("worker".to_string()),
            }
        );
        assert_eq!(entries[1].id, 3);
        assert_eq!(entries[1].duration_micros, 250);
        assert_eq!(entries[1].command, "GET key");
        assert_eq!(entries[1].client_addr, None);
        assert_eq!(entries[1].client_name, None);
    }

    #[test]
    fn parses_slowlog_nil_client_fields_and_skips_malformed_entries() {
        let entries = parse_slowlog_entries(&redis::Value::Array(vec![
            slowlog_entry(
                redis::Value::Int(1),
                redis::Value::Int(10),
                redis::Value::Int(5),
                redis::Value::Array(vec![redis::Value::BulkString(b"PING".to_vec())]),
                Some(redis::Value::Nil),
                Some(redis::Value::Nil),
            ),
            slowlog_entry(
                redis::Value::Int(2),
                redis::Value::Int(11),
                redis::Value::Int(6),
                redis::Value::Array(vec![redis::Value::BulkString(b"PING".to_vec())]),
                None,
                None,
            ),
            redis::Value::Array(vec![redis::Value::Int(3), redis::Value::Int(12)]),
            redis::Value::Int(9),
        ]));
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].client_addr, None);
        assert_eq!(entries[0].client_name, None);
        assert_eq!(entries[1].client_addr, None);
        assert_eq!(entries[1].client_name, None);
    }

    #[test]
    fn parses_slowlog_empty_and_non_array_values() {
        assert!(parse_slowlog_entries(&redis::Value::Array(vec![])).is_empty());
        assert!(parse_slowlog_entries(&redis::Value::Nil).is_empty());
        assert!(parse_slowlog_entries(&redis::Value::BulkString(b"oops".to_vec())).is_empty());
    }

    #[test]
    fn normalizes_redis_topology_names() {
        assert_eq!(normalize_mode("").unwrap(), "standalone");
        assert_eq!(normalize_mode(" Standalone ").unwrap(), "standalone");
        assert_eq!(normalize_mode("Cluster").unwrap(), "cluster");
        assert_eq!(normalize_mode("SENTINEL").unwrap(), "sentinel");
        assert!(normalize_mode("replica").is_err());
    }

    #[test]
    fn parses_cluster_and_sentinel_node_lists() {
        let nodes = parse_nodes(
            "10.0.0.1:6379, 10.0.0.2\nredis://10.0.0.3:6380/0\n10.0.0.1:6379",
            6379,
        )
        .unwrap();
        assert_eq!(
            nodes,
            vec![
                ("10.0.0.1".to_string(), 6379),
                ("10.0.0.2".to_string(), 6379),
                ("10.0.0.3".to_string(), 6380),
            ]
        );
    }

    #[test]
    fn parses_node_userinfo_and_ipv6() {
        assert_eq!(
            parse_nodes("rediss://user:pass@cache.local:7000", 6379).unwrap(),
            vec![("cache.local".to_string(), 7000)]
        );
        assert_eq!(
            parse_nodes("[::1]:6380", 6379).unwrap(),
            vec![("::1".to_string(), 6380)]
        );
        assert_eq!(
            parse_nodes("cache.local", 6379).unwrap(),
            vec![("cache.local".to_string(), 6379)]
        );
    }

    #[test]
    fn rejects_malformed_node_lists() {
        assert!(parse_nodes("", 6379).is_err());
        assert!(parse_nodes("host:0", 6379).is_err());
        assert!(parse_nodes("host:99999", 6379).is_err());
        assert!(parse_nodes("::1:6379", 6379).is_err());
        assert!(parse_nodes("[::1:6379", 6379).is_err());
    }

    #[test]
    fn extracts_unique_masters_from_cluster_slots() {
        let master = |host: redis::Value, port: redis::Value| {
            redis::Value::Array(vec![
                redis::Value::Int(0),
                redis::Value::Int(5460),
                redis::Value::Array(vec![host, port]),
            ])
        };
        let slots = redis::Value::Array(vec![
            master(
                redis::Value::BulkString(b"10.0.0.1".to_vec()),
                redis::Value::Int(6379),
            ),
            master(redis::Value::SimpleString("10.0.0.2".to_string()), redis::Value::BulkString(b"6380".to_vec())),
            master(
                redis::Value::BulkString(b"10.0.0.1".to_vec()),
                redis::Value::Int(6379),
            ),
            master(redis::Value::BulkString(b"".to_vec()), redis::Value::Int(6379)),
            redis::Value::Int(1),
        ]);
        assert_eq!(
            parse_cluster_slots(&slots),
            vec![
                ("10.0.0.1".to_string(), 6379),
                ("10.0.0.2".to_string(), 6380),
            ]
        );
        assert!(parse_cluster_slots(&redis::Value::Nil).is_empty());
    }
}
