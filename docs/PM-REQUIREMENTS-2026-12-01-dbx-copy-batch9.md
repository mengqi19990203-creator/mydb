# mydb 需求文档 — DBX 复制批次 9（2026-12-01）

## 文档信息

| 项 | 内容 |
|---|---|
| 文档编号 | PM-REQUIREMENTS-2026-12-01-dbx-copy-batch9 |
| 日期 | 2026-12-01 |
| 角色 | AI 产品经理（mydb 第三次上线） |
| mydb 基线 | `9cd5966`（v0.13.0）+ 2026-12-01 `[Unreleased]` 工作区（含 J-01 右侧工作台等并行改动） |
| DBX 参考 | `t8y2/dbx` @ `11fa53a657055addbb4b53528e4508c875b8ea1c`（`main` 分支快照，包版本 0.6.76；观察到的较新 tag 为 `0.6.77-beta.20261130.1`） |
| 授权边界 | 用户 2026-12-01 明确授权：可完整复制 DBX 功能甚至代码，取代此前“仅参考、不得复制源码”的限制 |
| 本批数量 | 5 项（B9-01 ~ B9-05） |
| 写入范围 | 本文件是本次任务唯一允许的写入；不改源码、CHANGELOG、BACKLOG、README、版本号、构建产物或 git 状态，不提交、不打包、不运行 npm/cargo 构建 |

> 行号说明：文中 mydb 行号基于 2026-12-01 当前工作区（包含尚未提交的 J-01 改动）；J-01 合入或后续改动后行号可能平移，实施时以函数名/符号名为准。DBX 行号基于上述 commit 的 `main` 分支快照。

---

## 0. 总览

### 0.1 执行摘要

本批从 `docs/PM-REQUIREMENTS-2026-11-30-dbx-parity.md` 的 P1 批次和明确低风险的 P2 条目中，选出 5 项在 mydb 当前版本中**确实缺失**、且可以在 1 个开发会话左右完成的功能：

1. **B9-01 WHERE 条件批量更新**：补齐“按条件更新整表匹配行”的能力。当前只有“批量设置值”作用于当前页选中的已加载行，跨页/全表更新只能手写 UPDATE，且没有影响行数预估。
2. **B9-02 查询历史保留上限与单条删除**：当前历史上限硬编码 100 条，只能全部清空。补齐保留条数设置、单条删除、按连接清理，并给历史文件写入加锁，避免并发丢记录。
3. **B9-03 数据库内容 / 结构搜索**：当前全局搜索只查对象名和字段名，且明确不查表数据。补齐表/字段注释搜索与表数据内容搜索，命中后直接打开带筛选的表数据或聚焦字段的表结构。
4. **B9-04 查询结果自动刷新与表格快照 PNG**：当前结果只能手动重跑、只能导出 CSV/JSON。补齐结果定时静默刷新（不写历史）和把当前结果渲染为 PNG 快照（复制/保存）。
5. **B9-05 Redis Slowlog 只读面板**：当前 Redis 只能看 key 和执行原始命令，没有结构化的慢日志。补齐 `SLOWLOG GET` 的可排序表格、详情与只读模式放行。

5 项相互独立，均可单独交付；B9-01、B9-03 价值最高，B9-02 风险最低，B9-04、B9-05 作为体验补强。

### 0.2 总览表

| 编号 | 名称 | 优先级 | DBX 来源 | 复制方式 | 预计改动面 | 依赖关系 | 建议实施顺序 |
|---|---|---|---|---|---|---|---|
| B9-01 | WHERE 条件批量更新（影响行数预估 + SQL 预览确认） | P1 | `crates/dbx-sql-data/src/data_grid_sql.rs`、`apps/desktop/src/components/grid/DataGridBulkEditDialog.vue`、`DataGrid.vue`、`DataGridSqlPreviewDialog.vue` | 部分参考（MySQL SQL 构造器可近直接移植；PostgreSQL/SQLite 重写；对话框用 mydb 组件重写） | 中：新增 1 个对话框 + `TableDataView` 接入；Rust 命令与 SQL 构造；无驱动 trait 变更 | 无；复用 `FilterBuilderDialog`、`sql-literal.ts`、`ensure_writable` | 1 |
| B9-02 | 查询历史保留上限 + 单条删除 + 按连接清理 | P1 | `crates/dbx-core/src/persistence/history.rs`、`src-tauri/src/commands/history.rs`、`src-tauri/src/commands/app_settings.rs`、`apps/desktop/src/composables/useHistoryRetentionSetting.ts` | 直接移植（存储与命令逻辑）+ 部分参考（设置 UI 重写） | 小：`history.rs`、`commands/history.rs`、新设置存储、`HistoryList.vue`、`RightDock.vue`、`SettingsDialog.vue` | 依赖 J-01 右侧工作台（当前工作区已存在，未提交）；若不等待 J-01，可先改 `HistoryPanel.vue` 旧入口，但不建议 | 2 |
| B9-03 | 数据库内容 / 结构搜索 | P1 | `crates/dbx-sql-data/src/database_search_sql.rs`、`database_structure_search_sql.rs`、`database_search_columns_sql.rs`、`apps/desktop/src/lib/database/databaseSearch.ts`、`databaseStructureSearch.ts`、`components/search/DatabaseSearchPanel.vue` | 部分参考（SQL 生成器与命中映射移植改写；面板重写） | 大：Rust 搜索命令 + 新对话框 + 命中跳转；预计 2~2.5 个会话 | 无硬依赖；复用现有 `openLinkedTable` 与 `TableStructureView` 聚焦 | 3 |
| B9-04 | 查询结果自动刷新 + 表格快照 PNG | P2 | `apps/desktop/src/composables/useDataGridAutoRefresh.ts`、`components/common/AutoRefreshControl.vue`、`lib/gridSnapshot/gridSnapshot.ts`、`GridSnapshotDialog.vue`、`lib/codeSnapshot/codeSnapshot.ts` | 部分参考（自动刷新逻辑可移植；快照渲染与 PNG 导出移植后适配；对话框重写） | 中：`App.vue` 计时器与执行入口、`QueryWorkspace.vue` 工具栏、`ResultGrid.vue` 快照数据、新快照对话框、`execute_query` 历史开关、新前端依赖 | 无；与 B9-02 的“历史污染”问题相关，但不依赖 B9-02 | 4 |
| B9-05 | Redis Slowlog 只读面板 | P2 | `apps/desktop/src/components/redis/RedisSlowlogPanel.vue`、`src-tauri/src/commands/redis_cmd.rs`、`crates/dbx-core/src/query/redis_ops.rs`、`crates/dbx-driver-redis/src/lib.rs` | 重写（面板）；部分参考（解析结构与命令形状） | 小到中：`commands/redis.rs`、`redis_client.rs`、`api.ts`、`types.ts`、`RedisWorkspace.vue` 新对话框 | 无 | 5 |

### 0.3 建议实施顺序

**B9-01 → B9-02 → B9-03 → B9-04 → B9-05**

- B9-01 放第一：需求最刚、DBX 有可复用 SQL 构造器、改动集中在一个表数据视图，能最快形成可感知价值。
- B9-02 放第二：改动最小、风险最低，且 J-01 刚把历史搬到右侧工作台，趁热补齐删除/保留上限最自然；同时为 B9-04 的“静默刷新不写历史”建立正确语义。
- B9-03 放第三：工作量最大，需要新的搜索命令与对话框；放在前两项之后可避免同时改 `App.vue` 与 `search.rs` 的冲突。
- B9-04、B9-05 放最后：都是体验增强，互不依赖；如果只剩一个会话，优先 B9-04（使用频率高于 Redis 慢日志）。

如果只做一项：选 **B9-01**。如果只做两项且追求最大价值：选 **B9-01 + B9-03**（B9-02 虽然小，但价值密度低于数据库搜索）。

### 0.4 与现有需求 / 未发布改动的去重

本批**不重复**以下已存在于 `[Unreleased]` 或 J-01 的能力：

- 右侧工作台 / 服务器页 / 对象页 / 会话页 / 首页工作区（J-01）。
- 高级复制、单元格详情、SQL 格式化、AI 流式与 AI 设置、未保存工作中心。
- 全局搜索对话框：当前只搜索对象名与字段名，**不搜索表数据、不搜索注释**；B9-03 是新增“结构 + 数据”搜索对话框，不替换也不重写现有全局搜索。
- 表数据“批量设置值…”：仅作用于当前页已选中行并进入待提交缓冲区；B9-01 是“按 WHERE 条件更新所有匹配行”，两者互补，入口和语义需明确区分。
- 查询结果“固定”：只在内存中保留最多 10 个结果，供对比/导出使用；B9-04 的 PNG 快照是导出能力，不替代固定。
- Redis 命令控制台：可以在可写连接上手动执行 `SLOWLOG GET`，但没有结构化解析、排序、详情、只读放行与集群提示；B9-05 补齐这些。

### 0.5 通用实施约束

1. 每个条目的代码改动完成后，必须写入 `CHANGELOG.md` 的 `[Unreleased]`（按新增/修复/优化/内部归类），不提升版本号。
2. 不自动提交、不打包、不覆盖 `/Applications/mydb.app`；仅在用户明确说“更新app/合并代码”时执行。
3. 前端检查：`npm run check`；Rust 检查：`. "$HOME/.cargo/env" && cd src-tauri && cargo test`。
4. 新增 Rust 命令必须同时在 `src-tauri/src/commands/mod.rs` 导出，并在 `src-tauri/src/lib.rs` 的 `invoke_handler` 中注册；新增命令模块需在 `mod.rs` 声明。
5. 新增 TypeScript 类型放 `src/lib/types.ts`；Rust 返回结构统一 `#[serde(rename_all = "camelCase")]`。
6. 不新增数据库驱动、不引入 Web/Docker/MCP/CLI/插件体系、不做完整国际化；所有 UI 文案保持中文，复用现有 `modal`、`button`、`Icon`、`ConfirmDialog`、`toast` 样式。
7. 所有写操作必须经过现有的只读连接拦截；所有搜索/预览/刷新类查询必须只读，不得产生副作用。
8. 错误必须回传具体原因；不得吞掉后端错误或伪装成功。
9. 新增依赖需在 `package.json` / `Cargo.toml` 中显式声明并说明许可证；优先复用已有依赖。
10. 每个条目至少包含 Rust 侧单元测试（SQL 构造、解析、保留策略）或前端可复现的手工验收步骤；纯 UI 条目必须给出 `examples/demo.db` 验收路径。

### 0.6 Apache-2.0 合规总则

DBX 采用 Apache-2.0。复制代码时需履行以下义务，实施批次必须逐项落实：

