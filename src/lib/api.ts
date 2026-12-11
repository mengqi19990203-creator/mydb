import { Channel, invoke } from "@tauri-apps/api/core";
import { loadCsvFormulaGuard } from "./csv-safety";
import type { ExportMaskRule } from "./export-mask";
import type {
  BackupJob,
  BackupRun,
  BackupRunSummary,
  CancelQueryResult,
  ColumnInfo,
  ColumnValue,
  ConnectionConfig,
  ConnectionContext,
  ConnectionGroupInfo,
  DatabaseExportOptions,
  DatabaseSearchResult,
  DatabaseDocsSnapshot,
  DatabaseExportSummary,
  DatabaseObjects,
  ErDiagram,
  ExplainResult,
  ExportObject,
  GeneratePreview,
  GenerateRequest,
  GenerateSummary,
  HistoryEntry,
  ImportMapping,
  ImportOptions,
  ImportPreview,
  ImportSummary,
  ObjectInfo,
  ObjectVariant,
  PendingTableChange,
  QueryEditability,
  QueryResult,
  RedisCommandResult,
  RedisDatabases,
  RedisSlowlogEntry,
  RedisKeyDetail,
  RedisScanResult,
  SchemaDiff,
  SchemaApplyResult,
  ScopeSearchHit,
  ScopeTableColumns,
  StructureSearchHit,
  ScriptOptions,
  ScopeForeignKey,
  ServerInfo,
  ServerOverview,
  ServerProcess,
  ServerUser,
  ServerUserDetail,
  ConditionalUpdatePreview,
  ConditionalUpdateRequest,
  ConditionalUpdateResult,
  SqlFileContent,
  SqlFileEntry,
  SqlFilePreview,
  SqlFileSearchResult,
  SqlFileStat,
  SqlScriptSummary,
  TableChangeResult,
  TableDataDiff,
  MongoCollectionInfo,
  MongoCollectionStats,
  MongoDocumentPage,
  MongoDumpSummary,
  MongoGridFsFile,
  MongoIndexInfo,
  MongoRoleInfo,
  MongoUserInfo,
  RestoreOptions,
  RestoreRecord,
  RestoreSourcePreview,
  RestoreSummary,
  SqliteBackupSummary,
  TableInfo,
  TableRows,
  TableSort,
  TableStructure,
  TestConnectionInfo,
  TransferOptions,
  TransferResult,
  TransferTable,
  XlsxExportSummary,
} from "./types";

export function listConnections(): Promise<ConnectionConfig[]> {
  return invoke("list_connections");
}

export function saveConnection(
  config: ConnectionConfig,
  password?: string,
  mongoUriSecret?: string,
  sshPassword?: string,
  sshKeyPassphrase?: string,
): Promise<ConnectionConfig> {
  return invoke("save_connection", {
    config,
    password: password ?? null,
    mongoUriSecret: mongoUriSecret ?? null,
    sshPassword: sshPassword ?? null,
    sshKeyPassphrase: sshKeyPassphrase ?? null,
  });
}

export function clearConnectionSecret(
  id: string,
  kind: "db" | "mongo-uri" | "ssh" | "ssh-key",
): Promise<void> {
  return invoke("clear_connection_secret", { id, kind });
}

export function deleteConnection(id: string): Promise<void> {
  return invoke("delete_connection", { id });
}

export function closeConnection(id: string): Promise<void> {
  return invoke("close_connection", { id });
}

export function duplicateConnection(
  id: string,
  newName: string | null,
  copySecrets: boolean,
): Promise<ConnectionConfig> {
  return invoke("duplicate_connection", { id, newName, copySecrets });
}

export type ConnectionInfoFormat =
  | "hostPort"
  | "url"
  | "urlWithPassword"
  | "jdbc"
  | "dsn"
  | "cli";

export function connectionInfo(
  id: string,
  format: ConnectionInfoFormat,
  includePassword: boolean,
): Promise<string> {
  return invoke("connection_info", { id, format, includePassword });
}

export function setConnectionReadOnly(
  id: string,
  readOnly: boolean,
): Promise<ConnectionConfig> {
  return invoke("set_connection_read_only", { id, readOnly });
}

export function listConnectionGroups(): Promise<ConnectionGroupInfo[]> {
  return invoke("list_connection_groups");
}

export function saveConnectionGroup(
  group: ConnectionGroupInfo,
): Promise<ConnectionGroupInfo[]> {
  return invoke("save_connection_group", { group });
}

export function renameConnectionGroup(
  oldName: string,
  newName: string,
): Promise<ConnectionGroupInfo[]> {
  return invoke("rename_connection_group", { oldName, newName });
}

export function deleteConnectionGroup(
  name: string,
): Promise<ConnectionGroupInfo[]> {
  return invoke("delete_connection_group", { name });
}

export function moveConnectionToGroup(
  id: string,
  group: string | null,
): Promise<void> {
  return invoke("move_connection_to_group", { id, group });
}

export function testConnection(
  config: ConnectionConfig,
  password?: string,
  mongoUriSecret?: string,
  sshPassword?: string,
  sshKeyPassphrase?: string,
): Promise<TestConnectionInfo> {
  return invoke("test_connection", {
    config,
    password: password ?? null,
    mongoUriSecret: mongoUriSecret ?? null,
    sshPassword: sshPassword ?? null,
    sshKeyPassphrase: sshKeyPassphrase ?? null,
  });
}

