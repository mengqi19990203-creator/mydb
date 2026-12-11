export type Driver = "sqlite" | "mysql" | "postgres" | "redis" | "mongodb";
export type ConnectionEnvironment = "" | "production" | "staging" | "development";
export type SslMode =
  | "disabled"
  | "preferred"
  | "required"
  | "verify-ca"
  | "verify-full";
export type SshAuth = "key" | "password";

export interface ConnectionConfig {
  id: string;
  name: string;
  driver: Driver;
  /** Driver flavor: `oceanbase` reuses the MySQL driver in MySQL mode. */
  flavor?: string;
  group: string;
  color: string;
  file: string;
  host: string;
  port: number;
  username: string;
  database: string;
  mongoAuthSource?: string;
  mongoUriMode?: boolean;
  mongoUri?: string;
  /** Redis topology: standalone (default), cluster or sentinel. */
  redisMode?: "standalone" | "cluster" | "sentinel";
  /** Redis Cluster seed nodes or Sentinel nodes, one host:port per line. */
  redisNodes?: string;
  /** Sentinel master name, only used in sentinel mode. */
  redisSentinelMaster?: string;
  sslMode: SslMode;
  sslCaPath: string;
  sslClientCertPath: string;
  sslClientKeyPath: string;
  sshEnabled: boolean;
  sshHost: string;
  sshPort: number;
  sshUsername: string;
  sshAuth: SshAuth;
  sshKeyPath: string;
  savePassword: boolean;
  saveSshPassword: boolean;
  saveSshKeyPassphrase: boolean;
  readOnly: boolean;
  environment?: ConnectionEnvironment;
  hasPassword: boolean;
  hasMongoUriSecret?: boolean;
  hasSshPassword: boolean;
  hasSshKeyPassphrase: boolean;
}

/** Result of `test_connection`; empty for drivers that cannot report it. */
export interface TestConnectionInfo {
  flavor: string;
  version: string;
}

export interface ConnectionGroupInfo {
  name: string;
  color: string;
  order: number;
  collapsed: boolean;
}

export interface ConnectionContext {
  database: string | null;
  schema: string | null;
}

export interface TableInfo {
  name: string;
  kind: "table" | "view" | string;
}

export interface DatabaseObjects {
  database: string;
  objects: TableInfo[];
}

export interface MongoCollectionInfo {
  name: string;
  kind: "collection" | "view" | "timeseries" | string;
}

export interface MongoDocumentPage {
  documents: Record<string, unknown>[];
  total: number;
  skip: number;
  limit: number;
  elapsedMs: number;
  truncated: boolean;
}

export interface MongoIndexInfo {
  name: string;
  keys: unknown;
  unique: boolean;
  sparse: boolean;
  expireAfterSeconds: number | null;
}

export interface MongoIndexSize {
  name: string;
  size: number;
}

export interface MongoUserInfo {
  username: string;
  database: string;
  roles: string[];
}

export interface MongoRoleInfo {
  name: string;
  database: string;
  builtin: boolean;
}

export interface MongoGridFsFile {
  id: unknown;
  filename: string;
  length: number;
  chunkSize: number;
  uploadDate: string;
  metadata: unknown;
}

export interface MongoTimeseriesInfo {
  timeField: string | null;
  metaField: string | null;
  granularity: string | null;
}

export interface MongoCollectionStats {
  namespace: string;
  kind: "collection" | "timeseries" | "view" | string;
  capped: boolean;
  count: number | null;
  size: number | null;
  storageSize: number | null;
  avgObjSize: number | null;
  nindexes: number | null;
  totalIndexSize: number | null;
  indexSizes: MongoIndexSize[];
  timeseries: MongoTimeseriesInfo | null;
  validator: unknown;
  readOnly: boolean | null;
}


export type SqlCheckSeverity = "error" | "warning" | "info";

export interface SqlCheckIssue {
  severity: SqlCheckSeverity;
  code: string;
  message: string;
  /// Absolute character offset in the editor document.
  from: number;
  to: number;
  /// 1-based position for display.
  line: number;
  column: number;
}