1. **保留许可证与版权声明**：mydb 根目录已有 `LICENSE`（Apache-2.0）；复制 DBX 代码的文件若带版权头，必须原样保留；新增 `NOTICE` 文件，写明“Portions derived from DBX (https://github.com/t8y2/dbx), Copyright ... , licensed under Apache-2.0”，并列出被移植的文件。
2. **标注修改**：所有包含 DBX 派生代码的文件，在文件头加一行注释，例如 `// Portions derived from DBX (Apache-2.0); modified for mydb.`，并在 `NOTICE` 中登记。
3. **不得使用 DBX 商标与品牌资产**：不得复制 DBX 名称、Logo、图标、截图、赞助商素材、About 页面文案；UI 一律使用 mydb 自己的文案与组件。
4. **不得引入专有依赖**：DBX 的 JDBC/JAR、Oracle/Dameng 等专有驱动分支不进入 mydb；只保留 SQLite/MySQL/PostgreSQL 可移植部分。
5. **README 表述必须同步修改**：`README.md` 第 294 行当前写明“本项目为独立实现，不包含 DBX 源码”。一旦本批任何条目直接复制 DBX 代码，实施批次必须更新该表述，改为“包含基于 DBX（Apache-2.0）移植/改写的部分，详见 NOTICE”，并保留对 DBX 的署名。该修改由实施批次完成，PM 文档不直接改 README。
6. **CHANGELOG 记录来源**：在 `[Unreleased]` 对应条目中注明“部分实现移植自 DBX（Apache-2.0）”，便于追溯。
7. **第三方依赖**：B9-04 新增 `dom-to-image-more`（MIT），需在 NOTICE/依赖说明中保留其许可证；不得把其代码内联进 mydb 源文件。

---

## 1. B9-01 WHERE 条件批量更新

| 项 | 内容 |
|---|---|
| 编号 | B9-01 |
| 原标题 | P1-2 WHERE 条件批量更新 |
| 优先级 | P1 |
| 预估 | 1~1.5 个开发会话 |
| 依赖 | 无；复用 `FilterBuilderDialog.vue`、`src/lib/sql-literal.ts`、`ensure_writable`、驱动现有 `execute` |
| 复制方式 | 部分参考 / 部分移植 |
| 去重 | 与现有“批量设置值…”不同；后者只改当前页选中行，本项按 WHERE 更新所有匹配行 |

### 1.1 用户问题与场景

用户维护生产数据时经常需要“把满足某条件的整批行改成同一个值”，例如：

- 把 `orders` 中 `status = 'pending'` 且 `created_at < '2026-01-01'` 的订单全部标记为 `status = 'closed'`。
- 把 `users` 中 `vip_level = 0` 且 `last_login < '2025-01-01'` 的用户批量设为 `active = 0`。
- 数据修复时按某个业务条件把某列统一置为 NULL 或固定值。

当前 mydb 只能：

1. 在当前页勾选若干行，点“批量设置值…”，把值写入待提交缓冲区，再提交；跨页/全表匹配行需要逐页操作。
2. 手写 `UPDATE ... WHERE ...` SQL，在查询标签执行；没有影响行数预估、没有确认步骤，容易误伤全表。

DBX 的“条件批量更新”提供了完整闭环：选择列与新值、选择条件来源（当前筛选/条件构造器/手写 WHERE）、预览影响行数、生成 SQL、确认后执行。mydb 应补齐同等能力。

### 1.2 现状核对（mydb）

- `src/components/TableDataView.vue`（4525 行）：
  - 表格工具栏约第 3346 行；多选操作条约第 3600 行；“批量设置值…”按钮约第 3623 行。
  - `BatchSetDialog` 引入于第 13 行，使用于第 4102 行；`ChangePreviewDialog` 引入于第 14 行，使用于第 4110 行。
  - `BatchSetDialog.vue` 的 props 只有 `open / columns / selectedCount`，emit `apply(column, value, useNull)`；语义是“将应用到当前选中的 N 行，先进入待提交缓冲区”，见其模板文案。
  - 待提交变更：`pendingDeletes` 第 237 行、`pendingInserts` 第 238 行、`buildPendingChanges()` 第 2900 行、`buildPendingSql()` 第 2949 行、`submitPendingChanges()` 第 3027 行。
  - 过滤能力已存在：`appliedFilter` 第 211 行、`filterDraft` 第 210 行；`FilterBuilderDialog` 使用于第 4135 行，emit `apply(filter: string)`；过滤器构造器支持 `= <> > >= < <= LIKE NOT LIKE IS NULL IS NOT NULL`，条件之间固定 `AND`，并按驱动生成带引号的 SQL 片段（见 `src/components/FilterBuilderDialog.vue` 的 `preview`）。
  - 表名限定：`tableIdentifier()` 第 1961 行，调用 `qualifiedSqlName(driverKind, table, database, schema)`。
  - 行级写操作已有只读拦截：`update_table_row` / `insert_table_row` / `delete_table_row` 均调用 `ensure_writable`（见 `src-tauri/src/commands/data.rs` 第 111/129/143 行）。
- `src/components/ChangePreviewDialog.vue`：只展示 `statements: string[]` 的 SQL 文本，支持复制与提交；**没有影响行数、没有行级差异、没有条件作用域概念**。
- `src/lib/api.ts`：`applyTableChanges` 第 411 行，仅接收 `changes: PendingTableChange[]`；没有条件更新命令。
- `src-tauri/src/commands/data.rs`：`apply_table_changes` 第 93 行；`sql_literal` 第 1054 行；`escape_sql_string` 第 1070 行。没有 `preview_conditional_update` / `apply_conditional_update`。
- `src-tauri/src/db/driver.rs`：`apply_table_changes` 第 307 行；各驱动实现 `mysql.rs` 第 855 行、`postgres.rs` 第 816 行、`sqlite.rs` 第 672 行；均按主键逐行拼 SQL/绑定参数，没有条件批量更新入口。

**结论**：mydb 目前完全没有 WHERE 条件批量更新；需要新增对话框、预览/执行命令和 SQL 构造。

### 1.3 期望行为（可验收）

1. **入口**：在表数据工具栏“批量设置值…”旁新增“条件批量更新…”。仅当满足以下条件时可用：
   - 连接不是只读；
   - 表是普通表（不是视图/物化视图）；
   - 表有主键（用于风险提示与条件构造，不要求用户逐行选主键）；
   - 至少存在一个可编辑列。
   不满足时按钮禁用并在 tooltip 中说明原因。
2. **对话框字段**：
   - 顶部显示“连接 / 库 / 模式 / 表”；
   - “要修改的字段”下拉：只列出非主键、非只读的列；
   - “新值”输入框（多行），加“设置为 NULL”开关；勾选 NULL 时值输入禁用；
   - “更新范围”三选一：
     - **当前筛选**：当 `appliedFilter` 非空时可用，显示当前 WHERE 原文，只读；
     - **条件构造器**：复用 `FilterBuilderDialog` 的条件行（列/操作符/值，AND 连接），允许增删条件；
     - **手写 WHERE**：多行文本，直接作为 `WHERE (...)` 条件。
3. **预览影响行数**：点击“预览影响行数”执行 `SELECT COUNT(*) FROM <qualified table> WHERE (<where>)`，显示“将影响 N 行”。当条件、字段或值变化后，旧计数标记为过期（stale），必须重新预览才能提交。
4. **SQL 预览**：对话框内可展开“查看 SQL”，显示生成的 `UPDATE <qualified table> SET <column> = <literal> WHERE (<where>)`；支持复制。SQL 只用于预览/复制，实际执行由后端重新构造，不直接执行前端字符串。
5. **空条件保护**：WHERE 为空或仅空白时禁止预览与提交；`WHERE 1=1` 等恒真条件允许，但确认对话框必须显著显示影响行数与“全表更新”警示。
6. **提交确认**：点击“执行更新”后弹出确认对话框，内容包含：连接、表、字段、新值摘要、影响行数、WHERE 原文；确认后才执行。影响行数 > 1000 时确认按钮文案改为“仍然更新 N 行”，并增加红色警示。
7. **执行**：后端在一个 `UPDATE` 语句中完成；返回 `rowsAffected`；成功后关闭对话框、刷新当前表数据（保留当前筛选/排序/分页尽量不跳页），toast 显示“已更新 N 行”；失败时保留对话框并显示完整错误，不修改本地待提交缓冲区。
8. **值类型**：
   - NULL 开关优先；
   - 数值列：前端按 `ColumnInfo.dataType` 把输入解析为数字后发送；解析失败时禁止提交并提示；
   - 布尔列：接受 `true/false/1/0`，按驱动生成 `TRUE/FALSE` 或 `1/0`；
   - 文本/日期/时间列：按字符串发送，后端按驱动转义为字面量；
   - 二进制/BLOB 列：不出现在字段下拉中。
9. **只读与安全**：只读连接禁用入口；后端再次调用 `ensure_writable` 与 SQL 只读守卫（生成的是 UPDATE，只读连接必然拒绝）；不允许 `WHERE` 子句包含多条语句（分号后还有内容直接拒绝）。
10. **键盘与无障碍**：`⌘/Ctrl+Enter` 执行，`Esc` 关闭；对话框 `role="dialog"`、`aria-modal="true"`，焦点落在字段下拉；错误文本使用 `role="alert"`。

### 1.4 DBX 源码落点与移植说明

| DBX 文件/符号 | 位置 | 处理方式 |
|---|---|---|
| `crates/dbx-sql-data/src/data_grid_sql.rs` — `DataGridConditionalUpdateSqlOptions` | 约第 392 行 | 参考其字段设计：`database_type / identifier_quote / table_meta / column_name / value / where_input`；mydb 可简化为 `driver / table / column / value / where` |
| 同文件 — `build_data_grid_count_sql` | 第 1327 行 | 移植计数思路：`SELECT COUNT(*) AS cnt FROM <qualified table> WHERE (<predicate>)`；mydb 直接复用自身 `qualifiedSqlName` + 条件文本 |
| 同文件 — `build_data_grid_conditional_update_sql` | 第 1352 行 | **只移植 MySQL 分支**（第 1356 行的 `if options.database_type != Some(DatabaseType::Mysql) { return None; }` 证明 DBX 也只支持 MySQL）；PostgreSQL/SQLite 需按各自引号与字面量规则重写 |
| 同文件 — `format_grid_save_sql_literal` | 第 3296 行 | 参考其“空字符串在非文本可空列保存为 NULL”的约定；mydb 用显式 NULL 开关替代隐式约定，避免误写 NULL |
| 同文件 — 主键/省略列拒绝逻辑 | 第 1352–1385 行 | 移植校验思路：主键列、自动生成列、只读列不得作为 SET 目标；mydb 在前端过滤 + 后端再次校验 |
| `apps/desktop/src/components/grid/DataGridBulkEditDialog.vue` | 全文件（166 行） | 参考交互流程：selection/condition 两种范围、三种条件来源、预览计数、应用；**重写**为 mydb 的 modal，去掉拖拽、i18n、shadcn、`@lucide/vue` |
| `apps/desktop/src/components/grid/DataGrid.vue` — 状态与动作 | 约第 1248–1259 行、第 11764 行、第 11782 行、第 11821 行、第 11858 行、第 11901 行 | 只作为行为参考：打开对话框、确定条件目标、预览计数、应用、确认；不复制其 1.8 万行组件 |
| `apps/desktop/src/components/grid/DataGridSqlPreviewDialog.vue`、`lib/dataGrid/dataGridSqlPreview.ts` | 全文件 | 参考 SQL 预览/复制交互；mydb 可在同一对话框内折叠展示，无需单独弹窗 |
| `apps/desktop/src/lib/dataGrid/dataGridInlineBulkEdit.ts` | 全文件 | 参考“空值/NULL 语义”；mydb 采用显式 NULL 开关，不照搬空字符串推断 |

**必须裁剪**：Oracle / SQL Server / Dameng / JDBC / ClickHouse 等分支；`DataGridTableMeta` 中 mydb 不存在的 catalog、分页策略、优化器 hint；i18n key；DBX 品牌样式；拖拽逻辑；keyless save guard（mydb 要求有主键）。

**必须重写**：条件构造器 UI（复用 mydb `FilterBuilderDialog` 的条件行逻辑，而不是 DBX 的 grid filter builder）；PostgreSQL/SQLite 的标识符引号与字面量；前端 API 与 Rust 命令；确认对话框。

### 1.5 mydb 落点

**前端**

- `src/components/TableDataView.vue`
  - 工具栏新增“条件批量更新…”按钮（约第 3600–3640 行区域）。
  - 新增状态：`conditionalUpdateOpen`、`conditionalUpdateColumn`（若从列头菜单打开可预选列）。
  - 传递 `columns`、`driverKind`、`appliedFilter`、`tableIdentifier()`、`readOnly`、`tableKind`。
  - 成功后调用现有刷新逻辑（与 `submitPendingChanges` 成功后的刷新一致），保留 `appliedFilter`。
- 新增 `src/components/ConditionalUpdateDialog.vue`：
  - props：`open`、`tableLabel`、`table`、`database`、`schema`、`driver`、`columns`、`readOnly`、`currentWhere`；
  - emits：`close`、`applied`；
  - 内部复用 `FilterBuilderDialog` 的条件编辑能力（可直接内嵌其条件行，或抽一个 `FilterConditionRows.vue` 子组件；若时间紧，第一版只提供“当前筛选”和“手写 WHERE”，条件构造器作为同一会话内的增强）。
- `src/lib/api.ts` 新增：
  - `previewConditionalUpdate(connectionId, table, column, value, useNull, where): Promise<{ count: number; sql: string }>`
  - `applyConditionalUpdate(...): Promise<{ affected: number; sql: string }>`
- `src/lib/types.ts` 新增对应返回类型。
- `src/lib/sql-literal.ts` 已有 `quoteIdentifier` / `sqlLiteral`，前端预览可复用；注意前端预览仅用于展示，后端必须独立构造。

**后端**

- `src-tauri/src/commands/data.rs` 新增两个命令：
  - `preview_conditional_update(app, state, connection_id, table, column, value, use_null, where_clause) -> ConditionalUpdatePreview`
  - `apply_conditional_update(...) -> ConditionalUpdateResult`
- SQL 构造建议放 `src-tauri/src/commands/data.rs` 内部私有函数或新文件 `src-tauri/src/conditional_update.rs`（纯函数，便于单测）：
  - `validate_where(where_clause)`：拒绝空、拒绝分号后的第二条语句、拒绝注释截断（`--`、`/*` 在末尾无闭合时拒绝）；
  - `quote_identifier(driver, name)` 与 `sql_literal(driver, value)` 复用 `data.rs` 现有 `sql_literal` / `escape_sql_string`；
  - MySQL：反引号标识符、字符串字面量处理反斜杠与 NUL；
  - PostgreSQL：双引号标识符、字符串单引号转义、数值/布尔不加引号；
  - SQLite：双引号标识符、字符串单引号转义。
- 执行：`let driver = driver_for(...); let result = driver.execute(&sql, 0).await?;`，使用 `result.rows_affected`；`driver.execute` 已在 MySQL 执行 `USE`、PostgreSQL 执行 `SET search_path`，与表数据视图当前库/模式一致。
- 只读校验：`ensure_writable(&app, &connection_id)?`；另外调用 `query::ensure_query_allowed(&app, &connection_id, &sql)?`（`pub(crate)`，见 `src-tauri/src/commands/query.rs` 第 86 行）确保只读连接被拒绝。
- 值类型：前端发送 `serde_json::Value`；后端按 `use_null` 与列类型决定字面量；列类型通过 `driver.list_columns(table)` 获取并校验列存在、非主键、非自动生成。
- 注册：`src-tauri/src/commands/mod.rs` 的 `pub use data::*;` 已覆盖，无需新模块；在 `src-tauri/src/lib.rs` 的 `invoke_handler` 注册两个命令。
- 单测：覆盖空 WHERE、分号注入、MySQL/PG/SQLite 引号与转义、NULL、数值/布尔、主键列拒绝。

**样式**

- 复用现有 `modal-backdrop` / `modal connection-modal` / `modal-header` / `connection-form` / `form-grid` / `checkbox-row` 类；不新增全局 CSS，仅允许组件内少量 scoped 样式。
- 危险确认复用 `ConfirmDialog.vue`，或使用现有 `askConfirm` 机制（参考 `App.vue` 的 `handleClearHistory`）。

### 1.6 明确不做

- 一条语句更新多个字段（DBX 也只支持单列；需要多列时分多次执行）。
- 可视化 JOIN / 子查询 / EXISTS 构造器；手写 WHERE 可以覆盖，但不提供图形化子查询。
- 执行前的行级 diff 网格（只做 COUNT + SQL 预览；行级 diff 成本高且容易与待提交缓冲区混淆）。
- 撤销 / 回滚已提交的批量更新（依赖数据库事务/备份，不在本项）。
- 无主键表的条件更新（风险不可控；要求有主键）。
- Oracle / SQL Server / Dameng / JDBC 方言。
- 保存“批量更新模板”或定时执行。

### 1.7 验收标准

在 `examples/demo.db`（SQLite）以及可用的 MySQL / PostgreSQL 连接上执行：

- [ ] 只读连接打开表数据，“条件批量更新…”禁用，tooltip 说明原因。
- [ ] 有主键表：选择字段、输入新值、选“手写 WHERE”，预览计数与实际匹配行数一致。
- [ ] 提交后仅匹配行被更新，未匹配行不变；toast 显示 `rowsAffected`，与预览计数一致。
- [ ] `WHERE` 为空时预览/提交均被拒绝，错误可读。
- [ ] `WHERE 1=1` 时确认框显示全表影响行数，并出现“全表更新”警示。
- [ ] 勾选“设置为 NULL”，目标列变为 NULL；文本列空字符串仍可保存为空串。
- [ ] 数值列输入非数字被前端拦截；布尔列 `true/false` 按驱动正确写入。
- [ ] SQL 预览中的标识符引号与字面量在当前驱动可执行；复制出的 SQL 手动执行结果一致。
- [ ] 影响行数 > 1000 时出现二次警示；取消不执行任何写入。
- [ ] 失败时对话框保留、错误完整显示、表数据未被错误刷新。
- [ ] MySQL / PostgreSQL / SQLite 三种驱动的引号、字符串转义、NULL、数值至少各验证一次。
- [ ] `cargo test` 中新增 SQL 构造单测全部通过；`npm run check` 通过。

### 1.8 Apache-2.0 合规说明

- `build_data_grid_conditional_update_sql` 的 MySQL 分支、`build_data_grid_count_sql`、`format_grid_save_sql_literal` 属于可移植的 DBX 派生代码；移植后在文件头标注“Portions derived from DBX (Apache-2.0); modified for mydb.”，并在 `NOTICE` 登记文件路径。
- `DataGridBulkEditDialog.vue` 只参考交互，不复制模板/样式；mydb 对话框为独立实现，不需在 NOTICE 中登记该 Vue 文件（如实际复制了模板片段，则必须登记）。
- 不得复制 DBX 的 i18n 文案、图标、品牌色；mydb 文案全部中文自写。

---

## 2. B9-02 查询历史保留上限与单条删除

| 项 | 内容 |
|---|---|
| 编号 | B9-02 |
| 原标题 | P1-4 历史保留与片段管理（缩减版） |
| 优先级 | P1 |
| 预估 | 0.5~1 个开发会话 |
| 依赖 | J-01 右侧工作台（`RightDock.vue` / `HistoryList.vue` 已在当前工作区，未提交）；不等待 J-01 时改用旧 `HistoryPanel.vue` 入口，不推荐 |
| 复制方式 | 存储/命令逻辑直接移植；设置 UI 重写 |
| 去重 | 不包含“片段加密”（DBX 也没有）；不包含保存的 SQL 库（`SqlLibraryPanel.vue` 体量过大，另立需求） |

### 2.1 用户问题与场景

- 用户执行了大量查询后，希望保留最近 1000 条而不是固定 100 条，以便回溯一周前的 SQL。
- 某条历史包含敏感信息或误执行的 SQL，希望只删除这一条，而不是“清空全部”。
- 切换连接后，希望只清掉当前连接的历史，保留其他连接的历史。
- 当前实现每次写入都截断到 100 条，且只能整体清空；历史文件写在配置目录，多个查询同时结束写入时可能互相覆盖。

DBX 提供了 200/1000/5000/10000/不限 的保留策略、按 ID 删除、按来源清理，并在命令层发出历史变更事件。mydb 需要补齐这些能力，并把历史写入串行化。

### 2.2 现状核对（mydb）

- `src-tauri/src/history.rs`：
  - `const MAX_ENTRIES: usize = 100;` 第 7 行；
  - `load` 第 30 行、`clear` 第 36 行、`record` 第 52 行；
  - `entries.truncate(MAX_ENTRIES);` 第 75 行；
  - 使用 `history.json` + 临时文件 + rename 原子写；**没有锁**，`record` 是 `load -> insert -> truncate -> write` 的读改写序列。
  - `HistoryEntry` 第 10–20 行包含 `id`（UUID）、`connectionId`、`connectionName`、`sql`、`executedAt`、`elapsedMs`、`success`、`error`，可直接按 `id` 删除。
- `src-tauri/src/commands/history.rs`（12 行）：仅 `list_history` 与 `clear_history`；没有 `delete_history_entry`、没有按连接清理、没有保留设置命令。
- `src-tauri/src/lib.rs`：`list_history` / `clear_history` 注册于第 518–519 行。
- `src/components/HistoryList.vue`（J-01 新增，未跟踪）：
  - props：`entries / loading / search / onlyCurrent / connectionId / driver`；
  - emits：`update:search / update:only-current / select / clear`；
  - 列表项是 `<button class="history-panel-item">`，内部没有删除按钮；搜索与“只看当前连接”均为前端过滤。
- `src/components/RightDock.vue`（J-01 新增）：历史页签的清空按钮约第 106 行；`HistoryList` 用法约第 122 行；只转发 `clear-history`。
- `src/App.vue`：`historyEntries` 第 1262 行；`loadHistory` 第 4906 行；`handleClearHistory` 第 5022 行；历史载入/清空事件接线约第 9547、9960 行。
- `src/components/SettingsDialog.vue`：现有分区仅为“外观”（第 135 行）、“编辑器”（第 153 行）、“查询”（第 177 行）、“安全”（第 210 行）、“关于”（第 227 行）；**没有历史设置**。
- `src-tauri/src/storage.rs`、`backup_store.rs` 也使用 `app_config_dir`，但没有通用应用设置存储；mydb 目前没有 `settings.json`。

**结论**：上限硬编码、无单条删除、无按连接清理、无保留设置、写入无并发保护；需要新增 Rust 设置存储与三个命令，并改造历史列表。

### 2.3 期望行为（可验收）

1. **保留条数设置**：在 `SettingsDialog.vue` 新增“历史”分区（或放在“编辑器”分区末尾），提供下拉：
   - 200 / 1000 / 5000 / 10000 / 不限制（0）；
   - 默认值 1000（DBX 默认；见 6.5 待确认）；
   - 选择后立即保存并生效，显示“已保存”状态；
   - 说明文案：“超过上限时自动删除最旧的记录；不限制时历史文件可能持续增大。”
2. **写入时截断**：`record` 按当前保留上限截断；上限为 0 时不截断。加载历史时不需要按上限过滤（文件已被截断）。
3. **修改上限立即收敛**：用户把上限从 10000 调到 200 时，保存设置后立即删除多余的最旧记录并持久化，列表同步刷新；调大上限不恢复已删除记录。
4. **单条删除**：历史列表每条记录增加删除按钮（悬停显示/始终显示均可），点击后只删除该 `id`；不弹确认（低风险、可重新执行），toast 显示“已删除 1 条历史”；删除失败时保留记录并报错。
   - 无障碍：删除按钮必须有 `title` 与 `aria-label`；点击不得触发“载入该条 SQL”。
   - 由于当前列表项是 `<button>`，需改为 `<div role="button" tabindex="0">` 或把删除按钮放到列表项外层容器，避免按钮嵌套按钮的非法结构。
5. **按连接清理**：历史工具栏“只看当前连接”旁新增“清空当前连接”菜单/按钮；仅删除 `connectionId` 等于当前连接的历史；需要确认对话框（显示连接名与条数）；其他连接记录保留。
6. **清空全部**：保留现有“清空历史”按钮与确认；清空后历史文件删除或写空数组，列表为空。
7. **并发安全**：所有历史文件读改写（`record`、`delete`、`clear`、`clear_by_connection`、`set_retention`）必须串行化；建议在 `history.rs` 内用 `static HISTORY_LOCK: OnceLock<Mutex<()>>` 或把锁放入 `AppState`，禁止两个查询同时写导致丢记录。
8. **前端刷新**：删除/按连接清理/修改上限后，`App.vue` 重新 `loadHistory(true)`，右侧列表立即更新；如果历史页未打开，下一次打开时也为最新。
9. **兼容旧数据**：现有 `history.json` 直接可读；新增设置文件缺失时按默认 1000 处理；不迁移、不改旧字段。
10. **搜索保持前端**：当前按 SQL / 连接名 / 错误文本的前端过滤保留；1000~10000 条在内存中过滤可接受。**不移植** DBX 的后端 `search_history` / 游标分页（见 2.6）。

### 2.4 DBX 源码落点与移植说明

| DBX 文件/符号 | 位置 | 处理方式 |
|---|---|---|
| `crates/dbx-core/src/persistence/history.rs` — `MAX_HISTORY` | 常量 1000 | 仅作参考；mydb 的上限由设置决定，不保留硬编码常量 |
| 同文件 — `validate_history_retention_limit` | 第 104–107 行 | **直接移植枚举**：`0 | 200 | 1000 | 5000 | 10000`，错误文案改为中文 |
| 同文件 — `load_history_entries` / `clear_history_entries` / `delete_history_entry_by_id` | 第 138 / 143 / 147 行 | 读改写逻辑简单，mydb 在自身 `history.rs` 上等价实现；`delete` 按 `id` 过滤后写回 |
| `src-tauri/src/commands/history.rs` — `delete_history_entry` | 第 78 行 | 参考命令签名（`id: String`）与“先持久化、再通知 UI”的顺序；mydb 增加 `clear_history_for_connection` |
| 同文件 — `clear_history_by_source` | 第 62 行 | DBX 的 `source` 是活动来源（sql/mcp）；mydb 没有该概念，改为 `connection_id` 过滤 |
| 同文件 — `HISTORY_CHANGED_EVENT` | 第 10–22 行 | mydb 当前由前端主动 `loadHistory`，无需事件总线；可跳过，避免引入全局事件复杂度 |
| `src-tauri/src/commands/app_settings.rs` — `load_history_retention_limit` / `save_history_retention_limit` | 第 166 / 171 行 | 参考“设置持久化 + 校验”的形状；mydb 新建最小 `settings.json` 存储，不照搬 DBX 的完整设置体系 |
| `apps/desktop/src/composables/useHistoryRetentionSetting.ts` | 全文件 | 参考可选值数组与默认 1000；mydb 用 `SettingsDialog` 内的本地状态 + `api` 读写 |
| `apps/desktop/src/components/editor/EditorSettingsDialog.vue` 历史设置段 | 约第 10923–10947 行 | 只参考“下拉 + 说明文案”的布局；mydb 用现有设置表单样式重写 |

**必须裁剪**：DBX 的活动来源（`activity_kind`、`source`、MCP 字段）、受影响行数、回滚 SQL、详情 JSON、游标分页、后端搜索、连接选项接口、事件广播。mydb 的 `HistoryEntry` 字段更少，不扩展。

**必须重写**：mydb 的单文件 `history.json` 存储、并发锁、设置文件、设置 UI、列表删除交互。

### 2.5 mydb 落点

**后端**

- `src-tauri/src/history.rs`
  - 删除 `const MAX_ENTRIES: usize = 100;`，改为读取设置：
    - `pub fn retention_limit() -> usize`（默认 1000，0 = 不限制）；
    - `pub fn set_retention_limit(limit: usize) -> Result<(), String>`（校验 0/200/1000/5000/10000；保存后立即 `trim_to_limit`）。
  - 新增 `pub fn delete(app, id: &str) -> Result<(), String>`；
  - 新增 `pub fn clear_for_connection(app, connection_id: &str) -> Result<(), String>`；
  - `record` 使用 `retention_limit()` 截断；
  - 所有读改写用同一把锁串行化（`static HISTORY_LOCK: OnceLock<Mutex<()>>`，`std::sync::Mutex` 即可，临界区内只做文件 I/O）；
  - 写文件继续使用临时文件 + rename；保留 Windows 的 remove-then-rename 分支。
- 新增 `src-tauri/src/settings.rs`（最小应用设置）：
  - `#[derive(Serialize, Deserialize, Default)] struct AppSettings { #[serde(default = "default_history_retention")] history_retention_limit: usize }`
  - `load(app) -> AppSettings`、`save(app, &AppSettings) -> Result<(), String>`；
  - 文件：`app_config_dir/settings.json`，原子写；缺失/损坏时返回默认值，不阻断启动。
- `src-tauri/src/commands/history.rs`：
  - `delete_history_entry(app, state, id) -> Result<(), String>`（`state` 可不用，视锁的实现位置而定）；
  - `clear_history_for_connection(app, connection_id) -> Result<(), String>`；
  - `get_history_retention_limit() -> Result<usize, String>`；
  - `set_history_retention_limit(limit: usize) -> Result<(), String>`；
  - 保留 `list_history` / `clear_history`。
- `src-tauri/src/lib.rs`：注册 4 个新命令。
- 单测：
  - `retention_limit` 默认 1000；`set_retention_limit` 拒绝非法值；
  - `record` 在 200 上限下只保留 200 条且删最旧；
  - `delete` 只删指定 id；
  - `clear_for_connection` 只删匹配连接；
  - 两次并发 `record` 不丢记录（可用线程 + 临时目录测试，或至少串行调用验证锁存在）。

**前端**

- `src/lib/api.ts`：
  - `deleteHistoryEntry(id: string): Promise<void>`（`invoke("delete_history_entry", { id })`）；
  - `clearHistoryForConnection(connectionId: string): Promise<void>`；
  - `getHistoryRetentionLimit(): Promise<number>`；
  - `setHistoryRetentionLimit(limit: number): Promise<void>`。
- `src/components/HistoryList.vue`：
  - 新增 emit `delete: [entry: HistoryEntry]`、`clear-current: []`；
  - 列表项结构改为可容纳删除按钮的容器（`div` + `role="button"` + `tabindex="0"` + `keydown.enter/space`），删除按钮 `@click.stop`；
  - 工具栏增加“清空当前连接”按钮（仅 `onlyCurrent` 或始终显示均可；建议始终显示，文案明确）。
- `src/components/RightDock.vue`：
  - 转发 `delete-history` / `clear-history-current`；
  - 清空全部按钮保持现有图标与确认。
- `src/App.vue`：
  - 新增 `handleDeleteHistory(entry)`：调用 API，成功后从 `historyEntries` 移除该 id，`status` 提示；
  - 新增 `handleClearHistoryForConnection()`：确认后调用 API，`loadHistory(true)`；
  - `handleClearHistory` 保持；
  - 若设置变化需要立即刷新列表，在保存回调中 `loadHistory(true)`。
- `src/components/SettingsDialog.vue`：
  - 新增加载/保存保留上限的状态与 API 调用；
  - 新增“历史”分区（放在“编辑器”之后、“查询”之前），下拉选项 `200/1000/5000/10000/0`，0 显示“不限制”；
  - 保存后 emit 或直接调用 API；`saved` 状态复用现有提示。
- `src/lib/api.ts` 的类型无需新增（返回 `number` / `void`）。

**样式**

- 复用 `history-panel-item`、`history-panel-meta`、`icon-button`、`link-button` 等现有类；删除按钮建议 `history-delete`，只在 hover/focus 时高亮。
- 设置项复用 `form-grid` / `checkbox-row` / `select`。

### 2.6 明确不做

- 片段加密（DBX 的保存 SQL 库也没有加密；历史仍是明文 JSON）。
- 保存的 SQL 库 / 文件夹 / 标签（`SqlLibraryPanel.vue` 2,159 行 + `SqlFilePanel.vue` 2,116 行 + store 1,273 行，体量过大，另立需求）。
- 后端全文搜索、游标分页、按时间/成功状态过滤、按数据库过滤（DBX 的 `HistorySearchRequest` 远超 mydb 需求）。
- 历史导出/导入、云同步、跨设备合并。
- 修改 `HistoryEntry` 结构或迁移旧记录。
- Redis / MongoDB 命令历史（当前明确不进入 SQL 历史）。

### 2.7 验收标准

- [ ] 默认安装/升级后，设置中历史保留上限显示 1000。
- [ ] 设为 200，连续执行 201 条查询，`history.json` 只保留最新 200 条，最旧记录被删除。
- [ ] 从 5000 调到 200，保存后列表立即只剩 200 条，重启应用仍为 200 条。
- [ ] 设为“不限制”，执行超过 1000 条查询后记录不被截断（测试可用脚本/多次执行，避免真实 1000 次手工操作）。
- [ ] 删除单条后列表少 1 条，其他记录不变；重启后仍不存在。
- [ ] 点击删除按钮不会载入该条 SQL；键盘可聚焦并删除。
- [ ] “清空当前连接”只删除当前连接记录，切到其他连接的历史仍在。
- [ ] “清空历史”仍需确认，清空后列表为空。
- [ ] 非法值（如 123）无法通过 UI 保存；后端直接调用也返回错误。
- [ ] 两个查询几乎同时结束时，两条历史都在（并发锁验证）。
- [ ] `history.json` 始终是合法 JSON；应用异常退出后不出现半截文件。
- [ ] `cargo test` 与 `npm run check` 通过。

### 2.8 Apache-2.0 合规说明

- `validate_history_retention_limit` 的枚举、`delete_history_entry_by_id` 的过滤逻辑、设置命令的“校验 + 持久化”形状来自 DBX；在 `history.rs` / `settings.rs` / `commands/history.rs` 文件头标注派生说明，并在 `NOTICE` 登记。
- DBX 的完整历史模型（MCP、活动来源、回滚 SQL）不复制，避免把无关字段带入 mydb。
- 设置 UI 为 mydb 独立实现，不复制 DBX 的 i18n 文案或 shadcn 组件。

---

## 3. B9-03 数据库内容 / 结构搜索

| 项 | 内容 |
|---|---|
| 编号 | B9-03 |
| 原标题 | P1-5 数据库内容与结构搜索 |
| 优先级 | P1 |
| 预估 | 2~2.5 个开发会话 |
| 依赖 | 无硬依赖；复用 `openLinkedTable`（`App.vue` 第 4220 行）、`openTableTabAt`（第 4147 行）、`TableStructureView` 的 `focusColumn` |
| 复制方式 | 部分参考 / 部分移植（SQL 生成器与命中映射），面板重写 |
| 去重 | 现有全局搜索只查对象名/字段名；本项新增“结构（含注释）+ 数据”搜索，不替换现有对话框 |

### 3.1 用户问题与场景

- 用户只记得某个字段的注释是“客户手机号”，不记得表名/字段名，当前全局搜索找不到。
- 用户需要在当前库里找“哪个表的哪一行包含某个订单号/手机号/邮箱”，当前只能逐表打开、逐列筛选。
- 用户排查数据问题时，希望一次搜索多个表，命中后直接跳到对应行，而不是复制主键再手动筛选。
- 当前全局搜索明确提示“不会搜索表数据内容”，无法满足上述场景。

DBX 的数据库搜索面板支持“数据 / 结构”两种范围：结构搜索覆盖表名、字段名、表注释、字段注释；数据搜索按表选择、按文本/数值列生成 LIKE/等值条件，返回命中行并可跳转。mydb 应在 SQLite / MySQL / PostgreSQL 上提供同等能力。

### 3.2 现状核对（mydb）

- `src-tauri/src/commands/search.rs`：
  - `const LIMIT: usize = 200;` 第 7 行；`search_scope_objects` 第 33 行；
  - MySQL：`information_schema.tables` 第 59 行、`routines` 第 86 行、`columns` 第 112 行；
  - PostgreSQL：`pg_class` 第 137 行、`pg_proc` 第 165 行、`pg_attribute` 第 193 行；
  - SQLite：复用 `list_tables` / `list_columns` 元数据；
  - `hits.truncate(LIMIT)` 第 249 行；
  - **只返回对象名/字段名，没有注释、没有表数据、没有分页/批处理**。
- `src/components/GlobalSearchDialog.vue`（313 行）：
  - 调用 `api.searchScopeObjects` 第 72 行；
  - 文案“当前连接跨库 / 模式搜索对象名与字段名”第 150 行；
  - 空状态明确“不会搜索表数据内容”第 171 行；
  - 没有“结构 / 数据”范围切换。
- `src/lib/api.ts`：`searchScopeObjects` 第 319 行；没有数据库搜索 API。
- 命中跳转基础设施已存在：
  - `App.vue` 的 `openLinkedTable(payload: { table, filter, label })` 第 4220 行，会查找当前 `tables` 中的表、按 `linkedFilter` 复用/新建表标签，并传给 `TableDataView` 的 `initialFilter`；
  - `openTableTabAt(table, mode, focusedIndex, forceNew, focusedColumn)` 第 4147 行，支持 `focusedColumn` 与 `focusedColumnPulse`；
  - `TableDataView.vue` props `initialFilter` 第 136 行、`linkedFilterLabel` 第 137 行；`TableStructureView.vue` 支持 `focusColumn` / `focusColumnPulse`（约第 32–33 行）。
- 结果表列元数据：`ScopeTableColumns`（`src/lib/types.ts` 第 193 行）包含 `columns: ColumnInfo[]`，其中 `ColumnInfo.comment`（第 183 行）可复用。

**结论**：对象名搜索已有，但结构注释与数据内容搜索完全缺失；跳转链路已经具备，B9-03 的主要工作是“搜索命令 + 搜索对话框 + 命中映射”。

### 3.3 期望行为（可验收）

1. **入口**：
   - 应用菜单“工具”新增“在数据库中搜索…”，命令面板新增同名命令；
   - 仅在当前连接是 SQLite / MySQL / PostgreSQL 且已选择数据库/模式时可用；Redis / MongoDB 暂不支持（菜单禁用并提示）。
2. **作用域**：对话框固定作用于“当前连接 + 当前数据库（MySQL）/ 当前模式（PostgreSQL）/ 当前主库（SQLite）”；顶部显示连接名、库/模式；不跨连接、不跨库。
3. **范围切换**：对话框顶部提供“结构 / 数据”分段控件，默认“结构”。
   - 结构：搜索对象名、字段名、表注释、字段注释；
   - 数据：搜索表行内容，必须由用户显式点击“开始搜索”，并在范围内显示“将读取表数据”的提示。
4. **结构搜索**：
   - 输入至少 1 个非空白字符后按 Enter 或点击“搜索”；
   - MySQL：查 `information_schema.COLUMNS`（字段名、字段注释）+ `information_schema.TABLES`（表注释），排除系统库；大小写不敏感；
   - PostgreSQL：查 `pg_attribute` + `pg_description`（字段注释）+ `pg_class` + `pg_description`（表注释），限定当前 schema，排除 `pg_catalog` / `information_schema`；
   - SQLite：查 `sqlite_schema` + `pragma_table_info`，只匹配表名/字段名（SQLite 没有注释）；
   - 默认上限 200，最大 5000；表注释命中单独预留约 1/4 配额，避免被字段命中挤掉（对齐 DBX）；
   - 结果按表分组：表名、对象类型（TABLE/VIEW/MATERIALIZED_VIEW）、命中的字段名、注释片段、命中类型（名称/注释/表注释）；
   - 点击字段命中：打开该表结构并聚焦该字段（`openTableTabAt(..., "structure", null, false, columnName)`）；点击表名/表注释：打开表数据。
5. **数据搜索**：
   - 表选择：默认当前范围内全部表；提供多选（全选/反选/搜索表名）以缩小范围；至少选择 1 张表才能开始；
   - 每表返回上限默认 20，可选 1–100；总表数按批处理（建议每批 50 张），显示“已完成 x / y 张表”进度；
   - 文本列（`char/text/clob/varchar/nvarchar/nchar/uuid/enum`）使用大小写不敏感的 `LIKE '%term%'`；数值列在 term 是合法数字时追加精确等值匹配；跳过 `blob/binary/bytea/image/geometry/geography` 列；
   - 只搜索当前库/模式中的普通表和视图；排除系统 schema（`information_schema`、`mysql`、`performance_schema`、`sys`、`pg_catalog`）；
   - 结果按表分组：表名、命中列、行预览（前若干列）、命中单元格高亮；显示“该表命中 N 行（上限 20）”；
   - 点击“打开”调用 `openLinkedTable`，filter 优先用该行主键构造（最多 3 个条件）；没有主键时用命中列构造；label 为“搜索：<term>”；
   - 单表失败不中断其他表：记录表级错误并在结果底部列出；全部失败时显示总错误；
   - 支持“停止”：停止后续批次；当前批次中的单表查询可等待完成（见 3.6 的取消限制）。
6. **只读与安全**：
   - 结构与数据搜索都是只读 SELECT，只读连接可用；
   - term 作为数据值处理：转义 `%`、`_`、`~`（`ESCAPE '~'`），不得拼接未转义的用户输入；
   - 数据搜索只在用户显式操作后执行，不因输入停顿自动全库扫描；
   - 不对结果做写操作；跳转只打开表标签并应用筛选，不自动修改数据。
7. **空结果与错误**：空结果给出“没有匹配的表/字段/行”提示；权限错误、表被删除、连接断开等错误逐表展示，保留已完成结果。
8. **状态不持久化**：关闭对话框后清空关键词、范围、选择和结果；不写入 localStorage（避免敏感数据残留）。
9. **大小写与空白**：term 前后空白自动 trim；匹配大小写不敏感（SQLite 使用 `LOWER`，MySQL/PostgreSQL 使用 `LOWER` 或 `ILIKE` 等价实现）；空 term 不发起查询。
10. **性能保护**：单次数据搜索最多 500 张表（超过时提示缩小范围）；结果总数超过 2000 行时停止继续收集并提示“结果过多，请缩小范围”。

### 3.4 DBX 源码落点与移植说明

| DBX 文件/符号 | 位置 | 处理方式 |
|---|---|---|
| `crates/dbx-sql-data/src/database_search_sql.rs` — `is_text_search_column` / `is_numeric_search_column` | 第 62 / 70 行 | **直接移植**类型分类与跳过类型；mydb 只保留 SQLite/MySQL/PostgreSQL 需要的类型名 |
| 同文件 — `build_table_search_conditions` | 第 87 行 | 移植：文本列 LIKE + 数值列等值，`OR` 连接，返回 `where_clause` 与 `searchable_columns` |
| 同文件 — `build_database_search_sql` | 第 129 行 | 只保留 `LIMIT` 分支（SQLite/MySQL/PostgreSQL 都是 `LIMIT`）；去掉 Teradata/SQL Server/Oracle 等分页策略 |
| 同文件 — `build_search_result_where` | 第 172 行 | **直接移植**：优先主键列，回退命中列，最多 3 个条件，NULL 用 `IS NULL`；输出给 `openLinkedTable` 作为 filter |
| 同文件 — `clamp_limit` | 第 215 行 | 移植上限 1–100，默认 20 |
| `crates/dbx-sql-data/src/database_structure_search_sql.rs` — `supports_database_structure_search` / `build_database_structure_search_sql` | 第 27 / 40 行 | 移植调度思路；只保留 MySQL / PostgreSQL / SQLite 三个分支，删除 Dameng/ClickHouse/Oracle/SQL Server 等 |
| 同文件 — `mysql_family_structure_search_sql` | 第 151 行 | **移植并裁剪**：字段名/字段注释 + 表注释两个分支、独立表注释限额、`ESCAPE '~'`、排除系统库；去掉 `CONVERT(X'...' USING utf8mb4)` 的复杂转义，改用普通字符串字面量（mydb 连接配置不涉及 `NO_BACKSLASH_ESCAPES` 兼容需求，若担心可保留十六进制方案） |
| 同文件 — `postgres_family_structure_search_sql` | 第 225 行 | **移植并裁剪**：`pg_attribute`/`pg_description`/`pg_class`，当前 schema 过滤，取消系统 schema |
| 同文件 — `sqlite_family_structure_search_sql` | 第 272 行 | 移植 `sqlite_schema` + `pragma_table_info` 思路；mydb 也可改用现有 `list_tables`/`list_columns` 元数据循环（更简单、无 SQL 注入面），二选一，建议元数据循环 |
| 同文件 — `like_pattern` / `table_comment_search_limit` | 第 583 / 575 行 | 直接移植：转义 `~ % _`，表注释预算 `max(1, limit/4)` |
| `crates/dbx-sql-data/src/database_search_columns_sql.rs` | 全文（248 行） | 可选：DBX 用于批量取列元数据以减少往返；mydb 第一版可直接用 `driver.list_columns` 逐表取列，暂不移植批量 SQL |
| `crates/dbx-sql-data/src/database_search_probe_sql.rs` | 全文（288 行） | 可选：DBX 用探测 SQL 跳过没有可搜索列的表；mydb 第一版逐表 `list_columns` 判断即可，不移植探测 |
| `apps/desktop/src/lib/database/databaseSearch.ts` | 全文（96 行） | 参考类型分类、数值 term 解析、命中列判定；mydb 可在 Rust 侧完成同样逻辑，前端只做展示 |
| `apps/desktop/src/lib/database/databaseStructureSearch.ts` — `mapStructureSearchRows` / `structureHitPreview` | 第 75 / 107 行 | 参考命中行映射与注释截断（90 字符）；mydb 返回结构化字段，前端无需解析 SQL 结果列 |
| `apps/desktop/src/lib/database/databaseSearchBatch.ts` | 全文 | 参考 200 张表/批的批处理常量；mydb 建议 50 张/批（IPC 更少、进度更细） |
| `apps/desktop/src/components/search/DatabaseSearchPanel.vue` | 全文（765 行） | 只参考交互：范围切换、表多选、每表上限、进度、停止、结果分组；**重写**为 mydb 对话框，去掉 Pinia、i18n、shadcn、虚拟滚动、tab 状态持久化 |

**必须裁剪**：Dameng / Oracle / SQL Server / ClickHouse / Snowflake / Redshift / JDBC 分支；批量探测与批量取列 SQL（第一版）；`DatabaseSearchTabState` 持久化；跨 tab 状态恢复；系统 schema 之外的数据库特有逻辑。

**必须重写**：Rust 命令组织（mydb 没有 `dbx-sql-data` crate，需把纯函数放进 `commands/search.rs` 或新模块）；搜索对话框；前端 API；命中跳转（复用 mydb 的 `openLinkedTable`，而不是 DBX 的 navigation target 体系）。

### 3.5 mydb 落点

**后端**

- `src-tauri/src/commands/search.rs` 扩展（或新文件 `src-tauri/src/commands/database_search.rs`，推荐后者，避免现有对象搜索膨胀）：
  - 结构搜索命令：
    `search_database_structure(connection_id, database, schema, term, limit) -> Vec<StructureSearchHit>`
  - 数据搜索命令（按批）：
    `search_database_data(connection_id, database, schema, tables: Vec<String>, term, per_table_limit) -> DatabaseSearchResult`
    - 每批建议 ≤50 张表；命令内部逐表：`list_columns` → 类型筛选 → 构造 SQL → `driver.execute` → 映射命中行 → 构造 `filter`；
    - 返回 `groups: Vec<TableSearchGroup>`、`errors: Vec<TableSearchError>`、`scanned: usize`、`truncated: bool`。
  - 取消：第一版由前端在批次之间停止；如果当前批次正在执行，可传 `operation_id` 给命令，命令在每张表开始前检查一个 `AtomicBool`（复用 `AppState` 的运行查询登记或命令内局部标志），实现“当前表完成后停止”。不要求真正中断单表 SQL。
- SQL 构造纯函数（放 `src-tauri/src/commands/search.rs` 的私有模块或 `src-tauri/src/database_search.rs`）：
  - `is_text_search_column(data_type: &str) -> bool`；
  - `is_numeric_search_column(data_type: &str) -> bool`；
  - `is_skipped_search_column(data_type: &str) -> bool`；
  - `build_table_search_conditions(driver, columns, term) -> Option<(where_clause, searchable_columns)>`；
  - `build_search_result_where(driver, columns, row, matched_columns) -> String`；
  - `build_structure_search_sql(driver, database, schema, term, limit) -> Option<String>`（MySQL/PG；SQLite 走元数据循环）。
- 标识符引号：复用各驱动模块的 `quote_identifier`（`mysql.rs` / `postgres.rs` / `sqlite.rs` 内已有私有函数；若不可见，在 `search.rs` 实现同规则的本地函数）。
- 字面量：复用 `data.rs` 的 `sql_literal` / `escape_sql_string`，或在 `search.rs` 写只读版本；注意 MySQL 反斜杠。
- `LIKE` 转义：`%` / `_` / `~` 前加 `~`，SQL 末尾 `ESCAPE '~'`；term 先 trim。
- 只读：数据/结构命令只用 `driver.execute(sql, limit)`；只读连接天然允许 SELECT，无需 `ensure_writable`。
- 单测：类型分类、数值 term、LIKE 转义、WHERE 构造、主键优先 filter、MySQL/PG/SQLite 引号、空 term、无文本列返回 None。

**前端**

- 新增 `src/components/DatabaseSearchDialog.vue`：
  - props：`open`、`connectionId`、`connectionName`、`driver`、`database`、`schema`、`tables: TableInfo[]`；
  - emits：`close`、`open-table`（payload 与 `openLinkedTable` 一致）、`open-structure`（table + column）；
  - 状态：scope、term、selectedTables、perTableLimit、results、errors、progress、running、stopped；
  - 结构：单次请求；数据：按 50 张表分批循环，批次之间检查 stopped；
  - 结果列表分组渲染，命中字段注释截断 90 字符；行预览只取前 6 列，单元格高亮 term（复用 `grid-search` 的 `highlightSegments` 或简单 `<mark>`)；
  - 空结果、错误、进度、停止按钮；
  - 关闭时清空状态。
