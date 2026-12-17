# 变更记录（Changelog）

版本号只在你明确要求「更新版本」时提升。两次版本更新之间的所有改动先记录在 **[Unreleased]**，版本更新时整体移入新的版本小节并写上日期；普通提交不再修改 `package.json` / `src-tauri/Cargo.toml` / `src-tauri/tauri.conf.json` / `package-lock.json` 中的版本号。

## [Unreleased]

### 新增

- **Redis Cluster / Sentinel**：Redis 连接新增拓扑选择「单机 / Cluster / Sentinel」。Cluster 模式填写种子节点（每行一个 `host:port`，支持 `redis://` / `rediss://` 前缀、用户名密码和 IPv6），后端通过 `CLUSTER SLOTS` 发现所有主节点，键扫描逐个主节点执行 `SCAN` 并合并结果，`DBSIZE` 汇总所有主节点，逻辑库固定为 `db0`；Sentinel 模式填写 Sentinel 节点列表和 Master 名称，自动发现当前 Master 后连接，仍可切换逻辑库。连接信息中 Cluster 的 `redis-cli` 自动带 `-c`，并附上节点 / Master 注释；两种拓扑都不支持 SSH 隧道，前端选择后隐藏 SSH 选项，后端保存与连接时也会拒绝，避免把多个节点错误地塞进单一本地转发。旧配置缺少 `redis_mode` 时按单机加载，`host` / `port` 与首个种子节点保持一致；`ConnectionConfig` 新增 `redis_mode` / `redis_nodes` / `redis_sentinel_master`。

- **导出脱敏规则**：查询结果导出、表数据导出（当前页 / 选中行 / 全部匹配）与对象树导出的对话框新增按列脱敏，支持全部掩码、保留首尾、邮箱、手机号、身份证、银行卡、姓名和自定义正则；可搜索列名、实时预览掩码结果、随时停用。规则只改写导出文件，网格显示、数据库、复制与执行历史保持原始值；按连接 + 表（查询结果为连接级）保存在 `mydb.exportMasks.v1`，最多保留 200 个范围。前端直接生成的 CSV / JSON / Markdown / SQL / XLSX 在写文件前应用规则；「全部匹配」和对象导出的流式写入由 Rust 使用同一套语义掩码，无效自定义正则会拒绝导出而不是退回原文。

### 修复

- **只读模式 SQLite PRAGMA 绕过**：只读分类器此前只检查 `PRAGMA` 后的第一个标识符，带 schema 限定或引号的写法（`PRAGMA main.wal_checkpoint`、`PRAGMA 'main'.'wal_checkpoint'`、`` PRAGMA `main`.`optimize` `` 等）会绕过 `wal_checkpoint` / `optimize` / `incremental_vacuum` 拦截。现在对无参数的 PRAGMA 重新扫描整条语句（保留引号内容、剥离注释），上述写法都会被拒绝；`PRAGMA main.table_info(t)` 等只读内省写法不受影响。补充正反回归用例。
- **只读模式 MariaDB 可执行注释绕过**：MariaDB 会执行 `/*M! ... */`、`/*M!100100 ... */` 注释体内的 SQL，只读分类器此前只拒绝 MySQL 的 `/*! ... */`，可把写操作或 `load_file` 藏在 `/*M! */` 中。现在 MySQL 方言连接遇到两种可执行注释都直接拒绝，并补充回归用例。
- **只读模式 PostgreSQL 副作用函数补漏**：危险函数名单新增 `lo_create` / `lo_unlink` / `lo_put` / `lo_from_bytea` / `lo_truncate` / `lowrite`（大对象写入）、`brin_summarize_*` / `gin_clean_pending_list`（索引页维护）、`pg_replication_slot_advance` / `pg_copy_*_replication_slot`（复制槽写入）、`pg_stat_reset*`（统计信息重置）与 `pg_wal_replay_pause` / `pg_wal_replay_resume`，避免只读连接通过 `SELECT function(...)` 触发写副作用；补充回归用例。
- **SQLite 字段修改的类型 / 默认值注入**：SQLite 重建字段（修改类型、可空或默认值）时，类型文本直接拼进 `CREATE TABLE`、默认值也原样拼接；恶意服务端可在 `data_type` 或默认值中返回 `INTEGER); DROP TABLE victim; --`，用户保存一次无关修改就会执行。现在整个类型按标识符加引号（SQLite 保留类型亲和性，`PRAGMA table_info` 仍返回原文），默认值改用片段校验拒绝分号、注释、未闭合引号 / 括号与顶层逗号；补充恶意类型与默认值的回归测试。
- **结构同步生成 DDL 的元数据注入**：结构同步按源库字段类型 / 默认值生成 `CREATE TABLE`、`ADD COLUMN`、`ALTER COLUMN` 时原样拼接服务端元数据。现在按 MySQL / PostgreSQL / SQLite 方言校验类型与默认值片段，不安全时不再生成语句并给出警告；MySQL 默认值的原始表达式分支同样校验，普通文本回退为重引号字面量（分号与注释落在字符串内，不会执行），PostgreSQL 保留原始表达式，校验失败即放弃生成。补充 `INT); DROP TABLE victim; --`、`0); DROP TABLE victim; --` 等拒绝用例。
- **字段编辑器预填元数据未校验**：字段编辑器的类型 / 默认值由服务端元数据预填，保存时直接拼进生成的 ALTER 语句。新增前端 `isSafeSqlFragment`（方言感知的引号 / 括号 / 注释 / 分隔符扫描，与 Rust 规则一致），不安全时拒绝生成并提示手动修改。
- **PostgreSQL 字面量在 `standard_conforming_strings = off` 下可被反斜杠逃逸**：应用生成的 PostgreSQL INSERT / UPDATE / DELETE、SQL 导出、对象搜索 LIKE、服务器角色查询、对象详情与 `regclass`、Navicat NB3 导入与条件更新过滤此前使用普通 `'...'` 字面量，只加倍单引号；服务端关闭标准字符串后，值末尾的反斜杠会转义收尾引号，后续文本变成 SQL。现在统一使用 `E'...'` 字面量并先加倍反斜杠、再加倍单引号（E-string 的转义语义与 `standard_conforming_strings` 无关），补充恶意反斜杠 / 引号组合回归测试；SQLite 与 MySQL 行为不变。
- **MySQL 例程导出的固定分隔符**：全库导出 MySQL 存储过程 / 函数时固定使用 `DELIMITER $$`，例程体（字符串或注释）中出现 `$$` 会提前结束 `CREATE`，其余内容按独立语句执行。现在按例程体生成随机 `$$mydb<uuid>$$` 分隔符，并确保正文不包含该串；补充回归测试。
- **生成 SQL 的 `--` 注释头可被换行截断**：数据导出、结构同步、数据同步与 SQL 文件执行历史把表名、连接标签、文件名、状态和警告直接写进 `--` 注释；对象名含 `\r` / `\n` 时注释提前结束，其余内容成为可执行 SQL。现在统一经 `comment_text` 把换行折叠为空格，补充回归测试。
- **结构同步危险语句确认只看开头**：结构同步对话框此前只把以 `DROP ` 开头的语句列入危险清单，`ALTER TABLE ... DROP COLUMN`、`DROP VIEW / INDEX / DATABASE / SCHEMA` 或 `TRUNCATE` 不会触发输入确认。现在按整条语句匹配 `DROP TABLE|VIEW|INDEX|DATABASE|SCHEMA|COLUMN` 与 `TRUNCATE`，命中即要求确认。
- **HTML 预览可被 `<meta http-equiv="refresh">` 导航**：结果集 HTML 预览使用 sandbox，但 meta refresh 仍会让预览框架跳转到远程地址（IP / 时序泄露，并在查看器内加载攻击者内容）。现在先用 DOMParser 解析并移除所有 `http-equiv=refresh` 的 meta（包括字符引用混淆形式），解析器不可用时回退正则。
- **Markdown 导出的链接 / 图片注入**：查询结果、复制为 Markdown、数据库文档与结果对比 / 剖析导出的表格单元格此前只转义 `\` 与 `|`，单元格文本中的 `[` `]` `<` `>` 可构造 Markdown 链接、图片与原始 HTML。现在统一转义（`\[` `\]`、`&lt;` `&gt;`），列剖析标题中的来源标签也折叠换行并转义；同时修正数据库文档 `mdCell` 的重复转义。
- **TSV / HTML 文档导出的公式注入补漏**：结果对比摘要 TSV、列剖析 TSV 与数据库文档 HTML 报告的列名、来源标签与单元格值此前未走公式防护，粘贴进 Excel 或作为 HTML 表格导入时可触发公式。现在与 CSV 导出共用 `guardFormulaText`（受设置中心开关控制），TSV 单元格同时折叠制表符与换行。
- **复制列名的公式注入补漏**：结果网格右键「复制列名」直接写剪贴板，恶意列名以 `=` / `+` / `-` / `@` 开头时粘贴进表格会变成公式。现在经 `guardedClipboardText` 处理。
- **无密钥时本地敏感数据降级明文**：`secureSetItem` 在钥匙串密钥不可用且目标键没有旧密文时，直接把值以明文写入 localStorage；密钥初始化失败后，查询标签 SQL、AI 对话、数据集等会静默变成明文，与静态加密承诺不符。现在无密钥时写入一律失败关闭，保留已有密文，由调用方显示保存失败。
- **含密码剪贴板在读取失败时不清空**：60 秒自动清空逻辑在读取当前剪贴板失败时直接放弃，含密码文本可能长期留在剪贴板。现在读取失败也会尝试清空，只有清空自身失败才放弃。
- **备份目录可写性探测使用可预测文件名**：探测文件名为 `.mydb-backup-test-<pid>`，可被同目录其他进程预置符号链接，把探测写入引向其他文件。现在使用随机 UUID 并以 `create_new` 独占创建。
- **导出文件权限与落盘完整性**：表数据 SQL、全库导出与 XLSX 导出的临时文件按进程 umask（通常 0644）创建，可能被其他本地用户读取，且未 fsync 就 rename，崩溃后可能留下截断文件。现在 Unix 下以 `0600` + `create_new` 创建，写入完成后 `sync_all` 再替换目标。
- **SQLite 备份 / 恢复的符号链接与临时文件**：SQLite 备份目标用 `exists()` 判断（跟随符号链接，悬空链接返回 false），`VACUUM INTO` 会通过悬空链接创建文件；恢复临时文件使用可预测名字、继承源权限且未 fsync，安全备份名精确到秒也可预测。现在目标存在性改用 `symlink_metadata`，恢复临时文件使用随机名 + `create_new` + `0600` + `sync_all` 后 rename，安全备份文件名追加 UUID。
- **导入 / 打开文件先检查后按路径读取**：CSV / JSON 导入、SQL 文件读取（编辑器与执行路径）与 GridFS 上传此前先读元数据再按路径读取，文件可在两步之间被替换为更大的文件而绕过大小限制。现在在同一句柄上检查并读取，再用 `take(cap + 1)` 兜底；CSV 嗅探与解析复用同一句柄并 `seek(0)`。
- **CSV / JSON 导入资源上限**：CSV 新增 100 MB 与 500,000 行上限；JSON 的 50 MB 上限改为有界读取（检查后文件增长也不会无限缓冲），并明确提示非 UTF-8 文件。
- **XLSX 解压炸弹**：`.xlsx` 是 ZIP，磁盘大小不能反映 calamine 解压后的内存占用。现在解析前读取 ZIP 中央目录，拒绝条目数超过 10,000 或声明解压总量超过 512 MB 的文件；`zip` 作为直接依赖加入（与 calamine 使用同一版本）。
- **MongoDB 备份恢复资源上限**：`manifest.json` 此前无上限读取，集合 dump 用 `lines()` 读取可被超长行耗尽内存。现在清单读取最多 10 MB，每行最多 16 MB 并校验 UTF-8，超出时按文档序号报错。
- **GridFS 上传 / 下载的大小竞态与缓冲**：上传先检查元数据再按路径读取，文件可被换成超大文件；下载先完整读入内存再检查 500 MB 上限。现在上传在同一句柄上检查并 `take(200 MB + 1)` 读取，下载在读取时即用 `take(500 MB + 1)` 限制。
- **Windows 备份文件名模板**：模板可包含 `:`（NTFS 备用数据流）与 `CON` / `NUL` / `COM1` 等设备名，生成路径可能指向设备或 ADS。Windows 下现在替换 `< > : " | ? *` 与控制字符、去掉结尾空格 / 点、为保留设备名加 `_` 前缀；其他平台行为不变。
- **服务端 DDL 可附带多条语句**：SQLx 0.9 的 `raw_sql` 会执行以 `;` 分隔的多条语句，MySQL 连接还启用了 `CLIENT_MULTI_STATEMENTS`。数据复制的同引擎建表、SQLite 表 / 视图复制与字段重建、MySQL / PostgreSQL 视图复制此前直接执行服务端返回的 DDL（`SHOW CREATE`、`sqlite_master`、`pg_get_viewdef`），恶意或被攻破的源库可让用户在另一个生产连接上执行任意 SQL。现在执行前要求 DDL 是单条 `CREATE TABLE / VIEW / INDEX`，拒绝 MySQL / MariaDB 可执行注释和触发器 / 事件等有副作用的对象，校验失败即中止。
- **结构同步直接使用源 DDL**：结构同步对目标缺失的表会原样生成源连接 `SHOW CREATE` / `sqlite_master` 的 DDL，再到目标连接执行。现在先做单条 `CREATE TABLE / VIEW` 校验，不通过时不再使用源文本，改为按已校验的字段元数据生成基础建表语句并给出警告。
- **PostgreSQL 建表 DDL 元数据注入**：PostgreSQL 表结构 / 表 DDL 导出按 `data_type` 与 `default_value` 拼接 `CREATE TABLE`，此前未校验；恶意服务端可返回 `int; DROP TABLE victim; --` 之类的字段类型或默认值。现在两处片段按 PostgreSQL 方言校验，不安全时拒绝生成并提示手动处理；普通数组默认值（`ARRAY[1, 2]`）与 E-string 不受影响。
- **SQL 片段校验可被反斜杠 / E-string 引号奇偶绕过**：`is_safe_sql_fragment` 此前只按一种会话设置解释字符串。MySQL 的 `NO_BACKSLASH_ESCAPES` 与 PostgreSQL 的 `standard_conforming_strings = off` 会改变普通字符串中 `\'` 的结束位置，`'a\''; DROP TABLE victim; --'`、`E'\''; DROP TABLE victim; --'` 在一个解释下是一个字符串、在另一个解释下是多条语句。现在片段包含反斜杠时同时按两种读取校验，两边都安全才放行；同时允许 PostgreSQL 数组下标内的顶层逗号，避免 `ARRAY[1, 2]` 默认值被误拒。
- **表数据导出与 MongoDB 备份文件权限 / 落盘**：表数据 CSV / JSON / SQL 导出的临时文件与 MongoDB 备份的集合文件、清单此前按 umask（通常 0644）创建且未 fsync，其他本地用户可读，崩溃后可能留下截断文件。现在 Unix 下统一以 `0600` + `create_new` 创建，写入完成后 `sync_all` 再提交 / rename。
- **外键引用动作的元数据注入**：结构同步与表 DDL 导出按服务端 `information_schema` 返回的 `ON DELETE` / `ON UPDATE` 原文拼接 `ALTER TABLE ... ADD CONSTRAINT ... FOREIGN KEY`，恶意或被攻破的源库可返回 `CASCADE; DROP TABLE victim; --`，额外语句会被写进在目标连接执行的同步 SQL（或导出文件）。现在只接受 SQL 标准动作（`NO ACTION` / `RESTRICT` / `CASCADE` / `SET NULL` / `SET DEFAULT`，大小写与空白规范化），其余值拒绝生成该外键语句并给出警告；`NO ACTION` 继续省略不写。补充恶意动作与普通 `CASCADE` / `SET NULL` 的回归测试；SQL 导出因外键被跳过时也会记入失败清单而不是静默遗漏。
- **SQLite 字段重建恢复触发器时的语句拼接**：修改 SQLite 字段会重建表，再按 `sqlite_master` 中的 `type, sql` 恢复原索引与触发器；触发器正文本身包含分号，而 `raw_sql` 会执行以 `;` 分隔的多条语句，被篡改的数据库文件可在 `sqlite_master.sql` 中写入 `CREATE TRIGGER ... END; DROP TABLE victim; --`，用户保存一次字段修改就会执行。现在恢复前按类型校验：索引必须是单条 `CREATE INDEX`，触发器必须是单条 `CREATE TRIGGER`，`BEGIN ... END` 完整闭合且 `END` 之后除一个结尾分号外不能再有任何记号；未知对象类型直接中止并回滚。补充触发器正文含分号 / 字符串 / `CASE`、`WHEN CASE ... END` 与追加语句的正反用例。
- **PostgreSQL 参数类型转换的类型名注入**：应用生成的 PostgreSQL INSERT / UPDATE / DELETE 把服务端 `format_type` 返回的字段类型原样拼进 `$n::<类型>` 占位符。语句走扩展协议不会执行多语句，但恶意类型 `int, admin = true` 能借顶层逗号改写 UPDATE 实际写入的列。现在拼接前按 PostgreSQL 方言校验类型片段，不安全时省略转换，由 PostgreSQL 按目标列推断类型或让语句直接失败；补充普通类型（`timestamp(3) with time zone`、`character varying(20)[]`）与恶意类型（逗号、注释、分号）的单测。
- **MySQL 全库导出的反斜杠转义可被导入端当成 SQL**：全库导出的文本值由服务端 `QUOTE()`（OceanBase 为客户端 `mysql_quote_literal`）生成反斜杠转义的字面量，文件头此前只写 `SET NAMES` / `SET FOREIGN_KEY_CHECKS`。若导入会话启用了 `NO_BACKSLASH_ESCAPES`，`\'` 会被读成「反斜杠 + 结束引号」；被攻破的源库只需返回一个以 `\'` 结尾再拼接语句的值，导出文件导入生产库时就会执行其中的 SQL。现在 MySQL 导出在文件头保存 `@@SQL_MODE` 并固定为 `NO_AUTO_VALUE_ON_ZERO`（与 mysqldump 一致，同时保留 0 自增值），文件尾恢复原模式；补充固定 / 恢复语句可被内置 SQL 文件执行器正确切分与执行的回归测试。
- **MySQL 事件导出的调度元数据注入**：不支持 `SHOW CREATE EVENT` 的兼容服务器（OceanBase 等）会用 `information_schema.events` 拼装 `CREATE EVENT`，其中 `interval_value` / `interval_field` 未加引号直接拼进 `EVERY ...`。被攻破的源库返回 `1; DROP TABLE victim; --` 时，导出文件在目标库执行就会带上额外语句。现在数值必须是纯无符号整数、单位必须属于 MySQL 文档列出的间隔单位，异常值直接中止该事件的导出并记入失败清单，不会写出可执行内容；补充恶意数值 / 单位的单测。

- **导出脱敏编辑器导致生产构建失败**：`ExportMaskEditor.vue` 开头缺少 `<script` 的 `<`，`vue-tsc` 未报错但 `npm run build` 解析 SFC 时把后续 TypeScript 泛型当成未闭合标签而失败。补回起始尖括号，`npm run build` 恢复正常。

- **Redis Cluster / Sentinel 的服务器信息显示**：Cluster 客户端会把 `INFO` 改写成 Map，服务器信息面板按字符串解析时直接报「未返回 INFO」；现在 Cluster 连接改为直连第一个主节点读取 `INFO`，并按连接配置把「运行模式」显示为 cluster / sentinel、Cluster 状态标记为已启用。连接列表与标题栏的 Redis 摘要也会显示 `Cluster · host:port` / `Sentinel · host:port · master`；`commands/info.rs`、`App.vue`。

- **Redis 键扫描达到上限时误显示「已全部加载」**：`SCAN` 的最后一批可能越过数量上限且游标已归零，前端只看 `cursor` 判断是否还有下一页，导致被截断时仍显示已全部加载；Cluster 一次性扫描所有主节点、返回 `cursor: 0` 时同样如此。现在结果同时携带 `truncated`，前端显示「已达到单次数量上限」并提示缩小 MATCH 或提高上限；`redis_client.rs`、`RedisWorkspace.vue`。

- **表数据导出隐藏列时表头 / JSON 键 / SQL 列错位**：当前页与选中行导出会先把数据投影到可见列，但 CSV 表头、JSON 对象键和 SQL INSERT 列名仍使用全部列，隐藏列存在时列名与值数量 / 顺序不一致。现在统一使用投影后的可见列；`components/TableDataExportDialog.vue`。

- **SQL 编辑器跨标签撤销串数据**：所有查询标签共用同一个 CodeMirror 视图，切换标签时只整体替换文档，而全量替换同样会写进撤销栈，切换后按 `Cmd+Z` 可能恢复成另一个标签的 SQL。现在按标签缓存 `EditorState`（最多 32 个，按最近使用淘汰），切走时保存文档、光标与撤销历史，切回时恢复并重新配置方言 / 补全；`SqlEditor.vue`。

### 优化

- **查询结果流式读取**：SQLite、MySQL、PostgreSQL 的查询执行从 `fetch_all` 后再按 `max_rows` 截断，改为逐行流式收集，只保留前 `max_rows` 行，其余结果继续排空以保证连接池状态干净。大结果集不再先把全部行读进内存再丢弃，内存峰值只与展示上限相关；`db/sqlite.rs`、`db/mysql.rs`、`db/postgres.rs`。
- **执行历史异步落盘**：每条 SQL 不再同步「读取全量历史 + 插入 + 加密全量 + fsync」，改为内存缓冲 + 300ms 防抖后台写盘。历史面板直接从内存读取，刚执行的语句立即可见；清空 / 删除仍立即写盘；应用退出时在 `RunEvent::Exit` 同步补写，写入失败保留待写状态并在下次记录时重试；`history.rs`、`lib.rs`。
- **连接与设置读取缓存**：`connections.json` 与 `settings.json` 增加按路径 + 修改时间 + 文件长度的进程内缓存，本进程保存后立即更新缓存，避免执行每条语句时反复读取和解析配置；文件被外部改动导致时间戳 / 长度变化时自动失效；`storage.rs`、`settings.rs`。
- **结果网格渲染**：可见行内每个单元格的格式化文本、悬浮提示、格式警告、覆盖值、只读 / 冻结状态与冻结列偏移改为在 computed 中一次性预计算，模板不再对同一单元格重复调用 `effectiveCell` / `formatCellForColumn` / `formatWarningForColumn` / `cellTitle`（原先每格 3~4 次），滚动与编辑后的重绘开销明显降低；`components/ResultGrid.vue`。
- **启动拆包**：`App.vue` 中只在需要时渲染的 `TableDataView`、`TableStructureView`、`ErDiagram`、`MongoWorkspace`、`RedisWorkspace` 以及 11 个带父级 `v-if` 的对话框改为 `defineAsyncComponent`；`QueryWorkspace` 新增 `visible` 门控，冷启动停在工作台时不再创建 CodeMirror 编辑器，首次进入查询视图后才加载，之后保持挂载以保留撤销历史。主包从 1,941.72 kB（gzip 608.47 kB）降至 957.90 kB（gzip 291.39 kB），编辑器与 CodeMirror / SQL 解析依赖拆成按需 chunk；`App.vue`、`components/QueryWorkspace.vue`。
- **树级导入批量提交**：对象树 CSV / JSON 导入从逐行 `insert_row` 改为每 500 行一个事务（`apply_table_changes`），失败只回滚当前批次、之前批次保留，错误信息带出记录范围；JSON 文件读取与解析移到 `spawn_blocking`，导入向导读取 CSV / JSON / XLSX 也移出异步运行时，避免大文件阻塞其他命令；`commands/data.rs`、`commands/import_wizard.rs`。
- **对象导出 SQL 批量 INSERT**：对象右键导出的 SQL 从每行一条 `INSERT` 改为最多 500 行 / 1 MB 一批的多行 `INSERT`，与数据库级导出保持一致，减少大表导出脚本的重复语句；`commands/data.rs`。