export interface SqlCheckResult {
  issues: SqlCheckIssue[];
  scope: "statement" | "tab" | "selection";
  checkedFrom: number;
  checkedTo: number;
  objectCheck: "available" | "unavailable";
  tokenCount: number;
  truncated: boolean;
}

export interface QueryResult {
  columns: string[];
  rows: unknown[][];
  rowsAffected: number;
  elapsedMs: number;
  truncated: boolean;
  isQuery: boolean;
}

export interface QueryEditColumn {
  resultName: string;
  sourceName: string;
  dataType: string;
  nullable: boolean;
  primaryKey: boolean;
  editable: boolean;
}

export interface QueryEditability {
  editable: boolean;
  reason: string | null;
  table: string | null;
  columns: QueryEditColumn[];
}

export interface CancelQueryResult {
  cancelled: boolean;
  message: string;
}

export interface ExplainResult {
  driver: Driver;
  flavor: string;
  statement: string;
  explainSql: string;
  format: "json" | "table" | "text";
  result: QueryResult;
}

export interface ColumnInfo {
  name: string;
  dataType: string;
  nullable: boolean;
  primaryKey: boolean;
  autoIncrement: boolean;
  defaultValue: string | null;
  comment?: string | null;
}

export interface ScopeTableColumns {
  name: string;
  kind: string;
  columns: ColumnInfo[];
}

export interface IndexInfo {
  name: string;
  columns: string[];
  unique: boolean;
  primary: boolean;
}

export interface ForeignKeyInfo {
  name: string;
  columns: string[];
  referencedTable: string;
  referencedColumns: string[];
  onDelete: string;
  onUpdate: string;
}

export interface ScopeForeignKey {
  table: string;
  name: string;
  columns: string[];
  referencedTable: string;
  referencedColumns: string[];
}

export interface TableStructure {
  columns: ColumnInfo[];
  indexes: IndexInfo[];
  foreignKeys: ForeignKeyInfo[];
  ddl: string;
}

export interface ErColumn {
  name: string;
  dataType: string;
  primaryKey: boolean;
}

export interface ErTable {
  name: string;
  kind: string;
  columns: ErColumn[];
}

export interface ErRelation {
  name: string;
  fromTable: string;
  fromColumns: string[];
  toTable: string;
  toColumns: string[];
}

export interface ErDiagram {
  tables: ErTable[];
  relations: ErRelation[];
}

export interface ImportPreview {
  columns: string[];
  rows: string[][];
  detectedDelimiter: string;
  format: string;
  /** Worksheet names for Excel imports; empty for CSV / JSON. */
  sheets?: string[];
  sheet?: string | null;
}

export interface ImportMapping {
  source: string;
  target: string | null;
}

export interface ImportOptions {
  delimiter: string | null;
  hasHeader: boolean;
  errorMode: "rollback" | "stop" | "skip" | string;
  emptyAsNull: boolean;
  /** Selected Excel worksheet; ignored for CSV / JSON. */
  sheet?: string | null;
}

export interface ImportFailure {
  row: number;
  message: string;
}

export interface ImportSummary {
  inserted: number;
  failed: number;
  skipped: number;
  elapsedMs: number;
  cancelled: boolean;
  rolledBack: boolean;
  failures: ImportFailure[];
}

export interface ImportProgress {
  operationId: string | null;
  processed: number;
  inserted: number;
  failed: number;
  total: number | null;
  message: string;
}

export interface DatabaseDocsSnapshot {
  tables: DocsTable[];
  failures: DocsFailure[];
  truncated: boolean;
}

export interface DocsTable {
  name: string;
  kind: string;
  structure: TableStructure;
}

export interface DocsFailure {
  name: string;
  error: string;
}

export interface ObjectVariant {
  id: string;
  label: string;
}

export interface ExportObject {
  kind: string;
  name: string;
}

export interface DatabaseExportOptions {
  includeStructure: boolean;
  includeData: boolean;
  includeDrops: boolean;
  createDatabase: boolean;
  removeDefiner: boolean;
  rowsPerInsert: number;
  useTransaction: boolean;
}

