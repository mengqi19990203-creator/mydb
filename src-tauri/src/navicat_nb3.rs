//! Navicat `.nb3` backup archives (import only).
//!
//! An `.nb3` file is a POSIX tar archive. `meta.json` lists every backed-up object;
//! each object has a gzipped `<uuid>.meta.json.gz` holding its DDL, and a table also
//! has gzipped `<uuid>.data.NNNNN.sql.gz` row chunks. A row chunk holds SQL value
//! tuples (`(1, 'a', NULL)`) separated by `\x1e\n`. Every member referenced by the
//! metadata carries the upper-case SHA-1 of its stored (compressed) bytes.
//!
//! This file is a partial port of DBX's `crates/dbx-core/src/data/navicat_nb3.rs`
//! (Apache-2.0); only the archive reader / SQL renderer is kept, and mydb feeds the
//! rendered statements through its own restore executor.

use std::collections::{HashMap, VecDeque};
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use flate2::read::MultiGzDecoder;
use serde::Deserialize;
use sha1::{Digest, Sha1};

const MANIFEST_NAME: &str = "meta.json";
const METADATA_MAX_BYTES: u64 = 256 * 1024 * 1024;
/// Upper bound for a single row tuple while it is still being decompressed. The
/// row stream only retains the unfinished tuple between reads, so without this
/// cap a crafted gzip member that never closes a tuple grows memory without limit.
const ROW_TUPLE_MAX_BYTES: usize = 64 * 1024 * 1024;
const RESTORE_INSERT_MAX_ROWS: usize = 1000;
const RESTORE_INSERT_MAX_BYTES: usize = 1024 * 1024;

/// Navicat archives only cover MySQL / PostgreSQL. The connection driver is
/// matched by its mydb driver name.
pub fn ensure_supported_driver(driver: &str) -> Result<(), String> {
    match driver {
        "mysql" | "postgres" => Ok(()),
        other => Err(format!(
            "Navicat .nb3 备份仅支持 MySQL / PostgreSQL 连接，当前连接是 {other}"
        )),
    }
}