export function listTables(connectionId: string): Promise<TableInfo[]> {
  return invoke("list_tables", { connectionId });
}

export function listScopeColumns(
  connectionId: string,
): Promise<ScopeTableColumns[]> {
  return invoke("list_scope_columns", { connectionId });
}

export function listDatabases(connectionId: string): Promise<string[]> {
  return invoke("list_databases", { connectionId });
}

export function createDatabase(
  connectionId: string,
  name: string,
  charset?: string | null,
  collation?: string | null,
): Promise<void> {
  return invoke("create_database", {
    connectionId,
    name,
    charset: charset ?? null,
    collation: collation ?? null,
  });
}

export function createSchema(
  connectionId: string,
  name: string,
): Promise<void> {
  return invoke("create_schema", { connectionId, name });
}

export function dropDatabase(
  connectionId: string,
  name: string,
): Promise<void> {
  return invoke("drop_database", { connectionId, name });
}

export function dropSchema(
  connectionId: string,
  name: string,
): Promise<void> {
  return invoke("drop_schema", { connectionId, name });
}

export function listSchemas(connectionId: string): Promise<string[]> {
  return invoke("list_schemas", { connectionId });
}

export function getConnectionContext(
  connectionId: string,
): Promise<ConnectionContext> {
  return invoke("get_connection_context", { connectionId });
}

export function checkConnectionHealth(connectionId: string): Promise<void> {
  return invoke("check_connection_health", { connectionId });
}

export function reconnectConnection(
  connectionId: string,
): Promise<ConnectionContext> {
  return invoke("reconnect_connection", { connectionId });
}

export function listContextTables(
  connectionId: string,
  database: string | null,
  schema: string | null,
): Promise<TableInfo[]> {
  return invoke("list_context_tables", {
    connectionId,
    database,
    schema,
  });
}

export function listContextSchemas(
  connectionId: string,
  database: string | null,
): Promise<string[]> {
  return invoke("list_context_schemas", { connectionId, database });
}

export function listDatabaseObjects(
  connectionId: string,
): Promise<DatabaseObjects[]> {
  return invoke("list_database_objects", { connectionId });
}

export function switchSchema(
  connectionId: string,
  schema: string,
): Promise<void> {
  return invoke("switch_schema", { connectionId, schema });
}

export function switchDatabase(
  connectionId: string,
  database: string,
): Promise<void> {
  return invoke("switch_database", { connectionId, database });
}

export function executeQuery(
  connectionId: string,
  sql: string,
  maxRows = 1000,
  operationId?: string,
  historySql?: string,
  recordHistory = true,
): Promise<QueryResult> {
  return invoke("execute_query", {
    connectionId,
    sql,
    maxRows,
    operationId: operationId ?? null,
    historySql: historySql ?? null,
    recordHistory,
  });
}

export function getQueryEditability(
  connectionId: string,
  sql: string,
  resultColumns: string[],
): Promise<QueryEditability> {
  return invoke("get_query_editability", {
    connectionId,
    sql,
    resultColumns,
  });
}

export function cancelQuery(operationId: string): Promise<CancelQueryResult> {
  return invoke("cancel_query", { operationId });
}

export function explainQuery(
  connectionId: string,
  sql: string,
  historySql?: string,
): Promise<ExplainResult> {
  return invoke("explain_query", {
    connectionId,
    sql,
    historySql: historySql ?? null,
  });
}

export function searchScopeObjects(
  connectionId: string,
  query: string,
): Promise<ScopeSearchHit[]> {
  return invoke("search_scope_objects", { connectionId, query });
}

export function searchDatabaseStructure(
  connectionId: string,
  database: string | null,
  schema: string | null,
  term: string,
  limit = 200,
): Promise<StructureSearchHit[]> {
  return invoke("search_database_structure", {
    connectionId,
    database,
    schema,
    term,
    limit,
  });
}

export function searchDatabaseData(
  connectionId: string,
  database: string | null,
  schema: string | null,
  tables: string[],
  term: string,
  perTableLimit = 20,
  rowBudget = 2000,
): Promise<DatabaseSearchResult> {
  return invoke("search_database_data", {
    connectionId,
    database,
    schema,
    tables,
    term,
    perTableLimit,
    rowBudget,
  });
}

export function beginTransaction(
  connectionId: string,
  sessionId: string,
): Promise<void> {
  return invoke("begin_transaction", { connectionId, sessionId });
}

export function executeTransactionQuery(
  connectionId: string,
  sessionId: string,
  sql: string,
  maxRows = 1000,
  operationId?: string,
  historySql?: string,
): Promise<QueryResult> {
  return invoke("execute_transaction_query", {
    connectionId,
    sessionId,
    sql,
    maxRows,
    operationId: operationId ?? null,
    historySql: historySql ?? null,
  });
}

export function commitTransaction(
  connectionId: string,
  sessionId: string,
): Promise<void> {
  return invoke("commit_transaction", { connectionId, sessionId });
}

export function rollbackTransaction(
  connectionId: string,
  sessionId: string,
): Promise<void> {
  return invoke("rollback_transaction", { connectionId, sessionId });
}

export function closeTransactionSession(sessionId: string): Promise<void> {
  return invoke("close_transaction_session", { sessionId });
}