export interface DatabaseExportProgress {
  operationId: string | null;
  phase: string;
  objectName: string;
  objectIndex: number;
  objectTotal: number;
  rows: number;
  bytes: number;
  message: string;
}

export interface DatabaseExportFailure {
  kind: string;
  name: string;
  message: string;
}

export interface DatabaseExportSummary {
  path: string;
  objectCount: number;
  tableCount: number;
  rows: number;
  bytes: number;
  failures: DatabaseExportFailure[];
  warnings: string[];
}

export interface XlsxExportSummary {
  path: string;
  rows: number;
  sheetName: string;
  bytes: number;
}

export interface ScriptOptions {
  stopOnError: boolean;
  useTransaction: boolean;
}

export interface SqlFileStatementPreview {
  index: number;
  line: number;
  preview: string;
  kind: string;
}

export interface SqlFileViolation {
  index: number;
  line: number;
  preview: string;
  message: string;
}

export interface SqlFilePreview {
  path: string;
  bytes: number;
  statementCount: number;
  statements: SqlFileStatementPreview[];
  violationCount: number;
  violations: SqlFileViolation[];
  readOnly: boolean;
}

export interface SqlScriptFailure {
  index: number;
  line: number;
  preview: string;
  message: string;
}

export interface SqlScriptSummary {
  path: string;
  total: number;
  succeeded: number;
  failed: number;
  skipped: number;
  rowsAffected: number;
  elapsedMs: number;
  rolledBack: boolean;
  cancelled: boolean;
  failures: SqlScriptFailure[];
  notes: string[];
}

export interface SqlScriptProgress {
  operationId: string | null;
  index: number;
  total: number;
  line: number;
  preview: string;
  status: "running" | "success" | "failed";
  rowsAffected: number;
  elapsedMs: number;
  error: string | null;
}

export interface TableSort {
  column: string;
  direction: "asc" | "desc";
}

export interface PendingTableChange {
  kind: "delete" | "update" | "insert";
  keys: ColumnValue[];
  changes: ColumnValue[];
  values: ColumnValue[];
  singleRow: boolean;
}

export interface RowDetailField {
  name: string;
  value: unknown;
  type?: string;
  nullable?: boolean;
  primaryKey?: boolean;
  autoIncrement?: boolean;
  comment?: string | null;
  hidden?: boolean;
  modified?: boolean;
  editable?: boolean;
  disabledReason?: string;
  binary?: boolean;
}

export interface TableChangeResult {
  applied: number;
}

export interface ConditionalUpdateRequest {
  connectionId: string;
  table: string;
  database?: string;
  schema?: string | null;
  column: string;
  value: unknown;
  useNull: boolean;
  whereClause: string;
}

export interface ConditionalUpdatePreview {
  count: number;
  sql: string;
}

export interface ConditionalUpdateResult {
  affected: number;
  sql: string;
}

export interface SchemaApplyResult {
  applied: number;
  total: number;
  failedAt: number | null;
  error: string | null;
  rolledBack: boolean;
  cancelled: boolean;
  elapsedMs: number;
}

export interface SchemaApplyProgress {
  operationId: string | null;
  index: number;
  total: number;
  preview: string;
  status: "running" | "success" | "failed";
  error: string | null;
}

export interface BackupSchedule {
  kind: "hourly" | "daily" | "weekly";
  intervalHours: number;
  hour: number;
  minute: number;
  weekday: number;
}

export interface BackupJob {
  id: string;
  name: string;
  connectionId: string;
  connectionName: string;
  connectionAvailable: boolean;
  database: string | null;
  schema: string | null;
  includeStructure: boolean;
  includeData: boolean;
  includeDrops: boolean;
  tableMode: "all" | "include" | "exclude";
  tablePattern: string;
  outputDir: string;
  filenameTemplate: string;
  enabled: boolean;
  schedule: BackupSchedule;
  retention: number;
  nextRun: string | null;
  lastRun: string | null;
  lastStatus: string | null;
  lastError: string | null;
  missed: boolean;
}