- `src/lib/api.ts`：
  - `searchDatabaseStructure(...)`；
  - `searchDatabaseData(...)`；
  - 类型从 `types.ts` 导入。
- `src/lib/types.ts`：
  - `StructureSearchHit { schema?, tableName, tableType?, columnName?, columnComment?, tableComment?, matchedIn: ("name"|"comment"|"tableComment")[] }`
  - `DatabaseSearchRowHit { table, columns: string[], row: unknown[], matchedColumns: string[], filter: string }`
  - `DatabaseSearchTableGroup { table, tableType, rows: DatabaseSearchRowHit[], truncated }`
  - `DatabaseSearchError { table, message }`
  - `DatabaseSearchResult { groups, errors, scanned, truncated }`
- `src/App.vue`：
  - 工具菜单/命令面板入口、`databaseSearchOpen` 状态；
  - 传入当前连接/库/模式/`tables`；
  - 处理 `open-table`：调用现有 `openLinkedTable(payload)`；
  - 处理 `open-structure`：从 `tables.value` 找到 `TableInfo`，调用 `openTableTabAt(table, "structure", null, false, columnName)`；
  - 如果命中表不在当前 `tables.value`（例如搜索期间对象变化），提示“目标表不存在或不在当前库 / 模式”。
- 不改 `GlobalSearchDialog.vue`，避免两个搜索入口语义混淆；可在其空状态增加一句“需要搜索注释或表数据？使用「在数据库中搜索…」”并带按钮跳转（可选）。

