# 安全策略

mydb 是一个本地优先的跨平台数据库客户端：没有服务端、没有账号体系、没有遥测，也不会在后台主动联网。所有数据库连接、SSH 隧道、AI 请求和文件读写都由用户在当前窗口内显式触发。

这份文档说明项目如何处理凭据、网络、WebView、SQL 与发布产物，以及哪些保证是硬性的、哪些只是尽力而为的纵深防御。

## 报告安全问题

请通过 GitHub 的私有安全公告报告漏洞，不要先开公开 issue：

<https://github.com/mengqi19990203-creator/mydb/security/advisories/new>

报告中请包含受影响版本、复现步骤、影响范围和建议修复方式。维护者会尽快确认并给出处理计划；修复发布后会在 Release 与 CHANGELOG 中说明。

## 支持范围

- 安全修复只针对最新发布版本（当前 `0.16.x`）。安装包默认未签名；更新检查只在应用内手动触发，更新包使用 minisign 签名校验，请仍以官方 Releases 页面为准。
- 从源码构建的 `main` 分支会包含尚未发布的修复，但不对应正式发布产物。

## 安全模型与信任边界

| 边界 | 说明 |
| --- | --- |
| WebView（Vue 前端） | 只加载打包进应用的本地资源，受严格 CSP 约束；数据库内容、AI 输出等都按不可信数据处理。 |
| Rust 核心 | 唯一持有数据库驱动、SSH、HTTP、文件系统和系统钥匙串访问权；前端只能通过注册过的 Tauri command 调用。 |
| 数据库 / SSH 主机 | 凭据由用户提供，权限由数据库和 SSH 主机决定；本应用不是数据库权限系统。 |
| AI 提供商 | 用户自行配置的第三方 HTTP(S) 端点；只有用户点击发送时才会收到请求。 |
| 本地文件 | 路径由用户在系统文件对话框中选择；导出的备份、SQL、CSV 可能包含敏感数据。 |

Tauri capabilities 只授予主窗口与查询子窗口 `core:default`、对话框、剪贴板、窗口拖动和受限的 `opener`：URL 仅允许 `mailto:` / `tel:` / `http(s):`，另允许 `reveal_item_in_dir`（在系统文件管理器中定位备份 / 导出文件，不打开文件内容），没有 shell、HTTP 等通用插件权限。生产构建不启用 devtools。Rust 后端在 crate 级启用 `#![forbid(unsafe_code)]`，当前没有手写 `unsafe` 代码，后续也无法用局部 `allow` 悄悄引入。Tauri 2.12 还会按页面来源限制 IPC：本项目的 capability 未声明 `remote`，因此即使 WebView 被导航到远程页面，自定义 command 与插件 command 也会被拒绝。

## 凭据处理