export function listColumns(
  connectionId: string,
  table: string,
): Promise<ColumnInfo[]> {
  return invoke("list_columns", { connectionId, table });
}

export function getTableStructure(
  connectionId: string,
  table: string,
): Promise<TableStructure> {
  return invoke("get_table_structure", { connectionId, table });
}

export function listScopeForeignKeys(
  connectionId: string,
): Promise<ScopeForeignKey[]> {
  return invoke("list_scope_foreign_keys", { connectionId });
}

export function readTableRows(
  connectionId: string,
  table: string,
  limit = 100,
  offset = 0,
  filter?: string,
  orderBy?: string,
  orderDir?: "asc" | "desc",
  sorts?: TableSort[],
): Promise<TableRows> {
  return invoke("read_table_rows", {
    connectionId,
    table,
    limit,
    offset,
    filter: filter ?? null,
    orderBy: orderBy ?? null,
    orderDir: orderDir ?? null,
    sorts: sorts?.length ? sorts : null,
  });
}

export function applyTableChanges(
  connectionId: string,
  table: string,
  changes: PendingTableChange[],
): Promise<TableChangeResult> {
  return invoke("apply_table_changes", {
    connectionId,
    table,
    changes,
  });
}

export function previewConditionalUpdate(
  request: ConditionalUpdateRequest,
): Promise<ConditionalUpdatePreview> {
  return invoke("preview_conditional_update", {
    connectionId: request.connectionId,
    table: request.table,
    database: request.database ?? null,
    schema: request.schema ?? null,
    column: request.column,
    value: request.value ?? null,
    useNull: request.useNull,
    whereClause: request.whereClause,
  });
}

export function applyConditionalUpdate(
  request: ConditionalUpdateRequest,
): Promise<ConditionalUpdateResult> {
  return invoke("apply_conditional_update", {
    connectionId: request.connectionId,
    table: request.table,
    database: request.database ?? null,
    schema: request.schema ?? null,
    column: request.column,
    value: request.value ?? null,
    useNull: request.useNull,
    whereClause: request.whereClause,
  });
}

export function previewGeneratedData(
  connectionId: string,
  request: GenerateRequest,
): Promise<GeneratePreview> {
  return invoke("preview_generated_data", { connectionId, request });
}

export function generateTableData(
  connectionId: string,
  request: GenerateRequest,
): Promise<GenerateSummary> {
  return invoke("generate_table_data", { connectionId, request });
}

export function cancelGenerate(operationId: string): Promise<void> {
  return invoke("cancel_generate", { operationId });
}

export function updateTableRow(
  connectionId: string,
  table: string,
  keys: ColumnValue[],
  changes: ColumnValue[],
  singleRow = false,
): Promise<number> {
  return invoke("update_table_row", {
    connectionId,
    table,
    keys,
    changes,
    singleRow,
  });
}

export function insertTableRow(
  connectionId: string,
  table: string,
  values: ColumnValue[],
): Promise<number> {
  return invoke("insert_table_row", { connectionId, table, values });
}

export function deleteTableRow(
  connectionId: string,
  table: string,
  keys: ColumnValue[],
  singleRow = false,
): Promise<number> {
  return invoke("delete_table_row", {
    connectionId,
    table,
    keys,
    singleRow,
  });
}

export function getObjectDdl(
  connectionId: string,
  kind: string,
  name: string,
  identity?: string | null,
): Promise<string> {
  return invoke("get_object_ddl", {
    connectionId,
    kind,
    name,
    identity: identity ?? null,
  });
}

export function listObjectVariants(
  connectionId: string,
  kind: string,
  name: string,
): Promise<ObjectVariant[]> {
  return invoke("list_object_variants", { connectionId, kind, name });
}

export function saveObjectDefinition(
  connectionId: string,
  kind: string,
  name: string,
  definition: string,
): Promise<void> {
  return invoke("save_object_definition", {
    connectionId,
    kind,
    name,
    definition,
  });
}

export function getIndexTable(
  connectionId: string,
  indexName: string,
): Promise<string> {
  return invoke("get_index_table", { connectionId, indexName });
}

export function getErDiagram(connectionId: string): Promise<ErDiagram> {
  return invoke("get_er_diagram", { connectionId });
}

export function databaseDocsSnapshot(
  connectionId: string,
): Promise<DatabaseDocsSnapshot> {
  return invoke("database_docs_snapshot", { connectionId });
}

export function compareSchemas(
  sourceConnectionId: string,
  targetConnectionId: string,
  sourceDatabase: string | null,
  sourceSchema: string | null,
  targetDatabase: string | null,
  targetSchema: string | null,
  sourceTable: string | null,
  targetTable: string | null,
  includeIndexes: boolean,
  includeForeignKeys: boolean,
  includeDrops: boolean,
): Promise<SchemaDiff> {
  return invoke("compare_schemas", {
    sourceConnectionId,
    targetConnectionId,
    sourceDatabase,
    sourceSchema,
    targetDatabase,
    targetSchema,
    sourceTable,
    targetTable,
    includeIndexes,
    includeForeignKeys,
    includeDrops,
  });
}

export function alterTableColumn(
  connectionId: string,
  table: string,
  column: string,
  name: string,
  dataType: string,
  nullable: boolean,
  defaultValue: string | null,
): Promise<void> {
  return invoke("alter_table_column", {
    connectionId,
    table,
    column,
    name,
    dataType,
    nullable,
    defaultValue,
  });
}