**样式**

- 复用 `modal-backdrop` / `modal` / `modal-header` / `connection-form` / `segmented` / `history-panel-list` 等；搜索对话框可宽一些（`connection-modal` 加 `wide` 类或新 scoped 宽度）。
- 结果行高亮使用现有 `mark` / `grid-hit` 样式；不要引入虚拟滚动（结果上限 2000 行，普通列表即可）。

### 3.6 明确不做

- 跨连接 / 跨数据库 / 跨模式搜索。
- 正则搜索、全文索引、模糊纠错、分词。
- MongoDB / Redis 内容搜索。
- 后台常驻索引、搜索历史、保存搜索条件。
- 真正中断正在执行的单表 SQL（第一版只在批次/表之间停止；当前表会跑完）。
- 批量取列 SQL 与探测 SQL 优化（第一版逐表 `list_columns`）。
- 搜索结果导出、批量打开多个命中表。
- 修改现有全局搜索的对象名搜索逻辑。

### 3.7 验收标准

在 `examples/demo.db` 上（若 demo 无注释，可临时用 SQLite 注释不可用的前提验证名称搜索）：

- [ ] 工具菜单与命令面板能打开“在数据库中搜索…”，默认结构范围，显示当前连接/库。
- [ ] 结构搜索输入表名片段，命中表；点击打开表数据。
- [ ] 结构搜索输入字段名片段，命中字段；点击打开表结构并聚焦该字段（高亮脉冲）。
- [ ] 空 term 不发起查询；无结果时显示空状态。
- [ ] 切到数据范围，默认全选当前表；点击开始后显示进度，结果按表分组。
- [ ] 搜索一个存在于某行文本列的值，命中该行；点击“打开”后表数据带 `WHERE` 筛选，且只显示匹配行（主键优先）。
- [ ] 搜索数字，文本列包含该数字与数值列等于该数字都能命中（在测试表上验证）。
- [ ] 跳过 BLOB/二进制列；不扫描系统 schema。
- [ ] 单表查询失败（可临时改权限/删表模拟）不影响其他表，错误列在底部。
- [ ] 点击“停止”后不再发起新批次，已得结果保留。
- [ ] 关闭再打开对话框，之前的 term/结果被清空。
- [ ] 只读连接可以执行结构与数据搜索。
- [ ] MySQL：表注释、字段注释命中（准备带 COMMENT 的表）；PostgreSQL：`COMMENT ON` 后命中；SQLite：表名/字段名命中。
- [ ] `cargo test` 覆盖 SQL 构造与转义；`npm run check` 通过。