### 内部

- **README 重写**：把原先近 340 行的逐项功能清单和发布签名维护细节压缩成工具定位、主要功能、下载与本地构建说明，减少重复描述，只保留用户真正需要的信息。
- `db::sql_guard` 的 `strip_sql` 增加引号保留策略（`Quoted::Drop / Identifiers / All`），PRAGMA 分析改用保留全部引号内容的重扫描；补充 schema 限定、引号与 MariaDB 可执行注释的单元测试。
- 新增 `db::is_safe_sql_fragment` 与 `SqlFragmentDialect`，作为结构同步、SQLite 字段重建与前端 `alter.ts` 共用的片段校验规则；新增 `db::postgres_string_literal`，统一生成不受 `standard_conforming_strings` 影响的 `E'...'` 字面量；新增 `commands::comment_text` / `comment_line`，统一折叠生成注释中的换行。相关调用点改为复用这些 helper，并补充各模块单测。
- `src-tauri/Cargo.toml` / `Cargo.lock` 新增 `zip = 9.8.2`（`default-features = false`）直接依赖，仅用于 XLSX 解压前检查中央目录；与 calamine 已使用的版本一致，不引入重复实现。
- `SECURITY.md` 支持范围更新为当前 `0.16.x`，只读模式说明补充 MariaDB 可执行注释、SQLite 限定 PRAGMA 与 PostgreSQL 副作用函数；修正 Redis 已支持 SSH 隧道的过时描述。同步补充 SQL 片段校验、PostgreSQL E-string、静态加密失败关闭、导入 / 恢复上限、导出权限与 fsync、HTML 预览与 Markdown / 公式防护的新边界。
- `db::sql_guard` 新增 `ensure_single_statement` / `ensure_create_table_or_view` / `ensure_create_index`，统一用两种反斜杠读取检查语句数量与对象类型；`escape_passes` 同时服务只读分类与 DDL 校验。数据复制、SQLite 字段重建 / 表与视图复制、MySQL / PostgreSQL 视图复制、结构同步的源 DDL 全部接入这些 helper，并补充多语句、可执行注释、触发器 / 事件与索引误判的单元测试。
- `db::is_safe_sql_fragment` 改为可执行两次解析（默认转义与字面反斜杠），PostgreSQL 额外跟踪数组方括号深度；`db::skip_quoted` 按方言与 E-string 选择转义规则。补充 E-string、MySQL 反斜杠、数组默认值与括号不配对的回归测试。
- PostgreSQL `build_table_ddl` 返回 `Result`，在拼接前校验字段类型与默认值；`table_structure` 与 `dump_table_ddl` 传播错误。补充恶意类型 / 默认值与普通数组、E-string 的单测。
- 新增 `commands::canonical_fk_action`，把外键引用动作限制在 SQL 标准集合内；结构同步的 `add_foreign_key_sql` 与 SQL 导出的 `add_foreign_key_statement` 共用该 helper，遇到未知动作返回 `None`，并补充 helper 与生成 SQL 的单测。
- 新增 `db::sql_guard::ensure_create_trigger`：为 SQLite 触发器定义做结构扫描（跳过注释与引号、统计 `BEGIN` / `CASE` / `END` 深度与 `WHEN` 表达式里的 `CASE`），只接受单条 `CREATE [TEMP] TRIGGER`；`ensure_single_statement` 无法直接用于含内部分号的触发器正文。SQLite 字段重建的索引 / 触发器恢复循环接入该 helper 与 `ensure_create_index`，并补充单测。
- PostgreSQL `cast_for` 改为只对通过 `is_safe_sql_fragment` 的 `data_type` 生成 `::<类型>`，不安全或找不到字段时返回空串；新增参数转换单测。
- 全库导出的 MySQL 文件头 / 文件尾改为引用 `MYSQL_DUMP_SQL_MODE_PIN` / `MYSQL_DUMP_SQL_MODE_RESTORE` 常量，固定与恢复 `sql_mode`；新增回归测试验证两条语句能被 `split_sql_script` 正确切分。
- 新增 `db::mysql::mysql_event_schedule_interval` 与 `MYSQL_EVENT_INTERVAL_FIELDS`，把 `ON SCHEDULE EVERY` 的数值与单位校验从 `mysql_event_ddl` 中抽出；补充合法 / 恶意数值与单位的单测。

- **Redis 拓扑抽象**：`redis_client.rs` 用 `RedisConnection::{Single, Cluster}` 统一实现 `ConnectionLike`，所有键操作、命令控制台与键详情无需区分底层连接；Cluster 的 `INFO` 返回 Map，`cluster_enabled` 走 `CLUSTER INFO` 兜底；`Cargo.toml` 的 redis 依赖启用 `cluster-async` 与 `sentinel` feature。新增 `normalize_mode`、`parse_nodes`、`parse_cluster_slots` 单测（节点列表去重、userinfo / IPv6、端口校验、主节点去重）。

- **导出脱敏实现**：新增 `src/lib/export-mask.ts`（规则校验、掩码、行级应用、按范围持久化）与 `components/ExportMaskEditor.vue`，接入 `ResultExportDialog` / `TableDataExportDialog` / `ExportDialog` / `ObjectCategoryGroups`；`api.ts` 的 `exportTableRows` / `exportObject` 增加 `maskRules` 参数。Rust 新增 `export_mask.rs`（与前端语义一致的规则编译与行级掩码、无效正则报错）并接入 `commands/export.rs` 与 `commands/data.rs::export_stream`，`Cargo.toml` 新增 `regex = "1"`；补充 7 个 Rust 单测与 11 个前端用例（含 `maskRuleIssue`）。
- **持续集成**：新增 `.github/workflows/ci.yml`，在 `macos-latest` 上对 push `main` 与 Pull Request 运行 `npm ci`、`npm run check`、`npm run test`、`cargo test`、`npm run build`；Actions 固定现有 commit SHA，权限仅 `contents: read`。
- **前端单元测试**：引入 Vitest 5.1.2，新增 `npm run test` / `test:watch`；首批 13 个用例覆盖 `sql-statements`（语句切分、注释 / 美元引号、光标所在语句）、`csv-safety`（公式注入防护）与 `dangerous-sql`（缺 WHERE / DROP / TRUNCATE / DROP COLUMN 识别）。
- **第一批性能改造实现说明**：`history` 抽出 `HistoryBuffer` / `HistoryState`，后台 flush 线程用 `flush_scheduled` 合并写入，`record_at` / `load_scrubbed` 等文件路径辅助仅保留给测试；`storage` / `settings` 的缓存结构各自持有 `Mutex<Option<...>>`，设置缓存 `load` 与测试用 `load_at` 分离；`ResultGrid` 新增 `GridCellModel` / `GridRowModel`，并移除模板中不再使用的 `hasOverride` / `formatWarningForColumn` / `cellTitle` / `isNull` 辅助函数。`cargo test`（265 项）与 `npm run check` 均通过。

## [0.16.0] - 2026-12-09

### 新增

- **应用内更新检查**：帮助菜单新增「检查更新…」，只在用户点击时请求 GitHub Releases 的 `latest.json`，不会后台联网。对话框显示新版本号、更新说明和下载进度，下载完成后用内置 minisign 公钥校验更新包签名，校验失败拒绝安装；安装完成提示手动重新打开 mydb。未配置更新签名密钥的发布不会产生更新产物，检查时会直接返回当前已是最新版本。
- **连接环境标记与生产护栏**：连接配置新增「连接环境」（未标记 / 生产 / 预发 / 开发），生产连接在侧栏、标题栏显示红色「生产」徽标，并在窗口顶部常驻红色警示条；执行缺少 WHERE 的 UPDATE / DELETE、DROP、TRUNCATE、DROP COLUMN 等危险 SQL 时，生产连接必须输入连接名才能确认（不受「危险 SQL 二次确认」总开关影响），普通连接保留原有的复选框确认。SQL 编辑器与 SQL 文件执行两条路径都生效。Redis 命令控制台在生产连接下执行 FLUSHALL、FLUSHDB、SHUTDOWN、DEBUG、CONFIG SET、SCRIPT FLUSH、CLUSTER RESET 等高风险命令时同样必须输入连接名，并额外对 KEYS、MONITOR 给出生产环境性能警告。对象树的删除 / 清空 / 截断与批量维护、数据导入传输的「先清空目标表」、MongoDB 控制台的集合级写命令确认也统一套用：目标连接为生产时改为输入连接名确认。后端保存连接时会规范化环境标记并拒绝未知值，旧版 `connections.json` 缺少该字段时自动按「未标记」加载。
- **只读连接的会话级兜底**：SQLite、MySQL、PostgreSQL 的只读连接在建立每条池内连接时，会额外尝试设置会话级只读（`PRAGMA query_only = ON`、`SET SESSION TRANSACTION READ ONLY`、`SET SESSION CHARACTERISTICS AS TRANSACTION READ ONLY`），作为命令层拦截之外的纵深防御；兼容内核不支持该语句时不会阻断连接，命令层仍会拒绝写入。Redis / MongoDB 没有等价的会话级开关，继续依赖命令层与数据库账号权限。
- **执行历史与本地敏感数据加密**：应用首次使用时生成一把随机 256 位 AES-GCM 密钥并保存在操作系统钥匙串（Debug 构建沿用开发版凭据文件）。`history.json` 整体加密保存；WebView localStorage 中的查询标签 SQL、SQL 片段 / 收藏脚本、已保存数据集、MongoDB 控制台草稿、AI 对话记录、表视图与数据库文档也使用同一把密钥加密。旧版本留下的明文历史与 localStorage 值会在下一次读取时透明迁移为密文。密钥丢失（例如重置钥匙串）后旧数据无法解密：历史面板会提示读取失败而不会覆盖原文件；前端保留原密文、拒绝在无密钥时覆盖，并把解密失败的旧值另存到 `<原键名>.undecryptable` 后再写入新值。主题、字体、窗口布局等纯界面配置仍为明文。

### 修复

- **MongoDB 控制台只读模式绕过**：只读连接此前只拦截 `insert` / `update` / `delete` 等方法调用，`db.runCommand` / `adminCommand` 可执行任意写命令（如 `createUser`、`drop`、`$out` 聚合）。现在只读连接只允许白名单内的诊断类原始命令（`ping`、`serverStatus`、`listCollections`、`count` 等），其余一律拒绝；`aggregate` 管道含 `$out` / `$merge` 时无论是否只读都拒绝执行。补充回归测试。
- **对象搜索 LIKE 转义不完整**：MySQL 库内对象搜索把用户输入直接拼进 `LIKE '...'` 字面量，仅转义单引号；默认 `sql_mode` 下反斜杠会转义引号，`\' OR 1=1 --` 这类输入可改变语法结构。现在先移除 NUL、再转义反斜杠与单引号，补充测试。
- **剪贴板 / HTML 报告的公式注入补漏**：查询结果、表数据、结果对比、转置、图表数据、MongoDB 结果复制到剪贴板以及数据集 HTML 报告此前未做公式防护，恶意的单元格文本（以 `=`、`+`、`-`、`@` 开头）粘贴进 Excel 会触发公式或 DDE。所有复制格式与 HTML 报告统一走 CSV 公式注入防护，受设置中心「安全」开关控制（默认开启）。
- **复制格式的公式防护开关失效**：`copy-extractor` 的 DSV / HTML / 原始文本复制路径自带一套弱转义且在传参时被写死为关闭，设置中心开关对这些复制格式不起作用；改为统一使用 `csv-safety` 的防护规则并读取开关状态。
- **SSL 模式静默降级**：连接配置的 `ssl_mode` 为未知值（如手改 `connections.json` 写成 `require`）时，MySQL、PostgreSQL 与 Redis 驱动会回退为明文连接；保存连接时也不校验取值。现在保存与连接两处都只接受规定取值（SQL 为 `disabled` / `preferred` / `required` / `verify-ca` / `verify-full`，Redis 为 `disabled` / `required`），未知值直接报错；连接信息中的 Redis URL / CLI 也会按实际 TLS 状态显示 `rediss://` 与 `--tls`。
- **复制含密码连接信息缺少后端确认**：`connection_info` 命令忽略前端的 `includePassword` 参数，只要请求 `UrlWithPassword` 格式就读取并返回密码。现在必须显式传 `includePassword: true`（前端仅在二次确认后发送），否则返回错误。
- **MySQL 事件 DDL 字面量转义不完整**：服务器不支持 `SHOW CREATE EVENT` 时，由 `information_schema` 拼装的近似 DDL 只把单引号加倍，默认 `sql_mode` 下含反斜杠的注释 / 时间值可提前结束字符串；改为先转义反斜杠再转义单引号。
- **只读模式 MySQL 可执行注释绕过**：MySQL 会执行 `/*! ... */` 与 `/*!50000 ... */` 注释体内的 SQL，原只读分类器把它们当普通注释剥掉，`SELECT 1 /*!50000 INTO OUTFILE '/tmp/x' */` 会被误判为只读语句。现在只读连接遇到 MySQL 可执行注释直接拒绝，并补充回归测试。
- **只读模式 MySQL `sql_mode` 绕过**：`NO_BACKSLASH_ESCAPES` 下反斜杠不再转义引号，`ANSI_QUOTES` 下双引号是标识符；只读分类器此前只按默认 `sql_mode` 解释剥离字符串，`SELECT 'a\'; DELETE FROM t; -- '` 或 `SELECT "load_file"('/etc/passwd')` 可能被误判为只读。现在 MySQL 语句同时按默认模式与 `NO_BACKSLASH_ESCAPES` 两种字符串语义各检查一遍，双引号内容也保留参与危险函数扫描，任一解释下不是只读就拒绝；补充回归测试。
- **数据库文档 Markdown 导出的 HTML 注入**：Markdown 查看器通常允许原始 HTML，表名 / 字段名 / 索引 / 外键 / 注释等来自数据库的文本直接写入报告时可能被当作 HTML 执行。Markdown 与 HTML 导出统一对这些文本做 HTML 转义，正常字符显示不变。
- **AI Base URL 可能明文发送密钥**：此前只在前端提示公网 `http://` 端点的风险，后端仍会照常发送。现在 Rust 端在保存 Key、对话、流式对话与获取模型列表前统一校验 Base URL：公网 HTTP 直接拒绝并提示改用 HTTPS，仅 localhost、回环、RFC 1918 内网与 IPv6 ULA 地址允许明文 HTTP，本地 Ollama / 局域网自建端点不受影响。
- **MongoDB 备份恢复可被符号链接引向任意文件**：备份清单虽已拒绝路径分隔符，但恢复读取时仍会跟随符号链接；现在用 `symlink_metadata` 拒绝符号链接和非普通文件；导出集合数据文件改用 `create_new` 独占创建，避免备份目录中的预置链接在写入时被跟随。
- **只读模式方括号标识符绕过**：SQLite 允许用 `[name]` 引用标识符，`SELECT [load_extension]('/tmp/evil')` 是真实函数调用，但只读分类器在扫描危险函数时丢弃了方括号内容，可绕过 `load_extension` / `readfile` / `writefile` 拦截。现在与 `"..."`、`` `...` `` 一致保留标识符内容参与调用扫描，补充正反用例。
- **AI 请求可能被跳转降级或转发**：AI 命令使用的 HTTP 客户端此前跟随任意 30x 跳转，恶意或被攻破的端点可把 HTTPS 请求降级为明文 HTTP，或把 API Key 与 SQL 转发到其他主机。现在只跟随与原始请求完全同源（协议、主机、端口一致）的跳转，其余直接拒绝，并补充跳转策略单测。
- **对象导出可能留下半截文件或跟随符号链接**：对象树导出（CSV / JSON / SQL / DDL）此前直接打开目标路径写入，取消或失败会留下不完整文件，目标路径若是预置符号链接还会写到其他文件；MongoDB GridFS 下载同样直接写目标路径。现在统一先写同目录随机临时文件，成功后再 rename 覆盖目标，失败或取消时清理临时文件并保留原文件。
- **开发版凭据临时文件可预测**：macOS Debug 构建的 `dev-credentials.json` 临时文件使用 `进程号 + 纳秒` 命名并允许覆盖，理论上可被预置路径干扰，写入失败时还会残留含密码的临时文件；改为随机 UUID + `create_new`，失败时删除临时文件。
- **执行历史明文保存凭据**：`CREATE USER ... IDENTIFIED BY`、`ALTER USER / ROLE ... PASSWORD`、`SET PASSWORD` 等语句此前原样写入 `history.json`，密码会长期留在磁盘。现在写入前把凭据字面量替换为 `***`（保留语句结构与引号），包含 `IDENTIFIED BY` / `IDENTIFIED WITH` / `SET PASSWORD` 的错误信息也会截断并标注「凭据已隐藏」；打开历史面板时会对旧版本留下的记录做一次性清理。
- **AI 请求携带数据库凭据**：AI 对话框会把当前 SQL 与数据库错误原样发给用户配置的提供商，`CREATE USER ... IDENTIFIED BY '...'` 中的密码以及带 `IDENTIFIED BY` / `SET PASSWORD` 字面量的错误回显会离开本机。现在发送前在本地按与执行历史相同的规则脱敏：凭据字面量替换为 `***`，错误按关键字截断并标注「凭据已隐藏」；「发送预览」显示脱敏后的实际请求内容。普通查询、含 `password` 字段的 SELECT 不受影响。
- **只读模式 `EXPLAIN ANALYSE` 绕过**：PostgreSQL 接受 `ANALYSE` 作为 `ANALYZE` 的拼写，`EXPLAIN ANALYSE` 会实际执行语句，而只读分类器此前只检查 `ANALYZE`。现在两种拼写都拒绝，并补充回归用例。
- **MongoDB 备份读取仍可被符号链接竞态利用**：清单与集合文件此前先 `symlink_metadata` 检查、后按路径打开，攻击者可在两步之间把文件替换为符号链接。现在 Unix 用 `O_NOFOLLOW` 直接打开（Windows 保留 `symlink_metadata` 检查），关闭检查与打开之间的窗口。

### 优化

- **发布签名与自动更新产物**：`release-installers` 工作流支持可选的 Apple Developer ID 签名 + 公证（`APPLE_CERTIFICATE` / `APPLE_CERTIFICATE_PASSWORD` / `APPLE_ID` / `APPLE_PASSWORD` / `APPLE_TEAM_ID`）与 Windows Authenticode 签名（`WINDOWS_CERTIFICATE` / `WINDOWS_CERTIFICATE_PASSWORD`），缺少 Secrets 时保持原有未签名出包流程；配置 `TAURI_SIGNING_PRIVATE_KEY` 后自动追加 `createUpdaterArtifacts`，上传 macOS `*.app.tar.gz` + `.sig`、NSIS `.exe.sig`，并由校验任务生成、上传 `latest.json`；`SHA256SUMS.txt` 纳入 `*.app.tar.gz`。README / SECURITY 补充签名配置、更新通道与私钥保管说明；`.gitignore` 忽略 CI 生成的 `tauri-build-config.json`。
- **发布产物校验**：Release 工作流新增 `SHA256SUMS.txt` 与每个安装包的 `.sha256` 文件，构建完成后自动生成并上传；README 补充校验命令。
- **发布工作流加固**：第三方 Actions 固定到 commit SHA（注释保留版本），macOS / Windows 构建设置 90 分钟超时，校验任务 10 分钟超时，避免构建挂起长期占用 runner。
- **安全文档**：新增 `SECURITY.md`，说明信任边界、凭据 / 网络 / WebView / SQL / AI 数据处理、只读模式的边界、发布完整性与已知限制；README 新增「安全」小节和安装包校验说明。仓库已启用 GitHub 私有漏洞报告，`SECURITY.md` 中的报告入口可直接使用。
- **含密码连接信息复制后自动清空剪贴板**：「复制含密码 URL」仍保留二次确认，复制成功后启动 60 秒计时；到时若剪贴板内容未被替换就清空，用户期间复制了别的内容则不覆盖，减少密码在剪贴板中长时间残留。
- **依赖与供应链自动化**：新增 `.github/dependabot.yml`（npm、Cargo、GitHub Actions 每周检查更新）与 `security-audit` 工作流（每周及手动运行 `npm audit` 与 `cargo audit`，Actions 固定 commit SHA、权限仅 `contents: read`）；`SECURITY.md` 同步补充这些措施与 GitHub secret scanning / push protection 状态。

### 内部