- 数据库密码、MongoDB 完整 URI、SSH 密码与私钥口令、AI API Key 存入操作系统钥匙串（macOS Keychain / Windows Credential Manager），不写入连接配置、JSON 导出或 localStorage。
- AI Key 按「供应商 + Base URL」分槽保存，错误信息中会用 `***` 替换 Key；Key 只发送给用户配置的该端点。
- 连接导出不包含密码；「复制连接信息 → 含密码 URL」需要二次确认，且只在用户主动操作时从钥匙串读取；后端也要求请求显式携带 `includePassword: true` 才会返回密码。含密码文本复制后 60 秒会自动清空剪贴板；若期间复制了其他内容则不会覆盖；读取剪贴板失败、无法确认当前内容时也会直接清空，避免密码长期残留。
- Debug 构建在 macOS 上使用 `~/Library/Application Support/com.mengqi.mydb/dev-credentials.json` 作为开发用凭据存储，目录 `0700`、文件 `0600`、原子写入；Release 构建使用系统钥匙串。
- 配置目录 `0700`、配置与历史文件 `0600`，写入使用临时文件 + rename，避免截断或权限漂移；临时文件用随机后缀并以 `create_new` 独占创建，防止被预置符号链接后写入其他路径。表数据 CSV / JSON / SQL 导出、全库 SQL、XLSX 导出与 MongoDB 备份的集合文件 / 清单在 Unix 下同样以 `0600` 创建，写入后 `sync_all` 再替换目标，避免导出内容被其他本地用户读取或崩溃后留下截断文件。
- 本机敏感数据使用一把随机 256 位 AES-GCM 密钥加密后落盘，密钥在首次使用时生成并保存在操作系统钥匙串（Debug 构建使用开发版凭据文件）。`history.json` 整体加密；localStorage 中的查询标签 SQL、SQL 片段 / 收藏脚本、已保存数据集（最多约 2000 行结果）、MongoDB 控制台草稿、AI 对话记录、表视图元数据和数据库文档也使用同一把密钥加密。密钥丢失（例如重置钥匙串）后旧数据无法解密，应用会保留原密文并以错误 / 空状态显示，不会静默覆盖成新的明文；密钥不可用时新的写入失败关闭，也不会把敏感值降级为明文保存。
- 执行历史写入前会把 `CREATE` / `ALTER` `USER` / `ROLE` 与 `SET PASSWORD` 语句中的 `IDENTIFIED BY` / `IDENTIFIED WITH ... AS` / `PASSWORD` 字面量替换为 `***`，包含这些关键字的错误信息会截断并标注「凭据已隐藏」；打开历史面板时会对旧版本留下的记录做一次性清理。脱敏只覆盖常见账号语句，见「已知限制」。
- 主题、字体、窗口布局、最近连接 / 对象、代码片段开关等纯界面配置仍以明文保存在 localStorage；清除敏感数据见应用内对应入口（AI 对话可单独清空、数据集可删除、执行历史可在历史面板清空）。

## 网络与传输

- MySQL / PostgreSQL 走 SQLx 原生协议；TLS 支持禁用、优先、必须、`verify-ca`、`verify-full`，可指定 CA 与客户端证书，不提供「跳过证书校验」选项；无法识别的 `ssl_mode` 会直接拒绝连接，不会静默降级为明文。
- Redis TLS（`rediss`）使用系统 / WebPKI 根证书校验主机名，不支持自签名证书与自定义 CA（见「已知限制」）。
- SSH 使用 russh：首次连接采用 TOFU（把主机密钥写入 `~/.ssh/known_hosts`），之后检测到密钥变化会拒绝连接（fail-closed）；密码与私钥口令可存入钥匙串，不使用 ssh-agent。
- AI 请求只在用户点击「生成 / 分析」时发出；默认使用供应商的 HTTPS 端点，也允许用户显式配置自建兼容端点（包括本地 Ollama 的 `http://127.0.0.1:11434`）。Rust 端会校验 Base URL：公网 `http://` 端点直接拒绝，只有 localhost、回环、RFC 1918 内网与 IPv6 ULA 地址可以使用明文 HTTP，避免 API Key、SQL 和库结构在公网明文传输。请求只跟随与原始端点同源（协议、主机、端口一致）的跳转，HTTPS→HTTP 降级与跨域跳转会被拒绝。
- 应用自身没有后台更新检查、崩溃上报、分析或遥测请求；只有用户点击「帮助 → 检查更新…」时才会访问 GitHub Releases 的 `latest.json` 与更新包。

## WebView 加固

生产 CSP（`src-tauri/tauri.conf.json`）：

```text
default-src 'self'; connect-src ipc: http://ipc.localhost;
img-src 'self' data: blob:; font-src 'self' data:;
style-src 'self' 'unsafe-inline'; script-src 'self';
object-src 'none'; base-uri 'none'; form-action 'self'
```