### 3.8 Apache-2.0 合规说明

- `database_search_sql.rs`、`database_structure_search_sql.rs` 的 SQL 构造逻辑会以派生形式进入 mydb；在对应 Rust 文件头标注，并在 `NOTICE` 登记 `crates/dbx-sql-data/src/database_search_sql.rs`、`database_structure_search_sql.rs`。
- `DatabaseSearchPanel.vue` 只参考交互，不复制模板；mydb 对话框为独立实现。
- 不复制 DBX 的系统 schema 列表之外的品牌文案；不引入 DBX 的图标、颜色 token、i18n 资源。

---

## 4. B9-04 查询结果自动刷新与表格快照 PNG

| 项 | 内容 |
|---|---|
| 编号 | B9-04 |
| 原标题 | P2-6 结果生命周期：归档 / 自动刷新 / 网格快照（缩减版） |
| 优先级 | P2 |
| 预估 | 1~1.5 个开发会话 |
| 依赖 | 无；新增 `dom-to-image-more`（MIT）；如需复制 PNG，需新增 `clipboard-manager:allow-write-image` 能力 |
| 复制方式 | 部分参考 / 部分移植（自动刷新逻辑、快照 HTML 渲染、PNG 导出）；对话框重写 |
| 去重 | 与“固定结果”（内存 pin）不同；本项是定时重跑与图片导出，不做结果归档文件 |

### 4.1 用户问题与场景

- 用户盯着一张监控/统计查询结果，希望每 10 秒自动刷新，而不是反复点运行；自动刷新不应把历史刷满。
- 用户需要把当前查询结果贴到周报、聊天或 issue 里，当前只能导出 CSV/JSON 再截图，格式不可控。
- 用户希望快照包含字段名、行号、浅色/深色主题、是否转置，并能直接复制 PNG 到剪贴板或保存文件。

DBX 的结果网格提供自动刷新（5/10/30/60/300 秒）和网格快照对话框（主题、标题、字段名、类型、注释、行号、换行、转置、紧凑、复制/保存 PNG）。mydb 应提供同类能力。

### 4.2 现状核对（mydb）

- `src/components/QueryWorkspace.vue`（1364 行）：
  - `liveResultGrid` 第 113 行；`result-panel` 第 988 行；结果工具栏约第 1000–1160 行（结果/转置/图表/剖析、固定、筛选、查找、导出等）；
  - `<ResultGrid>` 第 1290 / 1307 行；固定结果同样使用 `ResultGrid`；
  - **没有自动刷新按钮、没有计时器、没有快照入口**。
- `src/components/ResultGrid.vue`：
  - `defineExpose` 第 1796 行暴露 `showAllColumns / requestExport / focusSearch / toggleFilter / openFilter / clearSelection / getChartData / openCopyDialog`；**没有获取快照数据的方法**。
  - 结果导出通过 `export-request` 发出 `ResultExportSnapshot`，由 `QueryWorkspace` 打开 `ResultExportDialog`（`exportOpen` 第 386 行、`handleExportRequest` 第 407 行左右）。
- `src/App.vue`：
  - 查询执行调用 `api.executeQuery(...)` 第 5401 / 5501 行；
  - `runQueryOnTab` 第 5263 行、`runPreparedQueryOnTab` 第 5162 行、`executeSqlOnTab` 第 5343 行；
  - 没有“静默执行/不写历史”的参数。
- `src-tauri/src/commands/query.rs`：
  - `execute_query` 第 44 行，参数 `history_sql: Option<String>`；
  - 第 73–79 行**无条件**调用 `record_query_history_timed`；
  - 成功/失败记录在第 130–152 行；**没有跳过历史的开关**。