- **应用内更新实现**：`src-tauri/Cargo.toml` 新增 `tauri-plugin-updater`，`lib.rs` 注册插件并在帮助菜单加入「检查更新…」，capability 增加 `updater:default`，`tauri.conf.json` 写入 minisign 公钥与 GitHub `latest.json` 端点（`createUpdaterArtifacts` 不写入主配置，避免本地无密钥构建失败）；前端新增 `src/lib/updater.ts`（`useUpdater` 组合式函数，管理检查 / 下载 / 安装状态与进度），`App.vue` 接入菜单、Esc 关闭、模态框互斥与失败重试，`styles.css` 补充进度条与说明样式；`package.json` 新增 `@tauri-apps/plugin-updater`。
- **更新清单生成脚本**：新增 `scripts/make-latest-json.mjs`，从已上传的签名产物生成 `latest.json`（universal macOS 包同时登记 `darwin-aarch64` / `darwin-x86_64`，NSIS 登记 `windows-x86_64`），缺少签名产物时跳过并返回 0；已用伪造产物验证生成结果与空目录分支。
- **连接环境标记**：`ConnectionConfig` 新增 `environment` 字段（serde 默认空串，兼容旧配置），`validate_config` 统一小写化并拒绝未知值；前端新增 `src/lib/connection-environment.ts`，连接对话框、侧栏、标题栏、生产警示条与危险 SQL 对话框共用同一套标签 / 判定逻辑。`ConfirmDialog` 新增可选的 `requiredText` 输入确认，Redis 高风险命令、对象树删除 / 清空 / 截断 / 批量维护复用它；`ObjectBrowser` / `MongoWorkspace` 增加 `connectionName` / `production` 透传，MongoDB 控制台确认框在生产连接下切换为输入连接名。补充环境标记规范化与 SQLite 会话只读单测。
- `db::sql_guard` 补充 MySQL 可执行注释拒绝逻辑的单元测试（普通块注释与优化器提示仍然放行）。
- **MySQL 只读分类双解析**：`strip_sql` 增加反斜杠转义开关，`ensure_read_only_sql` 对 MySQL 分别按默认模式与 `NO_BACKSLASH_ESCAPES` 各分类一次；双引号内容在调用扫描中按标识符保留（覆盖 `ANSI_QUOTES`），补充按模式分歧构造的攻击用例。
- **原子写入临时文件加固**：设置文件、导出文件、二进制 / 文本导出与 MongoDB 备份清单的临时文件改用随机后缀并以 `create_new` 独占创建，避免可预测的临时文件名被预置符号链接后写入任意路径；写入失败时的清理逻辑不变。
- **依赖漏洞扫描（2026-12-03）**：`npm audit --omit=dev`（公共 registry）0 个漏洞；`cargo audit` 扫描 750 个 Rust 依赖 0 个漏洞，7 条警告均为未维护 / 仅 Linux 目标 / 已弃用版本提示（chrono、proc-macro-error、zbus_names、zvariant、zvariant_derive、glib、pin-project-lite），没有已发布 macOS / Windows 安装包中的可利用漏洞报告。
- **Rust 后端禁止 unsafe**：`src-tauri/src/lib.rs` 增加 crate 级 `#![forbid(unsafe_code)]`，把「后端没有手写 unsafe」从约定变成不可被局部 `allow` 覆盖的编译期约束；当前全部代码通过检查。补充 AI Base URL 校验与 MongoDB 备份符号链接拒绝的单元测试。
- **安全文档更新**：`SECURITY.md` 补充 localStorage 实际保存范围（SQL 片段、已保存数据集、MongoDB 控制台历史）、AI Base URL 校验、剪贴板自动清空、MongoDB 备份符号链接处理、自动化依赖审计，以及自建 Tauri command 没有逐命令 ACL 的边界说明；本机静态加密落地后更新「凭据处理」与「已知限制」：说明密钥保管、明文迁移、密钥丢失后果与「加密只保护静态文件」的边界。
- **安全文档补充远程来源与跳转边界**：`SECURITY.md` 说明 Tauri 2.12 的 remote-origin 保护（未声明 `remote` 的 capability 不会把自定义 command 暴露给远程页面）与 AI 请求的同源跳转限制；对象导出与 GridFS 下载的原子写入说明同步更新。
- `db::sql_guard` 新增方括号标识符用例（`SELECT [load_extension](...)` 拒绝、`SELECT [note] FROM t` 放行）；`commands::ai` 新增跳转策略单测（同源跟随、跨域 / 跨端口 / HTTPS→HTTP 拒绝）；`EXPLAIN ANALYSE` 补充拒绝用例。
- **执行历史脱敏**：新增 `redact` 模块，识别注释、字符串、quoted identifier 与 dollar-quote 后遮蔽凭据字面量；`history::save_file` 落盘前统一脱敏，`load` 对旧记录做一次性清理。新增 8 个脱敏单测与 2 个历史落盘 / 迁移测试。
- **本机静态加密实现**：Rust 新增 `local_crypto` 模块（`aes-gcm` + `base64` + `rand`，钥匙串 `local-storage` / `key` 条目缓存于 `OnceLock`，信封格式 `mydb:v1:<nonce>:<ciphertext>`），暴露 `local_storage_key` 命令；`history` 读写透明加解密，`cfg(test)` 下保持明文以免单测访问钥匙串，另有注入密钥的往返 / 篡改 / 错误密钥单测。前端新增 `src/lib/secure-storage.ts`（`@noble/ciphers` 同步 AES-GCM，`main.ts` 在挂载前取密钥，取不到时回退明文保证可用），`ai-session` 改为首次调用时懒加载，`datasets` / `mongo-console` / `sql-snippets` / `sql-files` / `table-views` / `database-docs` / 查询标签迁移到加密读写；无密钥时不覆盖已有密文，解密失败先备份 `<键名>.undecryptable`。
- **AI 请求脱敏**：新增前端 `src/lib/redact.ts`，与 Rust `redact` 模块保持同一套规则；`AiSqlDialog` 在组装提示词时对当前 SQL 与数据库错误应用，发送预览同步显示脱敏后的内容。
- **MongoDB 备份读取加固**：`commands::restore` 的 `manifest.json` 与集合数据文件改用 `O_NOFOLLOW` 打开（非 Unix 保留符号链接检查）；`src-tauri/Cargo.toml` 新增仅 Unix 使用的 `libc` 直接依赖。
- **后端代码精简（安全批次）**：`db::sql_guard` 的危险函数扫描只做一次小写转换，且 MySQL 第二种字符串语义仅在语句含反斜杠时复查；`history` 抽出 `scrub` / `write_file`，打开历史时不再重复脱敏；MongoDB 聚合校验抽出 `pipeline_from_stages`，控制台改为直接复用、不再做 JSON 序列化往返；`commands::data` 的二进制 / 文本导出改走共享原子写入，`keychain` 的开发版凭据复用配置文件的原子写入；`connections` 的 Redis TLS 判定收敛为一个谓词。导出与开发版凭据写入失败时的提示文案改为共享写入器的措辞。
- **前端代码精简（安全批次）**：`AiSqlDialog` 用 computed 缓存脱敏后的 SQL / 错误，输入时不再重复扫描；`clipboard` 去掉多余的 `clearValue` 状态，计时器闭包直接捕获待清空文本；`ResultTranspose` 的行 / 全量复制共用同一公式防护单元格函数，行为不变。

## [0.15.0] - 2026-12-02

### 新增

- **连接类型品牌图标**：新建 / 编辑连接对话框的数据库类型改为带图标的自定义下拉，按「基础类型 / MySQL 协议兼容 / PostgreSQL 协议兼容」分组；MySQL、MariaDB、TiDB、OceanBase、PolarDB for MySQL、PolarDB-X、TDSQL、GreatSQL、GoldenDB、KingbaseES、PanWeiDB、GBase 8c、Vastbase、HighGo、MogDB、IvorySQL、openGauss、GaussDB、PolarDB for PostgreSQL、AntDB 都显示各自的品牌图标，连接侧栏、工作区、首页与标题栏沿用同一套图标。下拉支持方向键 / Home / End / Enter / Esc，空间不足时向上展开并在视口内滚动。
- **OceanBase（MySQL 模式）连接**：连接对话框的数据库类型新增 OceanBase（MySQL 模式），内部复用 MySQL 驱动，默认端口 2881、默认库 `mysql`，用户名支持 `root@租户名` 形式；对象树、查询、表结构、数据编辑 / 导入导出、结构同步与数据同步等 MySQL 能力全部可用。OceanBase Oracle 模式暂不支持，对话框内已提示。
- **OceanBase 展示与导入导出**：连接侧栏、标题栏、工作区与首页显示 OceanBase 名称和图标（新增 `assets/drivers/oceanbase.svg`）；服务器信息页驱动显示 `oceanbase`，连接信息可生成 `jdbc:oceanbase://`；mydb JSON 导入导出保留 flavor，DBeaver / Navicat 导入可识别 OceanBase 类型。
- **OceanBase 自动识别**：测试连接会读取服务器 `VERSION()`，检测到 OceanBase（MySQL 模式）时自动把数据库类型切换为 OceanBase 并显示版本号，原来按 MySQL 配置的连接无需重建；已选 OceanBase 时只显示检测结果，不重复切换。
- **国产数据库兼容（MySQL / PostgreSQL 协议）**：连接类型下拉按「MySQL 协议兼容」「PostgreSQL 协议兼容」分组，新增 TiDB、PolarDB for MySQL、GoldenDB（中兴通讯）、PolarDB-X、TDSQL（MySQL 版）、GreatSQL，以及 KingbaseES（人大金仓）、openGauss、GaussDB、PolarDB for PostgreSQL、Vastbase（海量数据）、HighGo（瀚高）、MogDB（云和恩墨）、IvorySQL，共用对应协议驱动，默认端口分别为 4000 / 3306 / 3306 / 3306 / 3306 / 3306 与 54321 / 5432 / 8000 / 1921 / 5432 / 5866 / 5432 / 5432。连接侧栏、标题栏、工作区、服务器信息、执行计划、恢复与同步对话框统一显示所选内核名称；测试连接会先读版本串，未识别时再检查 `version_comment`、厂商版本变量（GreatSQL、PolarDB、TDSQL、GoldenDB）或 HighGo `kernel_version()`，自动识别内核并切换连接类型。另补充 MariaDB（MySQL 协议，3306）以及 PanWeiDB（中国移动磐维）、GBase 8c（南大通用）、AntDB（亚信科技）三个 PostgreSQL 协议内核（默认 5432）；openGauss 系中带品牌名的版本串会优先识别为自身内核。GBase 8a 虽使用 MySQL 协议，但服务端不实现预处理语句，暂不开放（见下方说明）。
- **CSV 公式注入防护**：查询结果、表数据当前页、表数据导出、对象树导出、MongoDB 文档与命令结果等全部 CSV 导出，统一对以 `=`、`+`、`-`、`@`、制表符或回车开头的文本加单引号前缀，避免在 Excel / Numbers / LibreOffice 中打开时触发公式或 DDE 命令；JSON 数字与电话号、负数等纯数字文本（如 `+8613800138000`、`-5`）保持原样。设置中心「安全」新增开关（默认开启），关闭后导出原始文本；XLSX 本就按字符串写入，不受影响。

### 修复

- **OceanBase 服务器信息**：连接与服务器信息面板的「驱动」跟随连接类型显示 `OCEANBASE`（此前即使选了 OceanBase 也显示 `MYSQL`）；按 MySQL 类型连接 OceanBase 时，服务器信息新增「服务器类型：OceanBase（MySQL 兼容模式）」提示。
- **OceanBase 内部库隔离**：对象树的数据库列表、全局对象元数据与库内搜索不再出现 `oceanbase`、`__recyclebin` 等租户内部模式；新建 / 删除数据库时后端与「新建数据库」对话框都会拒绝这些系统库，避免误操作租户内部对象。
- **OceanBase 元数据兼容回退**：导出数据时 `information_schema.columns.extra` 不可用会回退到 `generation_expression` 判断生成列；事件 DDL 读取失败会回退到事件定义查询；`SHOW FULL PROCESSLIST` 不可用会回退到短格式并按列名取值（兼容 OceanBase 多出的 Tenant / Ip / Port 列）；库内搜索的例程与字段查询失败不再连带丢弃已命中的表。
- **OceanBase 账号显示与授权**：服务器用户列表隐藏 MySQL 式 Host 列并按 `user@tenant` 搜索；用户详情读取 `SHOW GRANTS` 时优先使用不带 Host 的账号形式，失败再回退带 Host 形式；授权 / 回收对话框对 OceanBase 只显示并生成 `'user@tenant'`，不再追加 Host。
- **OceanBase 导出字面量**：导出数据不再依赖 OceanBase 兼容层未必提供的 `QUOTE()`、`CONCAT()` 与 `CAST ... AS BINARY`：文本列按原值读取后在客户端转义，二进制列用 `HEX()` 返回十六进制再在客户端包成 `X'...'`；导出失败时会逐列探测并在错误中点名具体列，单元格二进制读取在 `CAST AS BINARY` 失败时回退为直接切片。
- **日期时间值不再静默变 NULL**：MySQL / OceanBase 查询结果中的 DATE、DATETIME、TIMESTAMP、TIME 改为按服务器文本形式读取，修复零日期、超过 24 小时的 TIME 等合法值被 chrono 解码失败后显示为 NULL 的问题；非文本行仍保留 chrono 解码回退。
- **无主键表在 OceanBase 上的行编辑提示**：OceanBase 版本不支持带 LIMIT 的 UPDATE / DELETE 时，行内编辑与删除会返回明确原因，并提示该表没有主键、需先添加主键，而不是只显示原始语法错误。
- **跨内核备份 / 同步警告**：结构同步与数据同步在 MySQL ↔ OceanBase 之间比较时，会在结果上方显示「同协议、不同内核」警告；数据转移跨 flavor 时不再直接复制 DDL，改为按目标类型映射建表并返回警告；NB3 备份恢复到 OceanBase 连接时提示排序规则、DDL 选项与存储引擎参数可能不兼容。
- **OceanBase 字符集与排序规则**：新建数据库不再只依赖固定字符集白名单，后端会向 `information_schema.character_sets` / `collations` 校验字符集是否存在、排序规则是否属于该字符集（视图不可用时回退白名单）；「新建数据库」对话框在 OceanBase 下提供 gb18030、gb2312 等额外字符集，并提示不支持 MySQL 8 的 `utf8mb4_0900_*` 排序规则。
- **PostgreSQL 兼容内核元数据回退**：读取字段时缺少 `attidentity`（PostgreSQL 10+）、函数 / 过程列表与 DDL 缺少 `prokind`（PostgreSQL 11+）、序列 DDL 缺少 `pg_sequence`（PostgreSQL 10+）都会自动回退到旧版目录查询；索引与外键不再依赖 `LATERAL` / `WITH ORDINALITY`，改为按 `int2vector` 与数组文本解析字段序号；库内字段补全的主键标记改用相关 `EXISTS`，覆盖 openGauss 等基于旧版内核的数据库。
- **PostgreSQL 旧内核导出与识别**：导出 SQL INSERT 读取生成列信息时，若 `information_schema.columns` 没有 `is_generated`（PostgreSQL 11 及更早、openGauss / GaussDB / Vastbase 等），自动回退为只读取字段名，不再因生成列信息缺失而导出失败；HighGo 的 `version()` 未带品牌时会再调用 `kernel_version()` 识别内核。
- **PostgreSQL 旧内核复制表与删除函数**：复制表先尝试 `OVERRIDING SYSTEM VALUE`（PostgreSQL 10+），失败后改用普通 `INSERT ... SELECT` 重试，openGauss / GaussDB / KingbaseES V8R2 不再必然失败且不会误删刚创建的目标表；删除函数 / 过程改用 `DROP FUNCTION` / `DROP PROCEDURE`，不再依赖 PostgreSQL 11+ 的 `DROP ROUTINE`。
- **PostgreSQL 整型与单精度显示为 NULL**：查询结果解码按 INT2 / INT4 / INT8 / FLOAT4 / FLOAT8 分别使用 `i16` / `i32` / `i64` / `f32` / `f64`，数组同样补齐；sqlx 按 PostgreSQL 类型精确匹配，此前小整型与 `real` 列会静默显示为 NULL。
- **执行计划回退**：PostgreSQL 协议连接在服务端不支持 `EXPLAIN (FORMAT JSON, …, SETTINGS …)`（`SETTINGS` 为 PostgreSQL 12+）时，先尝试去掉 `SETTINGS` 的 JSON 计划（覆盖 PostgreSQL 11、openGauss / GaussDB / Vastbase 等），仍失败再回退为普通 `EXPLAIN` 表格。
- **认证方式提示**：PostgreSQL 协议内核返回不支持的认证方式（如 openGauss / GaussDB 默认 sha256）时，连接错误会附带调整服务端 `pg_hba.conf` 的提示，而不是只显示底层协议错误。
- **MySQL 协议二进制行的时间值与 BIT 备份**：查询结果 / 表数据在二进制协议下返回的 DATE、DATETIME、TIMESTAMP、TIME 改为先按原始字节判断文本或打包格式，再解码为服务器文本形式；超过 24 小时的 TIME、负 TIME、零日期与微秒不再显示为控制字符或 NULL。SQL 备份导出改走文本协议，BIT 列的 `CAST(... AS UNSIGNED)` 按文本读取，不再把二进制数值当成字符串写进备份。
- **MySQL 函数索引**：函数索引部分的 `information_schema.statistics.column_name` 为 NULL，读取索引时不再当作空列名，而是整体跳过该索引，避免结构同步生成非法的 `CREATE INDEX` 语句。
- **PolarDB-X 取消查询**：`KILL QUERY` 改走文本协议；PolarDB-X 的预处理语句只允许 DML，原实现取消长时间查询会失败。
- **无主键表的 LIMIT 行编辑提示**：带 `LIMIT` 的 UPDATE / DELETE 被服务端拒绝时，错误提示不再只针对 OceanBase，TDSQL、PolarDB-X、GoldenDB 等内核同样会说明该表没有主键并建议先添加主键；同时放宽「不支持 / 语法错误」的识别范围。
- **分布式内核清空表与数据同步截断**：TDSQL / GoldenDB 等拒绝不带 WHERE 的 DELETE，「清空表」失败时会提示改用「截断表」；数据同步的截断模式对 MySQL / PostgreSQL 目标改用 `TRUNCATE TABLE`，SQLite 仍用 `DELETE FROM`。
- **内核默认数据库**：KingbaseES 与 HighGo 不初始化 `postgres` 库，留空数据库时连接串、连接校验、实际连接与连接对话框占位提示改为分别使用 `test` / `highgo`，不再因默认库不存在而连接失败。
- **openGauss 系系统模式隔离**：openGauss / GaussDB / Vastbase / MogDB / PanWeiDB / GBase 8c 的模式列表、全局对象搜索以及服务器信息 / 概况的表数量与「最大表」不再包含 `dbe_perf`、`snapshot`、`cstore`、`db4ai`、`m_schema`、`pkg_service`、`sqladvisor` 等内核自带模式，删除模式时一并拦截。
- **TiDB 内部库隔离**：TiDB 连接的数据库列表、对象搜索与同步目标不再出现 `metrics_schema`、`inspection_schema`，新建 / 删除数据库时也会拒绝，避免误操作监控与巡检库。
- **RETURNING 误判**：MySQL 协议连接不再因为 INSERT / UPDATE 语句的字符串字面量里含 `returning` 就走查询分支，写操作的受影响行数恢复显示；PostgreSQL 与 SQLite 的 `INSERT ... RETURNING` 仍按返回结果集处理。
- **含中文注释的 SQL 文件预览卡死**：SQL 脚本行首 `DELIMITER` 检测按字节截取前 9 个字符，遇到 `/*逻辑删除*/`、`#逻辑删除说明` 这类以中文开头的注释会 panic，恢复对话框一直停在「正在分析」且「开始恢复」无响应；改为按字节比较关键字，补充多字节行回归测试。
- **内核识别顺序**：`polardb`、`openGauss`、`GaussDB` 等通用标记不再抢先匹配带品牌的内核，PolarDB-X 版本串写成 `PolarDB-X` 时也能识别，Vastbase / MogDB 等 openGauss 衍生内核的版本串仍带 `openGauss` 时优先报告自身名称；补充识别顺序回归测试。
- **服务器活动在 PG 协议连接上整体报错**：`pg_stat_activity` 查询把 `query_start` 列误写成 `query_start()`，服务端返回「函数不存在」，导致概览、进程与用户三个页签一起失败（覆盖原生 PostgreSQL 与全部 PG 协议内核）；改为列引用后恢复，会话面板同步修复。
- **KingbaseES 系统模式隔离**：`sys`、`sys_catalog`、`sysaudit`、`sysmac` 等 Oracle 兼容字典模式不再出现在模式列表、服务器对象统计与全局对象搜索中，删除模式时一并拦截；原生 PostgreSQL 中同名模式不受影响。
- **只读模式 SELECT INTO 绕过**：只读连接此前允许 `SELECT * INTO newtable FROM t`（PostgreSQL 协议内核合法建表语法）与 `SELECT ... INTO @var`（MySQL 会话变量写入）；只读关键字表补充 `into`，两类语句现在都会被拒绝。
- **只读分类器忽略方言差异**：`#` 仅在 MySQL 按行注释处理，openGauss / PostgreSQL 等内核的 `#` 是位异或运算符；单引号内的反斜杠转义仅在 MySQL 启用，PostgreSQL 标准字符串按 `''` 双写并由 `E'...'` 单独启用转义；MySQL 的 `--` 仅在后跟空白时按注释处理。修复 `SELECT 'C:\' , pg_terminate_backend(...)` 把后续调用吞进字符串、以及 `#` 后语句被误删的只读绕过。
- **SQL 文件切分按驱动处理引号与注释**：`split_sql_script` 增加驱动参数，SQL 文件预览、执行、恢复与执行计划统一传入连接类型；PostgreSQL 脚本中的 `'C:\'` 不再因把 `\'` 当作转义而误报「引号未闭合」，`#` 不再吞掉同一行的分号，`E'...'` 按转义字符串处理，MySQL `--` 需后跟空白才切分为注释。
- **条件批量更新 WHERE 校验误拒**：PostgreSQL 的 `E'O\'Reilly'` 与 MySQL 默认模式下的双引号字符串 `"O\"Reilly"` 不再被误报「引号未闭合」；PostgreSQL 普通字符串 `'O\'Reilly'` 仍按标准字符串规则拒绝。
- **SSH 主机密钥校验失败时放行**：`known_hosts` 读取失败、主机密钥已变化或密钥无法解析时，SSH 隧道此前仍会继续连接（fail-open），存在中间人攻击风险；现改为直接拒绝连接，并分别提示「密钥已变化，请确认主机身份后更新 known_hosts」「无法读取 known_hosts」等中文原因；首次连接的主机仍按 TOFU 写入 `known_hosts`。
- **只读模式仍可调用危险函数**：只读连接此前只校验首关键字与禁用词，`SELECT pg_read_file(...)`、`pg_ls_dir`、`lo_export`、`dblink(...)`、MySQL `LOAD_FILE`、SQLite `load_extension` / `readfile` 等仍可读写服务器文件或执行管理操作；新增函数调用级检测，识别引号与 schema 限定、忽略注释与字符串中的同名文本，并覆盖 PostgreSQL 复制 / 备份 / 日志管理与 MySQL `sys_exec` / `sys_eval` 等函数。PRAGMA 同步收紧：`PRAGMA journal_mode(WAL)`、`wal_checkpoint`、`optimize`、`incremental_vacuum` 等写状态 / 维护形式一律拒绝，只放行 `table_info`、`index_list`、`foreign_key_check` 等只读查询。