pub fn is_nb3_path(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("nb3"))
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Nb3Manifest {
    database_type: String,
    #[serde(default)]
    catalog: String,
    #[serde(default)]
    schema: String,
    #[serde(default)]
    encryption: String,
    #[serde(default)]
    objects: Vec<Nb3ObjectEntry>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Nb3ObjectEntry {
    name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    rows: Option<String>,
    metadata: Nb3MemberRef,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Nb3MemberRef {
    filename: String,
    #[serde(default)]
    checksum: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Nb3ObjectMeta {
    name: String,
    #[serde(rename = "Type")]
    object_type: String,
    #[serde(rename = "DDL", default)]
    ddl: String,
    #[serde(rename = "SubDDL", default)]
    sub_ddl: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    fields: Option<Vec<String>>,
    #[serde(rename = "TriggerDDL", default)]
    trigger_ddl: Vec<String>,
    #[serde(rename = "IndexDDL", default)]
    index_ddl: Vec<String>,
    #[serde(default)]
    data: Vec<Nb3MemberRef>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Nb3Dialect {
    Mysql,
    Postgres,
}

impl Nb3Dialect {
    fn from_archive(value: &str) -> Result<Self, String> {
        match value.trim().to_ascii_uppercase().as_str() {
            "MYSQL" | "MARIADB" => Ok(Self::Mysql),
            "PGSQL" | "POSTGRESQL" => Ok(Self::Postgres),
            other => Err(format!("Unsupported Navicat backup database type: {other}")),
        }
    }

    fn driver_name(self) -> &'static str {
        match self {
            Self::Mysql => "mysql",
            Self::Postgres => "postgres",
        }
    }

    fn quote(self, name: &str) -> String {
        match self {
            Self::Mysql => format!("`{}`", name.replace('`', "``")),
            Self::Postgres => format!("\"{}\"", name.replace('"', "\"\"")),
        }
    }
}

/// Creation order of Navicat object types: dependencies first, views after tables.
fn creation_rank(object_type: &str) -> u8 {
    match object_type {
        "Extension" => 0,
        "Type" | "Domain" => 1,
        "Sequence" => 2,
        "Function" | "Procedure" => 3,
        "Table" => 4,
        "View" | "MaterializedView" => 5,
        _ => 6,
    }
}

fn is_routine_like(object_type: &str) -> bool {
    matches!(object_type, "Function" | "Procedure" | "Event" | "Trigger")
}

fn sha1_hex(bytes: &[u8]) -> String {
    Sha1::digest(bytes).iter().map(|byte| format!("{byte:02X}")).collect()
}

fn io_error(message: impl Into<String>) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidData, message.into())
}

// ---------------------------------------------------------------------------
// Value tuples
// ---------------------------------------------------------------------------

/// Finds top-level `( ... )` value tuples, skipping quoted text. MySQL strings always
/// treat a backslash as an escape; PostgreSQL strings only do inside `E'...'`.
struct TupleScanner {
    dialect: Nb3Dialect,
    depth: usize,
    quote: Option<u8>,
    backslash_escapes: bool,
    escaped: bool,
    start: usize,
}

enum TupleScan {
    /// A complete tuple spans `start..end` of the scanned buffer.
    Tuple { start: usize, end: usize },
    /// The buffer ends inside a tuple, or between tuples.
    Incomplete,
}

impl TupleScanner {
    fn new(dialect: Nb3Dialect) -> Self {
        Self { dialect, depth: 0, quote: None, backslash_escapes: false, escaped: false, start: 0 }
    }

    fn is_between_tuples(&self) -> bool {
        self.depth == 0 && self.quote.is_none()
    }

    /// Scans `buffer[*pos..]` for the next complete tuple, advancing `pos`. State is
    /// kept between calls, so the buffer may grow while a tuple is open.
    fn next(&mut self, buffer: &[u8], pos: &mut usize) -> Result<TupleScan, String> {
        while *pos < buffer.len() {
            let index = *pos;
            let byte = buffer[index];
            *pos += 1;
            if let Some(quote) = self.quote {
                if self.escaped {
                    self.escaped = false;
                } else if self.backslash_escapes && byte == b'\\' {
                    self.escaped = true;
                } else if byte == quote {
                    self.quote = None;
                }
                continue;
            }
            if self.depth == 0 {
                match byte {
                    b'(' => {
                        self.depth = 1;
                        self.start = index;
                    }
                    b',' | 0x1e => {}
                    _ if byte.is_ascii_whitespace() => {}
                    _ => return Err(format!("Unexpected character {:?} between value tuples", byte as char)),
                }
                continue;
            }
            match byte {
                b'\'' | b'"' => {
                    self.quote = Some(byte);
                    self.backslash_escapes = match self.dialect {
                        Nb3Dialect::Mysql => true,
                        Nb3Dialect::Postgres => byte == b'\'' && is_escape_string_prefix(buffer, index),
                    };
                }
                b'(' => self.depth += 1,
                b')' => {
                    self.depth -= 1;
                    if self.depth == 0 {
                        return Ok(TupleScan::Tuple { start: self.start, end: index + 1 });
                    }
                }
                _ => {}
            }
        }
        Ok(TupleScan::Incomplete)
    }
}

fn is_escape_string_prefix(buffer: &[u8], quote_index: usize) -> bool {
    if quote_index == 0 || !matches!(buffer[quote_index - 1], b'E' | b'e') {
        return false;
    }
    quote_index < 2 || !is_identifier_byte(buffer[quote_index - 2])
}

fn is_identifier_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'$' || byte >= 0x80
}

// ---------------------------------------------------------------------------
// Restore: archive -> SQL script
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
struct ArchiveMember {
    offset: u64,
    size: u64,
}

struct LoadedObject {
    meta: Nb3ObjectMeta,
}

struct DataChunk {
    name: String,
    member: ArchiveMember,
    checksum: String,
}

enum RestoreStep {
    Sql(String),
    Rows { insert_prefix: String, chunks: Vec<DataChunk> },
}

fn read_archive_member(file: &mut File, name: &str, member: ArchiveMember, checksum: &str) -> Result<Vec<u8>, String> {
    if member.size > METADATA_MAX_BYTES {
        return Err(format!("Navicat backup member {name} is too large"));
    }
    file.seek(SeekFrom::Start(member.offset)).map_err(|error| error.to_string())?;
    let mut bytes = vec![0; member.size as usize];
    file.read_exact(&mut bytes).map_err(|error| format!("Failed to read {name} from Navicat backup: {error}"))?;
    if !checksum.is_empty() && !sha1_hex(&bytes).eq_ignore_ascii_case(checksum) {
        return Err(format!("Navicat backup member {name} is corrupted (checksum mismatch)"));
    }
    Ok(bytes)
}