export interface BackupRun {
  id: string;
  jobId: string;
  jobName: string;
  connectionId: string;
  connectionName: string;
  startedAt: string;
  finishedAt: string;
  status: "success" | "failed" | "cancelled" | "running" | string;
  path: string;
  bytes: number;
  rows: number;
  tables: number;
  error: string | null;
}

export interface BackupRunSummary {
  run: BackupRun;
  nextRun: string | null;
}

export type RestoreSourceKind = "sql" | "nb3" | "sqlite" | "mongo-dump";

export interface RestoreRecord {
  id: string;
  connectionId: string;
  connectionName: string;
  sourcePath: string;
  sourceKind: RestoreSourceKind | string;
  startedAt: string;
  finishedAt: string | null;
  status: "running" | "success" | "failed" | "cancelled" | string;
  applied: number;
  total: number | null;
  nextIndex: number;
  canResume: boolean;
  error: string | null;
  safetyBackup: string | null;
}

export interface RestoreSourceObject {
  name: string;
  kind: string;
  rows: number | null;
}

export interface RestoreSourcePreview {
  path: string;
  kind: RestoreSourceKind | string;
  driver: string;
  sizeBytes: number;
  statementCount: number | null;
  totalRows: number | null;
  database: string | null;
  schema: string | null;
  sourceDriver: string | null;
  objects: RestoreSourceObject[];
  warnings: string[];
}

export interface RestoreOptions {
  stopOnError: boolean;
  useTransaction: boolean;
  dropExisting: boolean;
  restoreIndexes: boolean;
  batchSize: number;
}

export interface RestoreProgress {
  operationId: string | null;
  stage: string;
  message: string;
  object: string | null;
  index: number;
  total: number | null;
  elapsedMs: number;
}

export interface RestoreSummary {
  record: RestoreRecord;
  warnings: string[];
}

export interface MongoDumpSummary {
  path: string;
  database: string;
  collections: number;
  documents: number;
  bytes: number;
}

export interface SqliteBackupSummary {
  path: string;
  bytes: number;
}

export interface GeneratorColumn {
  name: string;
  generator: string;
  enabled: boolean;
  nullPercent: number;
  sequenceStart: number;
  sequenceStep: number;
  minNumber: number;
  maxNumber: number;
  decimals: number;
  textMin: number;
  textMax: number;
  charset: "alpha" | "numeric" | "alphanumeric" | string;
  regex: string;
  dateFrom: string;
  dateTo: string;
  boolPercent: number;
  fixedValue: string;
}

export interface GenerateRequest {
  table: string;
  columns: GeneratorColumn[];
  count: number;
  seed: number;
  batchSize: number;
  operationId?: string | null;
}

export interface GeneratePreview {
  columns: string[];
  rows: unknown[][];
  warnings: string[];
}

export interface GenerateSummary {
  inserted: number;
  generated: number;
  elapsedMs: number;
  cancelled: boolean;
}

export interface GenerateProgress {
  operationId: string | null;
  phase: string;
  generated: number;
  inserted: number;
  total: number;
  message: string;
}

export interface ServerMetric {
  label: string;
  value: string;
}

export interface ServerOverview {
  driver: string;
  version: string;
  currentUser: string;
  currentDatabase: string;
  metrics: ServerMetric[];
  sampledAt: string;
  maxConnections: number | null;
  connectionUsagePercent: number | null;
  databaseSizeBytes: number | null;
  tableCount: number | null;
  qps: number | null;
  cacheHitPercent: number | null;
  activeSessions: number | null;
  idleSessions: number | null;
  topTables: ServerTopTable[];
}

export interface ServerTopTable {
  name: string;
  totalBytes: number;
  dataBytes: number;
  indexBytes: number;
}

export interface ServerUser {
  name: string;
  host: string;
  attributes: ServerMetric[];
}

export interface ServerUserDetail {
  name: string;
  host: string;
  grants: string[];
  memberships: string[];
  privileges: ServerMetric[];
  notes: string[];
}

export interface ServerProcess {
  id: string;
  user: string;
  database: string;
  state: string;
  timeSeconds: number;
  info: string;
}