### 优化

- **连接类型名称与图标**：基础类型的「MySQL / MariaDB」改名为「MySQL」，MariaDB 作为独立内核条目显示自己的海豹图标；深色主题下 MariaDB 官方深青色标志会改用白色剪影，保证 18px 尺寸下可辨识。对话框副标题改为跟随当前选中的类型显示（如「连接 AntDB 数据库」），下拉按钮的无障碍名称包含当前类型。
- **OceanBase 连接提示**：连接对话框补充 OBProxy 常用端口 2883，说明直连 2881、OBProxy 2883 的区别。
- **OceanBase 引擎名称统一**：新建表 / 新建对象、字段与索引编辑、外键编辑、服务器活动、数据库导出、执行计划与恢复对话框统一通过共享的 `engineLabel` 显示 `OceanBase`，不再硬编码 `MySQL`；相关对话框与表结构视图透传连接的 flavor，执行计划结果与数据库导出作用域也会带上 flavor。
- **内核默认端口与导入识别**：选择 TiDB、KingbaseES 等内核后，空端口会按内核默认端口填充，切换类型时只覆盖仍为已知默认值的端口，保留手填端口；mydb JSON 导入导出保留任意内核 flavor，DBeaver / Navicat 导入按已注册内核名称识别连接类型。
- **测试连接版本信息**：PostgreSQL 协议连接也会返回服务器版本号，成功提示显示版本并自动切换到识别出的内核；MySQL 协议在版本串未命中时继续检查 `SHOW VARIABLES LIKE '%version%'`，覆盖品牌只写在 `version_comment` / 厂商变量里的内核。
- **国产内核连接提示**：选择 openGauss / GaussDB / Vastbase / MogDB / PanWeiDB / GBase 8c / KingbaseES / HighGo 时，连接对话框提示默认私有 sha256、SM3 认证与当前驱动支持范围，并给出改用 md5 / 标准 scram-sha-256 的处理方向。
- **连接信息按内核生成**：复制连接信息时，MariaDB 使用 `jdbc:mariadb://`，KingbaseES 使用 `jdbc:kingbase8://` 与 `ksql`，openGauss 使用 `jdbc:opengauss://` 与 `gsql`；其余内核沿用 `jdbc:mysql://` / `jdbc:postgresql://` 与 `mysql` / `psql`，避免生成厂商驱动无法识别的连接串。
- **启用严格 CSP**：`tauri.conf.json` 从 `csp: null` 改为生产 / 开发两套内容安全策略（`default-src 'self'`、脚本仅允许自身、禁止 `object-src` / `base-uri`，样式保留内联以适配 CodeMirror 运行时样式，开发态额外放行 Vite HMR WebSocket 与 IPC），降低 WebView 被注入脚本后读取连接信息或调用命令的风险。
- **本机配置文件权限**：连接、分组、查询历史、备份 / 恢复记录、应用设置等 JSON 统一走同一原子写入：Unix 下配置目录 0700、文件 0600，写入后 fsync 再重命名；避免同机其他用户读取连接元数据与 SQL 历史，也降低断电后文件损坏概率。
- **备份 / 恢复完成后的打开位置**：按钮从 `openPath` 改为 `revealItemInDir`，只会在 Finder 中定位文件而不会直接启动；同时修正 `opener` 权限只授予了「在文件夹中显示」、原调用必然失败的问题。
- **TLS 默认与证书提示**：新建 MySQL / PostgreSQL 连接默认「优先使用 TLS」；连接对话框提示「优先使用 / 必须使用」只加密、不校验证书，生产环境应选择「完整验证」并填写 CA；Redis / MongoDB 提示使用系统根证书校验服务器证书与主机名，Redis 暂不支持自定义 CA。
- **AI Base URL 明文传输提示**：AI 设置里 Base URL 为非回环地址且使用 `http://` 时显示警告，说明 API Key、SQL 与数据库上下文会以明文在网络上传输，建议改用 HTTPS；本机 Ollama 等回环地址不受影响。
- **高级复制默认启用公式防护**：复制为 CSV / TSV 等分隔格式时默认勾选「Excel 防护」，已有用户显式关闭的配置保持不变，仍可在复制对话框中逐次调整。

### 内部

- **数据库图标资源**：新增 17 个品牌图标资源（MariaDB、TiDB 分别来自 Devicon 与 Simple Icons，其余取自厂商官网后裁剪、缩放并处理透明背景），来源、许可与商标说明写入 `src/assets/drivers/LICENSE`；`DriverIcon` 扩展 flavor 映射，`DriverIcon.vue` 增加 `data-flavor` 标记供主题样式使用。
- **连接校验**：后端 `validate_config` 按 flavor 补全 OceanBase 默认端口 2881，非 MySQL 驱动或未知 flavor 自动清空；新增 flavor 默认端口与作用域的单元测试。
- **测试连接返回值**：`test_connection` 改为返回 `TestConnectionInfo`（flavor / version，非 MySQL 驱动为空），版本识别逻辑新增单元测试。
- **OceanBase 后端适配**：MySQL 驱动的导出字面量拆分为「服务器已生成字面量 / 原始文本 / 十六进制」三种模式，新增 `engineLabel` 与 `flavor_warning` 共享函数；`ExplainResult`、`TransferResult`、`SchemaDiff` 增加 flavor / warnings 字段并同步 TypeScript 类型；MySQL dump 表达式与客户端转义新增 OceanBase 分支单元测试。
- **内核注册表**：后端新增 `src-tauri/src/flavor.rs`、前端新增 `src/lib/flavors.ts`，集中维护内核 id、显示名、协议驱动、默认端口与版本标记，检测、校验、默认端口和下拉分组都从注册表生成；后端单元测试覆盖 MySQL / PostgreSQL 两族内核识别、驱动作用域与默认端口。GBase 8a 因服务端不支持 `COM_STMT_PREPARE`、sqlx 元数据查询无法执行而暂不注册，代码内保留说明。
- **PG 字段补全元数据索引**：`scope_columns` 的查询同时返回注释、自增与主键三列，映射时整体错位，导致补全元数据里注释恒为空、主键标记实际读的是自增；按查询顺序改为注释 6、自增 7、主键 8，并补充内核系统模式过滤的单元测试。
- **SQL 方言词法辅助**：`db/mod.rs` 新增 `mysql_dash_comment` 与 `is_e_string`，供只读分类、脚本切分与条件更新 WHERE 校验共用；补充 `SELECT INTO`、方言注释 / 转义、`E'...'` 与 MySQL `--` 规则的回归测试。
- **CSV 公式防护共享实现**：新增 `src-tauri/src/csv_guard.rs` 与 `src/lib/csv-safety.ts`，前后端使用同一规则（只处理文本、跳过纯数字 / 电话号）；`export_table_rows` 与 `export_object` 新增 `formula_guard` 参数（缺省为开启），前端各导出入口统一从设置读取。补充公式载荷、电话号 / 负数保持、JSON 数字不处理的单元测试。
- **SQLite 依赖安全升级**：`sqlx` 0.9.0 → 0.9.1（放宽 SQLite 依赖上限）、`libsqlite3-sys` 0.37.0 → 0.40.0（随附 SQLite 3.54.1），修复 CVE-2026-119375：打开页大小不一致的数据库与同级 `-wal` 文件时，普通查询可能返回未初始化的页缓存内存（本地攻击，需诱导用户打开文件），对以「打开用户提供的数据库文件」为主要用途的客户端意义直接。
- **SSH 依赖安全升级**：`russh` 0.65.1 → 0.65.4、`ssh-key` 0.7.0-rc.11 → 0.7.0-rc.12，`rsa` 0.10.0-rc.18 → 0.10.0（修复 CVE-2023-49092 Marvin 计时侧信道）、`curve25519-dalek` 5.0.0 → 5.1.0（修复 AVX-512 后端的标量乘算术错误）；SSH 隧道与密钥处理行为不变。
- **Tauri / URL 依赖安全升级**：`cookie` 0.18.2 → 0.18.3（CVE-2026-140014，fork 进程中私有 cookie nonce 可能重复）、`url` 2.5.8 → 2.5.9（GHSA-hrj5-67jp-wqp9，嵌套 `blob:` URL 触发 `Url::origin()` 栈溢出）、`form_urlencoded` 1.2.3。
- **依赖审计基线**：用 OSV.dev（含 RustSec）对 749 个 registry crate 全量扫描并复核；升级后剩余告警仅为 unmaintained 信息类（`chrono`、`proc-macro-error`、`zbus_names` / `zvariant` / `zvariant_derive`）与仅 Linux GTK / D-Bus 使用的 `glib`，macOS / Windows 发布产物不包含后者，无已知可利用漏洞残留。

## [0.14.0] - 2026-12-01

- **开发流程**：新增仓库级 `CLAUDE.md`，约定每次改动（含 VS Code 扩展里的 Claude 会话）完成即写入本文件 `[Unreleased]`，并在「合并代码」前核对覆盖本次全部改动；解决跨入口改动只在合并时补记、容易遗漏的问题。版本号规则不变，普通提交仍不提升版本。

### 新增

- **查询结果直接编辑（P1-1）**：单表 SELECT 结果工具栏新增「编辑」开关，开启后双击单元格修改、右键「删除此行（待提交）」；待提交条显示行修改 / 删除数量，可放弃或「预览并提交」，预览对话框列出按主键（SQLite 支持 rowid）定位的 UPDATE / DELETE，确认后在单个事务中提交并原地刷新受影响行，不重跑查询。JOIN、聚合 / GROUP BY / DISTINCT、CTE、集合操作、计算列、无主键、结果未包含主键、跨库 / 跨模式、多语句结果与固定结果保持只读，并在按钮 title 说明原因；只读连接直接拦截；二进制列不可编辑但仍可作为定位键。
- **右侧工作台 Dock（J-01）**：右侧固定历史栏升级为统一工作台，顶部页签「历史 / 信息 / 对象 / 会话」，右上角关闭；当前页签高亮，支持 `←` / `→` 在页签间移动。开关继续走布局设置与 `⌘/Ctrl+Shift+H`，「历史」按钮与 `⌘/Ctrl+Y` 打开后切到历史页，再次触发当前入口则关闭；页签单独持久化到 `mydb.rightDock.v1`（损坏回退历史），宽度沿用 `mydb.workspaceLayout.v1`，`<1200px` 仍为覆盖式抽屉。Dock 对 SQLite / MySQL / PostgreSQL / Redis / MongoDB 全部开放：SQL 连接显示四个页签；Redis / MongoDB 的历史页说明命令不进入 SQL 历史，会话页说明当前驱动不支持进程列表；`Esc` 关闭 Dock 不卸载主工作区。
- **服务器信息页（J-01）**：新增只读命令 `server_info`，按驱动返回分区化字段：SQLite 版本、文件路径 / 大小、PRAGMA（journal mode / encoding / page size / page count / user_version / auto_vacuum）与表 / 视图 / 索引 / 触发器数量；MySQL 版本、当前用户 / 库、运行时长、连接 / 线程、累计查询与慢查询、最大连接数、连接使用率、数据 / 索引大小、表数量、缓存命中率与最大 5 张表；PostgreSQL 版本、当前用户 / 库 / 模式、运行时长、连接 / 活动 / 空闲会话、库大小、表数量与最大 5 张表；Redis `INFO` 的版本、运行模式、运行时长、客户端、内存、持久化、复制与各逻辑库键数；MongoDB `buildInfo` / `serverStatus` / `dbStats` / `hello` 的版本、运行时长、连接、存储与副本集 / 分片摘要。任一分区失败只显示该分区错误并可重试，分区权限不足给出可读原因；采集复用服务器活动的 `ServerSnapshot`，不推进 QPS 采样；支持刷新与复制全部（不含密码 / URI 凭据，复制前提示接收方可信）。
- **对象信息页（J-01）**：新增只读命令 `object_info`，SQLite / MySQL / PostgreSQL 表与视图显示对象类型、范围、估算行数（SQLite 为精确 `COUNT(*)`，4 秒超时降级为「统计超时」）、数据 / 索引 / 总大小、引擎与排序规则、注释、创建时间（MySQL）、属主与最后 vacuum / analyze（PostgreSQL）、字段 / 索引 / 外键数与 DDL 长度 / 是否有 DDL；MongoDB 集合复用集合统计（namespace、类型、文档数、大小、索引明细、timeseries、validator），Redis 键显示类型、TTL、编码、元素数量与内存占用（不读取键值）。对象跟随当前表标签、Mongo 集合或 Redis 键，切换时用请求序号丢弃过期结果；提供刷新、复制全部、打开结构（SQL）与在对象树中定位。
- **会话页（J-01）**：右侧工作台内嵌 MySQL / PostgreSQL 进程列表，字段为 ID、用户、数据库、状态、耗时与 SQL 摘要，支持复制单行 / 全部、0 / 5 / 10 秒自动刷新（仅在页签可见时运行）与终止会话二次确认；只读连接禁止终止并说明原因，最多显示 500 行，顶部保留「服务器活动…」入口，不迁移用户 / 角色 / 授权页。
- **主页工作台（B-26）**：统一标签栏最左侧新增固定、不可关闭的「主页」标签；应用启动时若没有可恢复的查询标签则默认打开主页，有恢复标签时仍激活恢复标签。标题栏新增主页按钮，命令面板标签组与 `Ctrl+Tab` 循环均包含主页；主页与工作区用 `v-show` 并存，切换时不会重建 SQL 编辑器、表数据或结果状态。主页覆盖零标签 / 查询 / 表 / ER / Redis / MongoDB 场景，Redis 与 MongoDB 的标签栏也显示主页标签；没有任何连接时复用现有欢迎卡与新建连接入口，独立查询窗口不显示主页。
- **主页内容**：最近连接（最近选择的 5 个，显示驱动、地址与当前连接状态，点击切换连接并打开查询标签）、收藏连接（卡片星标切换）、最近 SQL（执行历史前 5 条，点击打开对应连接并只回填 SQL、不自动执行）、最近对象（最近打开的 8 个表 / 视图，点击前校验连接与对象是否仍存在）、快捷动作（新建表、ER 图、结构同步、数据同步、导入数据，按当前连接类型、只读状态与表标签可用性禁用并提示原因）。
- **首页本地持久化**：最近连接、收藏连接、最近对象分别写入 `mydb.recentConnections.v1`、`mydb.favoriteConnections.v1`、`mydb.recentObjects.v1`；损坏数据回退空列表，已删除连接与失效对象在展示时隐藏。
- **AI 流式输出与停止**：AI 助手改为 SSE 流式输出（Claude / OpenAI 兼容 / Ollama），逐字显示；生成中可「停止生成」，取消后保留已输出内容；返回 token 用量（供应商提供时）。流式不可用的 OpenAI 兼容服务可在设置中关闭流式，或自动按 JSON 响应回退解析。
- **AI 模型与参数设置**：设置中心新增温度、最大输出 tokens、请求超时与流式开关；新增「获取模型」按钮，从 Claude `/v1/models`、OpenAI 兼容 `/models`、Ollama `/api/tags` 拉取模型列表并可选择，仍支持手动输入。
- **AI 上下文选择与发送预览**：AI 对话框可选择附带当前库表结构或单张表结构、当前结果统计（按当前筛选 / 排序 / 可见列，仅聚合，不含数据行）、执行计划、当前错误；新增「查看发送内容」，在请求前显示将发送的 system / user 文本与字符数。
- **AI 插入与替换安全**：SQL 生成结果改为插入到编辑器光标处（自动补换行），不再固定追加到末尾；替换前显示按行 diff 预览，确认后才修改编辑器；生成 SQL 自动运行本地 G-05 静态检查，列出未知表 / 字段、未闭合符号与危险语句等问题，不阻塞插入。
- **AI 会话与模板**：AI 对话按标签 / 连接 / 库保存在本机 localStorage（最多 20 个会话 × 20 轮，重启保留，可在对话框清空）；新增按模式变化的常用提示模板；AI 回复按代码块渲染，SQL / 命令块可单独复制。
- **高级复制（P0-1）**：查询结果与表数据的右键菜单新增「复制为」子菜单，工具栏新增「复制为…」；支持原始值、TSV / CSV（含表头）、竖线分隔、自定义分隔值、JSON 数组 / JSON Lines / Pretty JSON、单行分隔值、SQL IN / INSERT / UPDATE / DELETE / DELETE+INSERT / SELECT / WHERE、Markdown、HTML、XML、DbUnit 与 PHP 数组，共 **23 种格式**，与 DBX 格式清单一致。HTML 同时写入富文本表格与纯文本回退；SQL 按当前方言引用标识符，表数据自动带库 / 模式与主键；结果集没有表身份时可在复制对话框里填写目标表名。支持智能格式、列 / 行分隔符、NULL 文本、引号策略、表头大小写、公式防护、JSON 缩进与单列值数组等选项，配置保存在 `mydb.copyExtractor.v1`；复制只处理当前选区（5 万单元格 / 10 MB 上限），不查询数据库、不写历史、不执行 SQL。
- **单元格详情增强（P0-2）**：值查看器改为「文本 / JSON / Hex / 图片 / HTML」多标签：JSON 树支持展开折叠、键值搜索、复制值与 JSON 路径；Hex 按 16 字节/行显示偏移、十六进制与 ASCII，并支持分页与复制当前页；文本支持 UTF-8 / UTF-16 / GBK / Windows-1252 解码、自动换行、字符与字节数；识别 `0x...` 十六进制、`data:image/*` 与图片魔数并预览图片；HTML 使用禁用脚本 / 表单 / 外链的沙箱 iframe 预览。表数据中的 BLOB 可按主键从数据库读取原始字节（最多预览 2 MB、下载最多 8 MB），支持 Hex / 图片 / 文本解码与二进制另存为；查询结果没有表身份时仍只显示占位并明确提示。SQLite 驱动已用单测覆盖偏移切片与文本读取，MySQL / PostgreSQL 实现已编译接入。
- **SQL 格式化器对齐（P0-3）**：格式化设置扩展为关键字 / 函数 / 数据类型 / 标识符大小写、缩进宽度与风格、制表符、逻辑运算符换行、表达式宽度、语句间空行、密集运算符、分号前换行、保留注释与保存时格式化；新增表单 / JSON 双模式、方言预览、配置导入 / 导出 / 复制 / 恢复默认。配置升级为 `mydb.editor.format.v2` 并自动读取旧 v1；编辑器的格式化按当前连接方言调用 sql-formatter，保存 SQL 文件时可先格式化，失败或遇到 DELIMITER / 过程体 / 100 KB 上限时保留原文并提示。逗号位置、列表对齐、FROM 布局与自定义规则当前版本未支持，UI 中已明确标注。
- **AI 结果解读（AI-01）**：查询结果工具栏新增「AI 解读」，自动附带当前筛选 / 排序 / 可见列的统计（含 Top 3 值和列质量标记，Top 值按基础规则脱敏）；对话框新增「解读结果」模式与「附带样本行」开关（前 20 行、仅可见列、默认关闭）。样本在发送前可在「查看发送内容」中预览，邮箱 / 手机号 / 15 位以上长 ID 替换为占位符；样本只随本次请求发送，不作为会话历史重复发送。解读建议的 SQL 可在新查询标签打开或插入光标，均不自动执行。
- **AI 错误一键诊断（AI-03）**：查询错误条新增「AI 诊断」，Redis 命令错误、MongoDB 文档 / 聚合错误与 MongoDB 控制台命令错误旁新增「AI 诊断」；点击后以诊断 / 修复模式打开 AI 对话框并带上当前 SQL 或命令与错误信息，结果只读预览，不自动执行。
- **AI 自然语言筛选（AI-02）**：查询结果筛选条、表数据筛选构建器和 MongoDB 文档筛选新增「AI 生成」输入；只发送列名 / 字段名与描述，不发送数据行；结果解析为最多 5 个 AND 条件或 MongoDB filter JSON，先填入现有筛选 UI，由用户确认后应用或手动查询；未知列、非法操作符和缺少值会拒绝并给出提示。
- **执行计划 AI 分析（AI-04）**：执行计划工具栏新增「AI 分析」，以优化模式打开 AI 对话框并自动附带当前 SQL 与执行计划；提示词要求引用具体节点、成本与行数，只生成建议，不执行 DDL。
- **建表设计器 AI（AI-05）**：新建表对话框新增「AI 描述建表」，按自然语言生成表名、字段、类型、主键 / 自增、默认值、注释、索引与外键，填入现有设计器并实时更新 DDL 预览；可再次描述在当前设计上迭代修改。标识符、类型、默认值和引用表都会校验，执行仍需手动点击。
- **未提交工作与事务中心（J-03）**：状态栏右侧新增「N 项未提交」徽标，汇总四类会话内未落地工作——每张有手动事务的查询标签、每张有行变更待提交的表标签、每个未保存的 SQL 文件标签、每个运行中的查询标签各计 1 项（同一标签的事务与运行中分别计数）；点击打开新对话框，按「手动事务 → 表数据待提交 → 未保存 SQL 文件 → 运行中查询」分组，显示标签 / 连接 / 库或模式 / 持续时长 / 待提交项数 / 处理中状态，并提供逐项跳转、提交事务、回滚事务、提交表数据、放弃表数据、保存文件、停止查询；提交 / 回滚 / 放弃均有二次确认（事务确认显示连接与范围），失败保留条目并显示数据库原始错误，正在处理的条目按钮禁用；表数据提交在同一连接有未提交事务、事务操作进行中或运行中查询时禁用并说明原因；条目随后台状态实时更新，标签关闭后自动消失，最多显示 200 条并提示先处理部分；不提供批量操作、不持久化列表、不展示 SQL 文本、单元格值或密码。
- **窗口关闭守卫（J-03）**：注册 Tauri `onCloseRequested`，macOS 红绿灯关闭、菜单「关闭窗口」/「退出」与 `⌘Q` 统一走同一守卫；存在未提交事务 / 表数据待提交 / 未保存 SQL 文件 / 运行中查询时拦截并列出各类数量与后果（事务回滚、表行变更丢失、SQL 修改丢失、查询取消），确认后才关闭，取消则窗口、标签与编辑保持；无未提交项时直接关闭，不重复弹窗，也不自动提交 / 回滚 / 放弃。
- **未提交工作入口与快捷键**：视图菜单新增「未提交工作…」，命令面板新增同名命令，快捷键 `⌘/Ctrl+Shift+U`；macOS 系统菜单的「退出 mydb」改为自定义菜单项并经前端守卫处理，`⌘Q` 不再绕过未提交检查。
- **WHERE 条件批量更新（B9-01，部分实现移植自 DBX，Apache-2.0）**：表数据工具栏新增「条件批量更新…」，仅普通表、非只读连接、表有主键且至少有一个可编辑列时可用，不可用时在 tooltip 说明原因；对话框选择单个非主键 / 非自增 / 非二进制字段与新值（支持显式「设置为 NULL」，空字符串与 NULL 严格区分），更新范围支持「当前筛选」「条件构造器」（复用 `FilterBuilderDialog`）与「手写 WHERE」。影响行数通过 `SELECT COUNT(*) ... WHERE (...)` 预览，条件、字段或值变化后计数与 SQL 标记过期并禁止提交；SQL 预览可复制，实际执行由后端重新构造。确认框显示连接、表、字段、新值、影响行数与 WHERE 原文，超过 1000 行按钮改为「仍然更新 N 行」，恒真条件额外警示全表更新。执行成功后保留当前筛选 / 排序 / 分页并刷新，toast 显示实际更新行数；失败保留对话框与完整错误，不触碰本地待提交缓冲区。后端在单个 `UPDATE` 中完成，拒绝空 WHERE、分号多语句、`--` / `/* */` 注释、主键 / 自增 / 二进制目标，并按 MySQL / PostgreSQL / SQLite 各自规则引用标识符与转义字面量（SQLite 布尔写 1 / 0）。
- **查询历史保留与单条删除（B9-02，部分实现移植自 DBX，Apache-2.0）**：设置中心新增「历史」分区，保留条数可选 200 / 1000 / 5000 / 10000 / 不限制（默认 1000），选择后立即保存并生效；调小上限时立即删除最旧的多余记录并持久化，调大不恢复已删除记录。右侧历史列表每条记录新增删除按钮（悬停或键盘聚焦时显示，带 `title` / `aria-label`，不触发载入 SQL），删除后列表与 `history.json` 同步更新并提示「已删除 1 条历史」；历史工具栏新增「清空当前连接」，确认框显示连接名与条数，只删除该连接记录，其他连接保留。「清空历史」仍需确认并清空全部。所有历史读改写由进程内互斥锁串行化，避免多个查询同时结束写文件时丢记录；继续使用临时文件 + rename 原子写，旧 `history.json` 直接兼容，设置文件缺失或损坏时按默认 1000 处理。
- **库内搜索（B9-03，部分实现移植自 DBX，Apache-2.0）**：macOS「工具」菜单与命令面板新增「在数据库中搜索…」，支持 SQLite / MySQL / PostgreSQL 当前库（PostgreSQL 当前模式）。「结构」范围搜索表名、字段名、表注释和字段注释：SQLite 走元数据遍历，MySQL / PostgreSQL 分别用 `information_schema` / `pg_catalog` 一次查询；结果按表分组，点击字段打开表结构并定位高亮，点击表打开表数据。「数据」范围只读扫描所选表 / 视图的行：默认全选、可筛选 / 全选 / 反选，按 50 张表分批并显示进度与「停止」，每表默认 20 行（上限 100），单次最多 500 张表 / 2000 行且结果截断时明确提示；只搜索文本与数值字段、跳过二进制，`LIKE` 按 `~` 转义并兼容 MySQL / PostgreSQL 大小写规则。每行返回命中字段、前 6 个预览列与服务端生成的主键优先 WHERE 条件（最多 3 个条件），点击「打开」直接以该条件跳转表数据；单表失败记录到错误列表并继续其他表，所有表失败时给出汇总提示。搜索只执行只读查询，不写历史、不修改数据；关闭对话框清空关键词与结果。
- **查询结果自动刷新与表格快照 PNG（B9-04，部分实现移植自 DBX，Apache-2.0）**：结果工具栏新增自动刷新控件，按标签仅存内存，可选关闭 / 5 秒 / 10 秒 / 30 秒 / 60 秒 / 300 秒（默认 10 秒），选择间隔即启用并显示「自动 10s」状态；仅当当前标签有成功结果、最近一次执行是单条只读 SQL（SELECT / WITH / SHOW / EXPLAIN / DESCRIBE / PRAGMA）、不在手动事务中、没有运行中的查询、不是执行计划或固定结果、SQL 未被修改时可用，否则控件禁用并在提示中说明原因；到点静默重跑最近一次成功执行的 SQL（复用参数替换后的 SQL 与行数上限），不写执行历史，结果原地更新以保留列宽、列显隐、排序与本地筛选；左侧刷新按钮同样静默执行一次。手动运行、切换标签 / 连接、关闭标签、修改 SQL、连续 3 次失败或窗口隐藏时自动停止并提示，重启后默认关闭。结果工具栏「导出…」旁新增「快照…」，按当前可见列与筛选 / 排序后的行实时预览 HTML 快照，可选浅色 / 深色主题、标题、字段名、行号、窗口圆点、斑马纹、单元格换行、转置与紧凑模式，复制 PNG 到系统剪贴板或经原生保存对话框写文件（默认文件名「标题-时间戳.png」，写入沿用现有二进制文件命令）；超过 500 行提示快照可能较大，超过 2000 行禁止生成，PNG 生成失败显示具体错误且不留下半截文件。
- **Redis 慢日志只读面板（B9-05，部分实现移植自 DBX，Apache-2.0）**：Redis 工作区「Redis 命令」标题栏新增「慢日志」按钮，打开对话框自动加载当前连接节点的 `SLOWLOG GET`，显示连接名与当前 db 并说明慢日志为实例级、不随 db 变化；条数默认 100、可选 1–1000，修改后点「刷新」生效，加载中 / 原始错误 / 空状态分别提示，空状态说明可能未超过 `slowlog-log-slower-than` 阈值或慢日志被禁用；表格展示 ID、本地时间、耗时（微秒 + 毫秒）、单行截断命令以及客户端地址 / 名称（所有条目都为空时隐藏两列），点击 ID / 时间 / 耗时 / 命令表头排序并切换升降序，点击行打开详情查看完整命令、时间、耗时与客户端信息并可复制命令；只读连接可查看慢日志，`SLOWLOG` 加入只读白名单（仅 GET / LEN / HELP，`SLOWLOG RESET` 仍被拒绝且 UI 不提供）；集群连接顶部提示仅显示当前连接节点，节点选择延后；关闭对话框不保留条数、排序与结果。