export function serverOverview(connectionId: string): Promise<ServerOverview> {
  return invoke("server_overview", { connectionId });
}

export function serverInfo(
  connectionId: string,
  scope?: string | null,
): Promise<ServerInfo> {
  return invoke("server_info", { connectionId, scope: scope ?? null });
}

export function objectInfo(
  connectionId: string,
  kind: string,
  name: string,
  scope?: string | null,
): Promise<ObjectInfo> {
  return invoke("object_info", {
    connectionId,
    kind,
    name,
    scope: scope ?? null,
  });
}

export function transferTableData(
  sourceConnectionId: string,
  targetConnectionId: string,
  sourceDatabase: string | null,
  sourceSchema: string | null,
  targetDatabase: string | null,
  targetSchema: string | null,
  tables: TransferTable[],
  options: TransferOptions,
  operationId: string,
): Promise<TransferResult> {
  return invoke("transfer_table_data", {
    sourceConnectionId,
    targetConnectionId,
    sourceDatabase,
    sourceSchema,
    targetDatabase,
    targetSchema,
    tables,
    options,
    operationId,
  });
}

export function cancelDataTransfer(operationId: string): Promise<void> {
  return invoke("cancel_data_transfer", { operationId });
}

export function serverProcesses(connectionId: string): Promise<ServerProcess[]> {
  return invoke("server_processes", { connectionId });
}

export function serverUsers(connectionId: string): Promise<ServerUser[]> {
  return invoke("server_users", { connectionId });
}

export function serverUserGrants(
  connectionId: string,
  name: string,
  host: string,
): Promise<ServerUserDetail> {
  return invoke("server_user_grants", { connectionId, name, host });
}

export function terminateServerProcess(
  connectionId: string,
  processId: string,
): Promise<void> {
  return invoke("terminate_server_process", { connectionId, processId });
}

export function applySchemaSync(
  targetConnectionId: string,
  targetDatabase: string | null,
  targetSchema: string | null,
  statements: string[],
  operationId: string,
): Promise<SchemaApplyResult> {
  return invoke("apply_schema_sync", {
    targetConnectionId,
    targetDatabase,
    targetSchema,
    statements,
    operationId,
  });
}

export function cancelSchemaSync(operationId: string): Promise<void> {
  return invoke("cancel_schema_sync", { operationId });
}

export function compareTableData(
  sourceConnectionId: string,
  targetConnectionId: string,
  sourceTable: string,
  targetTable: string,
  sourceDatabase: string | null,
  sourceSchema: string | null,
  targetDatabase: string | null,
  targetSchema: string | null,
  maxRows: number,
): Promise<TableDataDiff> {
  return invoke("compare_table_data", {
    sourceConnectionId,
    targetConnectionId,
    sourceTable,
    targetTable,
    sourceDatabase,
    sourceSchema,
    targetDatabase,
    targetSchema,
    maxRows,
  });
}

export function applyTableDataSync(
  targetConnectionId: string,
  targetDatabase: string | null,
  targetSchema: string | null,
  statements: string[],
): Promise<number> {
  return invoke("apply_table_data_sync", {
    targetConnectionId,
    targetDatabase,
    targetSchema,
    statements,
  });
}

export type ExportFormat = "csv" | "json" | "sql" | "ddl" | "xlsx";

export function exportQueryResultXlsx(
  columns: string[],
  rows: unknown[][],
  path: string,
  sheetName: string,
  withHeader: boolean,
): Promise<XlsxExportSummary> {
  return invoke("export_query_result_xlsx", {
    columns,
    rows,
    path,
    sheetName,
    withHeader,
  });
}

export function exportObject(
  connectionId: string,
  kind: string,
  name: string,
  format: ExportFormat,
  path: string,
  limit: number | null,
  withHeader: boolean,
  operationId: string,
  formulaGuard: boolean = loadCsvFormulaGuard(),
  maskRules: ExportMaskRule[] | null = null,
): Promise<number> {
  return invoke("export_object", {
    connectionId,
    kind,
    name,
    format,
    path,
    limit,
    withHeader,
    operationId,
    formulaGuard,
    maskRules,
  });
}

export function cancelExport(operationId: string): Promise<void> {
  return invoke("cancel_export", { operationId });
}

export function exportDatabaseSql(
  connectionId: string,
  path: string,
  objects: ExportObject[],
  options: DatabaseExportOptions,
  operationId: string,
): Promise<DatabaseExportSummary> {
  return invoke("export_database_sql", {
    connectionId,
    path,
    objects,
    options,
    operationId,
  });
}

export function previewSqlFile(
  connectionId: string,
  path: string,
): Promise<SqlFilePreview> {
  return invoke("preview_sql_file", { connectionId, path });
}

export function listBackupJobs(): Promise<BackupJob[]> {
  return invoke("list_backup_jobs");
}

export function saveBackupJob(job: BackupJob): Promise<BackupJob> {
  return invoke("save_backup_job", { job });
}

export function deleteBackupJob(id: string): Promise<void> {
  return invoke("delete_backup_job", { id });
}

export function runBackupJob(
  id: string,
  operationId: string,
): Promise<BackupRunSummary> {
  return invoke("run_backup_job", { id, operationId });
}

