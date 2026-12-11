use serde::Serialize;
use std::fs;
use std::io::Read;
use std::path::Path;
use std::time::UNIX_EPOCH;

const MAX_SQL_FILE_BYTES: u64 = 5 * 1024 * 1024;
const MAX_SEARCH_FILE_BYTES: u64 = 2 * 1024 * 1024;
const MAX_SEARCH_FILES: usize = 2000;
const MAX_SEARCH_DEPTH: usize = 8;
const MAX_SEARCH_HITS: usize = 200;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SqlFileEntry {
    pub path: String,
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
    pub modified_ms: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SqlFileContent {
    pub contents: String,
    pub size: u64,
    pub modified_ms: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SqlFileStat {
    pub exists: bool,
    pub size: u64,
    pub modified_ms: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SqlFileSearchHit {
    pub path: String,
    pub name: String,
    pub line: usize,
    pub preview: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SqlFileSearchResult {
    pub hits: Vec<SqlFileSearchHit>,
    pub scanned_files: usize,
    pub truncated: bool,
}

fn modified_ms(metadata: &fs::Metadata) -> Option<u64> {
    metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|duration| duration.as_millis() as u64)
}

fn is_sql_file(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with(".sql")
}

/// Lists the immediate children of a folder for the SQL file tree. Hidden
/// entries and non-`.sql` files are skipped; directories are returned so the
/// frontend can expand them lazily.
#[tauri::command]
pub fn list_sql_directory(path: String) -> Result<Vec<SqlFileEntry>, String> {
    if path.trim().is_empty() {
        return Err("文件夹路径不能为空".to_string());
    }
    let dir = Path::new(&path);
    let metadata = fs::metadata(dir).map_err(|error| format!("读取文件夹失败：{error}"))?;
    if !metadata.is_dir() {
        return Err("路径不是文件夹".to_string());
    }
    let mut entries = Vec::new();
    let read = fs::read_dir(dir).map_err(|error| format!("读取文件夹失败：{error}"))?;
    for entry in read.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_symlink() {
            continue;
        }
        let is_dir = file_type.is_dir();
        if !is_dir && (!file_type.is_file() || !is_sql_file(&name)) {
            continue;
        }
        let file_metadata = entry.metadata().ok();
        entries.push(SqlFileEntry {
            path: entry.path().to_string_lossy().into_owned(),
            name,
            is_dir,
            size: file_metadata.as_ref().map(fs::Metadata::len).unwrap_or(0),
            modified_ms: file_metadata
                .as_ref()
                .and_then(|metadata| modified_ms(metadata)),
        });
    }
    entries.sort_by(|left, right| {
        right
            .is_dir
            .cmp(&left.is_dir)
            .then_with(|| left.name.to_lowercase().cmp(&right.name.to_lowercase()))
    });
    Ok(entries)
}

/// Reads a SQL file and reports its modification time so the caller can
/// detect external edits.
#[tauri::command]
pub fn read_sql_file(path: String) -> Result<SqlFileContent, String> {
    if path.trim().is_empty() {
        return Err("文件路径不能为空".to_string());
    }
    let file_path = Path::new(&path);
    // Open once and bound the read, so the file cannot be swapped for a larger
    // one between the size check and the read.
    let file = fs::File::open(file_path).map_err(|error| format!("打开文件失败：{error}"))?;
    let metadata = file
        .metadata()
        .map_err(|error| format!("打开文件失败：{error}"))?;
    if !metadata.is_file() {
        return Err("只能打开普通文件".to_string());
    }
    if metadata.len() > MAX_SQL_FILE_BYTES {
        return Err("文件超过 5 MB，无法在编辑器中打开".to_string());
    }
    let mut bytes = Vec::new();
    file.take(MAX_SQL_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("读取文件失败：{error}"))?;
    if bytes.len() as u64 > MAX_SQL_FILE_BYTES {
        return Err("文件超过 5 MB，无法在编辑器中打开".to_string());
    }
    let text = String::from_utf8(bytes).map_err(|_| "文件不是 UTF-8 文本".to_string())?;
    let contents = text
        .strip_prefix('\u{feff}')
        .map(str::to_string)
        .unwrap_or(text);
    Ok(SqlFileContent {
        contents,
        size: metadata.len(),
        modified_ms: modified_ms(&metadata),
    })
}

/// Returns the current modification time of a SQL file. Missing files are
/// reported with `exists: false` instead of an error so the UI can mark a
/// deleted file without breaking the editor.
#[tauri::command]
pub fn stat_sql_file(path: String) -> Result<SqlFileStat, String> {
    if path.trim().is_empty() {
        return Ok(SqlFileStat {
            exists: false,
            size: 0,
            modified_ms: None,
        });
    }
    match fs::metadata(Path::new(&path)) {
        Ok(metadata) if metadata.is_file() => Ok(SqlFileStat {
            exists: true,
            size: metadata.len(),
            modified_ms: modified_ms(&metadata),
        }),
        _ => Ok(SqlFileStat {
            exists: false,
            size: 0,
            modified_ms: None,
        }),
    }
}

fn collect_sql_files(
    dir: &Path,
    depth: usize,
    files: &mut Vec<std::path::PathBuf>,
) {
    if depth > MAX_SEARCH_DEPTH || files.len() >= MAX_SEARCH_FILES {
        return;
    }
    let Ok(read) = fs::read_dir(dir) else {
        return;
    };
    for entry in read.flatten() {
        if files.len() >= MAX_SEARCH_FILES {
            return;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_symlink() {
            continue;
        }
        if file_type.is_dir() {
            if matches!(name.as_str(), "node_modules" | "target" | "dist" | "build") {
                continue;
            }
            collect_sql_files(&entry.path(), depth + 1, files);
        } else if file_type.is_file() && is_sql_file(&name) {
            files.push(entry.path());
        }
    }
}

/// Searches `.sql` files under a folder for a case-insensitive substring and
/// returns the first match per line. File and depth budgets keep the search
/// responsive on large script folders.
#[tauri::command]
pub fn search_sql_files(
    root: String,
    query: String,
    limit: Option<usize>,
) -> Result<SqlFileSearchResult, String> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return Ok(SqlFileSearchResult {
            hits: Vec::new(),
            scanned_files: 0,
            truncated: false,
        });
    }
    let root_path = Path::new(&root);
    let metadata = fs::metadata(root_path).map_err(|error| format!("读取文件夹失败：{error}"))?;
    if !metadata.is_dir() {
        return Err("搜索根路径不是文件夹".to_string());
    }
    let limit = limit.unwrap_or(MAX_SEARCH_HITS).clamp(1, MAX_SEARCH_HITS);
    let mut files = Vec::new();
    collect_sql_files(root_path, 0, &mut files);
    let truncated_files = files.len() >= MAX_SEARCH_FILES;
    let mut hits = Vec::new();
    let mut scanned_files = 0;
    let mut truncated = truncated_files;
    for path in files {
        if hits.len() >= limit {
            truncated = true;
            break;
        }
        let Ok(file_metadata) = fs::metadata(&path) else {
            continue;
        };
        if file_metadata.len() > MAX_SEARCH_FILE_BYTES {
            continue;
        }
        let Ok(bytes) = fs::read(&path) else {
            continue;
        };
        scanned_files += 1;
        let Ok(text) = String::from_utf8(bytes) else {
            continue;
        };
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let path_text = path.to_string_lossy().into_owned();
        for (index, line) in text.lines().enumerate() {
            if hits.len() >= limit {
                truncated = true;
                break;
            }
            if !line.to_lowercase().contains(&needle) {
                continue;
            }
            let preview = line.trim();
            let preview = if preview.chars().count() > 200 {
                format!("{}…", preview.chars().take(200).collect::<String>())
            } else {
                preview.to_string()
            };
            hits.push(SqlFileSearchHit {
                path: path_text.clone(),
                name: name.clone(),
                line: index + 1,
                preview,
            });
        }
    }
    Ok(SqlFileSearchResult {
        hits,
        scanned_files,
        truncated,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn write_file(dir: &Path, name: &str, contents: &str) {
        let path = dir.join(name);
        let mut file = fs::File::create(path).expect("create file");
        file.write_all(contents.as_bytes()).expect("write file");
    }

    #[test]
    fn lists_directories_and_sql_files_only() {
        let dir = tempfile::tempdir().expect("temp dir");
        fs::create_dir(dir.path().join("nested")).expect("nested dir");
        write_file(dir.path(), "a.sql", "SELECT 1;");
        write_file(dir.path(), "b.txt", "not sql");
        write_file(dir.path(), ".hidden.sql", "hidden");
        let entries =
            list_sql_directory(dir.path().to_string_lossy().into_owned()).expect("list");
        assert_eq!(entries.len(), 2);
        assert!(entries[0].is_dir);
        assert_eq!(entries[0].name, "nested");
        assert_eq!(entries[1].name, "a.sql");
    }

    #[test]
    fn reads_utf8_sql_and_reports_mtime() {
        let dir = tempfile::tempdir().expect("temp dir");
        write_file(dir.path(), "a.sql", "\u{feff}SELECT 1;");
        let content =
            read_sql_file(dir.path().join("a.sql").to_string_lossy().into_owned())
                .expect("read");
        assert_eq!(content.contents, "SELECT 1;");
        assert!(content.modified_ms.is_some());
    }

    #[test]
    fn stat_reports_missing_file() {
        let dir = tempfile::tempdir().expect("temp dir");
        let stat = stat_sql_file(
            dir.path()
                .join("missing.sql")
                .to_string_lossy()
                .into_owned(),
        )
        .expect("stat");
        assert!(!stat.exists);
    }

    #[test]
    fn searches_recursively_ignoring_case() {
        let dir = tempfile::tempdir().expect("temp dir");
        fs::create_dir(dir.path().join("nested")).expect("nested dir");
        write_file(dir.path(), "a.sql", "SELECT id FROM users;\n-- users table");
        write_file(&dir.path().join("nested"), "b.sql", "select * from USERS;");
        write_file(dir.path(), "c.txt", "users");
        let result = search_sql_files(
            dir.path().to_string_lossy().into_owned(),
            "users".to_string(),
            None,
        )
        .expect("search");
        assert_eq!(result.scanned_files, 2);
        assert_eq!(result.hits.len(), 3);
        assert!(result.hits.iter().any(|hit| hit.line == 2));
        assert!(result.hits.iter().any(|hit| hit.name == "b.sql"));
    }
}