- **SQL 文件面板与 SQL 库（P1-3）**：「SQL 文件」入口（文件菜单 / 命令面板 / 查询工具栏「文件」/ 标题栏菜单）打开侧向对话框，含「文件 / 搜索 / 库」三个页签。「文件」页添加工作区文件夹（持久化）、懒加载 `.sql` 文件树、点击直接打开为查询标签、悬停星标收藏文件、收藏列表与移除；「搜索」页在所有工作区文件夹内递归搜索 SQL 文本（忽略大小写、按行命中、跨文件去重、显示扫描文件数与截断提示），点击结果打开对应文件；「库」页把当前 SQL 保存进本机 SQL 库，支持新建 / 删除文件夹（删除时条目移入未分组）、按文件夹筛选、重名覆盖、显示更新时间与 SQL 摘要、点击打开。已保存过的文件标签保存时同步磁盘修改时间；窗口重新获得焦点时检查所有文件标签，磁盘被外部修改且标签无未保存改动的弹「重新加载 / 保留当前内容」，有未保存改动只提示不覆盖，文件被删除时在状态栏提示。查询标签会持久化文件路径、基线 SQL 与修改时间，重启后恢复多文件会话并继续做外部变更检测。
- **备份与恢复（P2-3，部分实现移植自 DBX，Apache-2.0）**：文件菜单 / 命令面板「备份与恢复…」与备份计划历史的「恢复」统一打开新对话框，分「恢复 / 历史」两个页签。恢复源支持 SQL 脚本、Navicat `.nb3`（仅 MySQL / PostgreSQL，来源驱动与目标不一致时警告并拒绝执行）、SQLite 数据库文件（整库替换，先 `VACUUM INTO` 生成安全副本，替换后 `PRAGMA integrity_check` 不通过或失败时自动回滚），以及 mydb 导出的 MongoDB 备份目录。选择恢复源后自动分析并在卡片中展示语句数、对象 / 集合与行数、来源数据库 / 模式 / 驱动和警告；只读连接给出拒绝提示。恢复选项：遇错停止、整脚本事务（SQL），MongoDB 清空已存在集合、重建索引与每批写入条数。执行时显示进度条与当前对象并可取消；SQL / nb3 按语句、MongoDB 按批次记录断点，失败语句不前进，可在结果卡片「继续恢复」或从历史记录续传；关闭对话框不会中断已开始的恢复。恢复历史保留最近 100 条，记录源路径、连接、已应用数量、错误与安全副本路径，支持删除 / 清空。同一对话框按连接类型提供 SQLite 文件级备份与 MongoDB 备份导出（清单 + 每集合 JSONL + 索引，目录必须为空）。

### 修复

- **AI API Key 按供应商 + Base URL 分槽**：修复 0.13.0 单一 Key 槽位导致切换供应商后继续复用旧 Key、设置页误显示「已保存」的问题；每个供应商 / Base URL 独立保存与清除，Key 名称使用 Base URL 哈希以保持钥匙串账号简短。升级后旧版单槽 Key 不会自动复用，需要在设置中为当前供应商重新填写一次。
- **AI 流式兼容性**：部分 OpenAI 兼容服务忽略 `stream: true` 并返回普通 JSON，现按 `Content-Type` 自动回退非流式解析，不再误报「返回空内容」。
- **分屏 AI 归属**：从右侧分屏打开的 AI 使用分屏标签自己的 SQL、选区、结果与错误上下文；插入和替换落到分屏编辑器，不再误改左侧标签。
- **结果集工具栏排版（FIX-01）**：修复查询结果出现后工具栏被挤压、按钮文字逐字竖排的问题；结果操作组改为按整按钮换行，按钮禁止收缩和文字换行，并收紧间距与紧凑内边距；折叠按钮移出可换行区域并固定在右侧，1280×800 窗口下可保持单行。
- **结果集列宽**：查询结果表格不再把列拉伸到面板满宽，改为按列名与内容估算宽度（DBX 风格）；剩余宽度由填充列承接，表头与行分隔线仍延伸到面板右侧，不再出现表格截断感。仅当列总宽超过面板时才出现横向滚动，手动拖拽列宽后同样按新宽度显示。
- **事务提交 / 回滚失败状态**：修复提交或回滚失败时 `inTransaction` 仍在 `finally` 中被清空、界面误显示事务已结束的问题；现在失败时事务保持打开、显示数据库原始错误并可重新提交或回滚，只有成功后才清除事务状态与开始时间。

### 优化

- **连接侧栏**：连接悬停操作区新增星标按钮，可收藏 / 取消收藏常用连接；收藏状态与首页「收藏连接」实时同步。
- **右侧历史面板**：主页打开时仍可使用历史面板（`⌘/Ctrl+Y`），点击历史条目会回到对应查询标签。
- **AI 设置与错误提示**：Key 状态按当前供应商 / Base URL 显示，切换后自动刷新；流式请求失败时提示可在设置中关闭流式后重试；对话记录与发送内容在本机保存 / 预览，明确不发送结果行。

### 内部

- **P1-1 内部**：新增 `src-tauri/src/query_editability.rs`（移植自 DBX `crates/dbx-sql-core/src/sql_editability.rs`，Apache-2.0，文件头与 `NOTICE` 已标注）与 `commands/query.rs::get_query_editability`（单数据源、当前库 / 模式、结果列映射与 SQLite rowid 合成主键校验），`models.rs` 增加 `QueryEditColumn` / `QueryEditability`，`Cargo.toml` 增加 `unicode-ident`；新增 `src/components/QueryCellEditDialog.vue`（NULL 开关与数字 / 布尔解析）；`ResultGrid.vue` 增加 `editable` / `editColumns` / `editOverrides` / `editDeleted` 与单元格编辑、行删除事件和待提交高亮；`QueryWorkspace.vue` 增加编辑分析、待提交状态、SQL 预览与 `apply_table_changes` 提交，`App.vue` 记录每个标签的 `resultSql` 并在提交后原地更新结果行。
- 新增 `src-tauri/src/commands/info.rs`（`server_info` / `object_info` 按驱动分发、分区字段构造、Redis `INFO` 解析与单测）；`models.rs` 增加 `InfoField` / `InfoSection` / `ServerInfo` / `ObjectInfo`，`redis_client.rs` 增加只读 `key_info`（TYPE / TTL / OBJECT ENCODING / MEMORY USAGE / 长度）与 `RedisKeyInfo`，`mongo.rs` 抽出 `pub(crate) collection_stats` 供对象信息复用；`server.rs` 抽出 `collect_server_snapshot` 供服务器活动与信息页共用，`server_overview` 行为保持不变。
- 新增 `src-tauri/src/database_search.rs`（搜索字段类型判断、LIKE 转义、逐表 SELECT 与结果 WHERE 构造、MySQL / PostgreSQL 结构搜索 SQL，13 个单测）与 `src-tauri/src/commands/database_search.rs`（`search_database_structure` / `search_database_data` 两个只读命令，SQLite 元数据遍历、分批表扫描、预览列裁剪与错误收集）；`models.rs` 增加 `StructureSearchHit` / `DatabaseSearch*`，`lib.rs` 注册命令与「在数据库中搜索…」菜单项，`api.ts` / `types.ts` 增加对应类型与封装。
- 新增 `src/components/DatabaseSearchDialog.vue`（结构 / 数据双范围、表多选与筛选、分批进度与停止、结构 / 行结果分组、命中高亮、主键过滤跳转）；`App.vue` 增加对话框状态、菜单 / 命令面板入口、非 SQL 连接与未选库 / 模式的禁用原因，以及打开表数据与表结构的回调。
- B9-03 的派生后端 / 前端文件已登记到 `NOTICE`（DBX `database_search_sql.rs` / `database_structure_search_sql.rs` / `databaseSearch.ts` 与前端搜索 UI）。
- **B9-04 内部**：新增 `src/lib/grid-snapshot.ts`（快照主题色、`GRID_SNAPSHOT_CSS`、HTML 表格渲染与转置 / 行号 / 换行 / 紧凑 / 斑马纹、`snapshotElementToPng` 按完整内容尺寸与设备像素比截图并限制画布边长 / 像素、PNG 剪贴板与文件保存、文件名清理；文件头与 `NOTICE` 标注 DBX 派生）；新增依赖 `dom-to-image-more`（MIT，动态 import，避免首屏体积），capability 增加 `clipboard-manager:allow-write-image`。
- `src-tauri/src/commands/query.rs` 的 `execute_query` 增加 `record_history: Option<bool>`，为 `false` 时跳过 `record_query_history_timed`；`api.ts` 的 `executeQuery` 增加 `recordHistory` 参数；`ResultGrid.vue` 暴露 `getSnapshotData`（可见列 + 当前排序 / 筛选后的行与截断信息）；新增 `AutoRefreshControl.vue`（刷新按钮 + 间隔下拉 + 当前项勾选）与 `GridSnapshotDialog.vue`（选项、实时预览、复制 / 保存、500 / 2000 行保护），`QueryWorkspace.vue` 增加自动刷新与「快照…」工具栏入口、对话框状态和分屏禁用原因，`App.vue` 增加按标签的自动刷新状态机（资格判断、静默重跑、失败计数、原位更新结果、切换 / 执行 / 修改 SQL / 连接切换时停止）与 `execute_query` 静默标志接线。
- **B9-05 内部**：`redis_client.rs` 新增 `RedisSlowlogEntry`（camelCase 序列化）与 `slowlog_get`（条数 clamp 1–10000）及 `parse_slowlog_entry(s)`（兼容 Int / BulkString / SimpleString、Nil 客户端字段、畸形条目跳过，3 个单测），文件头与 `NOTICE` 标注 DBX 派生；`commands/redis.rs` 注册 `redis_slowlog_get`，`READ_COMMANDS` 增加 `SLOWLOG` 并在只读校验中仅放行 GET / LEN / HELP（拒绝 RESET，含单测）；`lib.rs` 注册命令；`api.ts` / `types.ts` 增加 `redisSlowlogGet` 与 `RedisSlowlogEntry`；新增 `RedisSlowlogDialog.vue`（自动加载、条数、排序、客户端列按需显示、详情与复制、集群提示），`RedisWorkspace.vue` 控制台头部增加「慢日志」入口并挂载对话框。
- 新增 `src/components/RightDock.vue`（页签容器 / `role="tablist"` / 方向键）、`HistoryList.vue`（原 `HistoryPanel.vue` 抽取为可嵌入列表，删除旧组件）、`InfoPanel.vue`、`ObjectInfoPanel.vue`、`InfoSectionList.vue`、`SessionsPanel.vue`、`src/lib/right-dock.ts` 与 `src/lib/info-format.ts`；`App.vue` 用 `rightDockTab`、`historySearch`、`historyOnlyCurrent` 与 Dock 对象状态接管右侧容器，`MongoWorkspace` / `RedisWorkspace` 新增 `object-change` / `key-change` 上报，`ObjectBrowser` 暴露 `locateActiveObject`；`api.ts` / `types.ts` 增加 `serverInfo` / `objectInfo` 与信息类型；`styles.css` 增加 Dock、信息分区、会话表格与窄屏抽屉样式。
- 新增 `src/lib/home-workspace.ts`（最近连接 / 收藏 / 最近对象的校验、读写、去重与上限）与 `src/components/HomeView.vue`；`Icon.vue` 增加 `home`、`star`、`star-filled` 图标，`src/lib/command-palette.ts` 的图标类型加入 `home`；`styles.css` 增加主页卡片、快捷动作与 `workspace-main` 布局样式。
- AI 后端新增 `ai_chat_stream`（SSE 解析、`Content-Type` 回退、watch 取消）、`ai_cancel` 与 `ai_list_models`，`AppState` 增加 `ai_cancels`，`reqwest` 启用 `stream`；前端新增 `src/lib/ai-session.ts`、`src/lib/ai-message.ts`、`src/lib/text-diff.ts`，`api.ts` 增加流式 / 取消 / 模型列表封装；`AiSqlDialog` 拆分主编辑器与分屏目标，`SqlEditor` 暴露光标插入。
- 新增 `docs/PM-REQUIREMENTS-2026-11-30-batch8.md`（J-01～J-06 下一批需求，其中 AI 专项 J-05 已按当前 WIP 收窄）。
- 新增 `docs/PM-REQUIREMENTS-2026-11-30-dbx-parity.md`（DBX 183 条功能全景、153 条缺口、路线 A + C1 推荐与 P0–P2 路线图）。
- 新增 `docs/PM-REQUIREMENTS-2026-12-01-dbx-copy-batch9.md`（DBX 复制第 9 批需求：B9-01～B9-05 的优先级、交互与验收口径）。
- 新增 `src/lib/ai-result-context.ts`（结果摘要、样本行与脱敏）、`src/lib/ai-filter.ts`（筛选提示词、JSON 解析、列 / 操作符校验）、`src/lib/ai-json.ts`、`src/lib/ai-schema.ts`（建表 JSON 规范化与校验）与 `src/components/AiFilterPrompt.vue`；`AiSqlDialog` 增加解读模式、样本行开关与新标签打开建议 SQL，`ExplainPlanViewer` / `QueryWorkspace` / `RedisWorkspace` / `MongoWorkspace` / `FilterBuilderDialog` / `ResultGrid` / `CreateTableDialog` 接入对应入口。
- 新增 `src/lib/copy-extractor.ts`（23 种复制格式、选项规范化与 localStorage 设置）与 `src/components/CopyExtractorDialog.vue`（格式选择、参数、预览、高级复制 / 配置）；`clipboard.ts` 增加 `writeClipboardHtml`，capability 增加 `clipboard-manager:allow-write-html`；`ResultGrid` 增加 driver 上下文并接入复制格式子菜单与对话框，`TableDataView` 复用同一套格式与对话框。
- 新增 `src/lib/cell-detail.ts`（值分类、Hex 编码 / 解码、Data URI、图片魔数、沙箱 HTML 文档）、`src/components/JsonTree.vue`（递归 JSON 树、搜索、复制路径 / 值）与 `src/components/HexViewer.vue`（分页 Hex / ASCII）；重写 `CellValueDialog.vue` 为多标签详情视图，并接入后端原始字节读取与下载（见下一条）。
- `sql-format.ts` 升级到 v2（方言映射、14 个格式化选项、配置 normalize / serialize / parse、v1 迁移与 `formatSqlText`）；`SqlEditor` 改用共享格式化函数并传递连接方言，`App.vue` 在保存 SQL 文件时按需格式化；`SqlFormatSettingsDialog` 重写为表单 / JSON / 预览 / 导入导出面板。
- 新增 Tauri 命令 `read_cell_hex` / `write_binary_file`，`DatabaseDriver` 增加带默认实现的 `read_cell_hex`，MySQL / PostgreSQL / SQLite 分别按主键与偏移读取原始字节；前端 `api.ts` 增加封装，`CellValueDialog` 接收表数据行来源并按需读取，`TableDataView` 用原始行主键构造来源；新增 SQLite 驱动单测覆盖字节切片。
- **文档**：`docs/BACKLOG.md` 新增「下一版修复计划」，登记 FIX-02 AI 对话框模式卡片 4+1 换行（P2）；FIX-01 结果集工具栏按钮竖排已在本轮修复并移入增补基线。
- **B9-02 内部**：新增 `src-tauri/src/settings.rs`（最小应用设置 `AppSettings`、0/200/1000/5000/10000 校验、缺失 / 损坏回退默认 1000、`settings.json` 原子写，3 个单测）；重写 `src-tauri/src/history.rs`（删除硬编码 100 条上限，改为按设置裁剪；新增按 id 删除、按连接清理与设置上限命令的路径级实现，所有读改写经 `OnceLock<Mutex<()>>` 串行化，抽出 `load_file` / `save_file` / `trim_entries` 与 6 个单测，含 8 线程并发写入不丢记录；文件头与 `NOTICE` 标注 DBX 派生）；`commands/history.rs` 新增 `delete_history_entry` / `clear_history_for_connection` / `get_history_retention_limit` / `set_history_retention_limit`，`lib.rs` 注册 4 个命令；`api.ts` 增加对应封装；`HistoryList.vue` 列表项由 `<button>` 改为可聚焦 `div[role=button]` 并加入删除按钮与「清空当前连接」，`RightDock.vue` 转发 `delete-history` / `clear-history-current`；`App.vue` 新增删除与按连接清理处理（含确认框与本地列表同步），并在设置保存后刷新历史；`SettingsDialog.vue` 增加历史保留条数下拉与保存失败提示；`styles.css` 增加删除按钮、当前连接清理与列表键盘焦点样式。
- **B9-01 内部**：新增 `src-tauri/src/conditional_update.rs`（WHERE 校验扫描、方言标识符 / 字面量、COUNT / UPDATE SQL 构造、列可写性校验与 7 个单测；文件头标注 DBX 派生，根目录新增 `NOTICE` 并在 README / `docs/ARCHITECTURE.md` 更新许可说明）；`commands/data.rs` 新增 `preview_conditional_update` / `apply_conditional_update`（复用 `ensure_writable`、`ensure_query_allowed` 与驱动现有 `execute`，读取 `rows_affected`），`models.rs` 增加 `ConditionalUpdatePreview` / `ConditionalUpdateResult`，`lib.rs` 注册命令；新增 `src/components/ConditionalUpdateDialog.vue`（三范围、计数过期、SQL 预览复制、`⌘/Ctrl+Enter` 执行 / 首次预览、Esc 关闭、恒真与千行警示、确认框），`TableDataView.vue` 接入工具栏入口与成功后刷新，`api.ts` / `types.ts` 增加请求与返回类型，`App.vue` 向表数据视图传入连接名称。
- **J-03 内部**：新增 `src/components/UnsavedWorkDialog.vue`（四分组列表、逐项操作、错误与 busy 展示、200 条上限、焦点陷阱，`suspended` 时把 Esc 交给上层确认框）；`src/lib/types.ts` 增加 `UnsavedWorkItem` / `UnsavedWorkCounts` 等条目类型；`App.vue` 的 `QueryTab` 增加 `transactionStartedAt` / `runStartedAt`（仅会话内显示持续时长，不持久化），`TableDataView.vue` 的 `defineExpose` 增加 `pendingCount` / `submitError` 并在 `pendingCount` 变化时 `emit("pending-count")`，App 用 `reactive(Map)` 维护 `tablePendingCounts` 并在标签关闭时清理；`StatusBar.vue` 增加徽标与 `open-unsaved-work` 事件；`ConfirmDialog` 移到模板最末，保证窗口关闭守卫等确认框始终渲染在未提交工作对话框之上；`src-tauri/src/lib.rs` 注册 `menu-unsaved-work` / `menu-quit-app`，`shortcuts.ts` 增加快捷键说明，`app-actions.ts` / `command-palette.ts` 增加 `warning` 图标，`styles.css` 增加未提交工作对话框样式。