- `src/lib/api.ts`：
  - `executeQuery` 第 287 行，参数 `(connectionId, sql, maxRows, operationId, historySql)`；没有 `recordHistory`；
  - `writeBinaryFile(path, hex)` 第 907 行、`writeTextFile` 第 883 行，可用于保存 PNG，无需新增 `plugin-fs`。
- `src/lib/pinned-results.ts`：固定结果只在内存中，最多 10 个、单个 10 MB、总计 50 MB；**没有归档、没有快照**。
- `package.json`：依赖中没有 `dom-to-image-more`；已有 `@tauri-apps/plugin-clipboard-manager`、`@tauri-apps/plugin-dialog`。
- `src-tauri/capabilities/default.json`：剪贴板仅允许 `read-text / write-text / write-html`，没有 `write-image`。
- `src/components/QueryWorkspace.vue` 没有将 `ColumnInfo` 类型/注释传给结果网格；`completionTables: ScopeTableColumns[]` 第 52 行包含当前库表的列元数据，但任意 SQL 的结果列不一定能对应到源表，因此快照第一版不显示 SQL 类型/注释。

**结论**：自动刷新与 PNG 快照均缺失；执行层需要增加“静默执行”开关，结果网格需要暴露快照数据。

### 4.3 期望行为（可验收）

#### A. 自动刷新

1. **入口**：结果工具栏新增自动刷新控件（复用 DBX 的“刷新按钮 + 间隔下拉”形态），选项：
   - 关闭 / 5 秒 / 10 秒 / 30 秒 / 60 秒 / 300 秒；
   - 选择任一间隔即启用；默认间隔 10 秒；按钮显示当前状态（如“自动刷新 10s”）。
2. **可刷新条件**（不满足时控件禁用并说明原因）：
   - 当前标签有成功的结果且不是错误/批量错误；
   - 最近一次执行是**单条可重跑的 SQL**（不是整个脚本多语句；`resultSets.length <= 1`）；
   - SQL 是只读语句（`SELECT` / `WITH` / `SHOW` / `EXPLAIN` / `DESCRIBE` / `PRAGMA`，按驱动判断）；
   - 标签不在手动事务中（`inTransaction === false`）；
   - 当前没有运行中的查询；
   - 不是“执行计划”视图、不是固定结果（固定结果不自动刷新）；
   - 查询没有使用无法复用的交互式参数（如果参数值仍保存在标签状态中则可复用；无法复用时禁用并提示）。
3. **刷新行为**：
   - 到点后重新执行最近一次成功执行的 SQL（同样的 `maxRows`、同样的参数值），更新结果；
   - **不写历史**（后端 `record_history = false`）；
   - 保留当前结果网格的列宽、列显隐、排序、本地筛选（如果新结果仍包含这些列）；行数变化时尽量保持滚动位置；
   - 刷新期间控件显示 loading，不阻塞编辑器；用户可以继续编辑 SQL（编辑后自动刷新暂停，见第 4 条）。
4. **自动停止**：
   - 用户手动运行、停止、切换标签、切换连接、关闭标签；
   - 用户修改 SQL（`tab.sql` 与最近执行 SQL 不一致）后自动停止，并提示“SQL 已修改，自动刷新已停止”；
   - 连续 3 次刷新失败后停止，显示最后一次错误；
   - 应用窗口隐藏/最小化时暂停，恢复后重新计时（可用 `document.visibilityState`；DBX 用 `canRefresh` 简化，mydb 可选择更稳妥的暂停）。
5. **状态范围**：自动刷新状态只保存在前端内存（按 tab id），不写入 localStorage、不随标签持久化；重启后默认关闭。
6. **手动刷新**：控件左侧的刷新按钮执行一次“静默刷新”（不写历史），与自动刷新使用同一路径；手动“运行”仍写历史。

#### B. 表格快照 PNG

7. **入口**：结果工具栏“导出…”旁新增“快照…”（或在导出菜单中增加“快照为图片…”）；固定结果也可使用（可选，第一版先支持实时结果）。
8. **快照内容**：使用当前结果网格**当前可见的列与当前本地筛选/排序后的行**；行号按当前顺序从 1 开始；NULL 显示为斜体 `NULL`；布尔显示 `true/false`；对象/数组按 JSON 文本显示（与网格显示一致）。
9. **快照选项**：
   - 主题：浅色 / 深色（默认跟随应用主题）；
   - 标题：默认标签名 + SQL 摘要，可编辑；
   - 显示字段名（默认开）；
   - 显示行号（默认开）；
   - 单元格换行（默认关）；
   - 转置（默认关）；
   - 紧凑模式（默认关）；
   - 窗口装饰（红黄绿圆点，默认开）；
   - 字段类型/注释：第一版**不提供**（任意 SQL 结果没有可靠的列元数据）；如果实现成本低，可在“结果列能唯一匹配到当前库某表”时显示，但不作为验收项。
10. **预览**：对话框内实时渲染快照预览（HTML），修改选项后即时更新；预览区域可滚动，导出时按完整内容尺寸截图，不只截可见区域。
11. **复制 PNG**：点击“复制图片”把 PNG 写入系统剪贴板；失败时提示“当前环境不支持复制图片，请使用保存”。
12. **保存 PNG**：点击“保存…”打开原生保存对话框，默认文件名 `<标签名>-YYYYMMDD-HHmmss.png`；通过 `writeBinaryFile(path, hex)` 写入；成功后 toast 显示路径；取消不报错。
13. **大结果保护**：当前结果超过 500 行时，对话框提示“快照可能较大”；超过 2000 行时禁止生成并提示先筛选/减少行数（查询默认上限 1000，通常不会触发）。
14. **失败处理**：PNG 生成失败（WebView 兼容、内存不足）时显示具体错误，不留下半截文件；保存失败时保留对话框。

### 4.4 DBX 源码落点与移植说明

| DBX 文件/符号 | 位置 | 处理方式 |
|---|---|---|
| `apps/desktop/src/composables/useDataGridAutoRefresh.ts` | 全文（62 行） | **移植逻辑**：`enabled / intervalSeconds / start / stop / setIntervalSeconds / toggle`；mydb 改为在 `App.vue` 中按 tab 管理，`canRefresh` 由当前标签状态计算；保留 `sweepKey` 思路用于按钮倒计时（可选） |
| `apps/desktop/src/components/common/AutoRefreshControl.vue` | 全文（99 行） | 参考“刷新按钮 + 间隔下拉 + 当前项勾选”的形态；**重写**为 mydb 的 `button`/`select`，去掉 shadcn、`@lucide/vue`、i18n |
| `apps/desktop/src/components/grid/DataGrid.vue` — `AUTO_REFRESH_INTERVAL_OPTIONS` | 第 820 行 | 直接采用 `[5, 10, 30, 60, 300]` |
| `apps/desktop/src/lib/gridSnapshot/gridSnapshot.ts` — `GRID_SNAPSHOT_CSS` / `formatGridSnapshotCell` / `renderGridSnapshotHtml` | 第 82 / 117 / 130 行 | **移植并适配**：保留 HTML 表格渲染、主题色、行号、转置、换行、紧凑、窗口装饰；类名从 `dbx-grid-snapshot` 改为 `mydb-grid-snapshot`，避免品牌混淆；数据源改为 mydb 的 `QueryResult` 可见列/行 |
| 同文件 — `gridSnapshotMetadataControlState` | 第 33 行 | 第一版不需要（不提供类型/注释开关）；如后续支持可移植 |
| `apps/desktop/src/lib/codeSnapshot/codeSnapshot.ts` — `snapshotElementToPng` | 第 343 行 | **移植核心**：动态 `import("dom-to-image-more")`、按完整 `scrollWidth/scrollHeight` 计算尺寸、按设备像素比与画布上限计算 `scale`、`onclone` 处理；去掉代码快照的行号 fallback 与 DBX 专用逻辑 |
| 同文件 — `copyPngDataUrlToClipboard` / `savePngDataUrlToFile` | 第 425 / 444 行 | 参考：桌面端 `writeImage`；mydb 保存改用现有 `writeBinaryFile`，不引入 `plugin-fs`；复制需新增 `clipboard-manager:allow-write-image` |
| `apps/desktop/src/components/grid/GridSnapshotDialog.vue` | 全文（231 行） | 参考选项与交互（主题、标题、行号、换行、转置、紧凑、复制/保存）；**重写**为 mydb modal，去掉 shadcn、i18n、拖拽 |
| DBX 根 `package.json` — `"dom-to-image-more": "^3.7.2"` | 依赖 | mydb 新增同一依赖（MIT）；动态 import，避免首屏体积 |

**必须裁剪**：字段类型/字段注释开关（第一版无元数据）、代码快照（SQL 编辑器截图）逻辑、DBX 的 `AppThemeAppearance` 主题体系、i18n、shadcn、拖拽、`plugin-fs` 保存路径。

**必须重写**：自动刷新与查询执行生命周期的对接（mydb 在 `App.vue` 执行 SQL，不在 grid 内）；`execute_query` 历史开关；快照数据获取（`ResultGrid` 暴露方法）；保存路径。

### 4.5 mydb 落点

**前端**

- `src/lib/api.ts`：
  - `executeQuery` 增加可选参数 `recordHistory = true`，invoke 参数 `recordHistory`；
  - 自动刷新/手动刷新调用时传 `false`。
- `src-tauri/src/commands/query.rs`：
  - `execute_query` 增加 `record_history: Option<bool>`；
  - `if record_history.unwrap_or(true) { record_query_history_timed(...) }`；
  - `explain_query` 不受影响（本来不写历史）。
- `src/App.vue`：
  - 新增每标签的自动刷新状态（内存 Map：`tabId -> { enabled, intervalSeconds, timer, lastSql, lastParams, failures }`）；
  - 在成功执行单条 SQL 后记录 `lastSql`（用于刷新）；批量脚本/多结果集不记录或标记不可刷新；
  - 新增 `startAutoRefresh(tabId, seconds)`、`stopAutoRefresh(tabId)`、`refreshQueryTab(tabId)`；
  - `refreshQueryTab` 复用现有执行路径，但传 `recordHistory=false`，并设置 `running`/`operationId`，避免与手动运行并发；
  - 切换标签/连接、SQL 编辑、手动运行、关闭标签时停止；
  - 把状态与回调传给 `QueryWorkspace`（新增 props/emits）。
- `src/components/QueryWorkspace.vue`：
  - props：`autoRefreshEnabled`、`autoRefreshInterval`、`autoRefreshAvailable`、`autoRefreshReason`、`autoRefreshLoading`；
  - emits：`set-auto-refresh`、`disable-auto-refresh`、`refresh-result`；
  - 在结果工具栏渲染控件（可新建 `AutoRefreshControl.vue`，props/emits 与 DBX 类似但用 mydb 样式）。
- 新增 `src/components/AutoRefreshControl.vue`（约 80 行）。
- `src/components/ResultGrid.vue`：
  - `defineExpose` 增加 `getSnapshotData(): { columns: string[]; rows: unknown[][]; title?: string }`，返回**当前可见列 + 当前过滤/排序后的行**；
  - 注意行数据是原始值数组，保持 NULL/布尔/对象类型，不要返回格式化后的显示字符串。
- 新增 `src/lib/grid-snapshot.ts`：
  - `renderGridSnapshotHtml(source, options): string`（移植 DBX，改类名/主题色/品牌）；
  - `snapshotElementToPng(element): Promise<string>`（动态 import `dom-to-image-more`）；
  - `pngDataUrlToBytes(dataUrl): Uint8Array`；`dataUrlToHex` 或直接生成 hex 供 `writeBinaryFile`；
  - 文件名清洗函数。
- 新增 `src/components/GridSnapshotDialog.vue`：
  - props：`open`、`source`（列/行/标题）、`appearance`；
  - 选项状态；`watch` 选项重渲染 HTML；预览容器用 `v-html`（内容由我们自己生成并转义，安全）；
  - 复制：`writeImage`（新增能力）或提示；
  - 保存：`saveDialog` + `api.writeBinaryFile(path, hex)`。
- `src/components/QueryWorkspace.vue`：结果工具栏增加“快照…”按钮，打开 `GridSnapshotDialog`，通过 `liveResultGrid.getSnapshotData()` 取数据。
- `package.json`：新增 `dom-to-image-more: ^3.7.2`。
- `src-tauri/capabilities/default.json`：新增 `clipboard-manager:allow-write-image`（如果复制图片要实现）；不新增 `plugin-fs`。

**后端**

- `src-tauri/src/commands/query.rs`：仅增加 `record_history` 参数与条件记录；不改执行/取消逻辑。
- `src-tauri/src/lib.rs`：`execute_query` 参数变化由 Tauri 自动映射，无需重新注册；但前端 invoke 参数名必须是 `recordHistory`。
- 测试：`record_history=false` 时不写 `history.json`；`record_history=true` 时仍写；自动刷新不改变 `history.json` 条数。

**样式**

- 自动刷新控件复用 `button ghost compact` 与现有下拉样式（参考 `TableViewMenu` 或 `select`）。
- 快照对话框复用 modal 样式；预览区深色/浅色由快照 HTML 自身背景决定，不依赖应用主题。
- 新增类名统一 `mydb-grid-snapshot`，不要使用 `dbx-` 前缀。

### 4.6 明确不做

- 结果归档到磁盘、归档文件重新打开、归档管理（DBX 的 result archive 是更大功能）。
- 自动刷新写入历史（必须静默）。
- 自动刷新用于固定结果、执行计划、图表/剖析/转置视图（只在“结果”网格视图启用）。
- 快照字段 SQL 类型/注释（第一版无元数据）、代码/SQL 编辑器快照、PDF/SVG 导出。
- 定时导出、快照上传、分享链接。
- 表数据网格（`TableDataView`）的自动刷新/快照；本项只做查询结果。
- 修改查询结果导出（CSV/JSON/Markdown/SQL INSERT）的现有逻辑。