fn gunzip(name: &str, bytes: &[u8]) -> Result<Vec<u8>, String> {
    let mut decoded = Vec::new();
    MultiGzDecoder::new(bytes)
        .take(METADATA_MAX_BYTES + 1)
        .read_to_end(&mut decoded)
        .map_err(|error| format!("Failed to decompress {name} from Navicat backup: {error}"))?;
    if decoded.len() as u64 > METADATA_MAX_BYTES {
        return Err(format!("Navicat backup member {name} exceeds the {METADATA_MAX_BYTES}-byte metadata limit"));
    }
    Ok(decoded)
}

fn index_archive_members(path: &Path) -> Result<HashMap<String, ArchiveMember>, String> {
    let file = File::open(path).map_err(|error| error.to_string())?;
    let mut archive = tar::Archive::new(BufReader::new(file));
    let mut members = HashMap::new();
    let entries = archive.entries_with_seek().map_err(|error| format!("Not a Navicat backup archive: {error}"))?;
    for entry in entries {
        let entry = entry.map_err(|error| format!("Not a Navicat backup archive: {error}"))?;
        let name = entry.path().map_err(|error| error.to_string())?.to_string_lossy().into_owned();
        members.insert(name, ArchiveMember { offset: entry.raw_file_position(), size: entry.size() });
    }
    Ok(members)
}

/// A parsed `.nb3` archive. Opening it reads the (small) metadata; row data stays in
/// the archive until [`Nb3SqlReader`] streams it.
pub struct Nb3Archive {
    path: PathBuf,
    manifest: Nb3Manifest,
    dialect: Nb3Dialect,
    objects: Vec<LoadedObject>,
    members: HashMap<String, ArchiveMember>,
}

impl Nb3Archive {
    pub fn open(path: &Path) -> Result<Self, String> {
        let members = index_archive_members(path)?;
        let mut file = File::open(path).map_err(|error| error.to_string())?;
        let manifest_member =
            *members.get(MANIFEST_NAME).ok_or("Not a Navicat backup archive: meta.json is missing")?;
        let manifest_bytes = read_archive_member(&mut file, MANIFEST_NAME, manifest_member, "")?;
        let manifest: Nb3Manifest = serde_json::from_slice(&manifest_bytes)
            .map_err(|error| format!("Invalid Navicat backup metadata: {error}"))?;
        if !manifest.encryption.is_empty() && !manifest.encryption.eq_ignore_ascii_case("None") {
            return Err("Encrypted Navicat backups are not supported; create the backup without encryption".into());
        }
        let dialect = Nb3Dialect::from_archive(&manifest.database_type)?;
        let mut objects = Vec::with_capacity(manifest.objects.len());
        for entry in &manifest.objects {
            let name = &entry.metadata.filename;
            let member = *members.get(name).ok_or_else(|| format!("Navicat backup is missing {name}"))?;
            let compressed = read_archive_member(&mut file, name, member, &entry.metadata.checksum)?;
            let meta: Nb3ObjectMeta = serde_json::from_slice(&gunzip(name, &compressed)?)
                .map_err(|error| format!("Invalid Navicat object metadata in {name}: {error}"))?;
            for chunk in &meta.data {
                if !members.contains_key(&chunk.filename) {
                    return Err(format!("Navicat backup is missing {}", chunk.filename));
                }
            }
            objects.push(LoadedObject { meta });
        }
        Ok(Self { path: path.to_path_buf(), manifest, dialect, objects, members })
    }