- **P1-3 内部**：新增 `src-tauri/src/commands/sql_files.rs`（`list_sql_directory` 跳过隐藏项 / 符号链接 / 非 `.sql`、`read_sql_file` 5 MB 与 UTF-8 校验并去 BOM、`stat_sql_file` 缺失文件返回 `exists: false`、`search_sql_files` 递归深度 8 / 2000 文件 / 单文件 2 MB / 200 命中预算，4 个单测）并在 `commands/mod.rs`、`lib.rs` 注册；新增 `src/lib/sql-files.ts`（工作区文件夹、书签、SQL 库 `[1, folders, items]` 的 localStorage 读写与 id 生成）、`src/components/SqlFileTree.vue`（递归树、懒加载、收藏按钮）与 `src/components/SqlFilesDialog.vue`（三页签、嵌套 Prompt / Confirm、Esc 守卫）；`App.vue` 的 `QueryTab` 增加 `filePath` / `savedSql` / `fileMtime`（`-1` 表示文件已删除）并随 `mydb.queryTabs.v1` 持久化，新增 `openSqlFilePath` 去重打开、`openSavedSql`、`saveQueryTab` 保存后回写 mtime、窗口 focus 外部变更检测，以及菜单 / 命令面板 / `modalBlockedActionIds` 入口；`QueryWorkspace.vue` 增加 `open-files` 事件与「文件」按钮，`closed-tabs.ts` 快照同步新增 `fileMtime`。
- **P2-3 内部**：新增 `src-tauri/src/navicat_nb3.rs`（移植自 DBX `crates/dbx-core/src/data/navicat_nb3.rs` 的只读部分：POSIX tar、`meta.json` 清单、gzip 元数据与数据块、SHA-1 校验、按对象渲染恢复 SQL，1 个单测，文件头与 `NOTICE` 标注 Apache-2.0 派生）、`src-tauri/src/restore_store.rs`（`restore-history.json`，最多 100 条）与 `src-tauri/src/commands/restore.rs`（源类型探测、SQL / nb3 / SQLite / MongoDB 恢复与 dump、`restore:progress` 事件、取消、SQLite 安全副本与自动回滚、3 个单测）；`models.rs` 增加 `RestoreRecord` / `RestoreSourcePreview` / `RestoreOptions` / `RestoreProgress` / `RestoreSummary` / `MongoDumpSummary` / `SqliteBackupSummary`，`db/driver.rs` 增加默认 `close()` 并由 `SqliteDriver` 关闭连接池，`commands/script.rs` 暴露 `preview_text` / `is_transaction_control` / `read_script` 供恢复复用，`Cargo.toml` 增加 `tar` / `flate2` / `sha1`，`lib.rs` 注册 8 个命令与「备份与恢复…」菜单项；前端新增 `src/components/RestoreDialog.vue`（恢复 / 历史页签、源分析卡片、选项、进度与取消、续传、安全副本打开、SQLite 备份与 MongoDB 导出），`types.ts` / `api.ts` 增加恢复类型与封装，`App.vue` 把备份计划历史的「恢复」改开新对话框并接入菜单 / 命令面板 / `modalBlockedActionIds`，`BackupSettingsDialog` 的恢复事件保持兼容。

### 重点

- **AI 助手（BYOK）**：SQL 编辑器、MongoDB 工作区、Redis 控制台都接入 AI，可生成 / 解释 / 优化 / 修复命令；支持 Claude、OpenAI、DeepSeek、Ollama 与自定义 OpenAI 兼容服务，API Key 存系统钥匙串，结果只读预览、需手动插入或替换，不自动执行。
- **MongoDB 能力补齐**：URI / SRV 连接、数据库与集合管理、查询控制台（状态诊断、`help` 命令目录、分片 / 复制集诊断、字段读取）、文档网格编辑、GridFS、用户与角色、集合统计。
- **数据工作流**：跨 SQL 驱动数据传输、数据集与可打印 HTML 报表、SQL 参数化查询、列显示格式器、列搜索与空列隐藏、SQL 用户授权 / 回收、脚本继续执行与事务包裹。

### 新增

- SQL 脚本模式增强（B-07 补全）：运行范围菜单新增「多语句出错继续」与「脚本事务包裹」，持久化到 `mydb.queryScriptOptions.v1`；多语句标签默认遇错停止，出错继续时按「结果 N」保留各自结果；事务包裹在独立事务中逐条执行，失败 / 取消整体回滚，成功一次提交，已有手动事务时沿用且不自动提交，MySQL DDL 隐式提交风险在菜单提示。结束统计成功 / 失败 / 未执行条数与总耗时；参数替换仍逐条应用，历史仍保存原始模板。运行按钮旁显示「脚本模式（N 条）」；逐条未执行列表仍留待后续。
- MongoDB 状态命令：MongoDB 查询控制台新增 `db.serverStatus()`、`db.stats()`、`db.hostInfo()`、`db.version()`、`db.currentOp({...})`、`db.getProfilingStatus()`、`db.adminCommand({...})`、`db.runCommand({...})`、`db.getCollectionNames()`、`db.getMongo().getDBNames()` 与 `rs.status()` / `rs.isMaster()`，参数使用 Extended JSON；未知状态命令仍返回可读错误。控制台同时接受 `#` 注释、`use("db")`、`db.getSiblingDB("db")...`、`printjson(...)` / `print(...)` / `console.log(...)` / `EJSON.stringify(...)` 包裹、`mongosh --eval "..."` 形式、`db.serverStatus().connections.current` 这类结果字段读取，以及用数组一次列出多条状态命令；新增 `sh.status()`（返回 shards / databases / balancer）与 `sh.getBalancerState()` / `sh.isBalancerRunning()` / `sh.getBalancerWindow()`，分片写命令仍会给出明确提示；AI 的 MongoDB 提示收敛为单个代码块，避免生成控制台不支持的命令。
- MongoDB 控制台命令目录：新增 `help` / `db.help()` / `rs.help()` / `sh.help()` 命令清单；`show users` / `show roles` / `show profile`；数据库级 `getUsers`、`getRoles`、`whoAmI`、`listCommands`、`getCmdLineOpts`、`getLogComponents`、`getName`、`hello`、`isMaster`、`getCollectionInfos`、`aggregate`、`printShardingStatus`；集合级 `stats`、`getIndexes`、`getIndexSpecs`、`dataSize`、`storageSize`、`totalIndexSize`、`isCapped`、`count`；复制集 `rs.hello`、`rs.conf`、`rs.printReplicationInfo`、`rs.printSecondaryReplicationInfo`；以上命令支持 `.字段` 读取，未知命令会提示 `help` 而不是只报"第一行"。
- AI 助手（BYOK，SQL / Redis / MongoDB）：SQL 查询工具栏、MongoDB 工作区、Redis 键面板与命令控制台新增「AI」，支持生成 / 解释 / 优化 / 修复 SQL、Redis 命令和 mongosh 命令；使用当前驱动方言、库 / 模式、表 / 集合 / key 上下文，默认不发送结果行。设置中心新增 AI 供应商配置：Claude / OpenAI / DeepSeek / Ollama / 自定义 OpenAI 兼容服务，支持 Base URL、模型、API Key 与测试连接；API Key 存系统钥匙串 / 开发版凭据文件，不写 localStorage / 日志 / 历史。AI 结果只读预览，可复制、插入编辑器、替换当前 SQL，不自动执行；错误信息不包含 Key。新增后端 `ai_chat` / `ai_save_api_key` / `ai_has_api_key`（reqwest + Rustls 系统根证书）；AI 面板支持多轮追问（最多保留最近 6 轮上下文）、清空对话、当前查询错误上下文、OpenAI content 数组响应，并在系统提示中把表结构 / SQL / 错误声明为数据而非指令。
- SQL 用户授权 / 回收（B-37 补全）：服务器活动的用户 / 角色详情新增「授权…」「回收权限…」；按 MySQL / PostgreSQL 方言生成受控 GRANT / REVOKE 语句，支持全局 / 数据库 / 模式 / 表范围与白名单权限，执行前显示最终 SQL，回收额外确认。只读连接禁用，执行走现有查询命令并写入 SQL 历史；不提供密码散列、角色继承编辑器或批量授权。
- 列快速定位与空列隐藏（I-06）：查询结果和表数据新增「列」面板，支持按列名 / 注释搜索列、勾选显示 / 隐藏、手动与自动隐藏计数、全部显示；自动隐藏提供「关闭 / 全 NULL / 全 NULL 与空串」三档互斥模式，逐列短路扫描已加载结果（结果不受本地筛选影响；表数据含待提交 overlay、排除待删除行），0 / false / 空白串不算空。自动隐藏是会话临时状态，不写入命名视图或本地配置；全部列都为空时保留第一列，关闭自动隐藏后手动隐藏仍保留，手动显示自动隐藏列会加入本次会话例外。列面板 Esc 关闭、搜索框自动聚焦，结果与表数据共用一套交互。
- 数据集与 HTML 报表（后续大项）：查询结果面板新增「数据集」，可把当前列 / 行快照命名保存到 `mydb.datasets.v1`（最多 100 个，单数据集约 2 MB / 2,000 行，超出截断并提示），列表支持打开原 SQL 到新的查询标签、导出独立可打印 HTML 报表、删除本地快照。报表包含标题、连接 / 库 / 模式、驱动、生成时间、原始 SQL、列与行，HTML 转义并带打印样式；报表是保存时快照，不代表数据库当前状态，刷新请打开 SQL 重新执行。数据集只保存在本机 localStorage，不写数据库、连接配置或服务端。
- 跨 SQL 驱动数据传输（后续大项）：数据传输向导支持 SQLite / MySQL / PostgreSQL 之间跨驱动传输，源 / 目标连接与数据库 / 模式分别按各自驱动读取；按同名字段复制，目标缺表时可自动生成基础目标表（类型映射、主键 / 自增，不迁移复杂默认值、索引、外键、注释），支持 append / upsert / truncate、只读目标拦截、进度与取消。跨驱动使用目标驱动生成 DDL，同驱动仍沿用原有 DDL 重命名路径；源 / 目标仍只允许 SQL 驱动，Redis / MongoDB 不参与表数据传输。
- MongoDB 用户与角色（后续大项）：MongoDB 数据库菜单新增「用户与角色…」，按当前数据库读取 `usersInfo` / `rolesInfo`，展示用户名、数据库、角色与内置 / 自定义角色列表；支持创建用户（用户名 / 密码 / 逗号分隔角色，角色支持 `role@db`）、编辑用户角色、删除用户。密码只用于发送 createUser，不回显、不保存到本地；只读连接只能查看，后端对创建 / 更新 / 删除调用 `ensure_writable`，权限不足时显示服务器错误。
- MongoDB 文档网格编辑（后续大项）：MongoDB 集合文档网格支持双击顶层标量单元格内联编辑、标记删除、待提交变更栏与「查看变更」预览；提交时逐文档执行 `updateOne` 的 `$set` 或 `deleteOne`，显示待执行语句与不可恢复提示。`_id`、对象 / 数组值不可内联编辑（继续使用文档 JSON 对话框），使用投影、聚合结果、视图 / 时间序列或只读连接时禁用网格编辑；提交失败保留错误并刷新服务器数据，已成功的变更不会回滚。新增后端 `mongo_update_document_fields`，只允许顶层字段名并复用只读拦截。
- MongoDB GridFS（后续大项）：MongoDB 工作区新增 GridFS 模式，可在当前数据库选择 / 自动发现 bucket（`<bucket>.files`），按文件名搜索并列出最近 200 个文件（文件名、大小、块大小、上传时间），从本机上传文件（第一版 200 MB 上限）、下载到指定路径、删除文件（只读连接禁用，删除确认不可恢复）。后端使用 MongoDB Rust 驱动的 GridFS Bucket，读取 / 删除复用连接、URI / 字段模式与只读保护；上传 / 下载 / 删除错误直接显示服务器原因，不写本地配置或历史。
- SQL 参数化查询（I-05）：查询编辑器检测 `:name` 与 SQLite / MySQL 单语句 `?` 参数，运行 / 解释前打开参数面板；支持字符串、数字、布尔、NULL、原始 SQL 五种类型，字符串按驱动转义，原始 SQL 必须显式确认且替换后仍为单条；支持 NULL / 空串区分、长度上限（SQL 100 KB、50 个参数、单值 10 KB）、敏感参数预览掩码、参数快照复用与工具栏「参数：N」徽标、结果面板「已应用 N 个参数」。多语句逐条替换 / 危险 SQL 检查 / 执行，事务与 EXPLAIN 复用现有路径；PostgreSQL 的 `::` 与 JSONB `?`、注释 / 字符串中的占位符不会误识别。历史保存原始模板而不是展开值（后端新增可选 `history_sql`），参数值不写 localStorage / 历史 / 预览复制。
- 结果与表数据列显示格式器（I-04）：查询结果和表数据列头右键新增「显示格式…」「清除此列格式」，支持日期时间（ISO / Extended JSON / epoch 秒 / 毫秒，本地或 UTC，固定 token）、数字（0–6 位小数、千分位、百分比、前后缀）、JSON 路径（点 / 方括号 / `$` 根，最多 200 字符与 10 层）、脱敏（全部 / 保留前后 / 邮箱）和 `{value}` 模板；列头显示 `fx` 标识，规则不合法或运行期失败回退原始值并显示警告提示。查询结果格式只保存在当前标签会话，切换结果 / 标签后重置；表数据按驱动 + 连接 + 库 / 模式 + 表 / 视图持久化到 `mydb.columnFormatters.v1`（每表 50 条、全局 200 个 scope、损坏回退、列失效剪枝）。网格显示、单元格 title、查找（显示文本）和转置视图使用格式；筛选、选区统计、剖析、图表、对比、编辑、行详情、复制原始值、整行 JSON 与所有导出继续使用原始值；新增「复制显示值」，导出对话框明确提示显示格式不会写入文件。脱敏只影响显示，不是数据安全边界。
- MongoDB 数据库与集合管理（I-03）：MongoDB 工作区数据库选择器新增「数据库操作」菜单，可新建数据库（必须填写首个集合，说明 MongoDB 不保留空库）、删除当前数据库（系统库 admin / local / config 禁止，删除前显示集合数量并要求输入数据库名）与手动刷新数据库列表；集合右键菜单新增重命名（同库、不覆盖已有目标、视图 / 时间序列禁用、提示可能短暂阻塞）和只读可用的集合统计，并保留删除集合确认（显示集合类型与不可恢复说明）。集合统计展示 namespace、类型、capped、readOnly、服务器文档数、数据 / 存储 / 平均对象 / 索引总大小、索引数量与各索引大小（人类可读 + 原始字节，最多 50 个并可展开），以及 timeseries 字段和 validator；支持刷新与复制 JSON。只读连接在前端禁用全部管理写入并由后端 `ensure_writable` 兜底；删除 / 重命名 / 统计失败保留服务器错误，不自动重试，控制台和文档页不强制关闭。
- MongoDB URI / SRV 连接（I-02）：MongoDB 连接对话框新增「主机 / 端口」与「连接串（URI / SRV）」两种方式，支持 `mongodb://` 单 / 多 host、IPv6、`mongodb+srv://`、`user:password@`、数据库路径以及 `authSource` / `replicaSet` / `tls` / `tlsCAFile` / `readPreference` / `retryWrites` / `w` / `directConnection` / `authMechanism` 等查询参数，参数由 MongoDB Rust 驱动解析，非法或冲突参数返回可读错误。完整 URI 单独保存在钥匙串 / 开发版本机凭据文件（`mongo-uri` 槽），`connections.json` 只保存密码替换为 `******` 的脱敏 URI；编辑时显示脱敏串，留空沿用已保存凭据，修改 URI 或清除连接串会替换 / 删除独立凭据。URI 模式禁用 SSH 隧道并拒绝 `mongodb+srv` + `directConnection=true`、非 mongodb scheme、空串与超过 2,048 字符的输入；测试连接、健康检查、重连、只读拦截、连接信息复制、复制连接、删除清理、导入 / 导出提示与 I-01 控制台全部复用 URI 路径。未保存或无法读取完整 URI 时不会把 `******` 当作密码；错误信息会脱敏，连接列表只显示 host 摘要。旧的主机 / 端口连接配置保持原行为。
- MongoDB 查询控制台（I-01）：MongoDB 工作区新增「查询」模式，使用 CodeMirror JavaScript 编辑器执行 mongosh 风格的单条命令；支持 `use` / `show dbs|databases|collections`、`db.<collection>` 与 `db.getCollection("<name>")`；支持 find / findOne（含 sort / skip / limit / count / pretty 链）、countDocuments、estimatedDocumentCount、distinct、aggregate（禁止 `$out` / `$merge`）、insertOne / insertMany、updateOne / updateMany、replaceOne、deleteOne / deleteMany、findOneAndUpdate / Replace / Delete。参数必须是 Extended JSON（双引号键名与字符串，支持 `$oid` / `$date` / `$numberLong` / `$binary`），解析失败给出语句序号与行列；单次最多 20 条命令、100 KB，结果最多 500 条，insertMany 最多 1,000 条，命令超时 30 秒。空筛选的危险写入与超过 100 条的 insertMany 先返回确认列表，勾选确认后才执行；只读连接在预检阶段拒绝写命令，后端 `ensure_writable` 再次兜底。控制台支持按连接保存草稿（`mydb.mongoConsoleDraft.v1`）、会话内 50 条历史、示例模板、数据库 / 集合 / 方法 / 操作符补全、`⌘/Ctrl+Enter` 运行当前命令或全部、多命令结果标签、标量 / 写入摘要 / 文档结果、复制与导出 JSON / CSV。写入立即生效，不自动重试、不自动回放；不提供事务、explain、GridFS、结果网格编辑与 mongosh 完整 JS 语法。

## [0.12.0] - 2026-11-26

### 新增