### 4.7 验收标准

- [ ] 执行一条 SELECT，结果工具栏显示自动刷新控件，默认关闭。
- [ ] 选择 5 秒，结果每 5 秒刷新一次；`history.json` 条数不增加。
- [ ] 手动点击刷新按钮，结果刷新一次，历史不增加。
- [ ] 手动点击“运行”，历史增加一条。
- [ ] 修改 SQL 后自动刷新停止并提示；再次手动运行后可重新启用。
- [ ] 事务标签、错误结果、批量多语句结果、固定结果上控件禁用并说明原因。
- [ ] 关闭标签/切换标签后计时器停止（可用多次切换验证无后台刷新）。
- [ ] 连续 3 次刷新失败后自动停止并显示错误（可断开连接模拟）。
- [ ] 结果工具栏“快照…”打开对话框，预览显示当前筛选/排序后的行与可见列。
- [ ] 切换浅色/深色、行号、换行、转置、紧凑、标题，预览即时变化。
- [ ] 复制图片后能在剪贴板/聊天工具中粘贴 PNG。
- [ ] 保存 PNG 到桌面，文件可打开，内容与预览一致；取消保存不报错。
- [ ] 宽表（列多）/长表（行多）快照不被裁切；超过 2000 行时禁止并提示。
- [ ] NULL 显示为斜体 `NULL`，布尔显示 `true/false`，对象按 JSON 文本显示。
- [ ] `npm run check` 与 `cargo test` 通过；应用启动不因动态 import 失败而崩溃（生成时再加载）。

### 4.8 Apache-2.0 合规说明

- `gridSnapshot.ts` 与 `codeSnapshot.ts` 的 `snapshotElementToPng` 属于 DBX 派生代码；移植后在文件头标注，并在 `NOTICE` 登记 `gridSnapshot.ts`、`codeSnapshot.ts`。
- `useDataGridAutoRefresh.ts` 逻辑简单但同样派生；在 `App.vue` 内的实现若大量照搬，需在 `NOTICE` 说明；若重写为 mydb 生命周期，可在 CHANGELOG 注明“参考 DBX 自动刷新交互”。
- `dom-to-image-more` 为 MIT，需在 NOTICE/依赖说明保留其许可证；不得把库代码复制进 mydb。
- 快照 HTML 的 CSS 不得保留 `dbx-` 类名、DBX 品牌色/名称；改为 `mydb-` 并适配 mydb 主题。

---

## 5. B9-05 Redis Slowlog 只读面板

| 项 | 内容 |
|---|---|
| 编号 | B9-05 |
| 原标题 | P2-5 Redis 工作台增强（缩减为 Slowlog） |
| 优先级 | P2 |
| 预估 | 0.5~1 个开发会话 |
| 依赖 | 无；复用 `redis_client::connect` / 连接缓存、`RedisWorkspace`、`api.ts` |
| 复制方式 | 面板重写；解析与命令形状部分参考 |
| 去重 | 不包含 Pub/Sub、Dashboard、MONITOR、SLOWLOG RESET；现有 Redis 控制台可执行原始 `SLOWLOG GET`，但没有结构化展示与只读放行 |

### 5.1 用户问题与场景

- Redis 变慢时，用户希望直接看到最近的慢查询（命令、耗时、客户端、时间），而不是登录服务器执行 `redis-cli SLOWLOG GET`。
- 用户需要按耗时/时间排序、查看完整命令、复制命令，快速定位问题。
- 只读连接下，用户也应能查看慢日志（`SLOWLOG GET` 是读命令），但当前只读白名单不包含 `SLOWLOG`，会被拦截。
- 集群环境下，用户至少需要知道“当前只显示所连接节点的慢日志”，避免误以为看到了整个集群。

DBX 的 Redis Slowlog 面板提供条数选择、集群节点选择、可排序表格、详情对话框；mydb 第一版做“当前连接节点的只读慢日志”，集群节点选择延后。

### 5.2 现状核对（mydb）

- `src-tauri/src/commands/redis.rs`（397 行）：
  - `READ_COMMANDS` 第 7–50 行包含 `INFO / TIME / COMMAND / MEMORY / OBJECT`，**不包含 `SLOWLOG`**；
  - `ensure_read_only_redis` 第 52 行左右：只读连接执行 `SLOWLOG GET` 会被拒绝；
  - `redis_connection` 约第 57 行：按 connectionId 复用 `MultiplexedConnection`；
  - `redis_command` 第 386 行：先做只读校验，再 `redis_client::run_command`；
  - 没有 `redis_slowlog_get`。
- `src-tauri/src/redis_client.rs`：
  - `connect` 第 126 行返回 `redis::aio::MultiplexedConnection`；
  - `cluster_enabled` 第 224 行、`list_databases` 第 275 行会检测集群，但**仍使用单个 multiplexed 连接**；
  - 命令函数包括 `ping / scan_keys / key_detail / run_command` 等，**没有 slowlog 解析**；
  - `RedisCommandResult` 第 77 行只有 `output: String / elapsed_ms / truncated`，结构化展示需要新类型。
- `src/lib/api.ts`：Redis API 从第 1049 行开始，`redisCommand` 第 1204 行；没有 slowlog。
- `src/components/RedisWorkspace.vue`（1262 行）：
  - 左侧 key 列表、右侧 `redis-detail`（约第 919 行 header、下方详情）与 `redis-console`（约第 1152 行）；
  - 没有 Slowlog 页签/按钮/面板。
- `src/lib/types.ts`：没有 Redis slowlog 类型。
- 集群限制：mydb 的 `redis_client::connect` 只连接配置的 host/port；即使检测到 cluster，也只通过该连接执行命令。因此 `SLOWLOG GET` 只能看到该连接所指向节点的记录。

**结论**：需要新增 Slowlog 命令、解析类型、API 与对话框，并把 `SLOWLOG` 加入只读白名单。

### 5.3 期望行为（可验收）

1. **入口**：Redis 工作区命令控制台头部（“Redis 命令”标题旁）新增“慢日志”按钮；点击打开 `RedisSlowlogDialog`。对话框显示连接名与当前 `db`（提示 Slowlog 是实例级，不随 db 变化）。
2. **加载**：对话框打开时自动加载一次；提供“刷新”按钮；加载中显示 loading，失败显示完整错误。
3. **条数**：数字输入，默认 100，范围 1–10000；修改后点击“刷新”生效（不自动防抖请求，避免频繁命令）。
4. **表格列**：
   - ID；
   - 时间（Unix 秒转本地时间 `YYYY-MM-DD HH:mm:ss`）；
   - 耗时（微秒；显示原值，可加 `(x.xx ms)` 辅助）；
   - 命令（单行截断，title 显示全文）；
   - 客户端地址；
   - 客户端名称；
   - 点击表头可按 ID / 时间 / 耗时 / 命令排序（升/降切换）。
   - 如果所有条目的 `clientAddr` 与 `clientName` 都为空，隐藏这两列（对齐 DBX）。
5. **详情**：点击某行打开详情对话框，显示 ID、时间、耗时（微秒 + 毫秒）、完整命令（可换行滚动）、客户端地址、客户端名称；提供“复制命令”。
6. **只读放行**：只读连接允许查看 Slowlog；`SLOWLOG` 加入 `READ_COMMANDS`，因此只读控制台执行 `SLOWLOG GET` 也不再被拒绝。**不提供** `SLOWLOG RESET`（写操作），也不在 UI 中暴露。
7. **空状态**：无记录时显示“当前节点没有慢日志记录”；可补充提示“可能未超过 slowlog-log-slower-than 阈值，或慢日志被禁用”。
8. **集群提示**：连接检测为集群时，在对话框顶部显示“集群模式：仅显示当前连接节点的慢日志；节点选择将在后续版本提供”。不做节点下拉、不做 fan-out。
9. **错误**：Redis 版本过低/命令被禁用/权限不足时，显示原始错误；不吞错、不显示空表冒充成功。
10. **不持久化**：不保存 slowlog 结果、排序状态、条数；关闭对话框即清空。

### 5.4 DBX 源码落点与移植说明

| DBX 文件/符号 | 位置 | 处理方式 |
|---|---|---|
| `apps/desktop/src/components/redis/RedisSlowlogPanel.vue` | 全文（246 行） | 参考交互：条数输入、刷新、可排序表头、客户端列按需显示、详情对话框、复制命令；**重写**为 mydb modal + 现有 table/button 样式，去掉 i18n、shadcn、虚拟滚动、集群节点下拉 |
| `src-tauri/src/commands/redis_cmd.rs` — `redis_slowlog_get` | 第 609 行 | 参考命令签名（`connection_id, count, node_host, node_port`）；mydb 第一版只保留 `connection_id, count`，不加节点参数 |
| `crates/dbx-core/src/query/redis_ops.rs` — `redis_slowlog_get_core` | 第 1487 行 | 参考“取连接 → 执行 → 返回结构”的组织；mydb 直接在 `commands/redis.rs` 中调用 `redis_client::slowlog_get` |
| `crates/dbx-driver-redis/src/lib.rs` — `RedisSlowlogEntry` | 第 663 行 | **直接采用字段**：`id: u64`、`timestamp: i64`、`duration_micros: u64`、`command: String`、`client_addr: Option<String>`、`client_name: Option<String>`；mydb 类型放 `redis_client.rs` 并 `Serialize` camelCase |
| 同文件 — `get_slowlog` | 第 3023 行 | **移植解析逻辑**：`SLOWLOG GET <count>` 返回嵌套数组；每条至少 4 项 `[id, timestamp, duration_micros, [args...], client_addr?, client_name?]`；兼容 Int/BulkString；args 逐个转字符串后 `join(" ")`；`Nil` → None；畸形条目跳过 |
| 同文件 — 集群节点相关 | 全文 | **不移植**；mydb 第一版不做节点路由/fan-out |

**必须裁剪**：集群节点选择、`redis_cluster_master_nodes`、Pub/Sub、Dashboard、MONITOR、SLOWLOG RESET、i18n、shadcn、虚拟滚动、面板状态持久化。

**必须重写**：Rust 命令与解析（适配 `redis::Value` 与 mydb 的连接缓存）；对话框 UI；前端 API；集群提示。

### 5.5 mydb 落点

**后端**

- `src-tauri/src/redis_client.rs`：
  - 新增 `#[derive(Debug, Clone, Serialize)] #[serde(rename_all = "camelCase")] pub struct RedisSlowlogEntry { id: u64, timestamp: i64, duration_micros: u64, command: String, client_addr: Option<String>, client_name: Option<String> }`；
  - 新增 `pub async fn slowlog_get(connection: &mut MultiplexedConnection, count: usize) -> Result<Vec<RedisSlowlogEntry>, String>`：
    - `count` clamp 1..=10000；
    - `redis::cmd("SLOWLOG").arg("GET").arg(count as u64).query_async::<redis::Value>(connection)`；
    - 解析 `Value::Array`；每条 `Value::Array`；`Value::Int / BulkString` 兼容；命令参数数组转字符串（UTF-8 失败用 `to_string_lossy`）；客户端字段 `Nil` → None；畸形条目跳过；
  - 单测：用构造的 `redis::Value` 覆盖正常条目、BulkString 数字、缺客户端字段、畸形条目、空数组。
- `src-tauri/src/commands/redis.rs`：
  - `READ_COMMANDS` 增加 `"SLOWLOG"`；
  - 新增 `#[tauri::command] pub async fn redis_slowlog_get(app, state, connection_id, count) -> Result<Vec<RedisSlowlogEntry>, String>`：
    - `let mut connection = redis_connection(&app, &state, &connection_id).await?;`
    - `redis_client::slowlog_get(&mut connection, count).await`
  - 不检查 `connection_read_only`（读命令允许）；如未来加 RESET 再拦截。
- `src-tauri/src/lib.rs`：注册 `redis_slowlog_get`。
- 说明：`redis_connection` 返回的连接已按 connectionId 缓存；Slowlog 不切换 db，不需要 `ensure_database`。

**前端**

- `src/lib/api.ts`：`redisSlowlogGet(connectionId: string, count: number): Promise<RedisSlowlogEntry[]>`。
- `src/lib/types.ts`：`RedisSlowlogEntry`（camelCase 字段与 Rust 对应）。
- 新增 `src/components/RedisSlowlogDialog.vue`：
  - props：`open`、`connectionId`、`connectionName`、`database`、`cluster`（布尔，由父组件传入或首次加载时通过 `api.redisDatabases` 的 `cluster` 判断）；
  - 状态：`count=100`、`entries`、`loading`、`error`、`sortKey`、`sortAsc`、`selected`；
  - 打开时加载；刷新按钮；排序；详情对话框（可复用 modal 或内嵌详情区）；复制命令用 `writeClipboard`；
  - 表格用普通 `<table>` 或现有 grid 样式，不引入虚拟滚动（最多 10000 条，但默认 100；10000 条普通 DOM 可能卡，建议上限 1000 或分页；见 5.6）；
  - 客户端列按需显示；空状态/错误/集群提示。
- `src/components/RedisWorkspace.vue`：
  - 控制台头部新增“慢日志”按钮；
  - `slowlogOpen`、`slowlogConnection` 状态；
  - 挂载 `RedisSlowlogDialog`；
  - 传入 `connectionId`、`connectionName`、`database`；集群标记可从 `dbOptions`/`api.redisDatabases` 的 `cluster` 获取（`loadDatabases` 已返回 `cluster`，见 `RedisWorkspace.vue` 第 683–690 行）。
- 不修改 Redis key 列表、详情、控制台的现有行为。