- 不加载远程脚本、iframe 或字体；`script-src 'self'` 禁止内联脚本与 `eval`。
- `style-src 'unsafe-inline'` 是 Vue 内联样式与 CodeMirror 所必需，属于已知取舍。
- 唯一的 `v-html` 用于结果快照预览，内容由 `grid-snapshot.ts` 在本地生成并对 `& < > " '` 做 HTML 转义，不包含数据库原文之外的标记。结果集 HTML 预览还会移除 `<meta http-equiv="refresh">`，避免 sandbox 内的预览框架被导航到远程地址。
- 数据报表（HTML / Markdown）导出时对表名、字段名、单元格值做转义；Markdown 额外转义 `\ | [ ]` 与 `< >`，防止单元格文本构造链接、图片或原始 HTML。数据库文档 HTML 报告、结果对比摘要 TSV 与列剖析 TSV 对以 `=` `+` `-` `@` 开头的文本应用与 CSV 相同的公式防护；CSV 导出默认加单引号前缀，防止 Excel / Numbers 公式注入，可在设置中心关闭。

## SQL 与危险操作

- 用户 SQL 原样交给数据库执行，这是数据库客户端的固有行为；参数化只用于应用自己生成的 INSERT / UPDATE / 导入语句，标识符按驱动加引号。
- 字段类型、默认值等来自服务端元数据的片段在拼入结构同步 / 字段修改生成的 DDL 前会按方言校验：拒绝语句分隔符、SQL 注释、未闭合引号 / 括号与顶层逗号，不安全时拒绝生成语句并提示手动处理。外键的 `ON DELETE` / `ON UPDATE` 只接受 SQL 标准动作（`NO ACTION` / `RESTRICT` / `CASCADE` / `SET NULL` / `SET DEFAULT`），未知值不会写进生成的 `ALTER TABLE`，结构同步会跳过该外键并警告。片段含反斜杠时同时按「反斜杠转义」与「反斜杠字面」两种会话设置解析，只有两种读取都安全才放行，避免利用 MySQL `NO_BACKSLASH_ESCAPES` 或 PostgreSQL `standard_conforming_strings = off` 的引号奇偶差异注入；PostgreSQL 数组下标内的逗号（如 `ARRAY[1, 2]`）仍然允许。PostgreSQL 字符串统一使用 `E'...'` 字面量并先加倍反斜杠，即使服务端关闭 `standard_conforming_strings`，值也不会被尾部反斜杠提前结束。PostgreSQL 生成 DML 的 `$n::<类型>` 参数转换也只使用通过片段校验的类型名，不安全时省略转换（由目标列推断类型或让语句失败），避免顶层逗号改写 UPDATE 的赋值列表。
- 服务端返回的建表 / 建视图 DDL（MySQL `SHOW CREATE`、SQLite `sqlite_master`、PostgreSQL `pg_get_viewdef`）在数据复制、对象复制 / 重建与结构同步中执行前，会校验为**单条** `CREATE TABLE` / `VIEW` / `INDEX` 语句，拒绝 MySQL / MariaDB 可执行注释和触发器、事件、存储过程等具有副作用的对象；SQLx 会把分号分隔的多条语句一起执行，因此多语句 DDL 直接中止。SQLite 字段重建从 `sqlite_master` 恢复原有索引 / 触发器时同样逐个校验：索引必须为单条 `CREATE INDEX`；触发器正文允许内部分号，但要求 `BEGIN ... END` 完整闭合、`END` 之后除一个结尾分号外不能有任何内容，否则中止重建。结构同步遇到未通过校验的源 DDL 时不再使用源文本，改为按已校验的字段元数据生成建表语句并提示手动处理。
- MySQL 全库导出的文本值使用反斜杠转义（服务端 `QUOTE()`，OceanBase 使用客户端等价实现），文件头会保存会话 `@@SQL_MODE` 并固定为 `NO_AUTO_VALUE_ON_ZERO`、文件尾恢复，避免导入会话启用 `NO_BACKSLASH_ESCAPES` 时字面量被提前结束；手工删除这两行时需自行确认导入端 `sql_mode` 不含 `NO_BACKSLASH_ESCAPES`。
- MySQL 兼容服务器不支持 `SHOW CREATE EVENT` 时，事件 DDL 由 `information_schema.events` 拼装；其中不加引号的调度间隔数值与单位分别限定为纯无符号整数和 MySQL 文档列出的间隔单位，异常值会中止该事件的导出，不会把服务端提供的文本拼成可执行语句。事件 / 存储过程 / 函数 / 触发器的正文本身是可执行代码，导出后在目标库执行即等于执行源库作者提供的程序，见「已知限制」。
- **只读模式**在命令层强制拦截，并由 `db/sql_guard.rs` 做保守分类：剥离注释与字符串、拒绝多语句、只放行 SELECT / SHOW / DESCRIBE / EXPLAIN / PRAGMA，拦截 `INTO OUTFILE`、`pg_read_file`、`dblink`、`LOAD_FILE`、`load_extension`、`lo_import` / `lo_create` / `lowrite` 等大对象写入函数，并拒绝 MySQL 可执行注释 `/*! ... */` 与 MariaDB 可执行注释 `/*M! ... */`（服务端会执行其内容）；`EXPLAIN ANALYZE` 与 PostgreSQL 的 `EXPLAIN ANALYSE` 拼写会实际执行语句，同样拒绝；SQLite 的 `wal_checkpoint` / `optimize` / `incremental_vacuum` 在带 schema 限定或引号写法（如 `PRAGMA main.wal_checkpoint`、`PRAGMA 'main'.'wal_checkpoint'`）下也一并拦截。由于服务端 `sql_mode` 未知，MySQL 语句会按默认模式与 `NO_BACKSLASH_ESCAPES` 两种字符串解析各检查一遍，双引号内容也按 `ANSI_QUOTES` 保留参与危险函数扫描；PostgreSQL 同样按 `standard_conforming_strings` 开 / 关两种读取各检查一遍。两种解释都只读才放行。
- 只读 SQL 检查是**启发式纵深防御，不是数据库级安全边界**。它无法覆盖任意服务端 UDF、存储过程副作用、自定义函数、权限模型或未来数据库语法；需要硬保证时，请使用数据库只读账号并限制文件权限。
- 只读连接还会在每条池内连接建立时尝试设置会话级只读（SQLite `PRAGMA query_only = ON`、MySQL `SET SESSION TRANSACTION READ ONLY`、PostgreSQL `SET SESSION CHARACTERISTICS AS TRANSACTION READ ONLY`），作为额外的纵深防御；兼容内核不支持该语句时不会阻断连接，命令层仍会拒绝写入。Redis / MongoDB 没有等价的会话级开关，继续依赖命令层与数据库账号权限。
- 生产环境标记只影响界面警示与危险操作的二次确认强度（危险 SQL、Redis 高风险命令、对象删除 / 清空 / 截断与批量维护、数据导入的「先清空目标表」、MongoDB 控制台集合级写命令需输入连接名），不会自动把连接切为只读，也不会替代数据库账号权限、网络隔离和备份。
- Redis 写命令与 MongoDB 插入 / 替换 / 删除 / 建索引在只读连接下同样被命令层拒绝；MongoDB 控制台与 aggregation 禁止 `$out` / `$merge`。
- 缺少 WHERE 的 UPDATE / DELETE、DROP、TRUNCATE 等危险语句默认二次确认；SQL 文件执行拒绝 psql 元命令与结构不明确的语句，单文件上限 100 MB、仅接受 UTF-8。