- MongoDB 核心支持（首版）：新增 `mongodb` 连接类型（默认端口 27017、用户名 / 密码、authSource、TLS、SSH 隧道、只读、钥匙串保存密码），连接侧栏使用 MongoDB 品牌图标。MongoDB 连接打开独立工作区：数据库选择、集合 / 视图搜索与列表、集合即时创建 / 删除、文档动态字段网格、JSON 筛选 / 投影 / 排序、分页与总数、文档 JSON 查看 / 插入 / 替换 / 删除、只读 aggregation pipeline（禁止 `$out` / `$merge`，最多 500 条结果）、JSON / CSV 批量导入（最多 10,000 个文档）与当前筛选 / 聚合结果导出（最多 10,000 个文档）、索引列表 / 创建 / 删除。文档使用 MongoDB Extended JSON 展示与编辑（ObjectId / 日期等），`_id` 编辑时保持不变；所有写操作在只读连接由后端拦截，连接健康检查与重连支持 MongoDB PING。首版不含 mongosh 语法控制台、数据库创建 / 删除、用户权限、SRV URI 与 MongoDB 事务，后续继续扩展。
- SQL 对象导航（H-01）：SQL 编辑器支持 `Cmd/Ctrl+Click` 与 `F12` 打开光标处的表 / 列，复用当前 scope 元数据解析表名、别名、CTE、派生表、表函数和限定列；表标签打开到数据 / 结构并定位字段，分屏查询路由到右侧，已有同来源对象复用标签。悬停时显示可选下划线，缺少对象时只提示、不改 SQL、不执行查询、不写历史；导航只使用编辑器 tokenizer 与现有对象打开入口。
- 结果固定与多轮对比（H-02）：查询标签新增结果固定条，可固定 / 命名 / 重命名 / 取消当前结果快照（每标签最多 10 个、单个约 10 MB、合计约 50 MB，仅会话内存）。固定结果在重新执行、切换结果集和切换标签后仍保留，实时与固定视图各自维护筛选、排序、列宽、隐藏、冻结和列顺序；固定视图横幅明确「不代表数据库当前状态」并提供返回实时结果。新增结果对比对话框，按显示值比较固定 / 实时结果，支持自动主键键、指定列键、按行号、只看差异、结构差异、变更单元格高亮，以及摘要 / TSV / Markdown / 差异 TSV 复制；固定结果可继续导出、复制 SQL 或再固定为对比基准，不写数据库。
- 结果列拖拽重排、转置与表数据列顺序（H-03）：查询结果列头可拖动重排，冻结块内可调整、跨冻结块拒绝并提示，单击排序、列宽、隐藏、冻结、筛选、复制和导出按新顺序映射；列顺序在当前结果网格内按列名恢复，结果结构变化时安全回退。结果面板新增只读「转置」视图，按字段 × 行显示当前筛选 / 排序后的可见列（最多 500 行 × 100 列），支持复制单元格 / 字段行 / 全部 TSV、NULL / 对象 / 长文本格式化与超限提示。表数据列顺序写入 `mydb.tableColumnOrder.v1`（每表最多 500 列、全局 200 张表），命名视图新增可选 `order` 并向后兼容，待提交编辑、隐藏列恢复、导出列顺序和冻结块规则保持；表数据不提供转置。
- 连接健康检查与断线重连（H-04）：连接 chip / 状态新增「已断线」，应用在前台且窗口可见时每 60 秒对当前连接做一次轻量健康检查（SQLite / MySQL / PostgreSQL 执行只读探测，Redis `PING`），查询失败时按保守错误模式归类连接丢失并显示横幅，可重试或忽略。设置中心新增「断线后自动重连」（默认开启），每次丢失最多自动尝试一次，不循环；手动 / 自动重连均保留当前库 / 模式，Redis 保留所选逻辑库，且在有未提交事务、运行中查询或独立查询窗口占用时拒绝重连；不自动重放 SQL、不自动回滚事务、不修改连接配置或凭据。新增 `check_connection_health` / `reconnect_connection` 命令并复用现有驱动 / SSH / Redis 上下文，失败保留原错误与手动重试入口。
- 结果列剖析（H-05）：结果面板新增「剖析」视图，按当前显示顺序统计可见列的推断类型（数值 / 文本 / 布尔 / 日期 / JSON / 二进制 / 全空 / 混合）、NULL、空白串、Distinct、唯一值、重复值、数值 min/max/平均/标准差、文本长度、日期范围、Top 20 值、数值 10 区间直方图与文本长度分布，并给出全 NULL / 高 NULL / 常量 / 含空白串 / 高重复 / 混合类型 / 文本数字 / 首尾空白质量标记。顶部标注当前结果 / 固定结果 / 表数据当前页、行数、筛选条件、截断与「不含待提交修改」；支持按列名 / NULL 比例 / Distinct / 类型排序、质量标记展开、右键或行尾复制列统计（TSV / Markdown）、复制全部统计（带来源列）、键盘展开与分布条 aria 标签。表数据工具栏新增「剖析当前页」，只分析当前页数据库行（不含待提交 overlay）与当前可见列；剖析完全在本地计算，不重新查询数据库、不改变筛选 / 排序 / 隐藏 / 列顺序 / 导出范围、不写历史。初始最多渲染 200 列，可每次再显示 50 列；超限明确提示。
- SQL 静态检查：查询工具栏新增「检查」按钮与范围下拉（检查当前语句 / 整个标签，有选区时始终检查选区），编辑菜单、macOS 原生编辑菜单与命令面板新增「检查 SQL」。检查完全在本地完成，不执行 SQL、不打开事务、不写执行历史、不修改编辑器内容、不阻塞运行：轻量 tokenizer 检测未闭合的单 / 双 / 反引号、方括号、PostgreSQL dollar quote、块注释与括号不配对；按当前连接 / 库 / 模式元数据校验 FROM / JOIN / UPDATE / INSERT INTO / DELETE FROM 表名，并对无 JOIN、UNION、CTE、子查询、函数与表达式的简单单表语句检查 SELECT 列表、WHERE、GROUP BY、ORDER BY、UPDATE SET 与 INSERT 列清单中的裸列名和 `表.列` / `别名.列`（未加引号大小写不敏感、加引号按原样，别名与跨范围对象跳过并提示）；危险 SQL 规则复用现有检测。结果对话框汇总错误 / 警告 / 提示、按级别筛选、点击问题跳转到编辑器并选中、复制问题、重新检查与免责声明；元数据为空时只做词法与危险语句检查并说明。限制 100 KB / 5,000 token / 200 条问题；不新增依赖或后端命令。
- 表数据隐藏列与命名视图：表数据列头右键新增「隐藏此列」「显示所有列」，工具栏徽标显示「已隐藏 N 列」并可一键恢复，至少保留一列；隐藏列不参与网格渲染、查找、复制、当前页 CSV / JSON / XLSX 导出和「导出…」，行详情仍显示并标记「已隐藏」。新增「视图」下拉：可把当前筛选、排序、每页行数、列宽、隐藏列与冻结列保存为命名视图（每表最多 20 个、1–40 字符、同表重名拒绝），支持应用、更新当前视图、重命名、删除、设为 / 取消默认；默认视图在打开表时自动应用，当前视图被手动修改后显示「已修改」圆点但不自动写回。视图按驱动 + 连接 + 库 / 模式 + 表 / 视图隔离，存入 `mydb.tableViews.v1`（version 1，全局最多 200 张表，损坏 / 旧版本 JSON 回退并清理；写入失败保留当前会话状态）；应用前走待提交变更的提交 / 放弃 / 取消守卫，应用后读取失败回退到应用前的筛选 / 排序 / 隐藏 / 列宽 / 冻结状态，失效列项自动剪枝并提示失效排序；列宽双击恢复默认。`TableDataExportDialog` 打开时快照可见列，「全部匹配」只导出可见列；SQL INSERT 有隐藏列时提示并可勾选「包含隐藏列」；`export_table_rows` 新增可选列投影并有 Rust 单测。
- 查询结果图表：结果面板新增「结果 / 图表 / 执行计划」切换，柱状图 / 折线图 / 饼图由原生 SVG 绘制，不引入图表库。图表读取当前结果集经 F-02 筛选、排序后的行与当前可见列（不重新查询数据库，不改变网格状态），支持 X / Y 列、不聚合 / 求和 / 平均 / 计数 / 最小 / 最大、Top N（5 / 10 / 20 / 50 / 全部，最多 50 个分类，柱 / 饼超出聚合为「其他」）、排序、数值标签、图例、hover 明细与数据表；含负值时 Y 轴包含零点，饼图按绝对值计算占比并提示。结果为空 / 非查询 / 无数字列时禁用入口或显示说明，运行中禁用；筛选徽标可「调整筛选」回到结果网格并打开筛选条；切换结果集 / 重新执行 / 切换标签重置配置，筛选 / 排序 / 隐藏列只重绘不重置。最多分析 10,000 行并提示，SVG 导出内嵌当前主题颜色与标题，文件名含标签名与时间戳；新增「复制数据表」，图表带 role="img" 与 aria 摘要。
- 表数据按范围导出：工具栏「导出…」支持当前页（含待提交显示值、排除待删除行）、当前页选中行、全部匹配（数据库当前值，按当前 WHERE + 多列排序 + 主键稳定排序）；格式 CSV / JSON / XLSX / SQL INSERT，SQL 目标表可编辑。全部匹配走新增只读 `export_table_rows`，流式写入临时文件、500ms 进度事件、可取消并删除半截文件；待提交时禁止「全部匹配」混入未提交值，XLSX 限制 200,000 行，CSV 可选表头。对象右键导出行为不变，导出不写数据库或执行历史。
- 结果集矩形选区与统计：结果网格支持单击、Shift+单击、拖动矩形选区，方向键 / Shift+方向键 / Home / End / PageUp / PageDown / `⌘/Ctrl+A` / `Esc` 与自动滚动；底部摘要条显示选中行 × 列、单元格数、非空 / NULL / 去重，数值单元格额外显示数量 / 求和 / 平均 / 最小 / 最大。`⌘/Ctrl+C` 或菜单可复制选区 TSV（可选列名，50,000 单元格 / 10 MB 上限），列头右键「统计此列」；选区按原始列索引记录，隐藏列只影响显示与复制，筛选 / 排序 / 新结果时清空，冻结列和虚拟滚动保持对齐。
- 外键关联跳转：新增只读 `list_scope_foreign_keys`（当前库 / 模式的全部外键，SQLite 自动补全隐式目标主键）。表数据单元格右键「关联」分组提供「打开引用行 → users（id）」与「查看引用记录 → orders.user_id」，按当前行值生成 `WHERE` 并打开目标表；表标签新增 `linkedFilter` / `linkedFilterLabel`，目标表预填筛选条并显示来源，源表保持打开。复合键 AND、NULL / 非标量值 / 跨范围禁用并说明，自引用可跳转，外键元数据 60 秒范围缓存、失败可重试、视图 / 只读按现有规则处理；跳转不写库、不写执行历史。
- SQL 执行范围控制：设置 → 查询新增「运行按钮默认范围」（当前语句 / 整个标签，默认改为当前语句，`mydb.queryRunMode.v1`）；有选区始终执行选区，无选区按设置执行光标所在语句或整个标签。运行按钮新增范围下拉（运行当前语句 / 运行整个标签，不改默认设置）和多语句光标位置徽标「第 N / M 条」；当前语句模式对 `DELIMITER` / 触发器体脚本拒绝猜测，命令面板新增「运行整个标签」。危险 SQL、事务、取消、历史都只作用于实际执行的 SQL。
- 从剪贴板粘贴新增行：表数据工具栏「粘贴新增…」、单元格右键「粘贴新增行…」或网格非编辑态 `⌘/Ctrl+Shift+V` 打开预览对话框，自动识别 TSV / CSV / 分号、RFC4180 引号与字段内换行，支持首行表头识别、分隔符切换、前 20 行预览、同名字段映射、忽略列、自增 / 二进制列默认忽略、空值 NULL 策略与错误行跳过。确认后只追加待提交新增（报告新增 / 跳过行数，最多 5,000 行 / 5 MB，待提交上限 10,000 行），由现有「提交」单事务写库；不劫持普通 `⌘V`、不直接写库、不写执行历史，且可被待提交撤销 / 重做。
- 查询结果本地筛选：结果标题栏「筛选」按钮（条件数徽标）与列头 / 单元格右键打开筛选条，支持最多 5 个 AND 条件（包含 / 不包含 / 等于 / 不等于 / 大于 / 大于等于 / 小于 / 小于等于 / 为空 / 不为空），默认忽略大小写、可切换区分大小写；只筛选当前已加载结果，实时计数「显示 X / 共 Y（筛掉 Z）」并提示截断。筛选在排序之前，隐藏列仍可参与条件，冻结列 / 查找 / 虚拟滚动均基于筛选后行集；复制与导出（含对话框摘要）使用筛选后的行。关闭筛选条保留条件与徽标，清除筛选恢复全部；新查询 / 切换结果集 / 列结构变化时重置。
- 结果网格与表数据的列冻结：列头右键「冻结到此列」把从最左侧可见数据列到该列的全部列固定在左侧（行号 / 复选框列始终固定），最后冻结列显示 pin 与分隔阴影；横向滚动、排序、隐藏列、列宽拖拽和虚拟滚动保持对齐。结果网格在内存中按列名恢复冻结（新结果列结构一致才恢复），表数据按驱动 + 连接 + 库 / 模式 + 表持久化到 `mydb.frozenColumns.v1`（分屏不写入，最多 200 张表）；至少保留一列可滚动，无需横向滚动时禁用并说明。
- 对象树常用对象置顶：表 / 视图 / 物化视图右键「置顶到常用对象」，对象树顶部出现可折叠的「常用对象」快捷区（点击打开数据、右键取消置顶、hover 显示取消按钮）；置顶按连接 + 库 / 模式隔离，持久化到 `mydb.objectPins.v1`，最多 50 个，支持对象搜索过滤、活动高亮与定位，对象删除 / 重命名后失效项自动隐藏，损坏存储回退为空；不参与分类多选、不触发数据库请求，只读连接同样可用。
- Excel（`.xlsx`）数据导入：导入向导的格式扩展为 CSV / JSON / Excel，可选择工作簿中的工作表并重新预览；读取数字（不写 `42.0`）、布尔、日期 / 时间与公式缓存值，空行跳过，空单元格继续沿用 NULL 策略。重复 / 空表头会生成唯一列名（如 `name (2)`、`column_3`）以便逐列映射；表头开关、列映射、忽略列、必填校验、三种错误策略、进度与取消全部复用现有流程。限制 50 MB / 200,000 行 / 2,000 列，加密或损坏文件返回可读错误；新增 `calamine`（MIT）读取依赖，CSV / JSON 路径保持不变。
- 行详情 / 表单视图：表数据页工具栏「行详情」和单元格右键「查看行详情…」打开右侧字段抽屉，集中查看一条记录的类型、PK / AI / NULL / 注释与完整值，支持上下行切换、复制字段值、查看值、复制整行 JSON；可编辑字段沿用待提交缓冲区（Enter / 失焦提交、Esc 取消、可设 NULL），与网格、撤销 / 重做同步；已标记删除的行显示原因并禁止编辑。查询结果也可通过单元格右键打开只读行详情，包含全部结果列（含当前隐藏列并标记），支持上下行、复制值 / 整行 JSON 和值查看器；结果集切换时自动关闭。
- 表数据待提交编辑撤销 / 重做：单元格编辑、新增行、克隆、标记删除 / 恢复、批量设置和批量删除都会记录一步快照（最多 100 步），工具栏待提交区新增撤销 / 重做按钮，`⌘/Ctrl+Z`、`⌘/Ctrl+Shift+Z`（Windows / Linux 另支持 `Ctrl+Y`）在表数据页聚焦且不在输入框 / 弹窗内时生效；提交、放弃、刷新、翻页、筛选、排序或切换表后清空历史，不写数据库。同时修复「编辑单元格 → 标记删除 → 撤销删除」会丢失此前编辑的问题：删除时保留待提交覆盖值，提交删除仍只生成 DELETE，恢复后才重新纳入 UPDATE。
- 结果网格与表数据快速查找：两者新增查找条（工具栏「查找」按钮或 `⌘/Ctrl+F`，仅在对应网格 / 结果面板获得焦点时生效），支持字面量子串、忽略 / 区分大小写、匹配计数与涉及行数、全部命中高亮和当前项强高亮；`Enter` / `Shift+Enter` 或上 / 下按钮按屏幕顺序循环跳转，虚拟滚动自动把目标行滚入视口。结果网格只查当前结果集与可见列，表数据只查当前页（含待提交 overlay），不触发数据库请求、不改变排序 / 筛选 / 总数 / 导出范围；关闭查找保留词句供再次打开全选，新结果 / 切换表时清空，SQL 编辑器内的 `⌘F` 仍归 CodeMirror。
- 编辑器多语句执行与多结果集：查询编辑器里一次运行多条 SQL 时，按分号安全拆分并顺序执行，每条语句的结果进入「结果 1 / 结果 2…」标签，可切换查看、复制和导出；执行失败时默认停止，已完成的结果和「部分语句失败」横幅会保留，取消 / 超时同样停止剩余语句。包含 `DELIMITER` 或触发器体的复杂脚本会提示改用「文件 → 执行 SQL 文件…」。非查询语句的头部提示改为显示影响行数。
- 双查询分屏：查询标签右键「在右侧分屏打开」后，右侧渲染完整的查询工作区（编辑器、运行 / 停止 / 解释、事务、结果网格与导出），可与左侧查询独立编辑和执行；分屏当前标签时自动新建一个同来源查询标签（复制当前 SQL），避免左右镜像同一份状态。分屏仍要求与当前连接及 MySQL 数据库 / PostgreSQL 模式一致，关闭分屏或标签时自动清理。
- 查询多窗口：查询标签右键「在新窗口打开」，用 Tauri 创建独立原生窗口，并带过去连接、库 / 模式与 SQL；新窗口隐藏连接侧栏和对象树，只保留菜单、连接 chip、标签栏和查询工作区，拥有独立标签、结果与事务状态，不写入主窗口的轻量标签 / 布局存储。原生菜单事件改为发送给当前聚焦窗口，避免后台窗口响应快捷键；独立窗口也具备自己的菜单与快捷键（新增 `query-*` 窗口 capability）。由于 MySQL / PostgreSQL 驱动每个连接只有一份当前库 / 模式上下文，独立查询窗口打开期间该连接会锁定库 / 模式切换，关闭窗口后恢复，避免不同窗口把 SQL 发到错误的库 / 模式。
- 数据库 / 模式级 SQL 导出：MySQL 数据库节点、PostgreSQL 模式节点、SQLite 对象面板和「文件」菜单新增「导出数据库 SQL…」。可选择表 / 视图 / 物化视图 / 序列 / 存储过程 / 函数 / 触发器 / 事件，导出结构、表数据、可选 `DROP ... IF EXISTS`、每条 INSERT 行数和数据事务；MySQL 可生成 `CREATE DATABASE` / `USE` 与移除 `DEFINER`。数据按方言生成 SQL 字面量，MySQL BLOB / PostgreSQL BYTEA / SQLite BLOB 使用十六进制保真（不再写 `<BLOB n bytes>`）；导出流式写入临时文件，显示对象 / 行 / 字节进度并可取消，失败对象单独汇总，成功后原子替换目标文件。
- SQL 脚本执行与还原：「文件」菜单新增「执行 SQL 文件…」。先读取并预览语句数、前 50 条语句与只读违规项，再选择「遇错停止 / 继续」和「整脚本事务」；执行时逐条显示进度、可取消，失败附带语句序号、文件行号与数据库原始错误。分句器支持引号、注释、PostgreSQL dollar quote、MySQL `DELIMITER` 与 SQLite `CREATE TRIGGER ... BEGIN ... END`；只读连接会在执行前整体拒绝含写语句的脚本；脚本自带 `BEGIN/COMMIT` 时自动关闭外层事务；一次脚本执行只写一条历史。
- 表数据待提交与批量编辑：单元格编辑、新增行、删除行先进入待提交缓冲区，工具栏显示变更数，支持查看 SQL、单事务提交、失败整体回滚并保留草稿、放弃恢复；新增行复选框多选（Shift 连续选择）、批量设置值 / NULL、克隆为新行、复制 TSV / JSON、批量标记删除。提交后端逐项校验更新 / 删除必须影响 1 行，失败项带序号与原始错误。
- 筛选、多列排序与分页增强：新增 AND 组合的筛选构建器（字段 / 操作符 / 值，按方言转义，可预览 WHERE），保留高级 WHERE；表头 `Shift + 点击` 追加排序，显示可移除的排序 chips，后端逐列校验并自动追加主键作为稳定次级排序；每页 50 / 100 / 200 / 500 行按表记忆，支持页码跳转和越界纠正。切换页码 / 筛选 / 排序 / 刷新 / 数据-结构视图 / 关闭标签前会提示提交或放弃待提交变更。
- 表设计器补全：新建表支持索引（唯一、复合、列顺序）、外键（引用表、列顺序、ON DELETE / ON UPDATE）、表注释和完整 DDL 预览；MySQL 内联索引 / 外键 / 注释，PostgreSQL 建表后生成 COMMENT ON、CREATE INDEX、ALTER TABLE ADD CONSTRAINT，PostgreSQL / SQLite 多语句在一个事务中执行；结构页新增字段注释列，支持添加 / 删除外键（SQLite 提示需重建表）。
- 数据传输向导：源 / 目标同类型连接、库 / 模式，支持多表选择、仅追加 / 按主键 upsert / 先清空再写入、目标缺表时按源结构创建；显示表 / 行进度并可取消，失败按表汇总。第一版按同名字段映射，不提供逐列映射与跨驱动传输。
- 结构同步应用到目标：对比后可在对话框内审阅语句类型与危险 DROP 数量，输入目标名称确认后执行；执行前重新对比，差异变化会中止；PostgreSQL / SQLite 单事务、失败回滚，MySQL 逐条执行并如实报告已执行条数；支持进度和取消，成功后自动刷新对象树并重新对比。
- 服务器活动面板：「工具 → 服务器活动…」显示 MySQL / PostgreSQL 概览（版本、用户、库、运行时长、连接数等）与进程列表，支持自动刷新、查看 SQL 和终止会话；只读连接只能查看，SQLite / Redis 不显示入口。
- ER 图增强：布局按连接 + 范围持久化到 localStorage，支持搜索 / 高亮 / 定位、重置布局和导出 SVG；导出文件保留表 / 视图节点、字段与关系线。
- 查询执行计划快捷入口：查询工具栏新增「解释」，对选中 SQL 或光标所在语句生成执行计划；SQLite 使用 `EXPLAIN QUERY PLAN`，MySQL / PostgreSQL 使用 `EXPLAIN`；不修改编辑器内容，结果直接进入结果网格，手动事务中复用事务会话。
- SQL 格式化：查询工具栏和编辑菜单新增「格式化 SQL」（`Shift+Alt+F`），按当前连接方言格式化选中 SQL 或整个标签；格式化器按需动态加载，不增加首屏包体。
- 执行计划可视化：结果面板新增「结果 / 执行计划」切换，以树形展示 MySQL JSON、PostgreSQL JSON 和 SQLite `EXPLAIN QUERY PLAN` 计划节点，可展开节点、查看筛选 / 索引 / 成本细节并复制原始计划；无法解析时回退为原始表格。
- 全局对象搜索：「工具 → 全局对象搜索…」跨当前连接的库 / 模式搜索表、视图、物化视图、例程、触发器和字段名，服务端过滤并限制 200 条；结果按对象 / 字段分组，键盘上下选择，回车打开对应表或字段。
- 连接配置导入 / 导出：「文件 → 导入 / 导出连接…」支持 mydb JSON、DBeaver `data-sources.json` 和 Navicat `.ncx`；导出永不包含密码与 SSH 密码，导入时按名称生成新连接，密码需要在应用中重新输入。
- 对象创建：对象树分类右键新增新建视图 / 存储过程 / 函数 / 触发器，按方言生成模板并对可执行部分做基本校验；PostgreSQL 触发器会在一个事务中同时创建触发函数与触发器。
- 单元格值查看器：查询结果双击非数字 / 布尔单元格或右键「查看值…」、表数据右键「查看值…」可打开只读查看器。合法 JSON 默认 2 空格格式化，可切换原始文本、自动换行、复制当前视图、另存为 `.json` / `.txt`；NULL 显示 `NULL` 并禁用保存，BLOB / BYTEA 显示字节占位，超过 2 MB 的文本只读预览。
- 结果 / 表数据虚拟滚动：结果超过 100 行、表数据页超过 100 行时只渲染视口上下各 10 行，固定 30px 行高并保持 sticky 表头、列宽、隐藏列、排序、行号、右键菜单与选择；复制全部和导出仍使用完整数据。表数据编辑中的行滚出视口前会自动提交为待提交值，避免输入被回收。
- XLSX 导出：查询结果「导出…」、表数据「导出当前页 XLSX」和对象右键导出新增 Excel 工作簿。首行表头加粗、冻结并启用自动筛选，数字 / 布尔保留原生类型，NULL 为空单元格，JSON 写紧凑文本，二进制写 `<BLOB n bytes>` 占位；以 `= + - @` 开头的字符串按文本写入，工作表名自动清理并截断到 31 字符。对象 XLSX 流式读取，单文件上限 200,000 行，使用临时文件 + rename 原子写入。
- 查询取消与超时：查询执行中运行按钮变为「停止」，支持 `Mod+.`；默认 60 秒超时。MySQL 通过另一条连接执行 `KILL QUERY`，PostgreSQL 使用 `pg_cancel_backend`，SQLite 明确提示只能等待超时；取消只作用于当前标签或事务会话，不自动回滚事务，取消 / 超时只写一条失败历史。关闭标签或连接前会先请求取消。
- 用户 / 权限只读与服务器概览增强：「服务器活动」新增「用户 / 角色」页。MySQL 显示 User / Host / 插件 / 锁定 / 过期状态并按需读取 `SHOW GRANTS`；PostgreSQL 显示角色属性、成员关系和当前库 CONNECT / CREATE / TEMPORARY；不查询密码散列，旧版授权语句中的散列会被隐藏。概览新增最大连接数、连接使用率、当前库大小、表数、QPS（两次采样）、缓存命中率、活动 / 空闲会话与 Top 5 表。
- 应用内备份计划：「文件 → 备份计划…」保存固定连接、当前库 / 模式、表匹配、结构 / 数据、输出目录、文件名模板、每小时 / 每天 / 每周频率与保留份数。仅在应用运行时每 30 秒检查；错过的计划只提示、不自动补跑。任务串行执行，支持进度、取消、历史（最多 200 条）、保留策略与「恢复…」预填 SQL 文件对话框；备份 JSON 不保存密码或 SSH 凭据。
- 对象定义查看与编辑：对象右键「查看定义…」打开只读 DDL，支持行号、搜索高亮、复制、另存为和 2 MB 只读保护。MySQL / PostgreSQL 视图、PostgreSQL 函数 / 过程、SQLite 视图 / 触发器可在预览后用 `CREATE OR REPLACE` 或事务内 DROP + CREATE 保存；PostgreSQL 重载函数先选签名，MySQL 例程保持只读，只读连接后端拒绝保存。
- 数据库 / 模式创建与删除：数据库节点右键新建数据库 / 模式、删除数据库 / 模式；MySQL 字符集与排序规则白名单，PostgreSQL 新建模式后自动刷新并可切换。删除前二次确认，系统库 / 系统模式后端拦截，不生成 CASCADE；删除当前 MySQL 库自动切到 `mysql`，当前 PostgreSQL 数据库禁止直接删除。
- SQL 片段库：编辑器标题栏「片段」、编辑菜单与 `Shift+Mod+K` 打开；内置 6 条只读模板，支持自定义增删改查、trigger 唯一校验、标签、驱动过滤、正文搜索、JSON 导入导出与 `${cursor}` 光标定位。插入为单个编辑器事务，可一次撤销，不执行 SQL、不写历史。
- SQL 格式化收口：无选区时只格式化光标所在语句（光标不在语句内才格式化整篇）；新增词法压缩，保留字符串 / 引号标识符 / MySQL 可执行注释与优化器提示，移除普通注释；关键字大小写、缩进、语句间空行、是否保留注释写入 localStorage；拒绝 DELIMITER、过程体和超过 100 KB 的文本。`Shift+Mod+F`、格式下拉、编辑菜单与格式化设置对话框同步可用。
- 测试数据生成器：表数据工具栏和表右键「生成数据…」按列选择序列 / 整数 / 小数 / 文本 / 有限正则 / 邮箱 / 姓名 / 电话 / 公司 / 日期 / 布尔 / UUID / 固定值 / NULL，支持 NULL 比例、可复现随机种子、前 20 行与 INSERT 预览。写入在一个事务中完成，失败整体回滚，支持进度与取消；自动跳过自增列与二进制列，NOT NULL 且无默认值的列必须在生成前配置。
- 查询构建器：「工具 → 查询构建器…」选择 1–5 张表 / 视图，勾选列、自动建议外键 JOIN、手动添加 INNER / LEFT 条件、AND 筛选、最多 3 列排序与 LIMIT；生成 SQL 可复制、另存为片段或打开到新查询标签，不自动执行；未连接的表提示笛卡尔积风险。
- 数据库文档与导出：「工具 → 数据库文档…」读取当前库 / 模式的表、字段、主键、外键、索引与数据库注释，支持本地表级 / 字段级笔记（自动保存、对象删除后保留为孤立笔记）、自定义分组与颜色。可预览并导出 DBML、Markdown 或自包含 HTML；导出报告列出读取失败的表、视图与缺失关系，不写入数据库。
- 导入向导：表数据工具栏与对象树「导入数据」共用同一向导。支持 CSV / JSON、自动识别逗号 / 分号 / 制表符 / 竖线、前 20 行预览、文件列 → 表字段映射、忽略列、必填字段校验、空字符串写 NULL 或空串，以及「全部回滚 / 遇错停止 / 跳过错误行」三种策略；CSV 使用流式读取，显示进度并可取消，失败列表包含行号与原始错误。JSON 支持对象数组或 `{rows:[...]}`，嵌套对象按 JSON 文本写入。
- Redis 键运维增强：SCAN 改为游标分页，列表底部「加载更多」可继续追加直到「已全部加载」，切换模式 / 逻辑库时重置；键详情新增 TTL 设置 / 永久、重命名（目标存在时二次确认覆盖）、string 值编辑（`SET ... KEEPTTL`，旧版本回退时尽量恢复 TTL）和 hash 字段新增 / 编辑 / 删除。只读连接隐藏写操作并在后端拒绝，集群模式仍只显示 db0。
- SSH 私钥口令：连接对话框「私钥」认证新增可选私钥口令，支持保存到系统钥匙串（独立 `ssh-key` 凭据，不写入 `connections.json`），编辑时可留空沿用或显式清除。加密私钥未填口令 / 口令错误会返回明确提示，不再笼统报认证失败；无口令私钥与密码认证行为保持不变。
- 危险 SQL 二次确认：默认开启（编辑菜单可关闭）。查询执行和 SQL 文件执行前，对缺少 WHERE 的 UPDATE / DELETE、DROP TABLE / DATABASE / SCHEMA、TRUNCATE、ALTER TABLE ... DROP COLUMN / CONSTRAINT 弹出确认；显示连接 / 库模式与 SQL，高危语句需勾选「不可恢复」后才能继续。字符串和注释中的关键字不触发，取消后不执行、不写历史。
- TLS 证书校验与客户端证书：MySQL / PostgreSQL 的 SSL 模式新增「验证 CA（verify-ca）」和「完整验证（verify-full / verify-full 主机名）」，可选择 CA 证书；任一加密模式可附客户端证书与私钥。缺失 / 不存在的证书文件在连接前报错，不回退明文；原有 disabled / preferred / required 行为保持不变，旧连接配置可直接加载。SSH 隧道下 verify-full 可能因隧道地址为 127.0.0.1 而出现主机名不匹配，界面已提示可先用 verify-ca。
- 设置中心与浅色主题：新增「设置…」（`⌘/Ctrl+,`），支持深色 / 浅色 / 跟随系统、SQL 编辑器字号、危险 SQL 确认开关、格式化设置入口和版本信息；浅色主题通过统一的 CSS 变量覆盖侧栏、对象树、结果网格、模态框、菜单和滚动条，重启后保持。macOS 原生「mydb」菜单也加入「设置…」。
- 标签管理升级：标签支持拖动排序（固定标签与普通标签分组拖动）、右键固定 / 取消固定，固定标签显示 pin 并排在标签栏左侧；「关闭其他 / 右侧 / 全部」不关闭固定标签；标签栏新增「全部标签」溢出菜单，列出全部标签、来源与运行状态并可快速激活。查询标签顺序写入现有 `mydb.queryTabs.v1`，固定状态单独持久化；`Ctrl+Tab` 按当前显示顺序循环。
- 右侧只读分屏：表 / ER 标签右键「在右侧分屏打开」，左侧保持当前查询 / 表 / ER，右侧以只读方式浏览另一张表的数据、结构或 ER 图；中间分隔条可拖动调整宽度（双击恢复 520 px），关闭分屏后左侧自动占满。右侧独立分页、筛选与滚动状态，不共享编辑草稿，也不影响左侧事务与查询。
- 修正清空 / 截断表的影响行数：MySQL / PostgreSQL 的 `TRUNCATE` 不返回受影响行数，命令执行前先统计表行数，界面现在显示实际删除行数（如「已截断表 orders（删除 1,024 行）」）；SQLite 与 DELETE 清空保持原有实际计数。
- 对象树批量操作：表 / 视图 / 例程行支持复选框、「⌘/Ctrl + 点击」多选与 Shift 范围选择；选中后显示批量操作栏，可清除选择、刷新、导出选中对象的 DDL（失败对象单独记录），或对选中的表执行清空 / 截断、对选中的对象执行删除。批量写操作先列出名称二次确认，遇错停止并汇总失败项，可确认「继续剩余」；只读连接禁用写操作，切换连接 / 库 / 模式清空选择。
- Redis list / set / zset 编辑：键详情新增结构化元素列表。List 支持从左侧 / 右侧插入、按索引修改、按值删除（删除第一个匹配项）；Set 支持添加与移除成员；ZSet 支持新增成员、修改 score、移除成员；所有写操作保持只读连接后端拦截，操作后自动刷新键详情。