**样式**

- 复用 `redis-console-header` 的按钮样式、`modal`、`redis-error`、`redis-empty`；表格可用 `table` + scoped 样式，或复用结果网格的简单表格样式。
- 排序指示用 `▲/▼` 文本或现有 `Icon`。

### 5.6 明确不做

- 集群节点选择、跨节点聚合、按节点分组。
- Pub/Sub、Dashboard、MONITOR、CLIENT LIST/KILL、CONFIG GET/SET。
- SLOWLOG RESET 或任何写命令。
- 慢日志导出、告警、与 AI 分析联动（可作为后续需求）。
- 面板状态持久化、自动定时刷新（用户可手动刷新；后续可加）。
- 修改 Redis 连接池/集群路由架构。

**实现注意**：`SLOWLOG GET` 的 count 上限虽是 10000，但一次性渲染 10000 行会卡；建议 UI 上限 1000（输入超过 1000 时提示并截断），或使用简单分页（每页 200）。本项验收以 1000 为上限。

### 5.7 验收标准

- [ ] Redis 工作区控制台头部出现“慢日志”按钮。
- [ ] 打开对话框自动加载；刷新按钮可重新加载；loading/错误/空状态正确。
- [ ] 条数默认 100；改为 10 后刷新只显示 10 条；输入 0/负数/超大值被 clamp 或提示。
- [ ] 表格显示 ID、时间、耗时、命令、客户端地址/名称；全部为空时客户端列隐藏。
- [ ] 点击表头按 ID/时间/耗时/命令排序，升降切换正确。
- [ ] 点击行打开详情，完整命令可滚动、可复制；时间/耗时显示正确。
- [ ] 只读连接可以打开并加载 Slowlog；只读控制台执行 `SLOWLOG GET 10` 不再被拒绝。
- [ ] 执行 `SLOWLOG RESET` 仍被只读模式拒绝，且 UI 不提供该操作。
- [ ] 集群连接显示“仅当前节点”提示；非集群不显示。
- [ ] 关闭对话框后重新打开，条数/排序恢复默认，不残留上次结果。
- [ ] `cargo test` 中 slowlog 解析单测通过；`npm run check` 通过。

### 5.8 Apache-2.0 合规说明

- `get_slowlog` 的解析结构（嵌套数组、字段顺序、Int/BulkString 兼容）来自 DBX；在 `redis_client.rs` 文件头标注派生说明，并在 `NOTICE` 登记 `crates/dbx-driver-redis/src/lib.rs`（仅解析逻辑）。
- `RedisSlowlogPanel.vue` 仅参考交互，不复制模板/样式/i18n；mydb 对话框为独立实现。
- 不复制 DBX 的 Redis 品牌图标、集群节点 UI、Pub/Sub 代码。

---

## 6. 待确认

以下问题在动工前需要用户/实施者确认；PM 已给出推荐方案，未确认时按推荐方案执行。

1. **B9-01 的跨驱动范围**：DBX 的条件批量更新 SQL 构造器只支持 MySQL（`data_grid_sql.rs` 第 1356 行显式返回 `None`）。mydb 是否要在第一版同时支持 PostgreSQL/SQLite？
   - 推荐：**同时支持三家**。MySQL 移植 DBX 分支；PostgreSQL/SQLite 用同一套“单列 SET + WHERE”逻辑重写，工作量增加约 0.3 个会话，但避免“只有 MySQL 能用”的产品割裂。
   - 若只做 MySQL：入口需按驱动禁用并说明，验收范围相应缩小。

2. **B9-03 数据搜索的默认范围与隐私**：数据搜索会读取表内容，可能涉及敏感数据。
   - 推荐：默认“结构”范围；切到“数据”后默认全选当前表，但必须由用户点击“开始搜索”，并在范围提示中写明“将读取表数据，仅在本地展示，不上传”。结果不持久化、不写日志。
   - 备选：默认不选任何表，用户手动勾选；更保守但多一步操作。
   - 需确认是否允许默认全选。

3. **B9-04 复制 PNG 的剪贴板能力**：当前 Tauri 能力只允许文本/HTML 写入。复制图片需要新增 `clipboard-manager:allow-write-image` 并使用 `writeImage`。
   - 推荐：**新增该能力并实现复制图片**；如果 WKWebView/Windows WebView2 实测失败，则降级为“仅保存 PNG”，并在按钮上提示。
   - 需确认是否接受新增该能力（权限范围仅图片写入，风险低）。

4. **B9-05 Redis 集群节点范围**：mydb 当前只有单个 multiplexed 连接，没有按节点连接池。第一版只能看所连接节点的慢日志。
   - 推荐：**第一版只查当前节点**，在集群连接上显示提示；节点下拉/聚合延后到独立需求。
   - 若必须第一版就支持节点选择：需要新增 `redis_cluster_master_nodes` 与按节点临时连接，工作量翻倍，不建议。

5. **B9-02 保留上限的默认值与迁移**：mydb 当前硬编码 100，DBX 默认 1000。
   - 推荐：**升级后默认 1000**，保留现有最多 100 条旧记录，不删除；用户在设置中可改回 200/100。
   - 备选：默认保持 100，仅提供可调选项；更保守，但与 DBX 默认不一致。
   - 需确认默认值。

6. **B9-03 搜索结果的“打开”行为**：当前计划复用 `openLinkedTable`，它会新建/复用带 `linkedFilter` 的表标签。若用户已打开同表但无筛选，会新增一个带筛选的标签，而不是替换现有标签。
   - 推荐：保持 `openLinkedTable` 现有行为（可回退、可对比）；不强制复用无筛选标签。
   - 需确认是否接受多标签。

---

## 7. 附录 A：DBX 源码地图（本批涉及）

| DBX 路径 | 作用 | 对应条目 |
|---|---|---|
| `crates/dbx-sql-data/src/data_grid_sql.rs` | 条件更新/计数 SQL、字面量格式化 | B9-01 |
| `src-tauri/src/commands/query.rs`（`execute_conditional_update` 第 168 行） | 条件更新执行入口 | B9-01 |
| `apps/desktop/src/components/grid/DataGridBulkEditDialog.vue` | 批量编辑对话框 | B9-01 |
| `apps/desktop/src/components/grid/DataGrid.vue` | 网格状态、预览计数、应用/确认 | B9-01 |
| `apps/desktop/src/components/grid/DataGridSqlPreviewDialog.vue` | SQL 预览 | B9-01 |
| `apps/desktop/src/lib/dataGrid/dataGridSqlPreview.ts` | SQL 预览文本 | B9-01 |
| `apps/desktop/src/lib/dataGrid/dataGridInlineBulkEdit.ts` | NULL/空值语义 | B9-01 |
| `crates/dbx-core/src/persistence/history.rs` | 历史保留/删除 | B9-02 |
| `src-tauri/src/commands/history.rs` | 历史命令 | B9-02 |
| `src-tauri/src/commands/app_settings.rs` | 保留设置命令 | B9-02 |
| `apps/desktop/src/composables/useHistoryRetentionSetting.ts` | 保留选项 | B9-02 |
| `apps/desktop/src/components/editor/EditorSettingsDialog.vue` | 设置 UI | B9-02 |
| `crates/dbx-sql-data/src/database_search_sql.rs` | 数据搜索 SQL | B9-03 |
| `crates/dbx-sql-data/src/database_structure_search_sql.rs` | 结构搜索 SQL | B9-03 |
| `crates/dbx-sql-data/src/database_search_columns_sql.rs` | 批量取列（本批不移植） | B9-03 |
| `crates/dbx-sql-data/src/database_search_probe_sql.rs` | 搜索探测（本批不移植） | B9-03 |
| `apps/desktop/src/lib/database/databaseSearch.ts` | 数据搜索前端映射 | B9-03 |
| `apps/desktop/src/lib/database/databaseStructureSearch.ts` | 结构搜索前端映射 | B9-03 |
| `apps/desktop/src/lib/database/databaseSearchBatch.ts` | 批处理常量 | B9-03 |
| `apps/desktop/src/components/search/DatabaseSearchPanel.vue` | 搜索面板 | B9-03 |
| `apps/desktop/src/composables/useDataGridAutoRefresh.ts` | 自动刷新 | B9-04 |
| `apps/desktop/src/components/common/AutoRefreshControl.vue` | 自动刷新控件 | B9-04 |
| `apps/desktop/src/lib/gridSnapshot/gridSnapshot.ts` | 快照 HTML/CSS | B9-04 |
| `apps/desktop/src/lib/codeSnapshot/codeSnapshot.ts` | PNG 生成/复制/保存 | B9-04 |
| `apps/desktop/src/components/grid/GridSnapshotDialog.vue` | 快照对话框 | B9-04 |
| DBX 根 `package.json` 的 `dom-to-image-more` | PNG 依赖 | B9-04 |
| `apps/desktop/src/components/redis/RedisSlowlogPanel.vue` | Slowlog 面板 | B9-05 |
| `src-tauri/src/commands/redis_cmd.rs` | Slowlog 命令 | B9-05 |
| `crates/dbx-core/src/query/redis_ops.rs` | Slowlog 核心 | B9-05 |
| `crates/dbx-driver-redis/src/lib.rs` | Slowlog 类型/解析 | B9-05 |

## 8. 附录 B：mydb 落点索引（本批涉及）

| mydb 路径 | 作用 | 对应条目 |
|---|---|---|
| `src/components/TableDataView.vue` | 表数据工具栏、选中行、过滤、待提交变更 | B9-01 |
| `src/components/FilterBuilderDialog.vue` | 条件构造器（可复用） | B9-01 |
| `src/components/ChangePreviewDialog.vue` | 现有 SQL 预览（参考） | B9-01 |
| `src/lib/sql-literal.ts` | 标识符/字面量（前端预览） | B9-01 |
| `src-tauri/src/commands/data.rs` | 表数据命令、`sql_literal`、只读校验 | B9-01 |
| `src-tauri/src/commands/query.rs` | `ensure_query_allowed`（只读） | B9-01 |
| `src-tauri/src/history.rs` | 历史存储 | B9-02 |
| `src-tauri/src/commands/history.rs` | 历史命令 | B9-02 |
| `src-tauri/src/settings.rs`（新建） | 最小应用设置 | B9-02 |
| `src/components/HistoryList.vue` | 历史列表 | B9-02 |
| `src/components/RightDock.vue` | 右侧历史页签 | B9-02 |
| `src/components/SettingsDialog.vue` | 设置分区 | B9-02 |
| `src/App.vue` | 历史状态/清空/删除接线；打开表/结构；查询执行 | B9-01/02/03/04 |
| `src-tauri/src/commands/search.rs` | 现有对象名搜索 | B9-03 |
| `src-tauri/src/commands/database_search.rs`（新建） | 结构/数据搜索命令 | B9-03 |
| `src/components/DatabaseSearchDialog.vue`（新建） | 搜索对话框 | B9-03 |
| `src/components/GlobalSearchDialog.vue` | 现有全局搜索（不改） | B9-03 |
| `src/components/TableDataView.vue`（`initialFilter`） | 搜索命中跳转 | B9-03 |
| `src/components/TableStructureView.vue` | 结构命中聚焦字段 | B9-03 |
| `src/components/QueryWorkspace.vue` | 结果工具栏、自动刷新控件、快照入口 | B9-04 |
| `src/components/ResultGrid.vue` | 结果网格、快照数据 | B9-04 |
| `src/components/GridSnapshotDialog.vue`（新建） | 快照选项/预览/复制/保存 | B9-04 |
| `src/components/AutoRefreshControl.vue`（新建） | 自动刷新控件 | B9-04 |
| `src/lib/grid-snapshot.ts`（新建） | 快照 HTML/PNG | B9-04 |
| `src-tauri/src/commands/query.rs` | `record_history` 开关 | B9-04 |
| `src-tauri/capabilities/default.json` | 剪贴板图片能力 | B9-04 |
| `src-tauri/src/commands/redis.rs` | Redis 命令、只读白名单 | B9-05 |
| `src-tauri/src/redis_client.rs` | Redis 连接/命令/解析 | B9-05 |
| `src/components/RedisWorkspace.vue` | Slowlog 入口 | B9-05 |
| `src/components/RedisSlowlogDialog.vue`（新建） | Slowlog 面板 | B9-05 |
| `src/lib/api.ts` | 新 API | 全部 |
| `src/lib/types.ts` | 新类型 | 全部 |
| `src-tauri/src/lib.rs` | 命令注册 | 全部 |

## 9. 实施完成定义（DoD）

单个条目完成需同时满足：

- [ ] 需求中的“期望行为”逐条实现，未实现项明确记录到 `CHANGELOG.md` 的 `[Unreleased]`（不得静默缩水）。
- [ ] 验收标准在 `examples/demo.db` 或现有连接上逐项勾选；数据库相关条目至少覆盖 SQLite，能在本地 MySQL/PostgreSQL 复测的尽量复测。
- [ ] `npm run check` 通过；`cargo test` 通过（含新增单测）。
- [ ] 新增 Rust 命令已注册；新增 TS 类型已同步；无 `any` 滥用（必要时用具体类型）。
- [ ] 只读连接、空条件、错误路径、取消路径均有处理，不只覆盖成功路径。
- [ ] 未引入新的数据库驱动、平台形态或专有依赖；新增依赖许可证已记录。
- [ ] 若复制了 DBX 代码：文件头标注、`NOTICE` 登记、README 第 294 行“独立实现”表述更新、CHANGELOG 注明来源。
- [ ] 未自动提交、未打包、未修改版本号；等待用户后续“更新app/合并代码”指令。

---

*本文档为 2026-12-01 DBX 复制批次 9 的唯一交付物；未修改任何源码、CHANGELOG、BACKLOG、README、版本号或构建产物。*