export function cancelBackup(operationId: string): Promise<void> {
  return invoke("cancel_backup", { operationId });
}

export function listBackupRuns(): Promise<BackupRun[]> {
  return invoke("list_backup_runs");
}

export function skipMissedBackups(): Promise<BackupJob[]> {
  return invoke("skip_missed_backups");
}

export function executeSqlFile(
  connectionId: string,
  path: string,
  options: ScriptOptions,
  operationId: string,
): Promise<SqlScriptSummary> {
  return invoke("execute_sql_file", {
    connectionId,
    path,
    options,
    operationId,
  });
}

export function cancelSqlScript(operationId: string): Promise<void> {
  return invoke("cancel_sql_script", { operationId });
}

export function previewRestoreSource(
  connectionId: string,
  path: string,
): Promise<RestoreSourcePreview> {
  return invoke("preview_restore_source", { connectionId, path });
}

export function executeRestore(
  connectionId: string,
  path: string,
  startIndex: number | null,
  options: RestoreOptions,
  operationId: string,
): Promise<RestoreSummary> {
  return invoke("execute_restore", {
    connectionId,
    path,
    startIndex,
    options,
    operationId,
  });
}

export function cancelRestore(operationId: string): Promise<void> {
  return invoke("cancel_restore", { operationId });
}

export function backupSqliteDatabase(
  connectionId: string,
  targetPath: string,
): Promise<SqliteBackupSummary> {
  return invoke("backup_sqlite_database", {
    connectionId,
    targetPath,
    operationId: null,
  });
}

export function dumpMongoDatabase(
  connectionId: string,
  targetDir: string,
  operationId: string,
): Promise<MongoDumpSummary> {
  return invoke("dump_mongo_database", {
    connectionId,
    targetDir,
    operationId,
  });
}

export function listRestoreHistory(): Promise<RestoreRecord[]> {
  return invoke("list_restore_history");
}

export function deleteRestoreHistory(id: string): Promise<void> {
  return invoke("delete_restore_history", { id });
}

export function clearRestoreHistory(): Promise<void> {
  return invoke("clear_restore_history");
}

export function maintainTable(
  connectionId: string,
  table: string,
  action: "empty" | "truncate",
): Promise<number> {
  return invoke("table_maintenance", { connectionId, table, action });
}

export function duplicateObject(
  connectionId: string,
  kind: string,
  source: string,
  target: string,
): Promise<void> {
  return invoke("duplicate_object", {
    connectionId,
    kind,
    source,
    target,
  });
}

export function snapshotViewToTable(
  connectionId: string,
  source: string,
  target: string,
  withData: boolean,
): Promise<void> {
  return invoke("snapshot_view_to_table", {
    connectionId,
    source,
    target,
    withData,
  });
}

export function renameObject(
  connectionId: string,
  kind: string,
  name: string,
  newName: string,
): Promise<void> {
  return invoke("rename_object", { connectionId, kind, name, newName });
}

export function dropObject(
  connectionId: string,
  kind: string,
  name: string,
): Promise<void> {
  return invoke("drop_object", { connectionId, kind, name });
}

export function writeTextFile(path: string, contents: string): Promise<void> {
  return invoke("write_text_file", { path, contents });
}

export function readCellHex(
  connectionId: string,
  table: string,
  column: string,
  dataType: string,
  keys: ColumnValue[],
  offset = 0,
  length = 2 * 1024 * 1024,
): Promise<string> {
  return invoke("read_cell_hex", {
    connectionId,
    table,
    column,
    dataType,
    keys,
    offset,
    length,
  });
}

export function writeBinaryFile(
  path: string,
  hex: string,
): Promise<void> {
  return invoke("write_binary_file", { path, hex });
}

export function readTextFile(path: string): Promise<string> {
  return invoke("read_text_file", { path });
}

export function listSqlDirectory(path: string): Promise<SqlFileEntry[]> {
  return invoke("list_sql_directory", { path });
}

export function readSqlFile(path: string): Promise<SqlFileContent> {
  return invoke("read_sql_file", { path });
}

export function statSqlFile(path: string): Promise<SqlFileStat> {
  return invoke("stat_sql_file", { path });
}

export function searchSqlFiles(
  root: string,
  query: string,
  limit?: number,
): Promise<SqlFileSearchResult> {
  return invoke("search_sql_files", { root, query, limit: limit ?? null });
}

export function quitApp(): Promise<void> {
  return invoke("quit_app");
}

export interface TableExportRowsRequest {
  connectionId: string;
  table: string;
  format: "csv" | "json" | "sql" | "xlsx";
  path: string;
  filter: string | null;
  sorts: TableSort[];
  limit: number | null;
  withHeader: boolean;
  targetTable: string | null;
  /// When set, export only these columns (current visible columns).
  columns: string[] | null;
  operationId: string;
  /// Prefix spreadsheet formula triggers in CSV text (defaults to the user setting).
  formulaGuard?: boolean;
  /// Column masking rules applied while streaming rows to disk.
  maskRules?: ExportMaskRule[] | null;
}

export function exportTableRows(
  request: TableExportRowsRequest,
): Promise<number> {
  return invoke("export_table_rows", {
    connectionId: request.connectionId,
    table: request.table,
    format: request.format,
    path: request.path,
    filter: request.filter,
    sorts: request.sorts,
    limit: request.limit,
    withHeader: request.withHeader,
    targetTable: request.targetTable,
    columns: request.columns,
    operationId: request.operationId,
    formulaGuard: request.formulaGuard ?? loadCsvFormulaGuard(),
    maskRules: request.maskRules ?? null,
  });
}