    pub fn driver_name(&self) -> &'static str {
        self.dialect.driver_name()
    }

    /// The source database and schema; a MySQL archive names its database as the schema.
    pub fn source_database_and_schema(&self) -> (String, String) {
        match self.dialect {
            Nb3Dialect::Mysql => (self.manifest.schema.clone(), self.manifest.schema.clone()),
            Nb3Dialect::Postgres => (self.manifest.catalog.clone(), self.manifest.schema.clone()),
        }
    }

    /// Archived objects with their Navicat type and recorded row count.
    pub fn object_summaries(&self) -> Vec<(String, String, Option<u64>)> {
        self.objects
            .iter()
            .map(|object| {
                (
                    object.meta.name.clone(),
                    object.meta.object_type.clone(),
                    self.manifest_row_count(&object.meta.name),
                )
            })
            .collect()
    }

    fn manifest_row_count(&self, name: &str) -> Option<u64> {
        self.manifest
            .objects
            .iter()
            .find(|entry| entry.name == name)
            .and_then(|entry| entry.rows.as_deref())
            .and_then(|rows| rows.trim().parse().ok())
    }

    fn ordered_objects(&self) -> Vec<&LoadedObject> {
        let mut objects = self.objects.iter().collect::<Vec<_>>();
        objects.sort_by_key(|object| creation_rank(&object.meta.object_type));
        objects
    }

    fn statement(&self, object_type: &str, ddl: &str) -> Option<String> {
        let trimmed = ddl.trim();
        if trimmed.is_empty() {
            return None;
        }
        if self.dialect == Nb3Dialect::Mysql && is_routine_like(object_type) {
            return Some(format!("{}\n\n", mysql_delimited_statement(trimmed)));
        }
        if trimmed.ends_with(';') {
            Some(format!("{trimmed}\n\n"))
        } else {
            Some(format!("{trimmed};\n\n"))
        }
    }

    fn drop_statement(&self, object: &LoadedObject) -> Option<String> {
        if object.meta.ddl.trim().is_empty() {
            // Data-only objects are loaded into the existing table, never replaced.
            return None;
        }
        let name = self.dialect.quote(&object.meta.name);
        let cascade = if self.dialect == Nb3Dialect::Postgres { " CASCADE" } else { "" };
        let kind = match (self.dialect, object.meta.object_type.as_str()) {
            (_, "Table") => "TABLE",
            (_, "View") => "VIEW",
            (Nb3Dialect::Postgres, "MaterializedView") => "MATERIALIZED VIEW",
            (Nb3Dialect::Postgres, "Sequence") => "SEQUENCE",
            (Nb3Dialect::Mysql, "Function") => "FUNCTION",
            (Nb3Dialect::Mysql, "Procedure") => "PROCEDURE",
            (Nb3Dialect::Mysql, "Event") => "EVENT",
            _ => return None,
        };
        let cascade = if matches!(kind, "FUNCTION" | "PROCEDURE" | "EVENT") { "" } else { cascade };
        Some(format!("DROP {kind} IF EXISTS {name}{cascade};\n"))
    }

    fn insert_prefix(&self, object: &LoadedObject) -> String {
        let table = self.dialect.quote(&object.meta.name);
        let columns = object
            .meta
            .fields
            .as_deref()
            .filter(|fields| !fields.is_empty())
            .map(|fields| {
                format!(" ({})", fields.iter().map(|field| self.dialect.quote(field)).collect::<Vec<_>>().join(", "))
            })
            .unwrap_or_default();
        let overriding = if self.dialect == Nb3Dialect::Postgres
            && object.meta.ddl.to_ascii_uppercase().contains("GENERATED ALWAYS AS IDENTITY")
        {
            " OVERRIDING SYSTEM VALUE"
        } else {
            ""
        };
        format!("INSERT INTO {table}{columns}{overriding} VALUES\n")
    }

    fn restore_steps(&self) -> Result<VecDeque<RestoreStep>, String> {
        let objects = self.ordered_objects();
        let mut steps = VecDeque::new();
        let mut header = format!(
            "-- Navicat backup restored by mydb\n-- Source: {} {}\n\n",
            self.manifest.database_type,
            [self.manifest.catalog.as_str(), self.manifest.schema.as_str()]
                .into_iter()
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join(".")
        );
        match self.dialect {
            Nb3Dialect::Mysql => header.push_str("SET NAMES utf8mb4;\nSET FOREIGN_KEY_CHECKS = 0;\n\n"),
            Nb3Dialect::Postgres => {
                header.push_str("SET check_function_bodies = false;\n");
                // Navicat DDL is unqualified and DBX DDL may be schema-qualified, so the
                // archived schema must exist and lead the search path for both to resolve.
                // `CREATE SCHEMA IF NOT EXISTS` checks the CREATE privilege before existence,
                // so only create the schema when it is really missing.
                let schema = self.manifest.schema.trim();
                if !schema.is_empty() {
                    // E-string rather than a plain literal: the schema name
                    // comes from an imported archive and must not be able to
                    // escape the literal via `standard_conforming_strings`.
                    let literal = crate::db::postgres_string_literal(schema);
                    let quoted = self.dialect.quote(schema);
                    header.push_str(&format!(
                        "DO $nb3$ BEGIN IF NOT EXISTS (SELECT 1 FROM pg_namespace WHERE nspname = {literal}) THEN CREATE SCHEMA {quoted}; END IF; END $nb3$;\n"
                    ));
                    if schema == "public" {
                        header.push_str("SET search_path TO \"public\";\n");
                    } else {
                        header.push_str(&format!("SET search_path TO {quoted}, public;\n"));
                    }
                }
                header.push('\n');
            }
        }
        for object in objects.iter().rev() {
            if let Some(drop) = self.drop_statement(object) {
                header.push_str(&drop);
            }
        }
        header.push('\n');
        steps.push_back(RestoreStep::Sql(header));

        let (before_views, after_tables): (Vec<&LoadedObject>, Vec<&LoadedObject>) =
            objects.iter().partition(|object| creation_rank(&object.meta.object_type) <= creation_rank("Table"));
        let mut structure = String::new();
        for object in &before_views {
            if let Some(statement) = self.statement(&object.meta.object_type, &object.meta.ddl) {
                structure.push_str(&statement);
            }
        }
        steps.push_back(RestoreStep::Sql(structure));

        for object in &before_views {
            if object.meta.data.is_empty() {
                continue;
            }
            let chunks = object
                .meta
                .data
                .iter()
                .map(|chunk| DataChunk {
                    name: chunk.filename.clone(),
                    member: self.members[&chunk.filename],
                    checksum: chunk.checksum.clone(),
                })
                .collect();
            steps.push_back(RestoreStep::Rows { insert_prefix: self.insert_prefix(object), chunks });
        }

        // Every primary key and unique index must exist before any foreign key, which
        // may reference a table archived later.
        let mut post_data = String::new();
        let index_ddl = before_views.iter().flat_map(|object| &object.meta.index_ddl);
        let sub_ddl = before_views.iter().flat_map(|object| &object.meta.sub_ddl);
        for ddl in index_ddl.chain(sub_ddl) {
            if let Some(statement) = self.statement("", ddl) {
                post_data.push_str(&statement);
            }
        }
        for object in &after_tables {
            if let Some(statement) = self.statement(&object.meta.object_type, &object.meta.ddl) {
                post_data.push_str(&statement);
            }
            for ddl in object.meta.index_ddl.iter().chain(&object.meta.sub_ddl) {
                if let Some(statement) = self.statement("", ddl) {
                    post_data.push_str(&statement);
                }
            }
        }
        for object in &objects {
            for ddl in &object.meta.trigger_ddl {
                if let Some(statement) = self.statement("Trigger", ddl) {
                    post_data.push_str(&statement);
                }
            }
        }
        if self.dialect == Nb3Dialect::Mysql {
            post_data.push_str("SET FOREIGN_KEY_CHECKS = 1;\n");
        }
        steps.push_back(RestoreStep::Sql(post_data));
        Ok(steps)
    }
}