## [0.11.0] - 2026-11-24

### 新增

- 结构同步生成可执行修改语句：字段类型 / 可空 / 默认值变更会按 MySQL（`MODIFY COLUMN`）或 PostgreSQL（`ALTER COLUMN ... TYPE ... USING`、`SET/DROP NOT NULL`、`SET/DROP DEFAULT`）直接生成 SQL；勾选「包含删除语句（危险）」后，目标多出的表 / 字段 / 索引 / 外键会生成 `DROP TABLE` / `DROP COLUMN` / `DROP INDEX` / `DROP CONSTRAINT`，MySQL 外键使用 `DROP FOREIGN KEY`；修改过的索引和外键自动生成删除并重建语句。SQLite 仍只提示限制，不生成不安全的 ALTER。
- ER 图展示视图与物化视图：节点带「视图 / 物化视图」标记并使用虚线边框，点击可直接打开数据；外键关系仍只从表读取，标题统计表和视图数量。
- Redis 支持 SSH 隧道与 TLS：连接对话框可为 Redis 配置 SSH 主机 / 认证方式与 TLS（`rediss`）；运行时复用与 MySQL / PostgreSQL 相同的隧道实现，关闭 / 编辑 / 删除连接或切换只读时同步释放隧道；「复制连接信息」会按 TLS 输出 `rediss://` 或 `redis-cli --tls`。
- 无主键表的行内编辑与删除：无主键时按整行匹配，并只修改 / 删除 1 行（SQLite 使用 `rowid` 子查询、MySQL 使用 `LIMIT 1`、PostgreSQL 使用 `ctid` 子查询）；NULL 字段使用 `IS NULL` 匹配，二进制字段不参与整行匹配；视图仍不可编辑。
- SQLite 字段类型 / 可空性 / 默认值修改：结构页编辑字段时自动重建表（关闭外键检查、单事务内创建临时表、复制数据、替换原表、恢复显式索引与触发器），失败自动回滚；重命名仍可在重建前完成，已有数据违反新约束时不会留下半成品。

- 标签右键菜单：支持关闭当前、关闭其他、关闭右侧、关闭全部、重新打开关闭的标签和复制来源；批量关闭前若存在未保存 SQL 文件修改或未提交事务会先确认，关闭栈继续可恢复。拖动排序、固定和溢出列表仍按 B-27 后续实施。
- 命令面板 / 快速打开：任意界面按 `⌘/Ctrl+K` 打开，可搜索连接、当前库/模式对象、已打开标签和命令；支持分组、最近使用（localStorage 持久化）、↑/↓/Home/End/PageUp/PageDown、Tab 循环、Enter 执行、`⌘/Ctrl+Enter` 强制新表标签、Esc/遮罩关闭并恢复焦点、中文输入法组合保护；菜单「视图 → 命令面板…」也可打开。面板只消费现有状态，不触发数据库请求。
- 菜单信息架构与双端一致性：窗口内菜单和 macOS 原生菜单统一动作与启禁用状态；文件菜单新增「重新打开关闭的标签」，视图面板开关带勾选，工具菜单补充编辑/关闭当前连接，macOS 原生菜单补齐导入/导出、SQL 文件、重新打开、编辑/关闭连接和 GitHub；`sync_menu_state` 以节流方式同步原生菜单的启用/勾选状态。移除文件/工具中重复的导入项、窗口菜单中重复的关闭项和 macOS 窗口内菜单的「退出」。
- 菜单键盘导航：窗口内菜单支持 roving tabindex、←/→ 切换顶层菜单、↑/↓/Home/End 选项、Enter/Space 执行、Esc 关闭并还焦点、500ms 首字母 typeahead、可聚焦的禁用项和 ARIA menubar/menu/menuitem 语义。
- 重新打开关闭的标签：会话内 LIFO 栈最多 10 条，文件菜单和 `⌘/Ctrl+Shift+T` 可恢复查询、表、ER 和 Redis 控制台标签；不恢复事务和结果，不持久化关闭栈；来源连接或对象已删除时提示并跳过。
- 状态栏上下文：显示活动标签/来源、连接状态、只读、事务中、执行中、结果行数/耗时/截断或失败；按窗口宽度隐藏结果、来源等低优先级信息。
- 编辑器菜单命令：编辑菜单新增查找和替换、查找下一个/上一个、转到行、注释/取消注释，复用 CodeMirror 命令；仅在活动查询标签可用。
- 导航联动：连接侧栏增加「只看有打开标签」过滤、定位当前标签连接、全部折叠（分组折叠状态持久化）；对象树增加定位当前对象和全部折叠，范围不一致时只提示，不切换数据库/模式。
- 快捷键速查：帮助菜单新增「键盘快捷键」，按全局/标签/编辑器/结果网格/表数据/Redis/菜单分组展示实际可用的快捷键，支持搜索；开发模式检查同 scope 重复键位并输出警告。
- macOS 原生编辑菜单补充查找和替换、查找下一个/上一个、转到行、注释/取消注释（不注册全局加速键，避免抢占 CodeMirror），并按活动标签启用/置灰。
- 菜单模态保护：连接、建表、导入、同步、确认、关于、快捷键等对话框打开时，原生菜单和窗口内菜单中的后台动作/编辑器命令会置灰并拒绝执行；通过 DOM 观察覆盖子组件弹窗，Tab 焦点限制在最上层对话框内；关闭窗口前检查未保存 SQL 与未提交事务。
- 导航收口：对象定位改用 data 属性匹配（表名含引号/方括号也安全），定位成功后聚焦目标行，找不到时提示；ER 标签定位到数据库/模式；全部折叠保留当前数据库/模式可见，只收起分类和字段；侧栏过滤状态持久化并带 `aria-pressed`。
- Windows/Linux 快捷键补齐：新建连接/查询、关闭标签/窗口、刷新、历史、最小化、退出、重新打开标签等与非 macOS 菜单一致；对话框打开时窗口级应用快捷键被抑制。
- 快捷键速查修正：Control 组合键在 macOS 显示为 `⌃`，补充反向切换标签、查找下一个/上一个的 `Mod+G` 变体和撤销/重做/剪贴板条目；弹窗限制 Tab 焦点并在关闭后恢复原焦点。
- 连接侧栏按驱动显示品牌图标：MySQL（海豚）、PostgreSQL（大象）、Redis（层叠方块）、SQLite（羽毛），来自 Devicon（MIT），不再统一使用通用数据库线框图标；保留连接颜色条、只读标记和状态点。MariaDB 复用 MySQL 驱动，因此暂显示 MySQL 图标。
- macOS 开发版凭据：debug 构建改用 `~/Library/Application Support/com.mengqi.mydb/dev-credentials.json`（0600，仅当前用户可读的明文文件），首次读取时通过 `/usr/bin/security` 从系统钥匙串静默迁移，避免每次重编译后重复钥匙串授权；正式安装版继续使用系统钥匙串。该文件已加入 `.gitignore`，不要提交或外传。
- 新增 SQL 文件打开 / 保存：文件菜单、窗口内菜单和 macOS 原生菜单新增「打开 SQL 文件…」（`⌘/Ctrl+O`）、「保存 SQL」（`⌘/Ctrl+S`）、「另存为…」（`⌘/Ctrl+Shift+S`）；打开时新建查询标签并沿用当前连接 / 库 / 模式，标题显示文件名；文件绑定标签在未保存时显示圆点，关闭时提示保存 / 不保存 / 取消，未绑定文件时保存自动转为另存为。文件读写只通过原生对话框，后端 `read_text_file` 限制 5 MB 并校验 UTF-8，文件路径仅保留在当前会话，不写入 localStorage。
- SQL 编辑器方言感知与补全：按连接驱动自动切换 MySQL / PostgreSQL / SQLite 方言；表、视图和字段补全来自新增的 `list_scope_columns`（按连接 + 库 / 模式缓存，对象刷新后失效重建）；元数据读取失败时只保留关键字补全，不阻塞编辑。
- 查询结果导出：结果面板标题栏和单元格 / 表头右键新增「导出结果…」，支持 CSV / JSON / Markdown / SQL INSERT；按当前可见列和当前排序导出，JSON 保留类型，Markdown 转义表格字符，SQL INSERT 按驱动引用标识符并转义字面量，截断结果会在对话框中提示。
- 行级复制：表数据页右键「复制为」支持 INSERT / UPDATE / JSON，INSERT 跳过自增列，UPDATE 使用全部主键（复合主键与 NULL 主键可用），无主键或无更新列时禁用；查询结果右键新增「复制为 JSON」，只包含当前可见列并尊重当前排序。
- 可调整、可折叠的工作区布局：连接侧栏、对象树、SQL 编辑器 / 结果分隔线、右侧面板都可拖拽调整，双击恢复默认；侧栏与对象树可折叠为 32px rail，结果面板可折叠为标题条；标题栏新增「布局」菜单，支持 `⌘/Ctrl+B`、`⌘/Ctrl+Shift+B`、`⌘/Ctrl+J`、`⌘/Ctrl+Shift+H`；宽度、折叠状态和编辑器比例写入 localStorage，重启恢复，窄窗口自动收缩但不会改写保存值。
- Redis Cluster 检测：连接集群时下拉框保留但只包含 `db00`，不展示其他逻辑库，也不执行 `SELECT`。
  - 后端使用 `INFO cluster`（失败时回退 `CLUSTER INFO`）判断集群模式；集群模式忽略非 0 库编号且不执行 `SELECT`。
  - 独立实例只有在确实存在多个逻辑库时才显示下拉框；库数量来自 `CONFIG GET databases`（不可用时回退 16），各库键数量来自 `INFO keyspace`。

### 变更

- macOS「文件」菜单移除「新建表」入口；新建表通过对象树顶部的 `+` 和右键菜单进入。
- 重构 macOS 顶层菜单为「文件 / 编辑 / 视图 / 工具 / 窗口 / 帮助」：文件新增关闭标签（`⌘W`）与关闭窗口（`⌘⇧W`），视图承载刷新对象（`⌘R`）、执行历史（`⌘Y`）和布局开关 / 重置，工具承载 ER 图、结构同步、数据同步；布局快捷键在 macOS 改由原生菜单加速键处理，关闭窗口通过前端窗口 API 执行。
- 移除菜单栏下方的应用工具栏整行（新建连接 / 新建查询 / 刷新 / 历史 / 导入导出等），主界面顶部只保留文本菜单栏和标题栏连接 chip；这些动作继续通过窗口内菜单、macOS 原生菜单、对象树与右键菜单使用，动作注册表、快捷键和禁用原因保持一致。
- 标签栏允许关闭最后一个查询标签：关闭后主工作区显示全幅「主工作区」起始面（淡点阵背景、新建查询 / 新建连接命令、最近查询、当前连接与当前库对象快捷入口），对象树保持可见，编辑器与右侧历史面板隐藏；零连接欢迎页使用同一套无卡片视觉。点击最近查询、当前库对象或新建查询即可恢复工作区。零标签状态会持久化到 localStorage，重启后保持；切换连接、数据库或模式时不再自动创建查询标签。
- 零标签主工作区覆盖所有驱动：MySQL / PostgreSQL / SQLite 共用上述逻辑；Redis 的控制台标签现在也可关闭，关闭后显示 Redis 版「主工作区」（当前连接、逻辑库和重新打开控制台入口），点标签栏 `+` 或重新选择该连接即可重新打开；控制台打开时 `⌘/Ctrl+W` 可关闭。
- 窗口内新增文本菜单栏（文件 / 编辑 / 视图 / 工具 / 窗口 / 帮助），并移除其左侧的 mydb 图标与文字，让菜单从左边缘开始。菜单在第一版基础上补全：文件增加导入数据、导出结果、退出；工具增加编辑 / 关闭当前连接；视图和窗口增加切换全屏；帮助增加关于 mydb 与 GitHub 项目主页。
- 关于 mydb 弹窗补充作者「蒙其同学」、个人 GitHub 主页、联系邮箱 jianglichun996@163.com（点击复制）和项目仓库入口。

### 工程

- `write_text_file` 改为同目录临时文件 + rename 的原子写入，失败时清理临时文件，避免留下半截导出文件。
- 新增本 CHANGELOG；版本号改为手动更新，后续提交只追加到 Unreleased。

## [0.10.0] - 2026-11-23

### 新增

- Redis 逻辑库下拉切换：工作区 `dbNN` 徽标点开后可选择逻辑库，列表显示各库键数量，切换后自动重新扫描键。
- 记住每个 Redis 连接当前选择的逻辑库；关闭连接或切换只读导致连接重建后自动恢复同一个库。

### 变更

- 版本号更新为 0.10.0（本次之后不再随提交自动更新版本号）。

## [0.9.0] - 2026-11-23

### 新增

- 统一标签栏：查询 / 表 / ER 图共用一条标签栏，可同时打开多个表；表标签分别保留数据 / 结构模式与索引高亮，分页、筛选、列宽在标签切换后保留。
- 对象右键「在新标签打开」启用；普通打开同一对象会复用已有表标签。
- ER 图以标签形式打开，同一连接 / 库 / 模式复用；`Ctrl+Tab` 在全部标签间循环。
- 删除连接、编辑连接或对象被删除时自动清理对应标签。

### 工程

- 项目初始化 Git 仓库并推送到 GitHub（public）。

## 更早版本

0.1–0.8 的逐版本明细未在仓库中保留；功能概览见 README（驱动抽象、表数据 / 结构编辑、ER 图、结构同步与数据同步、手动事务、CSV / JSON 导入导出等）。从 0.9.0 起逐版本记录。