export interface QueryWindowPayload {
  title?: string;
  connectionId?: string | null;
  database?: string | null;
  schema?: string | null;
  sql?: string;
}

export function openQueryWindow(
  payload: QueryWindowPayload,
): Promise<string> {
  return invoke("open_query_window", {
    title: payload.title ?? null,
    connectionId: payload.connectionId ?? null,
    database: payload.database ?? null,
    schema: payload.schema ?? null,
    sql: payload.sql ?? null,
  });
}

export function connectionHasQueryWindow(
  connectionId: string,
): Promise<boolean> {
  return invoke("connection_has_query_window", { connectionId });
}

export interface NativeMenuState {
  enabled: Record<string, boolean>;
  checked: Record<string, boolean>;
}

export function syncMenuState(state: NativeMenuState): Promise<void> {
  return invoke("sync_menu_state", { state });
}

export type ImportFormat = "csv" | "json" | "xlsx";

export function previewImportFile(
  path: string,
  format: ImportFormat,
  options: ImportOptions,
): Promise<ImportPreview> {
  return invoke("preview_import_file", { path, format, options });
}

export function executeImportFile(
  connectionId: string,
  table: string,
  path: string,
  format: ImportFormat,
  options: ImportOptions,
  mappings: ImportMapping[],
  operationId: string,
): Promise<ImportSummary> {
  return invoke("execute_import_file", {
    connectionId,
    table,
    path,
    format,
    options,
    mappings,
    operationId,
  });
}

export function cancelImport(operationId: string): Promise<void> {
  return invoke("cancel_import", { operationId });
}

export function importCsv(
  connectionId: string,
  table: string,
  path: string,
  hasHeader = true,
): Promise<number> {
  return invoke("import_csv", { connectionId, table, path, hasHeader });
}

export function importJson(
  connectionId: string,
  table: string,
  path: string,
): Promise<number> {
  return invoke("import_json", { connectionId, table, path });
}

export function listHistory(): Promise<HistoryEntry[]> {
  return invoke("list_history");
}

export function clearHistory(): Promise<void> {
  return invoke("clear_history");
}

export function deleteHistoryEntry(id: string): Promise<void> {
  return invoke("delete_history_entry", { id });
}

export function clearHistoryForConnection(connectionId: string): Promise<void> {
  return invoke("clear_history_for_connection", { connectionId });
}

export function getHistoryRetentionLimit(): Promise<number> {
  return invoke("get_history_retention_limit");
}

export function setHistoryRetentionLimit(limit: number): Promise<void> {
  return invoke("set_history_retention_limit", { limit });
}

export function redisPing(connectionId: string): Promise<string> {
  return invoke("redis_ping", { connectionId });
}

export function redisDatabases(
  connectionId: string,
): Promise<RedisDatabases> {
  return invoke("redis_databases", { connectionId });
}

export function redisSelectDatabase(
  connectionId: string,
  database: number,
): Promise<number> {
  return invoke("redis_select_database", { connectionId, database });
}

export function redisScanKeys(
  connectionId: string,
  pattern = "*",
  limit = 500,
  cursor = 0,
): Promise<RedisScanResult> {
  return invoke("redis_scan_keys", {
    connectionId,
    pattern,
    limit,
    cursor,
  });
}

export function redisKeyDetail(
  connectionId: string,
  key: string,
): Promise<RedisKeyDetail> {
  return invoke("redis_key_detail", { connectionId, key });
}

export function redisDeleteKey(
  connectionId: string,
  key: string,
): Promise<number> {
  return invoke("redis_delete_key", { connectionId, key });
}

export function redisSetTtl(
  connectionId: string,
  key: string,
  ttlSeconds: number | null,
): Promise<number> {
  return invoke("redis_set_ttl", { connectionId, key, ttlSeconds });
}

export function redisRenameKey(
  connectionId: string,
  key: string,
  newKey: string,
  overwrite: boolean,
): Promise<void> {
  return invoke("redis_rename_key", {
    connectionId,
    key,
    newKey,
    overwrite,
  });
}

export function redisSetString(
  connectionId: string,
  key: string,
  value: string,
): Promise<void> {
  return invoke("redis_set_string", { connectionId, key, value });
}

export function redisHashSet(
  connectionId: string,
  key: string,
  field: string,
  value: string,
): Promise<number> {
  return invoke("redis_hash_set", { connectionId, key, field, value });
}

export function redisHashDeleteField(
  connectionId: string,
  key: string,
  field: string,
): Promise<number> {
  return invoke("redis_hash_delete_field", {
    connectionId,
    key,
    field,
  });
}

export function redisListPush(
  connectionId: string,
  key: string,
  value: string,
  left: boolean,
): Promise<number> {
  return invoke("redis_list_push", { connectionId, key, value, left });
}

export function redisListSet(
  connectionId: string,
  key: string,
  index: number,
  value: string,
): Promise<void> {
  return invoke("redis_list_set", { connectionId, key, index, value });
}

export function redisListRemove(
  connectionId: string,
  key: string,
  value: string,
): Promise<number> {
  return invoke("redis_list_remove", { connectionId, key, value });
}