fn mysql_delimited_statement(statement: &str) -> String {
    if statement.get(..9).is_some_and(|prefix| prefix.eq_ignore_ascii_case("DELIMITER")) {
        return statement.to_string();
    }
    let body = statement.trim_end_matches(';').trim_end();
    let delimiter = ["//", "$$", ";;", "__DBX_DELIMITER__"]
        .into_iter()
        .find(|delimiter| !body.contains(delimiter))
        .unwrap_or("__DBX_DELIMITER__");
    format!("DELIMITER {delimiter}\n{body}{delimiter}\nDELIMITER ;")
}

/// Hashes the compressed bytes of a data chunk while it is decompressed.
struct ChunkSource {
    inner: std::io::Take<BufReader<File>>,
    hasher: Sha1,
    consumed: Arc<AtomicU64>,
    bytes_read: Option<Arc<AtomicU64>>,
}

impl Read for ChunkSource {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        let read = self.inner.read(buffer)?;
        self.hasher.update(&buffer[..read]);
        self.consumed.fetch_add(read as u64, Ordering::Relaxed);
        if let Some(bytes_read) = &self.bytes_read {
            bytes_read.fetch_add(read as u64, Ordering::Relaxed);
        }
        Ok(read)
    }
}

struct RowStream {
    insert_prefix: String,
    chunks: VecDeque<DataChunk>,
    current: Option<(String, String, MultiGzDecoder<ChunkSource>)>,
    buffer: Vec<u8>,
    pos: usize,
    scanner: TupleScanner,
    eof: bool,
}