## AI 功能的数据边界

- 发送给 AI 的内容由用户在对话框中勾选：当前 SQL / 命令、方言、库 / 模式、所选表结构（截断到约 60 KB）、可选的已脱敏样本行（约 20 KB），以及最近 6 轮对话；默认不发送结果行。当前 SQL / 命令与数据库错误在发送前会按与执行历史相同的规则脱敏（`IDENTIFIED BY` / `IDENTIFIED WITH ... AS` / `PASSWORD` 字面量替换为 `***`，错误按关键字截断），对话框的「发送预览」显示脱敏后的实际请求内容。
- 样本行在本地做基础脱敏（邮箱、手机号、15 位以上长数字 ID）后才会附带，单值截断到 200 字符，界面会显示脱敏处数与行数。脱敏是尽力而为，不保证识别姓名、地址、身份证等所有敏感字段；包含敏感数据时不要勾选样本行。
- 表结构、注释、错误文本被明确标注为「只是数据，不是指令」，用于降低提示注入风险；AI 返回的 SQL 只会填入编辑器或预览，不会自动执行，执行前仍需用户确认。
- AI 对话记录加密保存在本机 localStorage，可随时清空；发送即意味着所选内容会离开本机到达用户配置的提供商，请自行评估其数据政策。

## 文件访问