export function redisSetAdd(
  connectionId: string,
  key: string,
  member: string,
): Promise<number> {
  return invoke("redis_set_add", { connectionId, key, member });
}

export function redisSetRemove(
  connectionId: string,
  key: string,
  member: string,
): Promise<number> {
  return invoke("redis_set_remove", { connectionId, key, member });
}

export function redisZsetSet(
  connectionId: string,
  key: string,
  member: string,
  score: number,
): Promise<number> {
  return invoke("redis_zset_set", { connectionId, key, member, score });
}

export function redisZsetRemove(
  connectionId: string,
  key: string,
  member: string,
): Promise<number> {
  return invoke("redis_zset_remove", { connectionId, key, member });
}

export function redisCommand(
  connectionId: string,
  command: string,
): Promise<RedisCommandResult> {
  return invoke("redis_command", { connectionId, command });
}

export function redisSlowlogGet(
  connectionId: string,
  count: number,
): Promise<RedisSlowlogEntry[]> {
  return invoke("redis_slowlog_get", { connectionId, count });
}

// ---------- MongoDB ----------

export function mongoListDatabases(connectionId: string): Promise<string[]> {
  return invoke("mongo_list_databases", { connectionId });
}

export function mongoListCollections(
  connectionId: string,
  database: string,
): Promise<MongoCollectionInfo[]> {
  return invoke("mongo_list_collections", { connectionId, database });
}

export function mongoFindDocuments(
  connectionId: string,
  database: string,
  collection: string,
  filter: string,
  projection: string,
  sort: string,
  skip: number,
  limit: number,
): Promise<MongoDocumentPage> {
  return invoke("mongo_find_documents", {
    connectionId,
    database,
    collection,
    filter,
    projection,
    sort,
    skip,
    limit,
  });
}

export function mongoInsertDocument(
  connectionId: string,
  database: string,
  collection: string,
  document: string,
): Promise<unknown> {
  return invoke("mongo_insert_document", {
    connectionId,
    database,
    collection,
    document,
  });
}

export function mongoReplaceDocument(
  connectionId: string,
  database: string,
  collection: string,
  id: unknown,
  document: string,
): Promise<number> {
  return invoke("mongo_replace_document", {
    connectionId,
    database,
    collection,
    id,
    document,
  });
}

export function mongoUpdateDocumentFields(
  connectionId: string,
  database: string,
  collection: string,
  id: unknown,
  fields: Record<string, unknown>,
): Promise<boolean> {
  return invoke("mongo_update_document_fields", {
    connectionId,
    database,
    collection,
    id,
    fields,
  });
}

export function mongoDeleteDocument(
  connectionId: string,
  database: string,
  collection: string,
  id: unknown,
): Promise<number> {
  return invoke("mongo_delete_document", {
    connectionId,
    database,
    collection,
    id,
  });
}

export function mongoListIndexes(
  connectionId: string,
  database: string,
  collection: string,
): Promise<MongoIndexInfo[]> {
  return invoke("mongo_list_indexes", { connectionId, database, collection });
}

export function mongoCreateIndex(
  connectionId: string,
  database: string,
  collection: string,
  keys: string,
  name: string,
  unique: boolean,
): Promise<void> {
  return invoke("mongo_create_index", {
    connectionId,
    database,
    collection,
    keys,
    name,
    unique,
  });
}

export function mongoDropIndex(
  connectionId: string,
  database: string,
  collection: string,
  name: string,
): Promise<void> {
  return invoke("mongo_drop_index", { connectionId, database, collection, name });
}

export function mongoCreateCollection(
  connectionId: string,
  database: string,
  name: string,
): Promise<void> {
  return invoke("mongo_create_collection", { connectionId, database, name });
}

export function mongoCreateDatabase(
  connectionId: string,
  database: string,
  firstCollection: string,
): Promise<void> {
  return invoke("mongo_create_database", {
    connectionId,
    database,
    firstCollection,
  });
}

export function mongoDropDatabase(
  connectionId: string,
  database: string,
  confirmName: string,
): Promise<void> {
  return invoke("mongo_drop_database", { connectionId, database, confirmName });
}

export function mongoRenameCollection(
  connectionId: string,
  database: string,
  from: string,
  to: string,
): Promise<void> {
  return invoke("mongo_rename_collection", {
    connectionId,
    database,
    from,
    to,
  });
}

export function mongoCollectionStats(
  connectionId: string,
  database: string,
  collection: string,
): Promise<MongoCollectionStats> {
  return invoke("mongo_collection_stats", {
    connectionId,
    database,
    collection,
  });
}

export interface AiUsage {
  inputTokens?: number | null;
  outputTokens?: number | null;
}

export interface AiStreamResult {
  text: string;
  usage: AiUsage | null;
  cancelled: boolean;
}

export interface AiChatRequest {
  provider: string;
  baseUrl: string;
  model: string;
  systemPrompt: string;
  userPrompt: string;
  maxTokens?: number;
  temperature?: number;
  timeoutSeconds?: number;
  history?: Array<{ role: "user" | "assistant"; content: string }>;
}

export function aiSaveApiKey(
  provider: string,
  baseUrl: string,
  key: string,
): Promise<void> {
  return invoke("ai_save_api_key", { provider, baseUrl, key });
}