/// Renders an `.nb3` archive as a restore script: drops the archived objects, creates
/// them, loads their rows, then adds indexes, constraints and triggers.
pub struct Nb3SqlReader {
    path: PathBuf,
    dialect: Nb3Dialect,
    steps: VecDeque<RestoreStep>,
    rows: Option<RowStream>,
    output: Vec<u8>,
    output_pos: usize,
    /// Shared import progress counter; it ends at the archive size once the
    /// script is fully read, although only row chunks are counted while reading.
    bytes_read: Option<Arc<AtomicU64>>,
    consumed: Arc<AtomicU64>,
    file_size: u64,
    max_pending_row_bytes: usize,
}

impl Nb3SqlReader {
    pub fn open(path: &Path, bytes_read: Option<Arc<AtomicU64>>) -> Result<Self, String> {
        let archive = Nb3Archive::open(path)?;
        let file_size = std::fs::metadata(path).map_err(|error| error.to_string())?.len();
        Ok(Self {
            path: archive.path.clone(),
            dialect: archive.dialect,
            steps: archive.restore_steps()?,
            rows: None,
            output: Vec::new(),
            output_pos: 0,
            bytes_read,
            consumed: Arc::new(AtomicU64::new(0)),
            file_size,
            max_pending_row_bytes: ROW_TUPLE_MAX_BYTES,
        })
    }

    fn open_chunk(&self, chunk: &DataChunk) -> std::io::Result<MultiGzDecoder<ChunkSource>> {
        let mut file = File::open(&self.path)?;
        file.seek(SeekFrom::Start(chunk.member.offset))?;
        Ok(MultiGzDecoder::new(ChunkSource {
            inner: BufReader::new(file).take(chunk.member.size),
            hasher: Sha1::new(),
            consumed: self.consumed.clone(),
            bytes_read: self.bytes_read.clone(),
        }))
    }

    /// Fills `output` with the next piece of the script; returns `false` at the end.
    fn refill(&mut self) -> std::io::Result<bool> {
        loop {
            if self.rows.is_some() {
                if let Some(statement) = self.next_insert()? {
                    self.output = statement.into_bytes();
                    self.output_pos = 0;
                    return Ok(true);
                }
                self.rows = None;
            }
            match self.steps.pop_front() {
                Some(RestoreStep::Sql(sql)) => {
                    if sql.is_empty() {
                        continue;
                    }
                    self.output = sql.into_bytes();
                    self.output_pos = 0;
                    return Ok(true);
                }
                Some(RestoreStep::Rows { insert_prefix, chunks }) => {
                    self.rows = Some(RowStream {
                        insert_prefix,
                        chunks: chunks.into(),
                        current: None,
                        buffer: Vec::new(),
                        pos: 0,
                        scanner: TupleScanner::new(self.dialect),
                        eof: true,
                    });
                }
                None => {
                    if let Some(bytes_read) = &self.bytes_read {
                        let counted = self.consumed.swap(self.file_size, Ordering::Relaxed);
                        bytes_read.fetch_add(self.file_size.saturating_sub(counted), Ordering::Relaxed);
                    }
                    return Ok(false);
                }
            }
        }
    }

    /// Builds the next multi-row INSERT for the current table, or `None` when its
    /// chunks are exhausted.
    fn next_insert(&mut self) -> std::io::Result<Option<String>> {
        let mut statement = String::new();
        let mut rows = 0;
        while rows < RESTORE_INSERT_MAX_ROWS && statement.len() < RESTORE_INSERT_MAX_BYTES {
            let Some(tuple) = self.next_tuple()? else {
                break;
            };
            if rows == 0 {
                statement.push_str(&self.rows.as_ref().expect("row stream is active").insert_prefix);
            } else {
                statement.push_str(",\n");
            }
            statement.push_str(&tuple);
            rows += 1;
        }
        if rows == 0 {
            return Ok(None);
        }
        statement.push_str(";\n");
        Ok(Some(statement))
    }