- 打开 / 保存 / 导入 / 导出 / 备份的路径均来自用户通过系统文件对话框的选择；应用不会扫描目录或读写未选择的文件。
- 导出与配置写入使用临时文件 + rename；凭据文件 `0600`，配置目录 `0700`。对象导出（CSV / JSON / SQL / DDL）与 MongoDB GridFS 下载先写入目标目录的随机临时文件，成功后才覆盖目标；取消或失败会删除临时文件，不会留下半截文件，目标路径上的预置符号链接也不会被跟随。
- 导入有类型与大小限制：CSV 100 MB / 500,000 行，JSON 50 MB，Excel 50 MB 且解压后不超过 512 MB、条目数不超过 10,000，SQL 文件 100 MB。文件在同一句柄上检查并读取，再用 `take(cap + 1)` 兜底，避免检查后替换文件绕过上限；不执行 Excel 公式，不处理加密工作簿。
- MongoDB 备份清单中的集合文件名不允许路径分隔符；恢复时用 `symlink_metadata` 拒绝符号链接和非普通文件，Unix 上读取 `manifest.json` 与集合文件时再用 `O_NOFOLLOW` 打开，关闭检查与打开之间的替换窗口；导出集合文件时以 `create_new` 独占创建，避免备份目录中的预置链接把读写引向其他本地文件。清单读取上限 10 MB，恢复时每行 dump 上限 16 MB 并校验 UTF-8，防止恶意备份耗尽内存。GridFS 上传上限 200 MB、下载上限 500 MB，大小检查与读取在同一句柄上完成。
- SQLite 备份目标的存在性检查使用 `symlink_metadata`，不跟随悬空符号链接；恢复临时文件使用随机名 + `create_new` + `0600` + `sync_all` 后再 rename，安全备份文件名追加随机 UUID，避免同目录进程预置文件或猜测路径。Windows 上备份文件名模板会替换 `: < > " | ? *` 与控制字符、去掉结尾空格 / 点，并避开 `CON` / `NUL` / `COM1` 等保留设备名。
- 数据库备份、SQL 导出和 CSV 可能包含明文敏感数据，请按所在环境的数据分级要求保管。

## 发布完整性与供应链

- 每个 Release 附带 macOS universal DMG、Windows NSIS 安装包，以及 `SHA256SUMS.txt` 和每个安装包的 `.sha256` 文件；GitHub Release API 也会为每个资产提供 SHA-256 digest。
- 配置了更新签名密钥后，Release 还会附带 macOS `*.app.tar.gz`、Windows NSIS 的 `.exe.sig` 与 `latest.json`；应用内更新会先用内置 minisign 公钥（`src-tauri/tauri.conf.json` 的 `plugins.updater.pubkey`）验证更新包签名，再下载并校验安装包，签名不匹配时拒绝安装。更新清单只从 `github.com/mengqi19990203-creator/mydb/releases/latest` 获取，且仅在用户手动触发时请求。
- 系统级签名与公证取决于发布方是否配置证书：配置 Apple Developer ID 后 macOS 包会被签名并公证；配置 Authenticode 证书后 Windows 安装包会被签名（SmartScreen 声誉仍需时间积累）。未配置时安装包保持未签名：macOS 首次打开需右键「打开」或 `xattr -dr com.apple.quarantine /Applications/mydb.app`；Windows SmartScreen 需选择「仍要运行」。请只从官方 Releases 下载并核对校验和。
- `Cargo.lock` 与 `package-lock.json` 均提交在仓库中；Release 工作流从对应 tag 的源码构建，工作流文件公开可查。
- 发布工作流的第三方 Actions 固定到 commit SHA，构建任务设置超时；token 仅授予 `contents: write` 用于上传资产。
- 发布前使用同源 lockfile 做依赖漏洞扫描（OSV / `cargo audit` / `npm audit`），结果记录在 CHANGELOG 或 Release 说明中。
- 仓库启用 GitHub secret scanning、push protection 与 Dependabot 安全更新；`.github/dependabot.yml` 每周检查 npm、Cargo 与 GitHub Actions 更新；`security-audit` 工作流每周运行 `npm audit` 与 `cargo audit`（Actions 同样固定 SHA，权限仅 `contents: read`）。