export type InfoFieldKind = "text" | "bytes" | "count" | "duration" | "status";

export interface InfoField {
  label: string;
  value: string;
  kind?: InfoFieldKind;
  hint?: string;
}

export interface InfoSection {
  id: string;
  title: string;
  fields: InfoField[];
  error?: string;
  note?: string;
}

export interface ServerInfo {
  driver: Driver | string;
  connectionName: string;
  target: string;
  scope: string;
  readOnly: boolean;
  generatedAt: string;
  sections: InfoSection[];
}

export interface ObjectInfo {
  driver: Driver | string;
  kind: string;
  name: string;
  scope: string;
  generatedAt: string;
  sections: InfoSection[];
}

export interface ScopeSearchHit {
  database: string | null;
  schema: string | null;
  name: string;
  kind: string;
  column: string | null;
  owner: string | null;
}

export type StructureSearchMatch = "name" | "comment" | "tableComment";

export interface StructureSearchHit {
  schema: string | null;
  tableName: string;
  tableType: string;
  columnName: string | null;
  columnComment: string | null;
  tableComment: string | null;
  matchedIn: StructureSearchMatch[];
}

export interface DatabaseSearchRowHit {
  table: string;
  columns: string[];
  row: unknown[];
  matchedColumns: string[];
  filter: string;
}

export interface DatabaseSearchTableGroup {
  table: string;
  tableType: string;
  rows: DatabaseSearchRowHit[];
  truncated: boolean;
}

export interface DatabaseSearchError {
  table: string;
  message: string;
}

export interface DatabaseSearchResult {
  groups: DatabaseSearchTableGroup[];
  errors: DatabaseSearchError[];
  scanned: number;
  truncated: boolean;
}

export interface TransferTable {
  sourceTable: string;
  targetTable: string;
}

export interface TransferOptions {
  mode: "append" | "upsert" | "truncate";
  createMissing: boolean;
}

export interface TransferFailure {
  table: string;
  message: string;
}

export interface TransferResult {
  tables: number;
  rows: number;
  failures: TransferFailure[];
  warnings: string[];
  cancelled: boolean;
}

export interface TransferProgress {
  operationId: string | null;
  table: string;
  tableIndex: number;
  tableTotal: number;
  rows: number;
  message: string;
}

export interface ColumnChange {
  name: string;
  sourceType: string;
  targetType: string;
  details: string[];
  suggestedSql: string | null;
}

export interface SchemaTableDiff {
  name: string;
  status: "same" | "changed" | "onlySource" | "onlyTarget";
  sourceRows: number | null;
  targetRows: number | null;
  addedColumns: string[];
  missingColumns: string[];
  changedColumns: ColumnChange[];
  addedIndexes: string[];
  extraIndexes: string[];
  changedIndexes: string[];
  addedForeignKeys: string[];
  extraForeignKeys: string[];
  changedForeignKeys: string[];
  sql: string[];
  warnings: string[];
}

export interface SchemaDiff {
  sourceLabel: string;
  targetLabel: string;
  sameCount: number;
  changedCount: number;
  onlySourceCount: number;
  onlyTargetCount: number;
  tables: SchemaTableDiff[];
  sql: string;
  warnings: string[];
}

export interface RowChange {
  status: "added" | "updated" | "removed";
  key: string;
  changedColumns: string[];
}

export interface TableDataDiff {
  sourceLabel: string;
  targetLabel: string;
  sourceTable: string;
  targetTable: string;
  keyColumns: string[];
  comparedColumns: string[];
  skippedColumns: string[];
  sourceOnlyColumns: string[];
  targetOnlyColumns: string[];
  insertCount: number;
  updateCount: number;
  deleteCount: number;
  sameCount: number;
  sourceTotal: number;
  targetTotal: number;
  truncated: boolean;
  changes: RowChange[];
  changesTruncated: boolean;
  statements: string[];
  sql: string;
  warnings: string[];
}

export interface ColumnValue {
  column: string;
  value: unknown;
}