    fn next_tuple(&mut self) -> std::io::Result<Option<String>> {
        let max_pending_row_bytes = self.max_pending_row_bytes;
        loop {
            let opened_chunk = {
                let stream = self.rows.as_mut().expect("row stream is active");
                if stream.current.is_some() {
                    None
                } else {
                    match stream.chunks.pop_front() {
                        Some(chunk) => Some(chunk),
                        None => return Ok(None),
                    }
                }
            };
            if let Some(chunk) = opened_chunk {
                let decoder = self.open_chunk(&chunk)?;
                let stream = self.rows.as_mut().expect("row stream is active");
                stream.current = Some((chunk.name, chunk.checksum, decoder));
                stream.buffer.clear();
                stream.pos = 0;
                stream.scanner = TupleScanner::new(self.dialect);
                stream.eof = false;
            }

            let stream = self.rows.as_mut().expect("row stream is active");
            let scan = stream.scanner.next(&stream.buffer, &mut stream.pos).map_err(io_error)?;
            if let TupleScan::Tuple { start, end } = scan {
                let tuple = String::from_utf8(stream.buffer[start..end].to_vec())
                    .map_err(|_| io_error("Navicat backup data is not valid UTF-8"))?;
                return Ok(Some(tuple));
            }
            if stream.eof {
                let (name, checksum, decoder) = stream.current.take().expect("chunk is open");
                if !stream.scanner.is_between_tuples() {
                    return Err(io_error(format!("Navicat backup data chunk {name} ends inside a row")));
                }
                let mut source = decoder.into_inner();
                std::io::copy(&mut source, &mut std::io::sink())?;
                let digest = source.hasher.finalize().iter().map(|byte| format!("{byte:02X}")).collect::<String>();
                if !checksum.is_empty() && !digest.eq_ignore_ascii_case(&checksum) {
                    return Err(io_error(format!("Navicat backup data chunk {name} is corrupted (checksum mismatch)")));
                }
                continue;
            }
            // Keep the unfinished tuple (if any) and read more decompressed data.
            let keep_from = if stream.scanner.is_between_tuples() { stream.pos } else { stream.scanner.start };
            stream.buffer.drain(..keep_from);
            stream.pos -= keep_from;
            if !stream.scanner.is_between_tuples() {
                stream.scanner.start = 0;
            }
            let (name, _, decoder) = stream.current.as_mut().expect("chunk is open");
            let mut chunk = vec![0; 256 * 1024];
            let read = decoder
                .read(&mut chunk)
                .map_err(|error| io_error(format!("Navicat backup data chunk {name} is corrupted: {error}")))?;
            if read == 0 {
                stream.eof = true;
            } else {
                stream.buffer.extend_from_slice(&chunk[..read]);
                if stream.buffer.len() > max_pending_row_bytes {
                    return Err(io_error(format!(
                        "Navicat backup data chunk {name} contains a row larger than {max_pending_row_bytes} bytes"
                    )));
                }
            }
        }
    }

    /// Returns the next complete SQL statement (one archive chunk). The restore
    /// executor uses this to checkpoint after every statement without buffering
    /// the whole rendered script.
    pub fn next_statement(&mut self) -> Result<Option<String>, String> {
        match self.refill() {
            Ok(false) => Ok(None),
            Ok(true) => {
                self.output_pos = 0;
                Ok(Some(String::from_utf8(std::mem::take(&mut self.output))
                    .map_err(|_| "Navicat 备份中的 SQL 不是有效的 UTF-8".to_string())?))
            }
            Err(error) => Err(format!("读取 Navicat 备份失败：{error}")),
        }
    }
}

impl Read for Nb3SqlReader {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        if buffer.is_empty() {
            return Ok(0);
        }
        while self.output_pos >= self.output.len() {
            if !self.refill()? {
                return Ok(0);
            }
        }
        let available = &self.output[self.output_pos..];
        let count = available.len().min(buffer.len());
        buffer[..count].copy_from_slice(&available[..count]);
        self.output_pos += count;
        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::write::GzEncoder;
    use flate2::Compression;
    use serde_json::json;
    use std::io::Write;