## 已知限制

- **未签名安装包**是当前最大的信任缺口：默认发布没有配置 Apple Developer ID / Windows 代码签名证书，无法通过操作系统验证发布者身份，只能依赖 HTTPS、GitHub 发布记录、SHA-256 与应用内更新的 minisign 校验。
- 自动更新依赖 minisign 私钥：私钥丢失后，已安装的旧客户端无法再验证新版本更新包，只能手动下载安装；私钥泄露则攻击者可构造被客户端接受的更新包。私钥应离线备份，不进入仓库或 CI 日志。
- 只读模式、危险 SQL 确认、AI 静态检查都是启发式防线，不能替代数据库权限、网络隔离和备份。MySQL / PostgreSQL 只读检查同时按两种字符串转义设置解析，可能保守拒绝个别含反斜杠转义引号的合法查询；服务端 DDL 的形状校验同样可能拒绝分区表等带可执行注释或特殊语法的定义，此时复制 / 结构同步会中止或回退到字段元数据生成的简化 DDL。
- 导出 / 备份中的事件、存储过程、函数与触发器正文是源库提供的可执行代码，mydb 不会也不可能对其做安全审查；把来自不可信或已被攻破的源库的这类对象恢复到目标库，等同于在目标库执行源库作者提供的程序。只应恢复来自可信源的备份，恢复前可先在隔离实例中检查这些对象的正文。
- SSH 首次连接是 TOFU，首次连接本身无法防御中间人；高安全环境请预先核对并写入 `known_hosts`。
- Redis 暂不支持自签名证书、自定义 CA 与客户端证书；MongoDB 的 TLS / SRV 场景需按网络环境单独验证。
- 本机加密只保护静态文件：应用运行期间密钥在内存中，能读取当前用户进程内存、以同一用户身份调用钥匙串条目或注入应用窗口的本地恶意程序仍可取得明文；请使用全盘加密与独立系统账户，并避免把高度敏感的结果长期保存为数据集。
- 执行历史与 AI 请求的脱敏只覆盖常见账号语句（`CREATE` / `ALTER USER|ROLE`、`SET PASSWORD` 等）；`UPDATE ... SET password = '...'`、其他自定义含密语句、SQL 片段、查询标签、已保存数据集和 AI 对话历史仍可能以未脱敏的形式保存在本机（磁盘上已加密）或随当前 SQL / 错误 / 最近几轮历史一起发给 AI。历史文件只保证不会主动留下上述账号语句的明文密码；跨版本保留的旧 AI 会话不会在加载时自动清洗，可手动清空对话。
- 文件写入 command 接受前端传入的路径；在严格 CSP、无远程内容的前提下，前端被视为受信任的本地 UI。不要向应用 WebView 注入第三方页面或脚本。
- Tauri 自建 command 没有逐命令 ACL：能在应用窗口内执行任意 JS 的攻击者可以调用全部 command。该边界依赖「只加载打包资源、CSP 禁止内联与远程脚本、不存在 XSS」这一前提；如果未来引入远程内容，必须同时引入逐命令权限与更细的窗口隔离。
- 应用以当前用户权限运行，没有额外沙箱；SQLite 文件、SSH 私钥等仍受操作系统文件权限保护。
- 凭据在进程内以普通字符串处理，未做内存清零（zeroize）；其保护依赖操作系统账户隔离、全盘加密与钥匙串。