export function aiHasApiKey(
  provider: string,
  baseUrl: string,
): Promise<boolean> {
  return invoke("ai_has_api_key", { provider, baseUrl });
}

export function aiChat(payload: AiChatRequest): Promise<string> {
  return invoke("ai_chat", {
    provider: payload.provider,
    baseUrl: payload.baseUrl,
    model: payload.model,
    systemPrompt: payload.systemPrompt,
    userPrompt: payload.userPrompt,
    maxTokens: payload.maxTokens ?? 2048,
    temperature: payload.temperature ?? 0.2,
    timeoutSeconds: payload.timeoutSeconds ?? 120,
    history: payload.history ?? [],
  });
}

/**
 * Streams an AI reply. Deltas arrive through `onDelta`; the promise resolves
 * with the complete text, token usage and cancellation state.
 */
export function aiChatStream(
  payload: AiChatRequest & { requestId: string },
  onDelta: (text: string) => void,
): Promise<AiStreamResult> {
  const channel = new Channel<{ kind?: string; text?: string | null }>();
  channel.onmessage = (event) => {
    if (event.kind === "delta" && event.text) {
      onDelta(event.text);
    }
  };
  return invoke<AiStreamResult>("ai_chat_stream", {
    provider: payload.provider,
    baseUrl: payload.baseUrl,
    model: payload.model,
    systemPrompt: payload.systemPrompt,
    userPrompt: payload.userPrompt,
    maxTokens: payload.maxTokens ?? 2048,
    temperature: payload.temperature ?? 0.2,
    timeoutSeconds: payload.timeoutSeconds ?? 120,
    history: payload.history ?? [],
    requestId: payload.requestId,
    onEvent: channel,
  });
}

export function aiCancel(requestId: string): Promise<void> {
  return invoke("ai_cancel", { requestId });
}

export function aiListModels(
  provider: string,
  baseUrl: string,
): Promise<string[]> {
  return invoke("ai_list_models", { provider, baseUrl });
}

export function mongoListUsers(
  connectionId: string,
  database: string,
): Promise<MongoUserInfo[]> {
  return invoke("mongo_list_users", { connectionId, database });
}

export function mongoListRoles(
  connectionId: string,
  database: string,
): Promise<MongoRoleInfo[]> {
  return invoke("mongo_list_roles", { connectionId, database });
}

export function mongoCreateUser(
  connectionId: string,
  database: string,
  username: string,
  password: string,
  roles: string[],
): Promise<void> {
  return invoke("mongo_create_user", {
    connectionId,
    database,
    username,
    password,
    roles,
  });
}

export function mongoUpdateUserRoles(
  connectionId: string,
  database: string,
  username: string,
  roles: string[],
): Promise<void> {
  return invoke("mongo_update_user_roles", {
    connectionId,
    database,
    username,
    roles,
  });
}

export function mongoDropUser(
  connectionId: string,
  database: string,
  username: string,
): Promise<void> {
  return invoke("mongo_drop_user", { connectionId, database, username });
}

export function mongoListGridFsBuckets(
  connectionId: string,
  database: string,
): Promise<string[]> {
  return invoke("mongo_list_gridfs_buckets", { connectionId, database });
}

export function mongoListGridFsFiles(
  connectionId: string,
  database: string,
  bucket: string,
  search: string,
  skip: number,
  limit: number,
): Promise<MongoGridFsFile[]> {
  return invoke("mongo_list_gridfs_files", {
    connectionId,
    database,
    bucket,
    search,
    skip,
    limit,
  });
}

export function mongoUploadGridFsFile(
  connectionId: string,
  database: string,
  bucket: string,
  path: string,
  filename?: string,
): Promise<MongoGridFsFile> {
  return invoke("mongo_upload_gridfs_file", {
    connectionId,
    database,
    bucket,
    path,
    filename: filename ?? null,
  });
}

export function mongoDownloadGridFsFile(
  connectionId: string,
  database: string,
  bucket: string,
  id: unknown,
  destination: string,
): Promise<void> {
  return invoke("mongo_download_gridfs_file", {
    connectionId,
    database,
    bucket,
    id,
    destination,
  });
}

export function mongoDeleteGridFsFile(
  connectionId: string,
  database: string,
  bucket: string,
  id: unknown,
): Promise<void> {
  return invoke("mongo_delete_gridfs_file", {
    connectionId,
    database,
    bucket,
    id,
  });
}

export function mongoDropCollection(
  connectionId: string,
  database: string,
  name: string,
): Promise<void> {
  return invoke("mongo_drop_collection", { connectionId, database, name });
}

export function mongoAggregateDocuments(
  connectionId: string,
  database: string,
  collection: string,
  pipeline: string,
  limit: number,
): Promise<MongoDocumentPage> {
  return invoke("mongo_aggregate_documents", {
    connectionId,
    database,
    collection,
    pipeline,
    limit,
  });
}

export function mongoInsertDocuments(
  connectionId: string,
  database: string,
  collection: string,
  documents: string,
): Promise<number> {
  return invoke("mongo_insert_documents", {
    connectionId,
    database,
    collection,
    documents,
  });
}

export function mongoConsoleExecute(
  connectionId: string,
  database: string,
  script: string,
  confirmed: boolean,
): Promise<import("./types").MongoConsoleResponse> {
  return invoke("mongo_console_execute", {
    connectionId,
    database,
    script,
    confirmed,
  });
}