    fn gzip(bytes: &[u8]) -> Vec<u8> {
        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(bytes).expect("gzip");
        encoder.finish().expect("finish gzip")
    }

    fn append_member<W: std::io::Write>(
        builder: &mut tar::Builder<W>,
        name: &str,
        data: &[u8],
    ) {
        let mut header = tar::Header::new_ustar();
        header.set_entry_type(tar::EntryType::Regular);
        header.set_size(data.len() as u64);
        header.set_mode(0o644);
        header.set_uid(0);
        header.set_gid(0);
        header.set_mtime(0);
        builder
            .append_data(&mut header, name, data)
            .expect("append member");
    }

    fn sha1_hex(bytes: &[u8]) -> String {
        Sha1::digest(bytes)
            .iter()
            .map(|byte| format!("{byte:02X}"))
            .collect()
    }

    fn navicat_json(value: &serde_json::Value) -> Vec<u8> {
        serde_json::to_string_pretty(value)
            .expect("json")
            .replace('\n', "\r\n")
            .into_bytes()
    }

    /// Builds a minimal Navicat archive with one table and one row chunk.
    fn build_archive(path: &Path) {
        let mut builder = tar::Builder::new(File::create(path).expect("create archive"));
        let rows = gzip(b"(1, 'a')\x1e\n(2, 'b')");
        let meta = json!({
            "MetaVersion": "30101",
            "Name": "users",
            "Type": "Table",
            "DDL": "CREATE TABLE `users` (`id` int NOT NULL, `name` text)",
            "SubDDL": [],
            "AutoIncrement": "",
            "Fields": ["id", "name"],
            "TriggerDDL": [],
            "IndexDDL": ["ALTER TABLE `users` ADD PRIMARY KEY (`id`)"],
            "Data": [{ "Filename": "obj.data.00000.sql.gz", "Checksum": sha1_hex(&rows) }],
        });
        let compressed_meta = gzip(&navicat_json(&meta));
        append_member(&mut builder, "obj.meta.json.gz", &compressed_meta);
        append_member(&mut builder, "obj.data.00000.sql.gz", &rows);

        let manifest = navicat_json(&json!({
            "MetaVersion": "30101",
            "DatabaseType": "MYSQL",
            "ServiceProvider": "",
            "Catalog": "app",
            "Schema": "app",
            "StartTime": "1765165827",
            "EndTime": "1765165829",
            "Encryption": "None",
            "Comment": "",
            "Objects": [{
                "UUID": "00000000-0000-0000-0000-000000000000",
                "Type": "Table",
                "Name": "users",
                "Rows": "2",
                "Metadata": {
                    "Filename": "obj.meta.json.gz",
                    "Checksum": sha1_hex(&compressed_meta),
                },
            }],
        }));
        append_member(&mut builder, MANIFEST_NAME, &manifest);
        builder.into_inner().expect("finish archive");
    }

    #[test]
    fn renders_reader_archive_as_chunks() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("backup.nb3");
        build_archive(&path);
        let archive = Nb3Archive::open(&path).expect("open archive");
        assert_eq!(archive.driver_name(), "mysql");
        assert_eq!(archive.source_database_and_schema(), ("app".into(), "app".into()));
        assert_eq!(archive.object_summaries(), vec![("users".into(), "Table".into(), Some(2))]);

        let mut reader = Nb3SqlReader::open(&path, None).expect("reader");
        let mut chunks = Vec::new();
        while let Some(statement) = reader.next_statement().expect("statement") {
            chunks.push(statement);
        }
        let script = chunks.join("");
        assert!(script.contains("DROP TABLE IF EXISTS `users`;"));
        assert!(script.contains("CREATE TABLE `users` (`id` int NOT NULL, `name` text);"));
        assert!(script.contains("INSERT INTO `users` (`id`, `name`) VALUES\n(1, 'a'),\n(2, 'b');"));
        assert!(script.contains("ADD PRIMARY KEY"));
        assert!(script.trim_end().ends_with("SET FOREIGN_KEY_CHECKS = 1;"));
    }
}