export interface SqlFileEntry {
  path: string;
  name: string;
  isDir: boolean;
  size: number;
  modifiedMs: number | null;
}

export interface SqlFileContent {
  contents: string;
  size: number;
  modifiedMs: number | null;
}

export interface SqlFileStat {
  exists: boolean;
  size: number;
  modifiedMs: number | null;
}

export interface SqlFileSearchHit {
  path: string;
  name: string;
  line: number;
  preview: string;
}

export interface SqlFileSearchResult {
  hits: SqlFileSearchHit[];
  scannedFiles: number;
  truncated: boolean;
}

export interface TableRows {
  columns: ColumnInfo[];
  rows: unknown[][];
  total: number;
  offset: number;
  limit: number;
}

export interface HistoryEntry {
  id: string;
  connectionId: string;
  connectionName: string;
  sql: string;
  executedAt: string;
  elapsedMs: number;
  success: boolean;
  error: string | null;
}

export interface RedisKeyEntry {
  key: string;
  keyType: string;
  ttl: number;
}

export interface RedisScanResult {
  keys: RedisKeyEntry[];
  scanned: number;
  truncated: boolean;
  cursor: number;
}

export interface RedisHashEntry {
  field: string;
  value: string;
}

export interface RedisListEntry {
  index: number;
  value: string;
}

export interface RedisZsetEntry {
  member: string;
  score: number;
}

export interface RedisKeyDetail {
  key: string;
  keyType: string;
  ttl: number;
  value: string;
  truncated: boolean;
  hash: RedisHashEntry[];
  listEntries: RedisListEntry[];
  setMembers: string[];
  zsetEntries: RedisZsetEntry[];
}

export interface RedisCommandResult {
  output: string;
  elapsedMs: number;
  truncated: boolean;
}

export interface RedisDatabaseInfo {
  index: number;
  keys: number | null;
}

export interface RedisDatabases {
  databases: RedisDatabaseInfo[];
  count: number;
  cluster: boolean;
}

export interface RedisSlowlogEntry {
  id: number;
  timestamp: number;
  durationMicros: number;
  command: string;
  clientAddr: string | null;
  clientName: string | null;
}

export interface MongoConsoleOutcome {
  index: number;
  statement: string;
  kind: "documents" | "document" | "scalar" | "values" | "write" | "empty" | string;
  database: string;
  collection: string | null;
  documents: Record<string, unknown>[];
  values: unknown[];
  elapsedMs: number;
  truncated: boolean;
  error: string | null;
  message: string | null;
  warnings: string[];
}

export interface MongoConsoleConfirmation {
  index: number;
  database: string;
  collection: string;
  method: string;
  reason: string;
  estimatedCount: number | null;
  preview: string;
}

export interface MongoConsoleResponse {
  outcomes: MongoConsoleOutcome[];
  confirmations: MongoConsoleConfirmation[];
  database: string;
  refreshCollections: boolean;
  error: string | null;
  errorIndex: number | null;
}

// J-03 未提交工作与事务中心：跨标签聚合的会话内状态条目。

export interface UnsavedTransactionItem {
  kind: "transaction";
  tabId: string;
  title: string;
  connectionName: string;
  scope: string;
  startedAt: number | null;
  busy: boolean;
}

export interface UnsavedTableDataItem {
  kind: "table";
  tabId: string;
  title: string;
  table: string;
  connectionName: string;
  scope: string;
  count: number;
  submitBlockedReason: string;
}

export interface UnsavedSqlFileItem {
  kind: "sql-file";
  tabId: string;
  title: string;
  filePath: string;
  connectionName: string;
}

export interface UnsavedRunningQueryItem {
  kind: "running";
  tabId: string;
  title: string;
  connectionName: string;
  scope: string;
  startedAt: number | null;
  stopping: boolean;
  cancellable: boolean;
}

export type UnsavedWorkItem =
  | UnsavedTransactionItem
  | UnsavedTableDataItem
  | UnsavedSqlFileItem
  | UnsavedRunningQueryItem;

export interface UnsavedWorkCounts {
  transactions: number;
  tableData: number;
  sqlFiles: number;
  running: number;
}
