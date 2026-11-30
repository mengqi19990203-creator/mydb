# mydb × DBX 功能全景、差距矩阵与对齐路线图

> 文档编号：PM-REQUIREMENTS-2026-11-30-dbx-parity
> 日期：2026-11-30
> 角色：mydb AI 产品经理（第二次启动）
> 调研对象：DBX 源码 `a9c4973`（2026-11-30 09:51，Apache-2.0）；mydb `de8ffb3`（v0.13.0 + 2026-11-30 `[Unreleased]` 工作区）
> 任务约束：本文件只做调研、差距分析与路线图；不修改任何源代码、`CHANGELOG.md`、`docs/BACKLOG.md`、版本号、构建产物或连接配置；不提交 git、不打包；不修改 `/tmp/dbx-reference`。
> 竞品边界更新：用户本次明确要求「完全 copy DBX 的功能，甚至代码也可以 copy」。这**优先于** `docs/PM-REQUIREMENTS-2026-11-30-batch8.md` 中「只参考公开文档、不复制源码」的旧边界。本文件据此把「代码复用」作为可选手段，并单列许可证与 NOTICE 义务；但 mydb 现有 `README.md` 的「本项目为独立实现，不包含 DBX 源码」表述与此冲突，真正复制代码前必须先改 README 与发布说明（本任务不改）。

---

## 0. 执行摘要

### 0.1 一句话结论

DBX 是一个约 **4,293 个前端文件、595 个 Vue 组件、954 个 Rust 文件、27 个 crate + src-tauri、856 个 Tauri 命令、54 个 Agent、110 个连接档案、88 个连接类型描述、14 种界面语言** 的「数据库 + 中间件 + AI + MCP + CLI + Web/Docker + 插件平台」一体化工具；mydb 是一个约 **85 个 Vue 组件、44 个 Rust 文件、157 个 Tauri 命令** 的轻量客户端，已覆盖 SQLite / MySQL / PostgreSQL / MongoDB / Redis 的核心工作流，但在驱动广度、平台形态、专用工作区、企业级运维与深度数据工具上仍有数量级差距。

本文件把 DBX 用户可见能力拆成 **183 条**，逐条与 mydb 实际代码对照：

| 状态 | 条目数 | 含义 |
|---|---:|---|
| 已具备 | 29 | 用户可见行为基本对齐；允许文案、布局、细节不同 |
| 部分具备 | 88 | 有同类入口或部分能力，但缺少 DBX 的关键行为、范围、格式或安全边界 |
| 缺失 | 65 | 没有对应入口或能力 |
| 明确不做 | 1 | 与 mydb 现有产品决策冲突（B-13 工具栏自定义） |
| **合计** | **183** | 缺口合计 **153**（部分 + 缺失） |

### 0.2 推荐结论

1. **不要直接 fork DBX 替换品牌作为 mydb 的下一版**。Fork 能把功能覆盖率瞬间拉到接近 100%，但会把产品身份、用户数据、UI 技术栈、发布链路和长期维护全部换掉；DBX 还包含专有 JDBC 驱动 JAR、插件/Agent/JRE/Web/MCP 等巨大运行面，维护成本远高于 mydb。若目标是「做一个 DBX 等价产品」，应作为**独立产品立项**，而不是 mydb 的迭代。
2. **推荐路线 A（在 mydb 上增量移植）+ C1（只定向复用 DBX 的纯算法/小模块）**。mydb 的壳、连接存储、AI、表视图、数据生成器、数据库文档等已有差异化能力应保留；DBX 只作为行为规格与少量纯函数来源。
3. **近期只做 5 项 P0**：高级复制、单元格详情增强、SQL 格式化器对齐、全局搜索工作台 v1、表数据导入增强。它们都是日常高频、可控、不会引入新驱动或平台依赖的项。
4. **巨型工程单独立项**：100+ 驱动 / Agent+JDBC、MCP Server、CLI、Web/Docker、插件平台、14 语言 i18n、PL/SQL 调试器、MQ/中间件套件、专用数据库工作区、AI Agent、云同步。不要塞进 P0/P1/P2。
5. **许可证可行但必须做功课**：DBX 根目录、crates、apps、packages、plugins 源码基本都是 Apache-2.0，复制/修改/商用可行；但必须保留 `LICENSE` 与 `NOTICE`、标注修改、保留第三方 MIT/Apache 声明，并且**绝不能复制** `agents/drivers/*/libs/*.jar` 中的 GBase / OSCAR / CacheDB / UXDB / Transwarp / SunDB 等专有驱动 JAR，也不能复制 DBX 商标、Logo、截图、赞助商素材。

### 0.3 如果只能做前 5 项

推荐顺序：

1. **P0-1 结果网格与表数据高级复制（Copy Extractor）**——风险最低、每天都用。
2. **P0-2 单元格详情增强（JSON 树 / Hex / 编码 / 图片 / HTML / 大值）**——数据排障频率高。
3. **P0-3 SQL 格式化器对齐（配置、预览、导入导出、方言）**——纯前端，直接改善每条 SQL。
4. **P0-4 全局搜索工作台 v1（跨连接对象 / 字段 / 注释 / SQL 文件 / 命令）**——减少翻树，价值最大但工作量也最大。
5. **P0-5 表数据导入向导增强（多文件、编码、行范围、模板、建表）**——业务数据入口，Excel/CSV 高频。

如果当前最痛的是「批量导数据」，把 P0-5 提到 P0-3 前面；如果最痛的是「找对象」，把 P0-4 提到 P0-2 前面。五项之间没有代码依赖。

---

## 1. 调研方法与基线

### 1.1 调研方法

- **DBX 侧**：只读克隆在 `/tmp/dbx-reference`，版本 `a9c4973`。读取根 `README.md` / `README.zh-CN.md`、`NOTICE`、`LICENSE`、`Cargo.toml`、`package.json`、`docs/`、`apps/desktop/src/components`、`apps/desktop/src/lib`、`apps/desktop/src/i18n/locales`、`src-tauri/src/commands`、`crates/`、`agents/`、`plugins/`、`packages/`、`deploy/`。没有运行 DBX 的构建、安装或部署脚本。
- **mydb 侧**：读取 `CLAUDE.md`、`README.md`、`CHANGELOG.md` 的 `[Unreleased]`、`docs/BACKLOG.md`、`docs/PM-REQUIREMENTS-2026-11-30-batch8.md`、`package.json`、`src-tauri/Cargo.toml`、`src/`、`src-tauri/src/`，并以实际命令注册表、组件与 lib 文件为准，不只看宣传。
- **计数口径**：功能条目按「用户可见能力」拆分；同一底层能力如果在前端有独立入口、独立配置或独立安全边界，单独计数；纯内部性能优化不计数。`已具备` 不要求像素级一致，但要求用户能完成同一任务。

### 1.2 复杂度与工作量口径

| 标记 | 含义 | 粗略会话数 |
|---|---|---:|
| S | 小改动，单组件或单函数 | ≤ 0.5 |
| M | 一个完整交互或一个命令 + UI | 0.5–1.5 |
| L | 跨前后端、多个组件、需要元数据/驱动配合 | 2–4 |
| XL | 新架构、新运行时、新驱动或平台能力 | 5+，应单独立项 |

「1 个开发会话」沿用 batch8 定义：一次连续实现（编码 + `npm run check` + 涉及 Rust 时 `cargo test --manifest-path src-tauri/Cargo.toml` + 文档列出的可自动化验收）；真实 MySQL / PostgreSQL / SQLite / Redis / MongoDB / SSH 手工回归可另排。

### 1.3 事实基线（用于防止重复提案）

mydb 已具备且本文件不重复提案的能力：

- 连接：SQLite / MySQL / MariaDB / PostgreSQL / MongoDB / Redis；SSL 五档、CA / 客户端证书；MySQL / PostgreSQL / MongoDB / Redis SSH 隧道；钥匙串；连接分组 / 颜色 / 只读；连接导入导出（mydb / DBeaver / Navicat）；健康检查与单次自动重连。
- 对象树：MySQL 库 → 表 / 视图 / 例程 / 触发器 / 事件 / 序列；PostgreSQL 库 → 模式 → 表 / 视图 / 物化视图 / 例程 / 触发器 / 序列；SQLite 表 / 视图 / 索引 / 触发器；对象搜索、方向键、置顶、批量操作、对象创建 / 定义编辑。
- 查询：CodeMirror、方言补全、选区 / 当前语句 / 整标签执行、多语句多结果、脚本模式（出错继续 / 事务包裹）、查询取消 / 超时、手动事务、SQL 文件打开 / 保存 / 执行、SQL 参数、SQL 片段、格式化 / 压缩、静态检查、对象导航、EXPLAIN、双查询分屏、独立查询窗口。
- 结果：列宽 / 排序 / 隐藏 / 冻结 / 列序 / 转置、查找、本地筛选、矩形选区统计、行详情、固定结果与对比、列剖析、列格式器、空列隐藏、结果导出 CSV / JSON / Markdown / SQL INSERT / XLSX、结果图表（原生 SVG）。
- 表数据：分页、排序、WHERE / 筛选构建器、内联编辑、新增 / 删除 / 克隆、待提交缓冲区、撤销 / 重做、批量设置、粘贴新增、外键关联、值查看器、虚拟滚动、视图配置、导入 CSV / JSON / XLSX、导出当前页 / 选中 / 全部匹配、数据生成器。
- 表结构：字段 / 索引 / 外键 / DDL；ALTER 增删改；新建表设计器（复合主键 / 自增 / 默认值 / 注释 / 索引 / 外键）。
- 同步与运维：ER 图、结构同步、行级数据同步、多表数据传输（含跨驱动同名字段）、数据库 / 模式 SQL 导出、备份计划、服务器概览 / 进程 / 只读用户角色 / GRANT / REVOKE。
- Redis：SCAN、类型查看与编辑、TTL、重命名、删除、命令控制台、逻辑库、Cluster 检测、SSH / TLS。
- MongoDB：URI / SRV、库 / 集合 / 视图、文档筛选 / 投影 / 排序 / 分页、CRUD、聚合、GridFS、索引、用户角色、JSON / CSV 导入导出、mongosh 风格控制台。
- AI：Claude / OpenAI / DeepSeek / Ollama / 自定义兼容端点；流式 / 停止 / 模型列表 / 温度 / maxTokens / 超时；SQL 生成 / 解释 / 优化 / 修复；结果解读、结果筛选、错误诊断、执行计划分析、建表生成；会话本地保存、发送预览、样本行脱敏；不自动执行。
- 壳与工作台：统一标签栏、拖动 / 固定 / 溢出 / 重开、布局拖拽 / 折叠、命令面板、主页工作台、主题浅 / 深 / 系统、设置中心、快捷键速查、菜单栏、状态栏、独立窗口、查询分屏。

已知边界（`README.md`「已知限制」）：MySQL 例程定义查看未做；Redis 自签 CA / 客户端证书未做；MongoDB 事务 / 分片写命令未做；查询结果只读；表数据无 WHERE 批量更新；无 MCP / CLI / Web / Docker / 插件；无 i18n；无应用内更新。

---

## 2. 整体策略：增量移植 vs fork DBX vs 混合

### 2.1 三条路线

- **路线 A：在 mydb 现有代码上增量移植 DBX 功能/组件。** 保留 mydb 的 Tauri 壳、`App.vue` 状态模型、自定义 CSS、连接存储、AI、表视图、数据生成器、文档导出、备份计划等；按本文件批次逐项实现。DBX 只作为行为规格，必要时复制少量纯函数。
- **路线 B：直接 fork DBX（Apache-2.0），替换品牌与产品标识，保留 / 逐步合并 mydb 已有能力。** 以 DBX 为主干，改包名、图标、产品名、默认数据目录、更新源、官网链接、安装包标识；再把 mydb 的差异化能力移植进去。
- **路线 C：混合。** 复用 DBX 的部分 crates / 数据网格 / 编辑器组件 / 纯算法，其余保留 mydb。可再分：
  - **C1 纯算法/小模块定向复用**：复制 `dataGridCopyExtractor.ts`、`binaryHexViewer.ts`、`quickSearch.ts`、`sqlFormatterConfig.ts`、`sql_editability.rs` 等低耦合代码，改造成 mydb 类型。
  - **C2 组件级复用**：直接引入 DBX 的 Vue 组件（shadcn-vue + Tailwind + reka-ui + vue-i18n + Pinia）。
  - **C3 crate 级复用**：引入 `dbx-sql-core`、`dbx-formats`、`dbx-sql-dialect` 等 Rust crate。

### 2.2 对比表

| 维度 | A 增量移植 | B fork DBX | C 混合 |
|---|---|---|---|
| 首版可用周期 | P0 约 6–8 会话；P1 约 12–16；P2 约 14–18 | 30–50 会话才到「可发布、可回归、品牌干净」；不含 mydb 差异化合并 | C1 5–10 会话；C2 15–30；C3 10–20 |
| 功能覆盖率上限 | 逐项提升；不含巨型工程约 40–60 会话；含巨型 120–200+ | 首日接近 100%（DBX 已有）；但需剔除/替换不适用项 | 取决于复用比例；通常 30%–60% |
| 现有 mydb 用户数据 | 完全保留（`connections.json` / `groups.json` / `history.json` / 表视图 / AI Key / 备份计划） | 需迁移到 DBX 存储格式；连接、历史、密钥、片段、表视图、AI 配置都要写迁移器 | 保留；若引入 DBX 存储需双写/迁移 |
| 现有 mydb 功能 | 全部保留 | 需要逐项合并；不合并就丢失（AI 流式/结果解读、表视图、数据集/HTML 报表、数据生成器、查询构建器、数据库文档、备份计划、主页、跨驱动传输等） | 保留；复用模块需要适配 |
| 架构/UI 一致性 | 高；继续用 mydb 自定义 CSS 与 App 状态 | 高（DBX 自身一致），但与 mydb 历史风格断裂 | 中；两套 UI 体系容易割裂 |
| 技术栈成本 | 低；现有依赖即可 | 高；shadcn-vue/Tailwind/reka-ui/vue-i18n/Pinia/27 crates/Agent/JRE/Web/MCP/插件全部接手 | 中高；C2 等于引入 DBX 前端栈，C3 要处理 crate 耦合 |
| 许可/NOTICE | 低；复制少量代码时加 NOTICE 即可 | 中；必须保留 LICENSE/NOTICE、标注修改、剔除专有 JAR、处理商标 | 中；按复制范围处理 |
| 维护/上游 | 自己控制节奏；可选择性吸收 DBX 行为 | 长期跟进 DBX 上游；否则很快分叉；DBX 迭代很快（本调研当天仍有提交） | 中；复制模块会随上游漂移 |
| 发布/签名/更新 | 现有 GitHub Release 流程不变 | 需重建包名、签名、更新源、Docker/Web/CLI 发布链 | 现有流程 + 新依赖 |
| 主要风险 | 进度慢、UI 细节多、功能永远追不完 | 产品身份消失、用户数据迁移、专有驱动合规、维护面爆炸、回归成本极高 | 两套体系并存、依赖膨胀、复制代码与上游漂移 |
| 适用场景 | 继续做「轻量、日常、AI 友好」的 mydb | 目标是「DBX 等价产品」，愿意换产品身份与团队投入 | 想加速但不愿换壳 |

### 2.3 路线 B 的具体代价（必须说清）

1. **代码规模**：DBX 前端 4,293 个文件、595 个 Vue 组件、2,072 个 spec 测试；Rust 954 个文件、856 个命令引用。mydb 只有 85 个 Vue、44 个 Rust 文件。Fork 后不是「改个名字」，而是接手一个数量级更大的代码库。
2. **运行面**：DBX 默认包含/可安装 54 个 Agent、JRE 管理、JDBC 插件、MCP Server、Web 后端、CLI、插件运行时、云同步、自动更新、Docker 部署。每一项都要构建、签名、测试、发版、写文档。
3. **专有驱动**：`agents/drivers/*/libs/*.jar` 含 GBase、OSCAR、CacheDB、UXDB、Transwarp、SunDB 等厂商 JAR，不能按 Apache-2.0 分发；fork 时必须删除或改为用户自行安装，否则有许可风险。
4. **用户数据**：DBX 有自己的连接、历史、片段、MCP 策略、插件存储、云同步格式；mydb 的 `connections.json` / `groups.json` / `history.json` / 表视图 / AI Key 需要迁移器。迁移失败会直接丢用户配置。
5. **品牌与商标**：Apache-2.0 第 6 条明确不授予商标权。DBX 名称、Logo、图标、截图、赞助商素材不能直接复用；必须完整替换并避免暗示官方关联。
6. **产品身份**：fork 后 mydb 不再是 mydb；现有 README、Release、更新源、用户预期都要重写。若只是「想快速拥有 DBX 功能」，这等于换产品，不是升级。

### 2.4 推荐

**推荐路线 A + C1，拒绝 B，限制 C2/C3。**

- **A 为主**：mydb 的壳、数据模型、AI、表视图、文档、备份、跨驱动传输是已有资产；增量移植能保证每一批都可发布、可回滚、可写 CHANGELOG。
- **C1 为辅**：只复制低耦合、可测试的纯函数/小模块（复制格式、Hex、编码、搜索排序、格式化配置、SQL 可编辑性），改写成 mydb 类型；复制处加 NOTICE 与文件头说明。
- **C2 不作为默认手段**：DBX 组件依赖 shadcn-vue + Tailwind + reka-ui + vue-i18n + Pinia；直接复制会把 mydb 拖入两套 UI 体系。只有「组件复杂度极高且交互必须 1:1」时才评估，例如数据网格，但也要先做 spike。
- **C3 谨慎**：`dbx-sql-core` / `dbx-formats` 等 crate 若依赖 `dbx-types` / `dbx-core`，抽取成本可能高于重写；先做依赖图 spike，再决定。
- **B 只在独立立项时考虑**：如果用户真正想要的是「DBX 换皮产品」，应新建仓库/产品线，明确预算、品牌、迁移与维护负责人；不要以 mydb 迭代名义推进。

### 2.5 许可与用户数据影响（按路线）

| 路线 | 许可动作 | 用户数据影响 | 建议 |
|---|---|---|---|
| A | 复制少量代码时在 `NOTICE` / `THIRD_PARTY_NOTICES` 加 DBX 归属；修改文件加说明 | 无 | 默认路线 |
| B | 保留 DBX `LICENSE` + `NOTICE`；标注修改；剔除专有 JAR；替换商标/素材；发布物附 NOTICE | 必须写迁移器；建议先做只读迁移与回滚 | 仅独立产品立项 |
| C1 | 同 A | 无 | 推荐 |
| C2 | 同 A + 保留组件内版权头；引入的 npm 依赖各自许可 | 无 | 需 spike |
| C3 | 同 A + crate 内第三方许可 | 无 | 需依赖图评估 |

---

## 3. DBX 功能全景（183 条）

> 阅读说明：`复杂度` 是「在 mydb 现有架构中实现同等用户价值」的粗略估计，不是 DBX 原始实现成本。`依赖` 指主要前置能力。代码位置只列代表性入口，不追求穷举。

### 3.1 A. 连接与驱动（16 条）

| ID | 能力 | 入口 / 核心行为 | DBX 代码位置 | 复杂度 | 依赖 |
|---|---|---|---|---|---|
| A01 | 连接类型目录（110 档案 / 88 连接类型 YAML） | 新建连接按分类选择 100+ 数据库/数据服务：MySQL、PG、SQLite、Redis、Mongo、DuckDB、ClickHouse、SQL Server、Oracle、ES、向量库、国产库、MQ、KV 等 | `plugins/connection-types/profiles/catalog.yaml`、`plugins/connection-types/*.yaml` | XL | 驱动、图标、方言 |
| A02 | 原生 Rust 驱动矩阵 | MySQL/PG/SQLite/Redis/Mongo/ES/SQL Server 等直接 Rust 连接 | `crates/dbx-driver-*`、`crates/dbx-drivers/src/db` | XL | sqlx / tiberius / redis / mongodb |
| A03 | Agent 驱动 + JRE 管理 | 54 个 Agent，JDBC 或 Go 原生；自动下载/管理 JRE 21；stdin/stdout JSON-RPC | `agents/`、`crates/dbx-driver-agent`、`commands/agents.rs` | XL | Java、驱动分发 |
| A04 | JDBC 插件 / 驱动商店 | 可选 JDBC sidecar；Maven / 本地 JAR 导入；驱动更新、离线包、运行时监控 | `plugins/jdbc/`、`components/config/DriverStoreDialog.vue`、`commands/plugins.rs` | XL | JRE、网络、签名 |
| A05 | 连接编辑器与参数 | host/port/user/password/db/URL/参数/颜色/备注/水印/只读/兼容模式；测试连接 | `components/connection/ConnectionDialog.vue`、`ConnectionParametersDialog.vue`、`ConnectionWatermarkSettings.vue` | M | 驱动表单 |
| A06 | SSH 隧道与共享配置 | 私钥/密码、共享 Tunnel Profile、固定本地端口、LAN 暴露、HTTP tunnel、主机密钥确认 | `components/connection/TunnelProfileManager.vue`、`commands/ssh_config.rs`、`ssh_keys.rs`、`ssh_prompt.rs` | L | SSH |
| A07 | 代理设置 | HTTP/SOCKS 代理；数据库与 AI 代理分开配置 | `commands/connection.rs`、`settings`、`lib/backend` | M | 网络层 |
| A08 | TLS / 证书 / 主机密钥 | SSL 模式、CA、客户端证书、Redis TLS、SSH TOFU / known_hosts | `ConnectionDialog.vue`、`crates/dbx-drivers/src/db/transport_layer_tunnel.rs` | M | TLS 库 |
| A09 | 连接分组 / 虚拟分组 / 可见库过滤 | 分组、颜色、虚拟分组、仅显示选中库/schema、批量连接/断开 | `stores/connectionStore.ts`、`DatabaseBrowser.vue`、`commands/connection.rs` | M | 连接存储 |
| A10 | 连接导入 | DBeaver / Navicat / DataGrip / SQLark / RedisDesktopManager / Another Redis Desktop Manager | `apps/desktop/src/lib/imports/*.ts`、`ConnectionDialog` 导入流程 | M | 文件解析 |
| A11 | 配置导出 / 导入与加密 | AES-GCM 加密、版本兼容、选择性连接/设置 | `commands/config_cmd.rs`、`components/config/ConfigPassphraseDialog.vue`、`lib/settings/settingsTransfer.ts` | M | 加密 |
| A12 | 深链 / 文件关联 / 外部 SQL | `dbx://` 连接/插件/配置深链；`.db` / `.sql` 文件关联与拖放 | `commands/deep_link.rs`、`external_db.rs`、`external_sql.rs` | M | OS 集成 |
| A13 | 只读连接 / 临时写解锁 | 连接级只读；按会话临时解锁写，关闭/超时恢复 | `ReadOnlySessionControl.vue`、`commands/connection.rs`、`stores/readOnlyUnlockStore.ts` | M | 安全 |
| A14 | 生产环境保护 / 水印 | 连接/库标记生产；写操作逐次确认；连接水印/徽标 | `ProductionContextBadge.vue`、`ConnectionWatermark.vue`、`lib/security`、`productionSafetyStore.ts` | M | 安全 / UI |
| A15 | 自动重连 / 健康检查 / 预热 | 连接预热、健康检查、断线自动重连 | `commands/connection.rs`、`stores/connectionStore.ts` | M | 驱动 |
| A16 | 云同步 / 本地配置备份 | WebDAV / S3 / GitHub / Gitee / GitLab snippet 同步；本地备份导出/导入 | `commands/cloud_sync.rs`、`local_backup.rs`、`lib/cloudSync` | L | 网络 / 加密 |

### 3.2 B. 工作台 / 首页 / 搜索 / 标签 / 布局（14 条）

| ID | 能力 | 入口 / 核心行为 | DBX 代码位置 | 复杂度 | 依赖 |
|---|---|---|---|---|---|
| B01 | 首页工作区概览 | 连接统计、最近连接、最近 SQL、快速连接 | `components/layout/WelcomeScreen.vue` | S | 连接 / 历史 |
| B02 | 首页介绍模式（隐私） | 展示产品介绍，不显示个人连接/历史/统计，适配录屏 | `WelcomeScreen.vue`、`docs/home-page-privacy.md` | S | 设置 |
| B03 | 全局搜索工作台 | 连接 / 库 / schema / 对象 / 字段 / 注释 / SQL 文件 / 文件内容 / 命令；三栏、类别、预览、最近目标 | `components/quick-open/*`、`lib/quickOpen/quickSearch.ts`、`commands/global_search.rs` | L | 元数据缓存 / 文件索引 |
| B04 | 数据库内容搜索 | 表数据 / 结构搜索；选择表、每表 limit、批量、取消、进度 | `components/search/DatabaseSearchPanel.vue`、`lib/database/databaseSearch*` | L | 驱动 SQL |
| B05 | 命令面板 / Quick Open | 最近使用、类别导航、预览、键盘循环 | `QuickOpenDialog.vue`、`lib/quickOpen/*` | M | 命令注册表 |
| B06 | 统一标签栏 | 查询 / 表 / ER / Redis / Mongo / 特殊工作区共用 | `components/layout/AppTabBar.vue`、`lib/tabs` | M | 路由 |
| B07 | 标签管理 | 拖动、固定、溢出、重开、标签切换器、标签组 | `AppTabBar.vue`、`TabSwitcherDialog.vue`、`RecentClosedTabsDialog.vue` | M | UI |
| B08 | 分离窗口 / 多窗口 | 标签拖出为独立窗口、会话交接、窗口间状态 | `DetachedTabHeader.vue`、`commands/tab_drag_preview.rs`、`app_settings` | L | Tauri 窗口 |
| B09 | 结果标签 | 多结果、run 命名、固定、自动保留、批量选择、结果集导航 | `lib/tabs`、`QueryResultSurface.vue`、`ResultSetNavigator.vue` | M | 查询状态 |
| B10 | 结果归档导出 / 导入 | 把结果集保存为归档文件，恢复后继续查看 | `commands/query.rs`、`stores/queryStore.ts`、`components/layout/ContentArea.vue` | M | 序列化 |
| B11 | 结果自动刷新 | 按秒自动重跑查询/刷新结果 | `DataGridAutoRefreshClock.vue`、`stores/queryStore.ts` | M | 查询 |
| B12 | 可调整布局（侧栏 / 编辑器 / 结果 / 文件书签 Dock / 折叠） | 侧栏、编辑器、结果、SQL 文件/书签 Dock、折叠、宽窄自适应 | `components/layout/ContentArea.vue`、`SqlFilesBookmarksDock.vue`、`SidebarReveal.vue`、`App.vue` | M | UI |
| B13 | 工具栏自定义 | 分组、排序、固定、溢出、更多菜单 | `AppToolbar.vue`、`ToolbarSettingsList.vue` | M | 命令注册表 |
| B14 | 欢迎页 / 快速连接 | 无标签时连接统计、最近连接、快速入口 | `WelcomeScreen.vue` | S | 连接 |

### 3.3 C. 对象树与对象管理（14 条）

| ID | 能力 | 入口 / 核心行为 | DBX 代码位置 | 复杂度 | 依赖 |
|---|---|---|---|---|---|
| C01 | 对象层级与类型覆盖 | 库 / schema / 表 / 视图 / 物化视图 / 例程 / 触发器 / 事件 / 序列 / 类型 / 包 | `DatabaseBrowser.vue`、`ObjectBrowser.vue`、`lib/metadata` | L | 驱动元数据 |
| C02 | 多库对象树 / 懒加载 / 分页 | 大量库/schema 分页、懒加载、慢 schema 优化 | `DatabaseBrowser.vue`、`ObjectBrowser.vue` | L | 元数据 |
| C03 | 对象搜索 / 过滤 / 置顶 / 最近 | 名称/注释过滤、pinned tree nodes、最近对象 | `lib/sidebar`、`commands/app_settings.rs`（pinned tree） | M | 元数据 |
| C04 | 对象右键与常用操作 | 打开数据/结构/源码/DDL、生成 SQL、复制名称、重命名/删除/清空/截断/复制表/快照 | `DatabaseBrowser.vue`、`ObjectBrowser.vue`、`commands/query.rs` 的 `build_*_sql` | L | 驱动 |
| C05 | 对象多选批量操作 | 多选、批量刷新/导出/删除/清空/复制 | `ObjectBrowser.vue`、`components/diff/TableMultiSelect.vue` | M | UI |
| C06 | 对象源码查看 / 编辑 | 视图 / 过程 / 函数 / 触发器 / 包 / 类型源码；保存与迁移预览 | `ObjectSourceDialog.vue`、`ObjectSourceSqlPreview.vue`、`SourceMigrationPreview.vue` | L | 驱动 |
| C07 | 对象依赖面板 | 表/视图/例程依赖、影响对象 | `ObjectDependenciesPanel.vue`、`lib/database/objectDependencies` | L | 元数据 SQL |
| C08 | DDL 存储 / 搜索 / 复制 | DDL 查看、存储偏好、搜索、复制 | `DdlViewDialog.vue`、`DdlStorageToggle.vue`、`lib/sql/ddlSearchMarks.ts` | M | 元数据 |
| C09 | 数据库 / 模式管理 | 创建/删除/属性/字符集/排序规则/重命名/预检 | `DatabaseActionsMenu.vue`、`DatabaseBrowser.vue`、`commands/query.rs` | L | 驱动 |
| C10 | 索引管理 | schema 级索引列表、创建/编辑/删除、首索引向导 | `ObjectBrowser.vue` 的 schema indexes、`IndexEditor` | M | 驱动 |
| C11 | 外键 / 约束 / 触发器管理 | 外键、检查约束、触发器启停/编辑 | `TableStructureEditor.vue`、`ForeignKeyChecksSelect.vue`、`OracleTriggerStatus.vue` | L | 驱动 |
| C12 | 对象拖拽 / 复制粘贴 / 跨库移动 | 对象树拖拽、复制粘贴、跨库/跨连接移动 | `DatabaseBrowser.vue`、`lib/sidebar` | L | 驱动 |
| C13 | 虚拟分组 / 可见库/模式过滤 | 表虚拟分组（table vgroups）、仅显示选中库/schema | `stores/connectionStore.ts`、`save_table_vgroups`、`load_visible_*` | M | 存储 / UI |
| C14 | Oracle 专用对象管理 | package / type / database link / invalid objects / trigger status / security details | `components/objects/Oracle*.vue` | L | Oracle 驱动 |

### 3.4 D. SQL 编辑器与查询（24 条）

| ID | 能力 | 入口 / 核心行为 | DBX 代码位置 | 复杂度 | 依赖 |
|---|---|---|---|---|---|
| D01 | 编辑器基础 | 高亮、折叠、多光标、Vim、搜索替换、跳行、代码动作 | `QueryEditor.vue`、`useQueryEditor*.ts`、CodeMirror | L | 编辑器 |
| D02 | 方言感知补全 | 表/字段/例程/关键字/别名/CTE/跨 schema 补全 | `useQueryEditorCompletion*.ts`、`lib/sql/sqlCompletion*` | L | 元数据 / 解析 |
| D03 | 语义诊断 / 错误定位 | 实时诊断、错误位置定位、Oracle/MySQL 语法诊断 | `useQueryEditorDiagnostics.ts`、`sqlDiagnosticAnalysis.ts`、`errorPosition.ts` | L | 解析器 |
| D04 | 执行范围 | 当前语句 / 选区 / 整标签 / 脚本 / 多库；执行选择器 | `useQueryEditorExecution.ts`、`SqlExecutionTargetPicker.vue`、`execute_multi` | M | 查询 |
| D05 | 执行目标 / 多库 / 多源合并 | 选择目标连接/库执行；多源结果合并视图 | `MultiDbExecuteDialog.vue`、`MultiSourceMergeView.vue` | L | 查询 / 网格 |
| D06 | 事务 | 手动事务、2PC、脚本事务包裹、失败回滚 | `commands/query.rs`、`execute_script_with_2pc`、`transaction.ts` | L | 驱动 |
| D07 | 查询取消 / 超时 | 取消、超时、关闭会话 | `commands/query_cancel.rs`、`lib/sql/queryTimeout.ts` | M | 驱动 |
| D08 | 查询历史 / 保留策略 | 历史搜索/回填/清理、保留上限、MCP 历史独立 | `QueryHistory.vue`、`stores/historyStore.ts`、`commands/app_settings.rs` | M | 存储 |
| D09 | SQL 片段库 | 标签、驱动过滤、导入导出、占位符、云同步、密码 | `SnippetQuickAddDialog.vue`、`stores/savedSqlStore.ts`、cloud sync | L | 存储 / 同步 |
| D10 | SQL 文件树 / 书签 / 搜索 / 外部变更 | 文件树、书签、内容搜索、外部变更提示、多文件执行 | `SqlFilePanel.vue`、`SqlFilesBookmarksDock.vue`、`externalSqlFileChanges.ts` | L | 文件系统 |
| D11 | SQL 库 / 保存 SQL | 保存 SQL 库、文件夹、搜索、打开 | `SqlLibraryPanel.vue`、`stores/savedSqlStore.ts` | M | 存储 |
| D12 | SQL 参数 / 变量 | `:name`、`?`、`${var}`、类型、敏感值、预览、历史 | `SqlParameterDialog.vue`、`commands/app_settings.rs` | M | 编辑器 / 驱动 |
| D13 | 格式化 / 压缩 / 自动格式化 | 格式化、压缩、折叠、保存时格式化、配置导入导出、自定义规则、预览 | `lib/sql/sqlFormatter*.ts`、`lib/sql/layout/*`、`SqlFormatterSettingsPanel.vue` | L | 格式化库 |
| D14 | EXPLAIN / 执行计划 | EXPLAIN、可视化计划、会话证据 | `ExplainPlanViewer`、`commands/query.rs`、`components/explain/*` | M | 驱动 |
| D15 | PL/SQL 调试器 | 断点、变量、栈、步进、编译、恢复、Oracle 家族 | `components/debug/*`、`commands/pl_debug.rs`、`crates/dbx-core/src/query/pl_debug` | XL | Oracle / ODC |
| D16 | 危险 SQL 确认 / 变更预览 | 危险 SQL 确认、DML 变更预览、回滚建议 | `DangerConfirmDialog.vue`、`lib/sql/dmlChangePreview.ts`、`rollbackComparison` | M | SQL 解析 |
| D17 | SQL 静态分析 | 引用分析、可编辑性、语句边界、对象导航 | `lib/sql/sqlAnalysis.ts`、`crates/dbx-sql-core/src/sql_editability.rs` | L | 解析器 |
| D18 | 对象导航 | Cmd+Click / F12 / 悬停打开表/列 | `useQueryEditorObjectNavigation.ts`、`useQueryEditorHover.ts` | M | 元数据 |
| D19 | 查询结果可编辑性 | 单表 SELECT 判定、键/列映射、可编辑提示 | `sql_editability.rs`、`DataGrid` 的 `editable` | M | SQL 解析 |
| D20 | 代码快照 / 查询分享 | 保存查询/结果快照、分享/恢复 | `CodeSnapshotDialog.vue`、`lib/codeSnapshot` | M | 存储 |
| D21 | AI 编辑器动作 | 选中 SQL 解释/优化/修复/生成 | `AiAssistant.vue`、`lib/ai/aiIntentRouter.ts` | M | AI |
| D22 | 查询消息 / 执行摘要 / 计时 | 消息面板、执行摘要、阶段计时、服务端/客户端耗时 | `QueryMessagesView.vue`、`QueryTimingDetails.vue`、`observability` | M | 查询 |
| D23 | SQL 快捷动作 | 内置模板、自定义、按库配置、快捷键冲突 | `lib/sql/sqlShortcutActions.ts`、`docs/content/docs/sql-quick-actions.mdx` | M | 编辑器 |
| D24 | 结果集导航 / 多源合并 | 结果集导航、结果 run、多源合并、批量结果操作 | `ResultSetNavigator.vue`、`MultiSourceMergeView.vue` | M | 查询 / 网格 |

### 3.5 E. 结果网格（24 条）

| ID | 能力 | 入口 / 核心行为 | DBX 代码位置 | 复杂度 | 依赖 |
|---|---|---|---|---|---|
| E01 | 虚拟滚动 / 大数据量渲染 | 虚拟滚动、Canvas 网格、万行结果 | `DataGrid.vue`、`lib/dataGrid/canvasDataGridRenderer.ts` | L | 前端性能 |
| E02 | 列宽 / 列序 / 隐藏 / 冻结 | 拖拽列宽、自动宽度、列布局、列序、隐藏、冻结首列/选中列 | `DataGridColumnWidth*`、`DataGridFreezeFirstColumnControl.vue`、`DataGridColumnLayoutPopover.vue` | M | 网格 |
| E03 | 排序 | 单/多列、数据库/本地排序、排序历史 | `DataGridSortBuilder.vue`、`DataGridSortWorkbench.vue` | M | 查询 |
| E04 | 筛选 | 列筛选、DataGrip 风格、条件组、历史、本地筛选 | `DataGridFilterBuilder.vue`、`DataGridFilterWorkbench.vue`、`DataGridLocalFilterSummary.vue` | L | 网格 / 查询 |
| E05 | 查找 / 替换 / 高亮 / 跳转 | 查找、替换、高亮、滚动到匹配 | `DataGridSearchBar.vue`、`lib/dataGrid/dataGridReplace.ts` | M | 网格 |
| E06 | 分页 / 跳页 / 加载全部 / 总数 | 分页、跳页、加载全部、总数估算、深度分页确认 | `DataGridPagination.vue`、`lib/dataGrid/dataGridInfiniteScroll.ts` | L | 驱动 |
| E07 | 行号 / 斑马纹 / 行高 / 字体 / 类型颜色 | 行号模式、斑马纹、行高、字体、类型颜色方案 | `DataGridFontFamilyControl.vue`、`DataGridTypeColorSchemeDialog.vue` | S | 网格 |
| E08 | 单元格详情 | JSON 树、Hex、二进制、图片、编码、HTML、WKT、插件解码 | `DataGridCellDetailDialog.vue`、`DataGridCellDetailHexViewer.vue`、`lib/dataGrid/binary*`、`components/common/JsonTree.vue` | L | 网格 / 驱动 |
| E09 | 行详情 / 表单视图 | 整行字段抽屉、编辑、JSON 预览 | `DataGridRowJsonPreview.vue`、`lib/dataGrid/dataGridDetail.ts` | M | 网格 |
| E10 | 内联编辑 | 查询结果/表数据编辑、新增/克隆/删除/NULL/默认值/生成值 | `DataGrid.vue`、`lib/dataGrid/dataGridEditAdapter.ts`、`commands/query.rs` | L | 驱动 |
| E11 | 待提交 / 撤销 / 差异 / SQL 预览 | 待提交、撤销重做、差异预览、SQL 预览、事务提交 | `DataGrid.vue` 待提交状态、`DataGridSqlPreviewDialog.vue` | L | 驱动 |
| E12 | 多行粘贴 | Excel/TSV 批量粘贴、列映射、错误策略 | `DataGridInsertRowsDialog.vue`、`lib/dataGrid/dataGridInsertPaste.ts` | M | 网格 |
| E13 | 按 WHERE 批量更新 | MySQL 表数据按 WHERE 更新所有匹配行 | `buildDataGridConditionalUpdateSql`、`execute_conditional_update` | M | 驱动 |
| E14 | 外键跳转 / 反查 | 单元格外键跳转、反查引用、外键详情 | `DataGridCellDetailForeignKey.vue`、`lib/dataGrid/dataGridForeignKeyNavigation.ts` | M | 元数据 |
| E15 | 高级复制格式 | Smart / TSV / CSV / HTML / JSON / SQL IN / INSERT / UPDATE / DELETE / Markdown / XML / DbUnit / PHP / 列元数据 | `lib/dataGrid/dataGridCopyExtractor.ts`、`DataGridExtractorDialog.vue`、`docs/data-grid-copy-formats.md` | L | 网格 |
| E16 | 导出与范围 | CSV/JSON/Markdown/XLSX/SQL/HTML；当前页/选中/全部/结果；队列/进度 | `DataGridExportMenu.vue`、`components/export/*` | L | 文件 / 驱动 |
| E17 | 图表 | ECharts 柱/线/饼、多 Y 列、单行多列折线、数据标签、主题联动 | `components/chart/QueryChart.vue`、`lib/dataGrid/chartData.ts` | L | 图表库 |
| E18 | 列去重值 / 值分布 | 列去重值弹层、值分布与快速筛选 | `components/grid/DataGridDistinctValuePopover.vue` | S | 网格 |
| E19 | 结果对比 / 值差异 | 两结果集对比、单元格差异、摘要/TSV | `DataGridValueDiffDialog.vue`、`lib/diff` | M | 网格 |
| E20 | 转置视图 | 单行/多行转置、字段元数据 | `DataGrid.vue` 的 transpose 模式、`lib/dataGrid/transposedMarkdown.ts` | S | 网格 |
| E21 | 网格快照 / 结果归档 | 快照保存/恢复、结果归档导出/导入 | `GridSnapshotDialog.vue`、`lib/gridSnapshot` | M | 序列化 |
| E22 | 结果自动刷新 | 定时刷新结果 | `DataGridAutoRefreshClock.vue`、`stores/queryStore.ts` | S | 查询 |
| E23 | 列格式器 | 日期/数字/JSON/脱敏/模板 | `lib/dataGrid/columnFormatter.ts` | M | 网格 |
| E24 | 空列 / 列可见性 / 列查找 | 空列控制、列可见性、列查找面板 | `DataGridEmptyColumnsControl.vue`、`DataGridColumnLayoutPopover.vue` | M | 网格 |

### 3.6 F. 表数据编辑与结构设计（16 条）

| ID | 能力 | 入口 / 核心行为 | DBX 代码位置 | 复杂度 | 依赖 |
|---|---|---|---|---|---|
| F01 | 表结构编辑器 | 字段/索引/外键/触发器/分区/表选项；审阅后保存 | `components/structure/TableStructureEditor.vue`、`crates/dbx-core/src/schema/table_structure_sql` | L | 驱动 |
| F02 | 字段编辑 | 类型/长度/精度/可空/默认/注释/字符集/排序规则/生成列/自增 | `TableStructureEditor.vue`、`components/structure/*` | L | 驱动 |
| F03 | 索引 / 外键 / 约束 / 触发器 | 创建/编辑/删除、复合键、触发器源码/启停 | `components/structure/*`、`OracleTriggerStatus.vue`、`ForeignKeyChecksSelect.vue` | L | 驱动 |
| F04 | 分区 / StarRocks / 表选项 | 分区、布局、排序键、物理选项、表属性 | `TablePartitionsPanel.vue`、`StarRocks*`、`PostgresForeignTableOptionsEditor.vue` | L | 特定驱动 |
| F05 | 表复制 / 结构 / 数据 / 跨库 | 复制表结构+数据、复制为新表、跨库/跨连接 | `TableCopyProgressDialog.vue`、`build_duplicate_table*` | M | 驱动 |
| F06 | 表维护 | 清空/截断/VACUUM/ANALYZE/OPTIMIZE/自增重置 | `build_empty_table_sql`、`build_truncate_table_sql`、`build_vacuum_table_sql` | S | 驱动 |
| F07 | 新建表设计器 | 字段/索引/外键/复合主键/默认/注释/模板/预设/DDL | `TableStructureEditor.vue` create mode、`CreateDraftTableDialog.vue` | L | 驱动 |
| F08 | 视图 / 物化视图编辑 | 源码查看/编辑/重命名预览/保存 | `ObjectSourceDialog.vue`、`OracleViewRenamePreview.vue` | M | 驱动 |
| F09 | 例程 / 触发器 / 包 / 类型编辑 | Oracle 家族完整源码、编译、迁移预览 | `ObjectSourceDialog.vue`、`OraclePackage*`、`OracleType*` | XL | Oracle |
| F10 | 数据生成器 | 序列/正则/邮箱/姓名/电话/公司/日期/布尔/UUID/固定/NULL | `components/generate/*`、`lib/dataGrid/dataGenerate.ts` | M | 驱动 |
| F11 | 表数据导入 | CSV/Excel/JSON/Navicat nb3、建表、批量、映射 | `TableImportDialog.vue`、`lib/table/tableImport.ts`、`crates/dbx-core/src/data/table_import` | L | 文件 / 驱动 |
| F12 | 表数据导出 | 当前页/选中/全部、CSV/JSON/XLSX/SQL | `DataGridExportMenu.vue`、`commands/table_export.rs` | M | 文件 / 驱动 |
| F13 | 数据校验 / 外键检查 | 约束校验、外键检查开关 | `ForeignKeyChecksSelect.vue` | S | 驱动 |
| F14 | 表 / 列 / 数据库注释 | 注释查看、创建/编辑表时的注释、批量编辑 | `TableStructureEditor.vue`、`TableImportDialog.vue` | M | 驱动 |
| F15 | 结构并发 / 恢复 / DDL 历史 | 结构变更并发检测、恢复、DDL 历史 | `TableStructureEditor.concurrent.spec.ts`、`lib/sql/ddlStorage.ts` | M | 存储 |
| F16 | 表数据视图状态 | 列模板、行高、分页大小、视图状态缓存 | `lib/dataGrid/dataGridViewStateCache.ts`、`lib/table/tableColumnTemplates.ts` | M | 存储 |

### 3.7 G. 导入导出 / 备份 / 传输 / 对比（16 条）

| ID | 能力 | 入口 / 核心行为 | DBX 代码位置 | 复杂度 | 依赖 |
|---|---|---|---|---|---|
| G01 | 表导入向导 | 多文件/批量/编码/行范围/映射模板/生成列/建表 | `TableImportDialog.vue`、`lib/table/tableImport.ts`、`crates/dbx-core/src/data/table_import` | L | 文件 / 驱动 |
| G02 | 数据库导出 | 单库/全部库/结构/数据/DROP/前缀/自增/队列/进度 | `DatabaseExportDialog.vue`、`commands/database_export.rs` | L | 驱动 / 文件 |
| G03 | 数据库备份（逻辑 SQL / SQLite backup / MongoDB dump / Dameng dump） | MySQL/PG/openGauss 计划备份、SQLite backup、MongoDB dump、Dameng dump | `components/backup/*`、`commands/mongodb_dump.rs`、`sqlite_backup.rs`、`dameng_dump.rs` | XL | 驱动 / 原生工具 |
| G04 | 计划备份 | 小时/天/周/保留/历史/错过/后台 | `ScheduledDatabaseBackupSettings.vue`、`crates/dbx-core/src/scheduled_backup`、`background_backup.rs` | L | 调度 |
| G05 | 备份恢复 / 演练 / 外部导入 | 从文件恢复、导入历史、Navicat nb3、恢复演练 | `docs/content/docs/database-backup.mdx`、`commands/sql_file.rs`、`backup` | L | 驱动 |
| G06 | 数据传输向导 | 多表/跨库/跨实例/跨驱动/结构+数据/选项/预览/进度 | `DataTransferDialog.vue`、`commands/transfer.rs`、`crates/dbx-core/src/data/transfer` | XL | 驱动 |
| G07 | 查询结果传输到数据库 | 查询结果建表/写入目标 | `QueryResultTransferDialog.vue`、`components/transfer/queryResultTransfer*` | L | 查询 / 驱动 |
| G08 | 结构对比 | 跨连接/跨方言/重命名/字段映射/依赖顺序/影响报告 | `SchemaDiffDialog.vue`、`commands/schema_diff.rs`、`components/diff/*` | XL | 元数据 / 驱动 |
| G09 | 数据对比 | 多表/键列/忽略列/字段映射/insert-update-delete 计划 | `DataCompareDialog.vue`、`commands/data_compare.rs` | XL | 驱动 |
| G10 | 数据安全迁移 | 敏感数据扫描/脱敏/迁移向导 | `SecurityMigrationWizard.vue`、`lib/migration` | L | 安全 |
| G11 | 连接导入 | 多工具连接导入 | `apps/desktop/src/lib/imports/*` | M | 文件解析 |
| G12 | 配置导出 / 导入 | 加密配置、选择性导入 | `commands/config_cmd.rs`、`lib/settings/settingsTransfer.ts` | M | 加密 |
| G13 | CSV / JSON / XLSX 格式选项 | 分隔符、表头、NULL、引号、编码、公式防护 | `components/export/*`、`commands/csv_export.rs`、`xlsx_export.rs` | M | 文件 |
| G14 | 拖放文件预览 | Parquet/CSV/JSON 预览（DuckDB） | `build_dropped_file_preview_sql`、DuckDB worker | L | DuckDB |
| G15 | MongoDB dump / restore | mongodump/mongorestore 或等价流式导出/恢复 | `commands/mongodb_dump.rs`、`MongoDatabaseDumpDialog.vue` | L | Mongo |
| G16 | 后台备份 | 关闭桌面后继续备份、容器备份 | `background_backup.rs`、`deploy/` | L | 调度 / 容器 |

### 3.8 H. ER / 血缘 / 依赖（9 条）

| ID | 能力 | 入口 / 核心行为 | DBX 代码位置 | 复杂度 | 依赖 |
|---|---|---|---|---|---|
| H01 | ER 图基础 | 自动布局、拖拽、缩放、点击打开、导出 | `ErDiagram.vue`、`lib/diagram` | M | 元数据 |
| H02 | ER 图分层 / 草稿 / 同步 | 分层、草稿表、结构同步、检查器、匹配 | `DiagramToolbar.vue`、`SchemaDiagramDialog.vue`、`DiagramSyncDialog.vue` | L | 元数据 / 网格 |
| H03 | 表关系发现 | 外键/隐式关系/关系置信度 | `lib/diagram`、`components/lineage/*` | L | 元数据 |
| H04 | 字段血缘 | 列级来源、视图/例程/查询历史证据、置信度 | `FieldLineageDialog.vue`、`lib/lineage` | L | 元数据 / SQL 解析 |
| H05 | 对象依赖分析 | 表/视图/例程依赖、影响对象 | `ObjectDependenciesPanel.vue` | L | 元数据 |
| H06 | 影响报告 | 结构变更影响对象/字段/例程 | `ImpactReportPanel.vue` | M | 依赖 |
| H07 | 数据库结构搜索 | 对象/字段/注释/DDL 搜索 | `DatabaseSearchPanel.vue`、`build_database_structure_search_sql` | M | 驱动 |
| H08 | 数据字典 / 数据库文档 | 表/字段/注释/索引/外键文档、笔记、导出 | `DatabaseDocsDialog.vue`、`DataDictionaryDialog.vue` | M | 元数据 |
| H09 | DBML / HTML / 图表导出 | DBML/Markdown/HTML/SVG/PNG | `components/docs/*`、`lib/export/diagramFormats.ts` | M | 文件 |

### 3.9 I. AI / MCP / CLI / Web / 插件（14 条）

| ID | 能力 | 入口 / 核心行为 | DBX 代码位置 | 复杂度 | 依赖 |
|---|---|---|---|---|---|
| I01 | AI Ask | 生成/解释/优化/修复 SQL、Redis/Mongo 命令 | `components/editor/AiAssistant.vue`、`crates/dbx-ai-provider` | L | 模型 API |
| I02 | AI Agent | 工具调用、多轮、审批、最大轮数/重试、运行状态 | `lib/ai/aiAgentPlan.ts`、`AiToolApprovalCard.vue`、`commands/ai.rs` | XL | Agent |
| I03 | AI 多供应商 / 多配置 | Claude/OpenAI/Ollama/本地 CLI、多配置、模型列表、effort | `lib/ai/aiConfig*`、`commands/ai_multi_config.rs` | L | AI |
| I04 | AI 上下文 | schema/表/SQL 文件/选区/结果/计划/错误/附件 | `lib/ai/aiAttachments.ts`、`aiExternalContext.ts` | L | 编辑器 / 网格 |
| I05 | AI 指令 / 模板 / 技能 | 全局指令、提示模板、SKILL.md、用户技能 | `stores/promptTemplateStore.ts`、`lib/ai/aiSkills.ts`、`commands/user_skills.rs` | L | 文件 / 存储 |
| I06 | AI 富内容 | 图表、HTML 预览、代码高亮、推理展示 | `AiChartRenderer.vue`、`AiHtmlPreview.vue`、`lib/ai/aiMarkdown.ts` | M | UI |
| I07 | AI 会话 / 历史 / 导出 | 会话绑定、搜索、pin、导出、运行快照 | `lib/ai/aiConversation*`、`desktopAiRun*` | L | 存储 |
| I08 | AI 生产安全 | 写审批、SQL 执行策略、生产只读 | `lib/ai/aiSqlExecutionPolicy.ts`、`productionSafetyStore.ts` | L | 安全 |
| I09 | MCP Server | 本地/HTTP、连接白名单、三级权限、工具目录、审批、历史 | `crates/dbx-mcp`、`packages/mcp-server`、`components/settings/Mcp*` | XL | 平台 |
| I10 | CLI | 连接/查询/JSON/agent skill/深链 | `crates/dbx-cli`、`packages/cli` | L | 平台 |
| I11 | Web 版 | 登录/密码/会话/API/Captcha | `crates/dbx-web`、`components/auth/LoginPage.vue` | XL | 平台 |
| I12 | Docker | 单容器/Compose/数据卷/反代 | `deploy/`、`crates/dbx-web` | L | 平台 |
| I13 | 插件运行时 | `.dbxp`、签名、沙箱、sidecar、仓库、市场 | `crates/dbx-plugin-runtime`、`commands/plugins.rs`、`components/plugins` | XL | 平台 |
| I14 | 插件 SDK / 连接类型 / 文件系统 | Rust/Go/TS SDK、CLI、模板、S3/K8s/LDAP | `plugins/sdk`、`plugins/connection-types` | XL | 平台 |

### 3.10 J. 监控 / 权限 / 专用工作区（24 条）

| ID | 能力 | 入口 / 核心行为 | DBX 代码位置 | 复杂度 | 依赖 |
|---|---|---|---|---|---|
| J01 | MySQL 监控 | 版本/连接/QPS/缓存/库大小/Top 表/仪表盘 | `components/admin/MySqlDashboard.vue` | M | MySQL |
| J02 | PostgreSQL 监控 | 版本/连接/事务/缓存/库大小/Top 表/仪表盘 | `components/admin/PostgresDashboard.vue` | M | PostgreSQL |
| J03 | OceanBase / Oracle / Xugu 监控 | 各引擎 dashboard | `components/admin/*` | L | 各驱动 |
| J04 | 进程列表 / 终止会话 | 自动刷新、查看 SQL、终止 | `components/admin/ProcessListPanel.vue` | M | 驱动 |
| J05 | 会话诊断 | 等待事件/锁/诊断建议 | `components/admin/SessionDiagnostics.vue`、`observability` | L | 驱动 |
| J06 | 用户 / 角色管理 | 创建/编辑/删除用户、角色、密码、权限 | `components/admin/DatabaseUserAdmin.vue`、`DamengUserAdmin.vue`、`XuguUserPermissions.vue` | L | 驱动 |
| J07 | 权限 / GRANT / REVOKE | 全局/库/schema/表、白名单、授权范围 | `components/admin/AuthorizationScopeEditor.vue`、`OracleTableGrantsDialog.vue` | L | 驱动 |
| J08 | 计划任务 / 事件 | MySQL event、Dameng job、通用 job | `components/admin/DatabaseJobAdmin.vue`、`DamengJobAdmin.vue`、`MySqlEventEditor.vue` | L | 驱动 |
| J09 | SQL Server Trace | Activity Trace 面板 | `components/admin/SqlServerActivityTracePanel.vue` | L | SQL Server |
| J10 | Redis 工作区 | 键/类型/TTL/命令/pubsub/slowlog/dashboard/MONITOR/stream 消费组/分组/别名/JSON/编解码 | `components/redis/*`、`commands/redis_cmd.rs` | XL | Redis |
| J11 | MongoDB 工作区 | 文档/筛选/投影/聚合/GridFS/bucket/shell/索引/用户/导入导出/dump/restore | `components/document/*`、`commands/mongo_cmd.rs` | XL | MongoDB |
| J12 | Elasticsearch / Easysearch | 索引/映射/查询/分页/profile | `components/elasticsearch/*`、`lib/elasticsearch` | L | ES |
| J13 | Meilisearch | 索引/文档/设置/任务/管理 | `components/meilisearch/*` | M | Meilisearch |
| J14 | 向量数据库 | Qdrant/Milvus/Weaviate/Chroma 浏览/查询 | `components/vector/VectorBrowser.vue`、`commands/vector_cmd.rs` | L | 各 API |
| J15 | CouchDB | 文档/索引/查询 | `lib/couchdb`、`components/document/DocumentBrowser.vue` | M | CouchDB |
| J16 | HBase | 表/行/列族浏览 | `components/hbase/HBaseBrowser.vue`、`commands/hbase_cmd.rs` | L | HBase |
| J17 | Dolt 版本控制 | 提交/差异/分支/回滚 | `components/dolt/*`、`lib/dolt` | L | Dolt |
| J18 | Solr | 集合/文档/查询/管理 | `components/solr/SolrAdmin.vue`、`lib/solr` | M | Solr |
| J19 | Salesforce SOQL / OAuth | OAuth/设备码/密码登录、SOQL/DML | `lib/soql`、`commands/salesforce_oauth.rs` | L | Salesforce |
| J20 | DynamoDB PartiQL | 表/PartiQL 查询 | `crates/dbx-drivers/src/db/dynamodb_driver.rs` | L | AWS |
| J21 | MQ 控制台 | Kafka/RocketMQ/RabbitMQ/Pulsar 主题/消费组/消息/监控/权限 | `components/mq/*`、`commands/mq_cmd.rs`、`crates/dbx-core/src/admin/mq` | XL | MQ |
| J22 | MQTT | 主题树/订阅/发布 | `components/mqtt/*`、`commands/mqtt_cmd.rs` | M | MQTT |
| J23 | 服务注册 / 配置 | Nacos/Consul/ZooKeeper/etcd 服务/KV/健康/ACL | `components/{nacos,consul,kv,zookeeper,etcd}/*`、commands | XL | 中间件 |
| J24 | 通用 KV / S3 / 文件系统 | 插件提供的 S3/K8s/LDAP/文件系统 provider | `lib/s3`、`plugins/sdk`、plugin runtime | XL | 插件 |

### 3.11 K. 设置 / 快捷键 / i18n / 主题 / 更新 / 诊断（12 条）

| ID | 能力 | 入口 / 核心行为 | DBX 代码位置 | 复杂度 | 依赖 |
|---|---|---|---|---|---|
| K01 | 设置中心 | 外观/编辑器/格式化/导航/数据/备份/隧道/快捷键/片段/同步/AI/MCP/更新/安全/关于 | `components/editor/EditorSettingsDialog.vue`、`components/settings/*` | L | UI |
| K02 | 设置搜索 | 搜索设置项、定位、清空 | `lib/settings/settingsSearch.ts` | M | UI |
| K03 | 快捷键自定义 | 录制、冲突检测、作用域、重置、导入导出 | `lib/editor/shortcutRegistry.ts`、`shortcutRecorder.ts` | L | UI |
| K04 | 主题 | 浅/深/系统/自定义/9 编辑器主题/颜色 token | `ThemeCustomizerDialog.vue`、`stores/settingsStore.ts` | M | UI |
| K05 | 字体 / 字号 / 行高 | 编辑字体、表格字体、字号、行高、字重 | `DataGridFontFamilyControl.vue`、settings | S | UI |
| K06 | 多语言 | 14 语言：en / zh-CN / zh-TW / ja / ko / es / pt-BR / ru / th / tr / pl / id / it / az | `i18n/locales/*.ts` | XL | i18n |
| K07 | 自动更新 | 检查/下载/安装/便携版/回滚/签名 | `commands/update*`、`lib/updates` | L | 发布 |
| K08 | 更新日志面板 | 版本变更、更新内容 | `components/settings/ChangelogPanel.vue` | S | 文档 |
| K09 | 诊断 / 支持信息 | 进程内存、支持信息、日志、崩溃恢复、迁移门禁 | `commands/support_info.rs`、`diagnostics.rs`、`startup_recovery.rs` | M | 平台 |
| K10 | 云同步设置 | WebDAV/S3/Snippet 同步配置与密钥 | `lib/cloudSync`、`commands/cloud_sync.rs` | L | 网络 |
| K11 | 安全 / 密码 / 加密 / 迁移 | 钥匙串、配置加密、数据安全迁移、会话凭据 | `commands/keychain.rs`、`lib/security`、`lib/migration` | L | 安全 |
| K12 | 首页模式 / 隐私 | 工作区/介绍模式、隐藏个人信息 | `WelcomeScreen.vue`、`docs/home-page-privacy.md` | S | UI |

### 3.12 全景统计

| 分类 | 条目数 |
|---|---:|
| A 连接与驱动 | 16 |
| B 工作台 / 首页 / 搜索 / 标签 / 布局 | 14 |
| C 对象树与对象管理 | 14 |
| D SQL 编辑器与查询 | 24 |
| E 结果网格 | 24 |
| F 表数据编辑与结构设计 | 16 |
| G 导入导出 / 备份 / 传输 / 对比 | 16 |
| H ER / 血缘 / 依赖 | 9 |
| I AI / MCP / CLI / Web / 插件 | 14 |
| J 监控 / 权限 / 专用工作区 | 24 |
| K 设置 / 快捷键 / i18n / 主题 / 更新 / 诊断 | 12 |
| **合计** | **183** |

---

## 4. 与 mydb 的差距矩阵

> 状态口径：`已具备` 允许文案、布局、细节不同，但用户能完成同一任务；`部分具备` 表示有入口但缺关键行为；`缺失` 表示没有对应能力；`不做` 表示 mydb 已明确的产品决策。`mydb 对应模块` 只列代表性文件，不追求穷举。

### 4.1 A. 连接与驱动

| ID | DBX 能力 | mydb 状态 | 关键差异 | mydb 对应模块 |
|---|---|---|---|---|
| A01 | 连接类型目录 | 缺失 | mydb 只有 SQLite/MySQL/PG/Mongo/Redis 五种驱动；无连接类型档案、分类、图标与按类型表单 | `src/components/ConnectionDialog.vue`、`src-tauri/src/commands/connections.rs` |
| A02 | 原生 Rust 驱动矩阵 | 部分具备 | 已有 SQLite/MySQL/PG/Redis/Mongo；缺 ES、SQL Server、DuckDB、ClickHouse 等 | `src-tauri/src/db/{sqlite,mysql,postgres}.rs`、`redis_client.rs`、`commands/mongo.rs` |
| A03 | Agent 驱动 + JRE | 缺失 | 无 Agent 进程、无 JRE 管理、无 JDBC/Go 驱动分发 | 无 |
| A04 | JDBC 插件 / 驱动商店 | 缺失 | 无驱动商店、无 Maven 导入、无 JDBC sidecar | 无 |
| A05 | 连接编辑器与参数 | 部分具备 | 有 host/port/user/password/db/SSL/SSH/颜色/只读；缺连接参数键值对、备注、水印、兼容模式 | `ConnectionDialog.vue`、`src/lib/types.ts` |
| A06 | SSH 隧道与共享配置 | 部分具备 | 有私钥/密码/TOFU/钥匙串口令；缺共享 Tunnel Profile、固定本地端口、LAN 暴露、HTTP tunnel、ssh_config 导入 | `src-tauri/src/ssh.rs`、`ConnectionDialog.vue` |
| A07 | 代理设置 | 缺失 | 无 HTTP/SOCKS 代理配置 | 无 |
| A08 | TLS / 证书 / 主机密钥 | 部分具备 | MySQL/PG 五档 SSL + CA/客户端证书；Mongo TLS；Redis 仅受信任根证书；无自签 CA / 客户端证书 | `ConnectionDialog.vue`、`redis_client.rs`、`commands/mongo.rs` |
| A09 | 连接分组 / 虚拟分组 / 可见库过滤 | 部分具备 | 有分组、颜色、批量连接/断开；无虚拟分组、可见库/schema 过滤 | `src/lib/types.ts`、`src-tauri/src/commands/connections.rs` |
| A10 | 连接导入 | 部分具备 | 支持 mydb JSON / DBeaver / Navicat；缺 DataGrip / SQLark / RDM / ARDM | `ConnectionTransferDialog.vue` |
| A11 | 配置导出 / 导入与加密 | 部分具备 | 有连接导入导出，但为明文 JSON，无口令加密、无选择性配置 | `ConnectionTransferDialog.vue`、`src-tauri/src/storage.rs` |
| A12 | 深链 / 文件关联 / 外部 SQL | 部分具备 | 有打开/保存 SQL 文件；无 `mydb://` 深链、无 `.db` 文件关联、无拖放打开 | `src-tauri/src/commands/window.rs`、`src/App.vue` |
| A13 | 只读连接 / 临时写解锁 | 部分具备 | 有连接级只读与后端拦截；无临时解锁、无超时恢复、无按会话解锁 UI | `connections.rs::ensure_writable`、`db/sql_guard.rs` |
| A14 | 生产环境保护 / 水印 | 部分具备 | 有危险 SQL 二次确认；无生产连接/库标记、无逐次写确认、无水印/徽标 | `DangerousSqlDialog.vue`、`src/lib/dangerous-sql.ts` |
| A15 | 自动重连 / 健康检查 / 预热 | 部分具备 | 有 60 秒健康检查、断线横幅、单次自动重连；无连接预热、无后台 keepalive | `src/lib/connection-health.ts`、`connections.rs::check_connection_health` |
| A16 | 云同步 / 本地配置备份 | 缺失 | 无 WebDAV/S3/Snippet 同步、无本地配置备份导出/导入 | 无 |

### 4.2 B. 工作台 / 首页 / 搜索 / 标签 / 布局

| ID | DBX 能力 | mydb 状态 | 关键差异 | mydb 对应模块 |
|---|---|---|---|---|
| B01 | 首页工作区概览 | 已具备 | 已有最近连接、收藏、最近 SQL、最近对象、快捷动作；DBX 另有连接统计与介绍模式 | `src/components/HomeView.vue`、`src/lib/home-workspace.ts` |
| B02 | 首页介绍模式 | 缺失 | 只有工作区概览，无隐藏个人数据的介绍页 | 无 |
| B03 | 全局搜索工作台 | 部分具备 | 有命令面板（连接/标签/命令/当前连接对象）与当前连接对象搜索；无跨连接、无注释、无 SQL 文件/内容、无三栏预览、无最近目标 | `GlobalSearchDialog.vue`、`CommandPalette.vue`、`commands/search.rs` |
| B04 | 数据库内容搜索 | 缺失 | 不搜索表数据；无结构/数据范围选择、每表 limit、批量、取消 | 无 |
| B05 | 命令面板 / Quick Open | 部分具备 | 有命令面板、最近使用、键盘循环；无类别栏、预览、文件内容模式 | `CommandPalette.vue`、`src/lib/command-palette.ts` |
| B06 | 统一标签栏 | 已具备 | 查询/表/ER/Redis/Mongo 共用标签栏 | `src/App.vue`、`TabBar` 相关样式 |
| B07 | 标签管理 | 部分具备 | 有拖动排序、固定、溢出、重开、Ctrl+Tab；无 TabSwitcher 弹窗、标签组 | `src/lib/closed-tabs.ts`、`src/lib/layout.ts` |
| B08 | 分离窗口 / 多窗口 | 已具备 | 有独立查询窗口、双查询分屏；无跨窗口标签拖拽/会话交接 | `src-tauri/src/commands/window.rs`、`App.vue` |
| B09 | 结果标签 | 部分具备 | 有多结果、固定/对比、结果 N 标签；无 run 命名、自动保留、批量结果操作 | `QueryWorkspace.vue`、`ResultGrid.vue`、`src/lib/pinned-results.ts` |
| B10 | 结果归档导出 / 导入 | 缺失 | 固定结果只在会话内存，不能导出/导入归档 | `src/lib/pinned-results.ts` |
| B11 | 结果自动刷新 | 缺失 | 无定时刷新结果 | 无 |
| B12 | 可调整布局（侧栏 / 编辑器 / 结果 / 文件书签 Dock / 折叠） | 部分具备 | 有侧栏/对象树/编辑器/结果拖拽与折叠、右侧历史面板；无 SQL 文件/书签 Dock、无统一信息 Dock | `App.vue`、`HistoryPanel.vue`、`ResizeHandle.vue` |
| B13 | 工具栏自定义 | 不做 | mydb 已按用户决策移除整行应用工具栏，B-38 关闭 | 无 |
| B14 | 欢迎页 / 快速连接 | 已具备 | 无连接/无标签时有欢迎卡与新建连接入口 | `src/components/HomeView.vue`、`WelcomeScreen` 逻辑 |

### 4.3 C. 对象树与对象管理

| ID | DBX 能力 | mydb 状态 | 关键差异 | mydb 对应模块 |
|---|---|---|---|---|
| C01 | 对象层级与类型覆盖 | 部分具备 | 已有表/视图/物化视图/例程/触发器/事件/序列；缺类型/包/数据库链接等 Oracle 家族层级 | `ObjectBrowser.vue`、`src-tauri/src/commands/database.rs` |
| C02 | 多库对象树 / 懒加载 / 分页 | 部分具备 | MySQL/PG 多库；连接时一次性读取全部对象，无分页/懒加载 | `ObjectBrowser.vue`、`database.rs::list_database_objects` |
| C03 | 对象搜索 / 过滤 / 置顶 / 最近 | 部分具备 | 有对象名搜索、方向键、置顶；无注释过滤、最近对象（首页有最近对象，但树内无） | `ObjectBrowser.vue`、`src/lib/object-pins.ts` |
| C04 | 对象右键与常用操作 | 已具备 | 打开数据/结构/生成 SQL/DDL/复制/重命名/删除/清空/截断/复制表/快照 | `ObjectBrowser.vue`、`src/lib/generate-sql.ts` |
| C05 | 对象多选批量操作 | 已具备 | 多选、批量刷新/导出 DDL/清空/删除 | `ObjectBrowser.vue` |
| C06 | 对象源码查看 / 编辑 | 部分具备 | PostgreSQL 例程、SQLite 视图/触发器可编辑；MySQL 例程只列名称；无包/类型源码 | `ObjectSourceDialog.vue`、`database.rs` |
| C07 | 对象依赖面板 | 缺失 | 无依赖/被依赖对象面板 | 无 |
| C08 | DDL 存储 / 搜索 / 复制 | 部分具备 | 有 DDL 查看/复制；无 DDL 存储偏好、无 DDL 搜索 | `TableStructureView.vue`、`get_object_ddl` |
| C09 | 数据库 / 模式管理 | 部分具备 | 有创建/删除；无属性/字符集/排序规则编辑、无重命名、无预检 | `CreateDatabaseDialog.vue`、`database.rs` |
| C10 | 索引管理 | 部分具备 | 表结构页可增删索引；无 schema 级索引列表/首索引向导 | `TableStructureView.vue`、`IndexEditorDialog.vue` |
| C11 | 外键 / 约束 / 触发器管理 | 部分具备 | 有外键增删、SQLite 触发器编辑；无检查约束、无触发器启停/统一管理 | `ForeignKeyEditorDialog.vue`、`TableStructureView.vue` |
| C12 | 对象拖拽 / 复制粘贴 / 跨库移动 | 缺失 | 无对象树拖拽/跨库移动 | 无 |
| C13 | 虚拟分组 / 可见库/模式过滤 | 缺失 | 无表虚拟分组、无可见库/schema 过滤 | 无 |
| C14 | Oracle 专用对象管理 | 缺失 | 无 Oracle 驱动，也无 package/type/link/invalid objects 面板 | 无 |

### 4.4 D. SQL 编辑器与查询

| ID | DBX 能力 | mydb 状态 | 关键差异 | mydb 对应模块 |
|---|---|---|---|---|
| D01 | 编辑器基础 | 部分具备 | CodeMirror 6 高亮/折叠/多光标/搜索；无 Vim、无 code actions/意图弹窗 | `SqlEditor.vue` |
| D02 | 方言感知补全 | 部分具备 | 当前库/模式表名与字段补全、关键字；无语义别名/CTE/例程补全、无跨 schema 深度 | `SqlEditor.vue`、`list_scope_columns` |
| D03 | 语义诊断 / 错误定位 | 部分具备 | 有按需静态检查；无编辑器内实时诊断、无错误位置跳转、无方言语法诊断 | `src/lib/sql-check.ts`、`SqlCheckDialog.vue` |
| D04 | 执行范围 | 已具备 | 当前语句/选区/整标签/脚本模式；无多库执行 | `SqlEditor.vue`、`QueryWorkspace.vue` |
| D05 | 执行目标 / 多库 / 多源合并 | 缺失 | 无执行目标选择器、无多库执行、无多源结果合并 | 无 |
| D06 | 事务 | 部分具备 | 有手动事务、脚本事务包裹；无 2PC、无跨连接事务 | `commands/transaction.rs`、`src/lib/query-script-options.ts` |
| D07 | 查询取消 / 超时 | 已具备 | 停止、超时、取消 | `commands/query_cancel.rs` |
| D08 | 查询历史 / 保留策略 | 部分具备 | 100 条上限、搜索/回填/清空；无配置化保留策略、无 MCP 历史 | `HistoryPanel.vue`、`commands/history.rs` |
| D09 | SQL 片段库 | 部分具备 | 内置模板、标签、驱动过滤、JSON 导入导出、`${cursor}`；无云同步、无加密、无批量删除 | `SqlSnippetDialog.vue`、`src/lib/sql-snippets.ts` |
| D10 | SQL 文件树 / 书签 / 搜索 / 外部变更 | 部分具备 | 打开/保存/执行 SQL 文件；无文件树、书签、内容搜索、外部变更提示、多文件会话 | `commands/script.rs`、`SqlFileExecuteDialog.vue` |
| D11 | SQL 库 / 保存 SQL | 缺失 | 无保存 SQL 库/文件夹/搜索；只有查询标签与片段 | 无 |
| D12 | SQL 参数 / 变量 | 部分具备 | `:name`、SQLite/MySQL `?`、类型、敏感值、预览；无 `${var}`、无参数历史 | `SqlParametersDialog.vue`、`src/lib/sql-parameters.ts` |
| D13 | 格式化 / 压缩 / 自动格式化 | 部分具备 | 格式化/压缩/缩进/关键字大小写/语句间空行；无配置 JSON/导入导出/预览/自定义规则/保存时格式化 | `src/lib/sql-format.ts`、`SqlFormatSettingsDialog.vue` |
| D14 | EXPLAIN / 执行计划 | 部分具备 | EXPLAIN 与可视化；无会话证据/其他会话计划 | `ExplainPlanViewer.vue`、`commands/explain.rs` |
| D15 | PL/SQL 调试器 | 缺失 | 无调试器 | 无 |
| D16 | 危险 SQL 确认 / 变更预览 | 部分具备 | 有危险 SQL 二次确认；无 DML 变更预览、无回滚建议 | `DangerousSqlDialog.vue`、`src/lib/dangerous-sql.ts` |
| D17 | SQL 静态分析 | 部分具备 | G-05 静态检查、H-01 对象导航；无完整引用分析、无可编辑性判定 | `src/lib/sql-check.ts`、`src/lib/sql-navigation.ts` |
| D18 | 对象导航 | 已具备 | Cmd/Ctrl+Click、F12、表/列打开 | `src/lib/sql-navigation.ts` |
| D19 | 查询结果可编辑性 | 缺失 | 查询结果只读；只有表数据可编辑 | `ResultGrid.vue` |
| D20 | 代码快照 / 查询分享 | 缺失 | 无查询/结果快照分享 | 无 |
| D21 | AI 编辑器动作 | 已具备 | 生成/解释/优化/修复、结果解读、错误诊断、计划分析 | `AiSqlDialog.vue`、`src/lib/ai-*` |
| D22 | 查询消息 / 执行摘要 / 计时 | 部分具备 | 有耗时/影响行数/状态栏；无消息面板、无阶段计时 | `StatusBar.vue`、`QueryWorkspace.vue` |
| D23 | SQL 快捷动作 | 缺失 | 有片段库，不是按库配置的快捷动作 | 无 |
| D24 | 结果集导航 / 多源合并 | 部分具备 | 有多结果标签、固定对比；无结果集导航器、无多源合并 | `QueryWorkspace.vue`、`ResultCompareDialog.vue` |

### 4.5 E. 结果网格

| ID | DBX 能力 | mydb 状态 | 关键差异 | mydb 对应模块 |
|---|---|---|---|---|
| E01 | 虚拟滚动 / 大数据量渲染 | 部分具备 | 有 DOM 虚拟滚动；无 Canvas 渲染、无无限加载 | `src/lib/virtual-rows.ts`、`ResultGrid.vue` |
| E02 | 列宽 / 列序 / 隐藏 / 冻结 | 已具备 | 列宽、列序、隐藏、冻结、恢复自动宽度；无全局首列冻结、无列布局面板 | `ResultGrid.vue`、`src/lib/frozen-columns.ts` |
| E03 | 排序 | 已具备 | 表头三态排序、表数据多列排序 | `ResultGrid.vue`、`TableDataView.vue` |
| E04 | 筛选 | 部分具备 | 本地筛选最多 5 个 AND、筛选构建器、AI 生成；无 DataGrip 风格条件树/历史/分组 | `ResultFilterBar.vue`、`FilterBuilderDialog.vue` |
| E05 | 查找 / 替换 / 高亮 / 跳转 | 部分具备 | 查找、匹配计数、高亮、循环跳转；无替换 | `GridFindBar.vue`、`src/lib/grid-search.ts` |
| E06 | 分页 / 跳页 / 加载全部 / 总数 | 部分具备 | 表数据分页/跳页/每页大小；查询结果最多 1000 行，无加载全部/总数估算 | `TableDataView.vue`、`QueryWorkspace.vue` |
| E07 | 行号 / 斑马纹 / 行高 / 字体 / 类型颜色 | 部分具备 | 行号、字体大小；无斑马纹、行高、类型颜色方案 | `ResultGrid.vue`、`styles.css` |
| E08 | 单元格详情 | 部分具备 | JSON 格式化/原始/自动换行/另存；无 JSON 树、Hex、二进制下载、编码、HTML、图片、WKT | `CellValueDialog.vue` |
| E09 | 行详情 / 表单视图 | 已具备 | 只读行详情抽屉、字段查看、复制整行 JSON；表数据行详情可编辑 | `RowDetailPanel.vue`、`TableDataView.vue` |
| E10 | 内联编辑 | 部分具备 | 表数据可编辑、新增/克隆/删除/批量/生成值；查询结果不可编辑 | `TableDataView.vue`、`QueryWorkspace.vue` |
| E11 | 待提交 / 撤销 / 差异 / SQL 预览 | 部分具备 | 待提交、撤销重做、SQL 预览、事务提交；无逐单元格差异预览 | `TableDataView.vue`、`ChangePreviewDialog.vue` |
| E12 | 多行粘贴 | 已具备 | TSV/CSV 粘贴、表头识别、列映射、错误策略 | `PasteRowsDialog.vue`、`src/lib/clipboard-table.ts` |
| E13 | 按 WHERE 批量更新 | 缺失 | 无按 WHERE 更新所有匹配行 | 无 |
| E14 | 外键跳转 / 反查 | 部分具备 | 表数据外键关联/反查；结果网格无外键详情 | `src/lib/foreign-key-cache.ts`、`TableDataView.vue` |
| E15 | 高级复制格式 | 部分具备 | 复制单元格/整行/列名/全部 TSV/整行 JSON；无 Smart/HTML/SQL IN/INSERT/UPDATE/DELETE/Markdown/XML/DbUnit/PHP/列元数据 | `ResultGrid.vue`、`TableDataView.vue`、`src/lib/row-copy.ts` |
| E16 | 导出与范围 | 部分具备 | CSV/JSON/Markdown/SQL INSERT/XLSX；当前页/选中/全部匹配；无 HTML、无导出队列 | `ResultExportDialog.vue`、`ResultExportDialog`、`TableDataExportDialog.vue` |
| E17 | 图表 | 部分具备 | 原生 SVG 柱/线/饼、聚合/Top N/SVG 导出；无 ECharts 多 Y 列/数据标签/主题联动 | `ResultChart.vue`、`src/lib/result-chart.ts` |
| E18 | 列去重值 / 值分布 | 已具备 | mydb 已有完整列剖析（类型/NULL/去重/数值/长度/日期/Top 20/分布），强于 DBX 的去重值弹层 | `ResultProfile.vue`、`src/lib/result-profile.ts` |
| E19 | 结果对比 / 值差异 | 已具备 | 固定结果对比、键列/行号、差异高亮、摘要/TSV | `ResultCompareDialog.vue`、`src/lib/result-compare.ts` |
| E20 | 转置视图 | 部分具备 | 只读转置 500×100；无多行转置模式、无字段元数据 | `ResultTranspose.vue` |
| E21 | 网格快照 / 结果归档 | 缺失 | 无快照/归档文件 | 无 |
| E22 | 结果自动刷新 | 缺失 | 无定时刷新 | 无 |
| E23 | 列格式器 | 已具备 | 日期/数字/JSON/脱敏/模板、`fx` 标记、原始值保留 | `ColumnFormatDialog.vue`、`src/lib/column-format.ts` |
| E24 | 空列 / 列可见性 / 列查找 | 已具备 | 列面板、按名称/注释搜索、手动/自动隐藏空列 | `ColumnVisibilityPanel.vue`、`src/lib/column-visibility.ts` |

### 4.6 F. 表数据编辑与结构设计

| ID | DBX 能力 | mydb 状态 | 关键差异 | mydb 对应模块 |
|---|---|---|---|---|
| F01 | 表结构编辑器 | 部分具备 | 字段/索引/外键/DDL；无触发器/分区/表选项统一编辑 | `TableStructureView.vue`、`TableStructureView` |
| F02 | 字段编辑 | 部分具备 | 类型/可空/默认/注释/自增；无长度/精度/字符集/排序规则/生成列 | `ColumnEditorDialog.vue`、`alter.rs` |
| F03 | 索引 / 外键 / 约束 / 触发器 | 部分具备 | 索引/外键增删；无检查约束、无触发器管理 | `IndexEditorDialog.vue`、`ForeignKeyEditorDialog.vue` |
| F04 | 分区 / StarRocks / 表选项 | 缺失 | 无分区、无引擎特有布局/物理选项 | 无 |
| F05 | 表复制 / 结构 / 数据 / 跨库 | 已具备 | 复制为新表（结构+数据）、视图快照；无跨库复制 | `commands/database.rs`、`ObjectBrowser.vue` |
| F06 | 表维护 | 部分具备 | 清空/截断；无 VACUUM/ANALYZE/OPTIMIZE/自增重置 | `commands/database.rs::table_maintenance` |
| F07 | 新建表设计器 | 部分具备 | 字段/索引/外键/复合主键/默认/注释/DDL；无模板/预设字段 | `CreateTableDialog.vue` |
| F08 | 视图 / 物化视图编辑 | 部分具备 | 视图定义查看/编辑；物化视图未覆盖 | `ObjectSourceDialog.vue` |
| F09 | 例程 / 触发器 / 包 / 类型编辑 | 部分具备 | PostgreSQL 例程、SQLite 触发器；无 MySQL 例程定义、无 Oracle 包/类型 | `ObjectSourceDialog.vue` |
| F10 | 数据生成器 | 已具备 | 序列/数字/文本/正则/邮箱/姓名/电话/公司/日期/布尔/UUID/固定/NULL、种子、预览、事务写入 | `GenerateDataDialog.vue`、`src/lib/data-generator.ts` |
| F11 | 表数据导入 | 已具备 | CSV/JSON/XLSX、工作表、预览、列映射、空值、错误策略、进度/取消 | `ImportWizardDialog.vue`、`commands/import_wizard.rs` |
| F12 | 表数据导出 | 已具备 | 当前页/选中/全部匹配、CSV/JSON/XLSX/SQL INSERT | `TableDataExportDialog.vue`、`TableDataView.vue` |
| F13 | 数据校验 / 外键检查 | 缺失 | 无外键检查开关/约束校验 | 无 |
| F14 | 表 / 列 / 数据库注释 | 部分具备 | 建表/字段注释、数据库文档展示；无批量注释编辑 | `CreateTableDialog.vue`、`DatabaseDocsDialog.vue` |
| F15 | 结构并发 / 恢复 / DDL 历史 | 缺失 | 无结构变更并发检测/恢复/DDL 历史 | 无 |
| F16 | 表数据视图状态 | 部分具备 | 命名视图、列顺序、列宽、冻结、分页；无列模板/行高 | `src/lib/table-views.ts`、`TableViewMenu.vue` |

### 4.7 G. 导入导出 / 备份 / 传输 / 对比

| ID | DBX 能力 | mydb 状态 | 关键差异 | mydb 对应模块 |
|---|---|---|---|---|
| G01 | 表导入向导 | 部分具备 | 单文件 CSV/JSON/XLSX、映射、错误策略；无多文件批量、编码、行范围、映射模板、建表 | `ImportWizardDialog.vue`、`import_wizard.rs` |
| G02 | 数据库导出 | 部分具备 | 单库/模式/SQLite 结构+数据、DROP、批量 INSERT、进度/取消；无全部库、队列、表前缀、自增起点 | `DatabaseExportDialog.vue`、`commands/export.rs` |
| G03 | 数据库备份（逻辑 SQL / SQLite backup / MongoDB dump / Dameng dump） | 部分具备 | 有逻辑 SQL 导出与计划备份；无 SQLite backup、Mongo dump、Dameng dump；DBX 计划备份本身也只做 MySQL/PG/openGauss 逻辑 SQL | `commands/export.rs`、`commands/backup.rs` |
| G04 | 计划备份 | 部分具备 | 每小时/天/周、保留、历史、错过提示、立即运行、取消 | `BackupSettingsDialog.vue`、`commands/backup.rs` |
| G05 | 备份恢复 / 演练 / 外部导入 | 缺失 | 无恢复入口、无 nb3 导入、无恢复演练 | 无 |
| G06 | 数据传输向导 | 部分具备 | 多表、同驱动/跨驱动、append/upsert/truncate、缺表建表、进度/取消；无逐列映射、结构预览、跨实例任务库 | `DataTransferDialog.vue`、`commands/transfer.rs` |
| G07 | 查询结果传输到数据库 | 缺失 | 查询结果不能直接建表/写入目标 | 无 |
| G08 | 结构对比 | 部分具备 | 同驱动结构同步、全部/指定表、索引/外键、危险删除、应用；无跨方言、重命名检测、字段映射、依赖顺序、影响报告 | `SchemaSyncDialog.vue`、`commands/sync.rs` |
| G09 | 数据对比 | 部分具备 | 单表按主键逐行 INSERT/UPDATE/DELETE、差异展示、事务应用、5000 行上限；无多表、忽略列、字段映射 | `DataSyncDialog.vue`、`commands/data_sync.rs` |
| G10 | 数据安全迁移 | 缺失 | 无敏感数据扫描/脱敏/迁移 | 无 |
| G11 | 连接导入 | 部分具备 | DBeaver/Navicat；缺 DataGrip/SQLark/RDM/ARDM | `ConnectionTransferDialog.vue` |
| G12 | 配置导出 / 导入 | 部分具备 | 明文连接 JSON；无口令加密、无选择性配置 | `ConnectionTransferDialog.vue`、`storage.rs` |
| G13 | CSV / JSON / XLSX 格式选项 | 已具备 | 表头、分隔符、NULL、公式防护、XLSX 类型；较丰富 | `ResultExportDialog.vue`、`src/lib/result-export.ts` |
| G14 | 拖放文件预览 | 缺失 | 无 Parquet/CSV/JSON 拖放预览、无 DuckDB | 无 |
| G15 | MongoDB dump / restore | 缺失 | 有 JSON/CSV 导入导出，无 dump/restore | `commands/mongo.rs` |
| G16 | 后台备份 | 缺失 | 备份计划只在应用运行时执行，关闭后停止 | `commands/backup.rs` |

### 4.8 H. ER / 血缘 / 依赖

| ID | DBX 能力 | mydb 状态 | 关键差异 | mydb 对应模块 |
|---|---|---|---|---|
| H01 | ER 图基础 | 已具备 | 外键自动布局、拖拽、缩放、适应窗口、搜索定位、SVG 导出、布局持久化 | `ErDiagram.vue`、`src/lib/dbml.ts` |
| H02 | ER 图分层 / 草稿 / 同步 | 缺失 | 无分层/草稿表/图内结构同步/检查器 | 无 |
| H03 | 表关系发现 | 部分具备 | 仅外键关系；无隐式关系/置信度 | `ErDiagram.vue` |
| H04 | 字段血缘 | 缺失 | 无列级血缘 | 无 |
| H05 | 对象依赖分析 | 缺失 | 无依赖面板 | 无 |
| H06 | 影响报告 | 缺失 | 无结构变更影响报告 | 无 |
| H07 | 数据库结构搜索 | 部分具备 | 当前连接对象名/字段名搜索；无注释/DDL/数据搜索 | `GlobalSearchDialog.vue`、`commands/search.rs` |
| H08 | 数据字典 / 数据库文档 | 部分具备 | 表/字段/主键/外键/索引/注释、笔记、DBML/Markdown/HTML | `DatabaseDocsDialog.vue`、`src/lib/database-docs.ts` |
| H09 | DBML / HTML / 图表导出 | 已具备 | DBML/Markdown/自包含 HTML、ER SVG | `DatabaseDocsDialog.vue`、`ErDiagram.vue` |

### 4.9 I. AI / MCP / CLI / Web / 插件

| ID | DBX 能力 | mydb 状态 | 关键差异 | mydb 对应模块 |
|---|---|---|---|---|
| I01 | AI Ask | 已具备 | 生成/解释/优化/修复 SQL、Redis/Mongo 命令、结果解读、错误诊断、计划分析、建表 | `AiSqlDialog.vue`、`src/lib/ai-*` |
| I02 | AI Agent | 缺失 | 无工具调用、无审批、无 Agent 循环 | 无 |
| I03 | AI 多供应商 / 多配置 | 部分具备 | Claude/OpenAI/DeepSeek/Ollama/自定义、模型列表、温度/超时/流式；无多配置管理、无 effort、无本地 CLI | `AiSettingsSection.vue`、`src/lib/ai-settings.ts` |
| I04 | AI 上下文 | 已具备 | schema/表/结果统计/计划/错误/样本行/发送预览；无 SQL 文件/附件 | `AiSqlDialog.vue`、`src/lib/ai-result-context.ts` |
| I05 | AI 指令 / 模板 / 技能 | 部分具备 | 按模式提示模板；无全局指令、无 SKILL.md/用户技能 | `AiSqlDialog.vue` |
| I06 | AI 富内容 | 部分具备 | 代码块渲染/复制；无图表、HTML 预览、推理展示 | `AiSqlDialog.vue` |
| I07 | AI 会话 / 历史 / 导出 | 部分具备 | 按标签/连接/库 localStorage 会话、20×20；无导出、无运行快照 | `src/lib/ai-session.ts` |
| I08 | AI 生产安全 | 部分具备 | 生成结果不自动执行、插入/替换 diff；无生产标记、无写审批 | `AiSqlDialog.vue`、`src/lib/text-diff.ts` |
| I09 | MCP Server | 缺失 | 无 MCP Server、无 MCP 策略/工具目录/审批/历史 | 无 |
| I10 | CLI | 缺失 | 无 CLI | 无 |
| I11 | Web 版 | 缺失 | 无 Web 后端/登录/API | 无 |
| I12 | Docker | 缺失 | 无 Docker 部署 | 无 |
| I13 | 插件运行时 | 缺失 | 无插件运行时/市场/沙箱 | 无 |
| I14 | 插件 SDK / 连接类型 / 文件系统 | 缺失 | 无插件 SDK/连接类型/FS provider | 无 |

### 4.10 J. 监控 / 权限 / 专用工作区

| ID | DBX 能力 | mydb 状态 | 关键差异 | mydb 对应模块 |
|---|---|---|---|---|
| J01 | MySQL 监控 | 部分具备 | 有版本/用户/连接数/库大小/QPS/缓存/Top 表；无完整 dashboard 布局/历史趋势 | `ServerActivityDialog.vue`、`commands/server.rs` |
| J02 | PostgreSQL 监控 | 部分具备 | 同上；无完整 dashboard/趋势 | `ServerActivityDialog.vue`、`server.rs` |
| J03 | OceanBase / Oracle / Xugu 监控 | 缺失 | 无对应驱动/面板 | 无 |
| J04 | 进程列表 / 终止会话 | 已具备 | 自动刷新、查看 SQL、终止会话 | `ServerActivityDialog.vue`、`server.rs` |
| J05 | 会话诊断 | 缺失 | 无等待事件/锁/诊断建议 | 无 |
| J06 | 用户 / 角色管理 | 部分具备 | 只读用户/角色、成员关系、当前库权限；无创建/编辑/删除用户 | `ServerUsersPanel.vue`、`server.rs` |
| J07 | 权限 / GRANT / REVOKE | 已具备 | MySQL/PG 全局/库/模式/表范围、白名单权限、只读拦截 | `ServerGrantDialog.vue`、`server.rs` |
| J08 | 计划任务 / 事件 | 缺失 | 无数据库 job/event 管理 | 无 |
| J09 | SQL Server Trace | 缺失 | 无 SQL Server 驱动/Trace | 无 |
| J10 | Redis 工作区 | 部分具备 | SCAN/类型/TTL/重命名/删除/命令/逻辑库/Cluster；无 pubsub/slowlog/dashboard/MONITOR/stream 消费组/分组/别名/JSON/编解码 | `RedisWorkspace.vue`、`commands/redis.rs` |
| J11 | MongoDB 工作区 | 部分具备 | 文档/筛选/投影/排序/分页/CRUD/聚合/GridFS/索引/用户/导入导出/shell；无 dump/restore、bucket 浏览、字段搜索 | `MongoWorkspace.vue`、`commands/mongo.rs` |
| J12 | Elasticsearch / Easysearch | 缺失 | 无 ES 驱动/工作区 | 无 |
| J13 | Meilisearch | 缺失 | 无 Meilisearch 驱动/工作区 | 无 |
| J14 | 向量数据库 | 缺失 | 无向量库驱动/工作区 | 无 |
| J15 | CouchDB | 缺失 | 无 CouchDB 驱动/工作区 | 无 |
| J16 | HBase | 缺失 | 无 HBase 驱动/工作区 | 无 |
| J17 | Dolt 版本控制 | 缺失 | 无 Dolt 驱动/版本控制 | 无 |
| J18 | Solr | 缺失 | 无 Solr 驱动/工作区 | 无 |
| J19 | Salesforce SOQL / OAuth | 缺失 | 无 Salesforce 驱动/OAuth/SOQL | 无 |
| J20 | DynamoDB PartiQL | 缺失 | 无 DynamoDB 驱动 | 无 |
| J21 | MQ 控制台 | 缺失 | 无 Kafka/RocketMQ/RabbitMQ/Pulsar 控制台 | 无 |
| J22 | MQTT | 缺失 | 无 MQTT 控制台 | 无 |
| J23 | 服务注册 / 配置 | 缺失 | 无 Nacos/Consul/ZooKeeper/etcd | 无 |
| J24 | 通用 KV / S3 / 文件系统 | 缺失 | 无 S3/K8s/LDAP/FS provider | 无 |

### 4.11 K. 设置 / 快捷键 / i18n / 主题 / 更新 / 诊断

| ID | DBX 能力 | mydb 状态 | 关键差异 | mydb 对应模块 |
|---|---|---|---|---|
| K01 | 设置中心 | 部分具备 | 主题/字号/运行范围/危险 SQL/格式化/版本；缺备份/隧道/快捷键/片段/同步/AI/MCP/更新/安全等标签 | `SettingsDialog.vue` |
| K02 | 设置搜索 | 缺失 | 无设置搜索 | 无 |
| K03 | 快捷键自定义 | 缺失 | 只有快捷键速查，不能改键 | `ShortcutHelpDialog.vue`、`src/lib/shortcuts.ts` |
| K04 | 主题 | 部分具备 | 浅/深/系统；无自定义主题、无编辑器主题库 | `src/lib/theme.ts`、`styles.css` |
| K05 | 字体 / 字号 / 行高 | 部分具备 | 编辑器字号；无字体族/行高/表格字体 | `SettingsDialog.vue` |
| K06 | 多语言 | 缺失 | 仅中文硬编码；无 i18n 框架/英文界面 | 全部组件 |
| K07 | 自动更新 | 缺失 | 只有 GitHub Release 安装包，无应用内检查/下载/安装 | `.github/workflows` |
| K08 | 更新日志面板 | 缺失 | 无应用内 changelog | 无 |
| K09 | 诊断 / 支持信息 | 部分具备 | 有错误提示/连接测试；无进程内存/支持信息/日志/崩溃恢复面板 | 无 |
| K10 | 云同步设置 | 缺失 | 无云同步 | 无 |
| K11 | 安全 / 密码 / 加密 / 迁移 | 部分具备 | 钥匙串、只读、危险 SQL；无配置加密、无数据安全迁移 | `keychain.rs`、`db/sql_guard.rs` |
| K12 | 首页模式 / 隐私 | 部分具备 | 只有工作区概览，无介绍模式 | `HomeView.vue` |

### 4.12 差距统计

| 分类 | 已具备 | 部分具备 | 缺失 | 不做 | 小计 |
|---|---:|---:|---:|---:|---:|
| A 连接与驱动 | 0 | 11 | 5 | 0 | 16 |
| B 工作台 / 首页 / 搜索 / 标签 / 布局 | 4 | 5 | 4 | 1 | 14 |
| C 对象树与对象管理 | 2 | 8 | 4 | 0 | 14 |
| D SQL 编辑器与查询 | 4 | 14 | 6 | 0 | 24 |
| E 结果网格 | 8 | 13 | 3 | 0 | 24 |
| F 表数据编辑与结构设计 | 4 | 9 | 3 | 0 | 16 |
| G 导入导出 / 备份 / 传输 / 对比 | 1 | 9 | 6 | 0 | 16 |
| H ER / 血缘 / 依赖 | 2 | 3 | 4 | 0 | 9 |
| I AI / MCP / CLI / Web / 插件 | 2 | 5 | 7 | 0 | 14 |
| J 监控 / 权限 / 专用工作区 | 2 | 5 | 17 | 0 | 24 |
| K 设置 / 快捷键 / i18n / 主题 / 更新 / 诊断 | 0 | 6 | 6 | 0 | 12 |
| **合计** | **29** | **88** | **65** | **1** | **183** |

### 4.13 差距结论

1. **mydb 的强项集中在“日常 SQL + 表数据 + AI”**：结果网格、表数据编辑、结构同步、数据同步、备份计划、AI 上下文与结果解读都已超过“雏形”，不是缺口重点。
2. **最大缺口不是单个功能，而是“广度”**：100+ 驱动、MQ/中间件、专用数据库、Web/CLI/MCP/插件、i18n、PL/SQL 调试器，任何一项都不是一个批次能解决。
3. **第二类缺口是“深度工作流”**：查询结果直接编辑、WHERE 批量更新、复制格式、单元格二进制/Hex、全局搜索、对象依赖/血缘、备份恢复、结构/数据对比升级。这些直接提升日常效率，适合 P0/P1。
4. **第三类缺口是“安全与平台”**：生产保护、临时写解锁、配置加密、自动更新、诊断、云同步。它们不直接产生新功能，但决定能否放心用于生产。
5. **明确不做**：B-13 工具栏自定义与 mydb 已移除工具栏的决策冲突；不要因为 DBX 有就重新引入。

---

## 5. 完整对齐路线图

### 5.1 排期原则

1. **先补日常高频、低风险、纯前端可交付的项**；驱动、平台、运行时类能力一律单独立项。
2. **每批 3–6 项，最多 5 项并行**；每项必须有可验收的用户行为，不以「代码写完」为完成。
3. **优先复用 mydb 已有后端命令与数据模型**；新增 Rust 命令必须同时考虑只读拦截、取消、超时、错误文案与真实驱动回归。
4. **不做“为了像 DBX 而像 DBX”**：交互可以借鉴，视觉与命名保持 mydb 自己的风格；不引入 shadcn-vue/Tailwind/Pinia 作为默认方案。
5. **每批结束更新 `CHANGELOG.md` 的 `[Unreleased]`**；本文件只规划，不代替 CHANGELOG。

### 5.2 P0 批次（5 项，约 7 个会话）

| 顺序 | 编号 | 标题 | 预估 | 主要依赖 | 验收要点 | 建议改动模块 |
|---|---|---:|---|---|---|---|
| 1 | P0-1 | 结果网格与表数据高级复制（Copy Extractor） | 1 | `ResultGrid.vue`、`TableDataView.vue`、`clipboard.ts`、`row-copy.ts`、`sql-literal.ts` | 12+ 格式、配置持久化、Smart Copy、HTML/TSV/CSV/SQL 可粘贴、NULL/引号/Unicode 正确 | 新增 `src/lib/copy-extractor.ts`、`CopyExtractorDialog.vue`；改两个网格与剪贴板封装 |
| 2 | P0-2 | 单元格详情增强（JSON 树 / Hex / 编码 / 图片 / HTML） | 1.5 | `CellValueDialog.vue`、`RowDetailPanel.vue`、驱动二进制值 | JSON 折叠/路径复制、Hex 分块、编码切换、图片/WKT 预览、HTML 沙箱、二进制下载不阻塞 | 新增 `JsonTree.vue`、`HexViewer.vue`、`cell-detail.ts`；可选 Rust `read_cell_value` |
| 3 | P0-3 | SQL 格式化器对齐（配置 / 预览 / 导入导出 / 方言） | 1 | `src/lib/sql-format.ts`、`SqlEditor.vue`、`SettingsDialog.vue` | 15+ 选项、JSON 导入导出、实时预览、方言选择、过程体保护、保存时格式化 | 扩展 `sql-format.ts`、重写 `SqlFormatSettingsDialog.vue`、接入 `SqlEditor.vue` |
| 4 | P0-4 | 全局搜索工作台 v1（跨连接对象 / 字段 / 注释 / 文件 / 命令） | 2 | `GlobalSearchDialog.vue`、`CommandPalette.vue`、`commands/search.rs`、`App.vue` 对象索引 | 三栏、类别、过滤语法、预览、最近目标、跨已加载连接、Enter 打开、不自动执行 SQL | 重写 `GlobalSearchDialog.vue`、新增 `src/lib/search-index.ts`、扩展 `search.rs`、接入 `App.vue` |
| 5 | P0-5 | 表数据导入向导增强（多文件 / 编码 / 行范围 / 模板 / 建表） | 1.5 | `ImportWizardDialog.vue`、`commands/import_wizard.rs`、`types.ts`、`api.ts` | 多文件批量、UTF-8/GBK/UTF-16、行范围、映射模板、逐文件状态、取消、失败汇总 | 扩展 `ImportOptions`、`import_wizard.rs`、对话框；新增 `import-templates.ts` |

**P0 完成定义**：五项全部通过 `npm run check`；涉及 Rust 的项通过 `cargo test --manifest-path src-tauri/Cargo.toml`；手工在 SQLite + MySQL + PostgreSQL 上各验证一次（P0-2 另验 Redis/Mongo 文本值不回归）；`CHANGELOG.md` 的 `[Unreleased]` 各一条。

### 5.3 P1 批次（6 项，约 13.5 个会话）

| 顺序 | 编号 | 标题 | 预估 | 主要依赖 | 验收要点 | 建议改动模块 |
|---|---|---:|---|---|---|---|
| 1 | P1-1 | 查询结果直接编辑（单表安全编辑） | 3 | `QueryWorkspace.vue`、`ResultGrid.vue`、`commands/query.rs`、`db/sql_guard.rs`、元数据 | 单表 SELECT 可编辑；JOIN/聚合/CTE 只读并说明原因；PK/rowid/ctid 定位；SQL 预览；事务提交；刷新只改受影响行；只读/生产拦截 | 新增 `query-editability` 前后端、复用 `TableDataView` 待提交模型、扩展 `ResultGrid` |
| 2 | P1-2 | 按 WHERE 批量更新 + 待提交差异预览 | 1.5 | `TableDataView.vue`、`apply_table_changes`、`build_conditional_update` | MySQL/PG/SQLite 按 WHERE 更新所有匹配行；预览 SQL 与影响行数；事务/回滚；只读拦截；差异逐单元格高亮 | 新增 `BulkUpdateDialog.vue`、扩展 `commands/data.rs`、`ChangePreviewDialog.vue` |
| 3 | P1-3 | SQL 文件面板 + 保存 SQL 库 | 2.5 | `commands/script.rs`、`SqlFileExecuteDialog.vue`、localStorage/文件系统 | 文件树、打开/保存/另存、书签、内容搜索、外部变更提示、多文件会话、保存 SQL 库/文件夹 | 新增 `SqlFilePanel.vue`、`SavedSqlPanel.vue`、`saved-sql.ts`；扩展 Tauri fs 命令 |
| 4 | P1-4 | 查询历史保留策略 + 片段加密/搜索 | 1 | `commands/history.rs`、`src/lib/sql-snippets.ts`、`SettingsDialog.vue` | 历史保留 100/500/1000/不限；超限清理；片段搜索/批量删除/口令加密导入导出 | 扩展 `history.rs`、`sql-snippets.ts`、设置页 |
| 5 | P1-5 | 数据库内容/结构搜索 | 2.5 | `commands/search.rs`、`DatabaseSearchPanel` 无、驱动 SQL | 选择表/全部表、数据/结构范围、每表 limit、批量、进度、取消、结果跳转 | 新增 `DatabaseSearchDialog.vue`、`database-search.ts`、扩展 `search.rs` |
| 6 | P1-6 | 对象依赖 + 字段血缘基础 | 3 | 元数据、`get_object_ddl`、视图/例程 SQL 解析 | 依赖/被依赖对象；字段来源（FK/视图 SELECT/例程参数）；置信度；点击跳转；不做完整 SQL 血缘 | 新增 `ObjectDependenciesPanel.vue`、`FieldLineageDialog.vue`、`commands/lineage.rs` |

### 5.4 P2 批次（6 项，约 15.5 个会话）

| 顺序 | 编号 | 标题 | 预估 | 主要依赖 | 验收要点 | 建议改动模块 |
|---|---|---:|---|---|---|---|
| 1 | P2-1 | 连接安全与导入（加密 / 多工具 / SSH Profile / 生产保护） | 2 | `ConnectionTransferDialog.vue`、`storage.rs`、`ssh.rs`、`connections.rs` | AES-GCM 口令导出/导入；DataGrip/SQLark/RDM 导入；SSH 共享 Profile/固定端口；生产标记写确认 | `ConnectionTransferDialog.vue`、新增 `crypto.ts`/Rust 加密、`TunnelProfileManager.vue`、`ProductionBadge` |
| 2 | P2-2 | 结构与数据对比升级 | 4 | `SchemaSyncDialog.vue`、`DataSyncDialog.vue`、`commands/sync.rs`、`data_sync.rs` | 跨方言字段映射、重命名检测、依赖顺序、影响报告；数据多表/键列/忽略列/字段映射 | 扩展 `sync.rs`/`data_sync.rs`、新增 `diff-plan.ts`、对比 UI |
| 3 | P2-3 | 备份恢复与外部备份导入 | 3 | `commands/backup.rs`、`script.rs`、`mongo.rs`、SQLite backup | SQL 恢复、SQLite backup/restore、Mongo dump/restore、Navicat nb3 导入、历史标签、失败可恢复 | 扩展 `backup.rs`、新增 `restore.rs`、`RestoreDialog.vue` |
| 4 | P2-4 | 服务器监控与权限扩展 | 3 | `ServerActivityDialog.vue`、`commands/server.rs`、用户/角色命令 | MySQL/PG dashboard、会话诊断、用户创建/编辑/删除、数据库 job/event | 扩展 `server.rs`、拆分 `ServerDashboard.vue`、`SessionDiagnostics.vue`、`UserAdmin.vue` |
| 5 | P2-5 | Redis 工作区增强 | 2 | `RedisWorkspace.vue`、`commands/redis.rs` | Pub/Sub、Slowlog、Dashboard、MONITOR、Stream 消费组、键分组、JSON 编辑 | 扩展 `redis.rs`、新增面板组件 |
| 6 | P2-6 | 结果生命周期（归档 / 自动刷新 / 快照） | 1.5 | `pinned-results.ts`、`QueryWorkspace.vue`、`ResultGrid.vue` | 结果归档导出/导入、自动刷新、网格快照、固定结果保留策略 | 新增 `result-archive.ts`、扩展 `QueryWorkspace.vue`/`ResultGrid.vue` |

### 5.5 单独立项（不要塞进近期批次）

| 编号 | 工程 | 内容 | 预估会话 | 为什么单独立项 |
|---|---|---|---:|---|
| S1 | 驱动矩阵与 Agent/JDBC 运行时 | 100+ 连接类型、54 Agent、JRE 管理、驱动商店、离线包 | 20–40 | 新运行时、驱动许可、打包体积、跨平台 JRE、安全面 |
| S2 | MCP Server | 本地/HTTP、连接白名单、三级权限、工具目录、审批、历史 | 10–20 | 新协议、新进程、安全模型、与桌面/CLI/Web 共享 |
| S3 | CLI | 连接/查询/JSON/agent skill/深链 | 5–10 | 新发布物、脚本接口、与桌面存储共享 |
| S4 | Web 版 / Docker | Web 后端、登录/密码/会话/API、容器、反代 | 15–30 | 服务端架构、认证、部署、与桌面数据同步 |
| S5 | 插件平台 / SDK / 市场 | `.dbxp`、签名、沙箱、sidecar、Rust/Go/TS SDK、仓库 | 30–60 | 新生态、供应链安全、版本兼容、商店运营 |
| S6 | i18n（14 语言） | vue-i18n 或自研、字符串抽取、翻译、日期/数字、RTL | 10–20 | 全量字符串抽取、持续翻译、UI 回归 |
| S7 | PL/SQL 调试器 | 断点、变量、栈、步进、编译、恢复、Oracle 家族 | 15–30 | 协议复杂、Oracle 专有、真实环境回归 |
| S8 | MQ / 中间件套件 | Kafka/RocketMQ/RabbitMQ/Pulsar/MQTT/Nacos/Consul/ZK/etcd | 20–40 | 每个都是独立协议与运维模型 |
| S9 | 专用数据库工作区 | ES/Meili/向量/CouchDB/HBase/Dolt/Solr/Salesforce/DynamoDB | 30–60 | 每个驱动/工作区都是一个小产品 |
| S10 | AI Agent + 工具审批 + 技能 | 工具调用、多轮、审批、运行状态、SKILL.md | 10–20 | 安全、成本、可解释性、与 MCP 联动 |
| S11 | 云同步 / 数据安全迁移 | WebDAV/S3/Snippet 同步、敏感数据扫描/脱敏/迁移 | 15–25 | 加密、冲突、凭据、合规 |
| S12 | 完整字段血缘 / 影响分析 | 视图/例程/查询历史、置信度、影响报告 | 10–20 | SQL 解析深度、跨库依赖、性能 |

### 5.6 明确不做 / 暂不做

| 项 | 决定 | 理由 |
|---|---|---|
| B-13 工具栏自定义 | 不做 | mydb 已按用户决策移除整行应用工具栏；重新引入会与现有标题栏/菜单冲突 |
| 100+ 驱动原生移植 | 暂不做 | 与轻量定位冲突；按真实用户需求逐个加驱动，优先国产库/分析库 |
| 默认内置 JRE / Java Agent | 暂不做 | 体积、许可、安全、跨平台维护成本高；如做必须单独立项 |
| DBX 品牌 / Logo / 截图 / 赞助商素材 | 禁止复制 | Apache-2.0 不授予商标权；素材可能另有版权 |
| 14 语言全量人工翻译 | 暂不做 | 先做 i18n 框架 + 中英，其他语言社区/机器翻译后校对 |
| 插件市场 / Web / Docker / MCP / CLI 进入近期批次 | 不做 | 都是平台级工程，单独立项 |
| 复杂 BI / 报表引擎 | 不做 | mydb 已有数据集 + HTML 报表；不引入 PDF/调度/图表引擎 |
| MongoDB 事务 / 分片写命令 | 暂不做 | 现有边界明确，风险高；专项评估后再做 |
| 物理备份 / PITR | 暂不做 | 依赖原生工具与运维环境；P2 只做逻辑恢复与外部导入 |
| 遥测 / 使用统计 | 不做 | 与本地优先、隐私友好的定位冲突 |

### 5.7 如果只能做前 5 项（推荐顺序）

| 顺序 | 项 | 理由 | 风险 |
|---:|---|---|---|
| 1 | P0-1 高级复制 | 每天复制结果到 Excel/SQL/文档；纯前端、可快速验收 | 低 |
| 2 | P0-2 单元格详情 | 排障看 JSON/大文本/二进制；提升数据可信度 | 低–中（二进制需后端） |
| 3 | P0-3 SQL 格式化器 | 每条 SQL 都受益；配置可分享 | 低 |
| 4 | P0-4 全局搜索 | 跨连接找对象/字段，减少翻树；价值最高但工作量最大 | 中 |
| 5 | P0-5 导入增强 | Excel/CSV 批量入仓；业务数据入口 | 中 |

**如果只能做一项**：P0-1。**如果只能做两项**：P0-1 + P0-2。**如果只能做三项**：P0-1 + P0-2 + P0-3。第四项开始按团队痛点选择：找对象多就 P0-4，导数据多就 P0-5。

---

## 6. 第一批 3–5 项 ready-to-code 细化

> 本节是「可以直接开工」的粒度：用户场景、交互、DBX 复用文件、mydb 改动文件、实施步骤、验收步骤、风险。仍然只写文档，不改代码。所有路径以 2026-11-30 工作区为准；实现前先 `git status` 核对是否有其他入口的改动。

### 6.1 P0-1 结果网格与表数据高级复制（Copy Extractor）

- **实施状态**：已完成（2026-11-30），23/23 格式与 DBX 清单一致；`npm run check` / `npm run build` 通过；表数据 SQL UPDATE / DELETE 的右键复制仍需真实表手工点选验收。
- **优先级**：P0
- **预估**：1 个开发会话
- **依赖**：`ResultGrid.vue`、`TableDataView.vue`、`src/lib/clipboard.ts`、`src/lib/row-copy.ts`、`src/lib/sql-literal.ts`、`src/lib/result-export.ts`
- **去重关系**：扩展现有右键“复制单元格/整行/列名/全部 TSV/JSON”，不重复 B-02 导出、不重复 G-01 导出；复制不写数据库、不写历史。

#### 用户场景

用户在查询结果里筛出一批订单，想分别粘贴到 Excel（TSV/HTML 表格）、Markdown 周报、`WHERE id IN (...)`、`INSERT INTO ...`、JSON 测试夹具、DbUnit/PHP 测试数据。现在只能复制 TSV 或整行 JSON，格式固定、NULL/引号/表头不可控，常常要手工再加工。

#### 交互

1. 结果网格 / 表数据工具栏增加“复制为”下拉：显示当前默认格式，右侧齿轮打开“配置数据提取器…”。
2. 右键菜单增加“复制为”子菜单：`Smart Copy`、`TSV`、`TSV（含表头）`、`CSV`、`CSV（含表头）`、`JSON 数组`、`JSON Lines`、`单行`、`SQL IN 列表`、`SQL INSERT`、`SQL UPDATE`、`SQL DELETE`、`WHERE 条件`、`Markdown 表格`、`HTML 表格`、`XML`、`DbUnit Flat XML`、`PHP 数组`。
3. “配置数据提取器…”：左侧格式列表，右侧参数；保存后成为默认复制格式；取消不保存；“恢复默认”只恢复格式清单，不改参数。
4. “高级复制…”：一次性选择格式与参数，点“复制”立即写入剪贴板，不改默认值；预览默认收起。
5. Smart Copy 规则：
   - 单选一列：按默认单列格式（原始/TSV/CSV/单行/SQL IN/JSON/JSON Lines）拼接；
   - 多选单元格/行/列：按二维表格式输出；
   - 有表头时按当前可见列名，尊重列顺序与隐藏列。
6. 参数 v1：
   - 分隔符（列/行）、NULL 文本、引号策略（always/minimal/never/strings/all-but-numbers/all-including-nulls）、是否引用数字字符串；
   - 表头位置（无/顶部/底部）、表头格式（名称/注释/两者）、大小写；
   - 公式防护、换行替代串、数组括号、数字格式（继承/原生/显示）；
   - SQL：是否跳过计算列/生成列、INSERT 模式（普通/REPLACE）、主键模式（包含/排除生成/排除全部）、是否带库名、是否引用标识符、时间格式；
   - JSON：pretty、camelCase、单列 values-only；
   - DbUnit：表名、大小写、NULL 标记；PHP：数组语法、引号、日期 ISO、行分隔符、变量名。
7. 默认配置写 `localStorage` `mydb.copyExtractor.v1`；按连接驱动记录标识符引用风格；不写 `connections.json`。

#### 复用的 DBX 文件 / 模块

| DBX 文件 | 复用方式 | 说明 |
|---|---|---|
| `apps/desktop/src/lib/dataGrid/dataGridCopyExtractor.ts` | **直接移植 + 改类型** | 23 种 extractor ID、选项 schema、默认值、数据库禁用规则（Neo4j/TDengine/Mongo 限制可裁剪） |
| `apps/desktop/src/components/grid/DataGridExtractorDialog.vue` | **交互参考 + 重写** | 左侧格式、右侧参数、保存/取消/恢复默认、高级复制；不复制 shadcn/Tailwind 结构 |
| `apps/desktop/src/components/grid/DataGridCopyFormatControl.vue` | **交互参考** | 默认格式下拉 + 齿轮入口 |
| `docs/data-grid-copy-formats.md` | **行为规格** | 格式定义、值表现、NULL/引号/公式防护规则 |
| `apps/desktop/src/lib/dataGrid/dataGridClipboard.ts` | **参考** | 剪贴板写入与 HTML 双写 |

#### mydb 侧改动文件

- 新增 `src/lib/copy-extractor.ts`：类型、默认值、格式注册表、`buildCopyText(input)`、`buildHtmlTable`、`buildSqlInsert/Update/Delete/InList/Where`、`smartCopy`。
- 新增 `src/components/CopyExtractorDialog.vue`：配置与高级复制；使用 mydb 自定义 CSS，不引入 UI 库。
- 修改 `src/components/ResultGrid.vue`：
  - 替换 `copySelection`（约 899 行）、`copyCell` / `copyDisplayCell` / `copyRow` / `copyColumnName` / `copyAsJson` / `copyAll`（约 1530–1622 行）为统一 extractor；
  - 右键菜单（约 1981–2109 行）增加“复制为”子菜单；工具栏复制按钮（约 2250 行）接入默认格式；
  - 传入列类型/表名（结果没有表名时 SQL 格式禁用或要求用户填写）。
- 修改 `src/components/TableDataView.vue`：右键“复制为”子菜单、工具栏入口；传入 `connectionId`、`database/schema`、`table`、`primaryKey`、列类型，供 SQL INSERT/UPDATE 使用。
- 修改 `src/lib/clipboard.ts`：新增 `writeClipboardHtml(html, text)`，优先 `@tauri-apps/plugin-clipboard-manager` 的 `writeHtml`，失败降级 `writeClipboard(text)`。
- 复用 `src/lib/row-copy.ts`、`src/lib/sql-literal.ts`、`src/lib/result-export.ts` 的 CSV/Markdown/SQL 构建逻辑，避免重复实现。
- 修改 `src/styles.css`：对话框与子菜单样式。
- 不改 Rust。

#### 实施步骤

1. 定义 `CopyExtractorId`、`CopyExtractorOptions`、`CopyInput`（columns/rows/driver/table/primaryKey/selectionKind）；从 DBX 移植 23 个 ID，v1 先实现 12 个，其余保留枚举但 UI 标记“即将支持”或直接隐藏。
2. 实现纯函数：值字符串化（NULL/数字/布尔/对象/数组/二进制占位）、DSV 引号、HTML 转义、SQL 字面量、标识符引用、行/列选择。
3. 实现 Smart Copy：单列 vs 二维表；默认格式与单列格式；表头与行号。
4. 实现 `CopyExtractorDialog.vue`：格式列表、动态参数面板、预览（可选）、保存/取消/恢复默认、高级复制。
5. 接入 `ResultGrid.vue` / `TableDataView.vue` 的右键与工具栏；保持现有快捷键行为：默认复制使用保存的默认格式，`Cmd/Ctrl+C` 不再固定 TSV。
6. 加入大选区保护（沿用 50,000 单元格 / 10 MB 限制）；HTML 写入失败时提示并降级。
7. `npm run check`；在 SQLite/MySQL/PG 上手工验收。

#### 验收步骤

1. 3×3 选区分别复制为 TSV、CSV（含/不含表头）、HTML、Markdown、JSON 数组、JSON Lines、SQL IN、INSERT、UPDATE、DELETE、WHERE，逐字符比对预期；NULL、空串、单引号、双引号、反斜杠、制表符、换行、中文、emoji、数字字符串。
2. 单选一列复制为单行/IN/JSON values-only；多选不连续单元格时按矩形或按选中集合输出，行为在 UI 明示。
3. MySQL 用反引号、PG/SQLite 用双引号；表数据 SQL 带库/schema/表名；结果没有表名时要求填写或禁用；生成 SQL 不自动执行。
4. 保存默认格式后重启恢复；配置对话框取消不改变默认；高级复制不改变默认。
5. 粘贴到 Excel/Numbers（TSV 或 HTML）、VS Code（Markdown）、数据库控制台（SQL）、浏览器（HTML 表格）各一次。
6. 选区超过 50,000 单元格或 10 MB 时拒绝并提示；复制过程不冻结 UI。
7. 现有“复制单元格/整行/列名/全部”快捷键不回归；只读连接可复制；不写历史、不写数据库。
8. `npm run check` 通过。

#### 风险与回退

- **HTML 剪贴板在 WKWebView 不稳定**：失败时降级纯文本并在 toast 说明；不阻塞复制。
- **SQL 生成跨驱动错误**：复用 `sqlLiteral` / `quoteIdentifier`，加驱动矩阵手工用例；生成 SQL 永远不自动执行，风险可控。
- **选项过多导致 UI 复杂**：v1 只暴露 12 个格式与 10 个高频参数，其余放“高级”；不做格式搜索。
- **大结果内存**：复制只处理选区，限制 50,000 单元格 / 10 MB；不做全结果复制（导出走 E16）。
- **回退**：新增 lib/dialog 可独立删除；网格只替换复制函数，保留旧函数作为 fallback 一个版本。

---

### 6.2 P0-2 单元格详情增强（JSON 树 / Hex / 编码 / 图片 / HTML / 大值）

- **实施状态**：前端 + 后端已完成（2026-11-30）：JSON 树 / Hex / 编码 / 图片 / HTML 与表数据按主键读取原始字节、下载均已接入；SQLite 驱动单测覆盖字节偏移与文本读取，MySQL / PostgreSQL 实现已编译接入；图片 / HTML 标签仍待 dev 版逐一手工点选验收。
- **优先级**：P0
- **预估**：1.5 个开发会话（纯前端 1；二进制后端 +0.5）
- **依赖**：`CellValueDialog.vue`、`RowDetailPanel.vue`、`ResultGrid.vue`、`TableDataView.vue`；可选 `src-tauri/src/commands/query.rs`、`db/driver.rs`、`db/mysql.rs`、`db/postgres.rs`、`db/sqlite.rs`
- **去重关系**：扩展现有“查看值…”；不重复 E-02 行详情、不重复 H-05 列剖析；大字段下载是新增。

#### 用户场景

用户遇到 JSONB 嵌套配置、几 MB 的文本、BLOB 图片、`bytea`、WKT 几何、HTML 片段，当前对话框只能 pretty JSON / 原文 / 另存为；BLOB 只显示 `<BLOB n bytes>`，看不到内容，也不能下载。排障时需要折叠 JSON、复制路径、按编码解码文本、查看十六进制、预览图片或 HTML。

#### 交互

1. 双击单元格或右键“查看值…”打开详情对话框；标题显示列名、行号、类型、大小；左侧/顶部 Tab：
   - **文本**：格式化/原始、自动换行、编码选择（UTF-8/UTF-16LE/UTF-16BE/GBK/Latin-1）、字符数/字节数；
   - **JSON**：树形折叠、搜索键、复制路径/值/整棵 JSON、格式化/压缩；
   - **Hex**：16 字节/行，偏移 + 十六进制 + ASCII；大值分块加载；
   - **图片**：data URI / http(s) URL / 二进制图片类型预览，缩放/适应；
   - **HTML**：沙箱 iframe 预览，禁止脚本/外链；
   - **几何**：WKT/WKB 画布预览（可选）。
2. 操作：复制当前视图/原始值、另存为文件、二进制下载、导入到表（仅表数据且有 PK 时）。
3. 二进制下载/导入只在能确定表、列、主键（或 rowid/ctid）时开放；查询结果没有表身份时只读预览，不下载原始二进制（可提示“从表数据打开以获取原始字节”）。
4. 大值阈值：预览 2 MB；超过走分块读取（64 KB/块），Hex 只加载当前窗口附近；不把完整 BLOB 放进查询结果 JSON。

#### 复用的 DBX 文件 / 模块

| DBX 文件 | 复用方式 | 说明 |
|---|---|---|
| `apps/desktop/src/components/grid/DataGridCellDetailDialog.vue` | **交互参考 + 重写** | Tab、元数据、复制、下载、导入、JSON 格式化、word wrap |
| `DataGridCellDetailHexViewer.vue` | **直接移植** | 偏移/Hex/ASCII 三列布局与分页数据模型 |
| `DataGridCellDetailTextPreview.vue` | **直接移植 + 改类型** | 编码选择、字节数、HTML 预览、错误文案 |
| `DataGridCellDetailHeader.vue`、`DataGridCellDetailPanel.vue` | **参考** | 头部/面板布局 |
| `lib/dataGrid/binaryHexViewer.ts` | **直接移植** | 行构建、偏移、ASCII |
| `lib/dataGrid/binaryCellDownload.ts` | **移植 + 适配** | 编码、二进制判定、下载模式 |
| `lib/dataGrid/cellDetailPresentation.ts`、`cellImageUrl.ts`、`cellExternalUrl.ts`、`geometryPreview.ts` | **直接移植** | 值展示、图片 URL、外部链接、WKT 画布 |
| `components/common/JsonTree.vue` + `lib/common/safeHtmlPreview.ts` | **直接移植/改写** | JSON 树与安全 HTML 预览 |
| `DataGrid.vue` 的 `read_large_value_chunk` / `download_large_value` 调用 | **参考** | 分块读取/下载协议 |

#### mydb 侧改动文件

- 重写/扩展 `src/components/CellValueDialog.vue`：Tabs、详情模型、复制/下载/导入、编码、Hex、图片、HTML。
- 新增 `src/components/JsonTree.vue`、`src/components/HexViewer.vue`、`src/components/ImagePreview.vue`。
- 新增 `src/lib/cell-detail.ts`（值分类、大小、编码、MIME、二进制判定）、`src/lib/binary-view.ts`（Hex/ASCII/分块）、`src/lib/safe-html.ts`（沙箱）。
- 修改 `src/components/ResultGrid.vue`、`src/components/RowDetailPanel.vue`、`src/components/TableDataView.vue`：传入列类型、表身份、PK、rowid/ctid；结果网格无表身份时禁用下载/导入。
- 可选后端：新增 `src-tauri/src/commands/query.rs::read_cell_value`（参数：connectionId、table、database/schema、column、pk JSON、offset、length），`db/driver.rs` 增加 `read_cell_bytes` 默认实现，MySQL/PG/SQLite 实现；`src-tauri/src/lib.rs` 注册；`src/lib/api.ts` 包装；`src/lib/types.ts` 增加返回类型。
- 修改 `src/styles.css`。
- 不改数据库结构；读取二进制不触发 `ensure_writable`，导入才校验只读。

#### 实施步骤

1. 前端先做纯展示 v1：值分类、JSON 树、编码预览（字符串）、HTML 沙箱、图片 URL/data URI、WKT；BLOB 占位仍只显示大小。
2. 增加详情模型与 Tab；接入 ResultGrid / TableDataView / RowDetailPanel；保持 Esc/焦点/暗色主题。
3. 做 Hex 视图（字符串与 `0x...` 十六进制值），加入大值分块与窗口化。
4. 后端二进制：`read_cell_value` 按表 + PK 读取原始字节；MySQL BLOB/BINARY、PG BYTEA、SQLite BLOB 分别实现；限制 2 MB 预览、下载流式。
5. 二进制下载：保存对话框 + 原子写；导入：生成参数化 UPDATE/INSERT，二次确认，只读拦截。
6. 验收与回归。

#### 验收步骤

1. JSON 嵌套 1,000 节点：展开/折叠、搜索键、复制路径/值、格式化/压缩，滚动不卡；非法 JSON 回退原文并提示。
2. 1 MB 文本：编码切换 UTF-8/GBK/UTF-16 正确；字符数/字节数准确；HTML 预览不执行脚本、不加载外链。
3. 图片 data URI / http(s) URL 预览；无法加载时显示错误，不崩溃。
4. Hex：1 KB 与 1 MB 值；偏移/Hex/ASCII 对齐；滚动分块；空值提示。
5. 表数据 BLOB 下载：文件大小/哈希与数据库一致；取消/失败不留半文件；只读连接可下载、不可导入。
6. 查询结果无表身份时不显示下载/导入；提示从表数据打开。
7. 键盘 Esc/方向键、暗色/浅色、窄窗口可用；复制/另存为不回归。
8. `npm run check`；涉及 Rust 时 `cargo test --manifest-path src-tauri/Cargo.toml`。

#### 风险与回退

- **二进制读取绕过只读**：读取只读允许；导入/写入必须 `ensure_writable`；命令层不暴露任意文件路径。
- **敏感数据**：预览不写日志、不写历史；复制/下载由用户主动触发；不自动外发。
- **大值内存**：预览 2 MB、分块 64 KB、下载流式；超限提示用导出/原生工具。
- **驱动差异**：MySQL `BLOB`、PG `BYTEA`、SQLite `BLOB` 分别测试；图片 MIME 只按扩展名/魔数做提示，不做完整嗅探。
- **回退**：前端增强可独立保留；后端子命令可移除，前端回退到占位显示。

---

### 6.3 P0-3 SQL 格式化器对齐（配置 / 预览 / 导入导出 / 方言）

- **实施状态**：已完成 sql-formatter 原生能力（2026-11-30）：14 个选项、表单 / JSON 配置、方言预览、导入 / 导出 / 复制 / 恢复默认、v1 迁移与保存时格式化；DBX 自研布局引擎（逗号位置、列表对齐、FROM 布局、自定义规则、过程体保持）尚未实现，UI 已标注为后续范围。
- **优先级**：P0
- **预估**：1 个开发会话
- **依赖**：`src/lib/sql-format.ts`、`src/components/SqlEditor.vue`、`src/components/SqlFormatSettingsDialog.vue`、`src/components/SettingsDialog.vue`、`sql-formatter`（已有）
- **去重关系**：扩展现有格式化/压缩；不重复 B-01 补全、不重复 G-05 静态检查；格式化不执行 SQL、不写历史。

#### 用户场景

团队对 SQL 风格有约定（关键字大写、逗号前置/后置、JOIN 换行、表达式宽度、列表对齐）。当前 mydb 只有关键字大小写、缩进、语句间空行、保留注释四个选项，配置不能分享，不能预览，也不能按方言格式化。用户希望把配置导出成 JSON 发给同事，或在设置里实时看到格式效果。

#### 交互

1. 设置中心“SQL 格式化”入口打开面板；面板顶部“表单 / JSON”切换。
2. 表单分组：
   - 大小写：关键字、函数、数据类型、标识符；
   - 缩进：空格/制表符、宽度、缩进风格（标准/表格左/表格右）；
   - 布局：DBX/经典、逻辑运算符换行（前/后/同行）、逗号位置（后/前）、FROM 布局、表达式宽度、语句间空行、保留空行、密集运算符、分号换行；
   - 列表：SELECT/INSERT/UPDATE 列表布局、续行对齐、空行模式；
   - DML/条件：SELECT 别名对齐、UPDATE 赋值对齐、短语句折叠、WHERE/JOIN ON/其他表达式逻辑运算符；
   - 自定义规则：列表布局、DML、条件规则；过程体保持基础格式。
3. 底部“格式化预览”：方言选择（MySQL/PostgreSQL/SQLite/通用）、预览 SQL 文本框、格式化结果；解析失败显示最后一次成功结果并提示。
4. 按钮：导入配置、导出配置、复制 JSON、恢复默认；导入/导出走 Tauri 文件对话框；JSON 校验失败给出行列与原因。
5. 编辑器格式化/压缩作用于选区或光标语句；设置“保存时格式化”后，保存 SQL 文件前先格式化（失败则提示并保留原文）。
6. 保护：含 `DELIMITER`、过程/函数/触发器体、超过 100 KB 时拒绝，提示拆分或只选过程体内 SQL。

#### 复用的 DBX 文件 / 模块

| DBX 文件 | 复用方式 | 说明 |
|---|---|---|
| `apps/desktop/src/lib/sql/sqlFormatterConfig.ts` | **直接移植 + 精简** | 设置 schema、默认值、normalize、serialize/parse、版本迁移 |
| `apps/desktop/src/lib/sql/sqlFormatter.ts` | **参考 + 部分移植** | `formatSqlText` 的方言、保护、压缩、错误诊断；自定义布局引擎先不整体移植 |
| `apps/desktop/src/lib/sql/layout/*` | **参考/后续** | 自定义列表/条件布局；P0 先用 `sql-formatter` 内置能力 + 少量后处理 |
| `apps/desktop/src/components/editor/SqlFormatterSettingsPanel.vue` | **交互参考 + 重写** | 表单/JSON/预览/导入导出/恢复默认 |
| `apps/desktop/src/lib/sql/sqlFormatOnSave.ts` | **直接移植** | 保存时格式化 |
| `docs/content/docs/sql-formatter.mdx` | **行为规格** | 选项说明、方言、JSON 模式 |

#### mydb 侧改动文件

- 扩展 `src/lib/sql-format.ts`：
  - `SqlFormatOptions` 增加 case、indentStyle、layoutStyle、logicalOperatorNewline、commaPosition、fromClauseLayout、expressionWidth、listLayout、alignment、customRules、formatOnSave 等；
  - `DEFAULT_FORMAT_OPTIONS`、`normalizeFormatOptions`、`serializeFormatConfig`、`parseFormatConfig`；
  - `formatSql(text, driver, options)` 使用 `sql-formatter` 的 `format`，传入 language/options；保留 `compressSql` 与 `formatGuard`；
  - 迁移旧 key `mydb.editor.format.v1` 到 v2。
- 重写 `src/components/SqlFormatSettingsDialog.vue`：表单/JSON/预览/导入导出；不引入 UI 库。
- 修改 `src/components/SqlEditor.vue`：`formatSql()`（约 167–215 行）改为调用新 `formatSql`；读取连接驱动作为方言；`formatOnSave` 接入保存流程。
- 修改 `src/components/QueryWorkspace.vue`：格式化菜单/快捷键、busy/error 提示；预览不执行。
- 修改 `src/components/SettingsDialog.vue`：入口与说明。
- 修改 `src/styles.css`。
- 不新增依赖（`sql-formatter` 已在 `package.json`）。

#### 实施步骤

1. 定义 v2 配置 schema，保留旧字段兼容；默认值对齐 DBX 的直观默认（关键字大写、2 空格、标准缩进、逗号后置、逻辑运算符前置）。
2. 实现 `formatSql(text, driver, options)`：方言映射（mysql/postgresql/sqlite/generic）、tabWidth、keywordCase、linesBetweenQueries、expressionWidth、logicalOperatorNewline、commaPosition 等 `sql-formatter` 支持的选项；不支持的选项在 UI 标注“v2 后支持”或做后处理。
3. 实现 JSON 导入/导出/复制/恢复默认；校验版本、类型、非法值；保留未知字段用于向前兼容。
4. 实现预览：输入 SQL、选择方言、异步格式化、错误提示、防止竞态。
5. 编辑器接入：选区优先、否则光标语句；格式化失败保留原文；保存时格式化可关闭。
6. 验收。

#### 验收步骤

1. 同一段 SQL 在 MySQL/PostgreSQL/SQLite 下分别格式化，标识符/关键字/函数大小写与方言一致；预览结果与编辑器应用结果一致。
2. 导出 JSON → 修改 → 导入 → 预览/应用；非法 JSON/未知版本/错误类型被拒绝并给出可读错误；恢复默认生效。
3. 15 个核心选项逐项切换，预览/应用符合预期；不支持的选项不静默改变结果。
4. `DELIMITER`、`CREATE PROCEDURE`、`CREATE TRIGGER`、超过 100 KB 时拒绝并提示；只选过程体内 SQL 可格式化。
5. 选区格式化、当前语句格式化、整标签压缩；保存时格式化开关（开/关）行为正确；失败保留原文。
6. 重启后配置恢复；旧配置迁移不丢失；不执行 SQL、不写历史。
7. `npm run check` 通过。

#### 风险与回退

- **DBX 自定义布局引擎很重**：P0 不整体移植；先用 `sql-formatter` 能力，复杂列表/条件规则放 P2 或后续；UI 明确标注支持范围。
- **选项语义差异**：`sql-formatter` 版本升级可能改变输出；锁定 `package-lock.json`，加固定用例手工比对。
- **过程体保护误判**：沿用现有正则 + 用户选区；无法解析时拒绝而不是破坏 SQL。
- **回退**：保留旧 `SqlFormatOptions` 读取与旧对话框一个版本；新配置解析失败回退默认。

---

### 6.4 P0-4 全局搜索工作台 v1（跨连接对象 / 字段 / 注释 / 文件 / 命令）

- **优先级**：P0
- **预估**：2 个开发会话
- **依赖**：`GlobalSearchDialog.vue`、`CommandPalette.vue`、`App.vue` 的 `databaseObjects` / `tables` / `scopeColumns`、`commands/search.rs`、`src/lib/command-palette.ts`、`src/lib/home-workspace.ts`
- **去重关系**：吸收 batch8 的 J-04（跨连接对象与字段搜索）；扩展 B-25 命令面板；不重复对象树搜索、不重复数据库内容搜索（P1-5）。

#### 用户场景

用户有 5 个环境连接、几十个库，想找“订单表在哪个库”“哪个表有 `customer_id``”“注释里写‘结算’的字段”“上次改过的 SQL 文件”“执行结构同步的命令”。现在只能逐个连接展开对象树，或在命令面板里搜当前连接对象；没有预览、没有注释、没有文件/内容、没有最近目标。

#### 交互

1. `Cmd/Ctrl+K` 打开全局搜索工作台（替换现有命令面板入口；原命令面板成为“命令”类别，`Shift+Cmd+K` 仍打开片段库）。
2. 三栏布局：
   - 左栏：连接范围（全部/分组/单连接/已打开），显示连接状态与对象数量；可勾选“包含未连接（仅缓存）”；
   - 中栏：类别栏“全部 / 连接 / 数据库 / 对象 / 字段 / SQL 文件 / 命令”，实时数量；结果列表显示图标、名称、类型、连接/库/schema、注释摘要、来源（缓存/远程/文件）；
   - 右栏：选中结果预览：连接 → 地址/驱动/状态；库/schema → 对象数；表/视图 → 列数/注释/默认动作；字段 → 所属表/类型/注释；SQL 文件 → 路径/最近修改；命令 → 描述/快捷键。
3. 搜索语法：`kind:`、`db:`、`schema:`、`comment:`、`conn:`、`file:`、`source:`；普通词做模糊匹配（名称/注释/上下文/路径）。
4. 键盘：↑/↓、Enter 默认动作、`Cmd/Ctrl+Enter` 第二动作（表→结构、字段→表数据）、`Cmd/Ctrl+1..7` 类别、Esc 关闭。
5. 最近目标：最近 12 条，30 天过期；已删除连接/失效对象不恢复；打开时才连接/校验。
6. 默认动作：
   - 连接 → 连接并打开查询；
   - 库/schema → 切换并展开对象树；
   - 表/视图 → 打开数据标签；
   - 字段 → 打开所属表结构并定位字段；
   - 例程/触发器 → 打开定义/源码；
   - SQL 文件 → 打开编辑器（v1 先支持已打开/最近文件）；
   - 命令 → 执行命令。
7. 不自动执行 SQL、不写历史、不在搜索阶段建立远程连接（v1 只用已加载/缓存）。

#### 复用的 DBX 文件 / 模块

| DBX 文件 | 复用方式 | 说明 |
|---|---|---|
| `apps/desktop/src/lib/quickOpen/quickSearch.ts` | **直接移植 + 精简** | 结果类型、类别、过滤语法、匹配打分、索引构建 |
| `apps/desktop/src/components/quick-open/QuickOpenDialog.vue` | **交互参考 + 重写** | 三栏、类别栏、结果列表、键盘 |
| `GlobalSearchHome.vue`、`GlobalSearchCategoryBar.vue`、`GlobalSearchResultList.vue`、`GlobalSearchPreview.vue`、`GlobalSearchScopeRail.vue` | **参考** | 布局与预览；不复制 shadcn/Tailwind |
| `lib/quickOpen/quickOpenMetadataCache.ts`、`quickOpenScope.ts` | **参考** | 缓存/范围模型 |
| `lib/globalSearch/globalSearchSettings.ts` | **参考** | 搜索设置 |
| `commands/global_search.rs` | **参考（v2）** | 文件内容搜索、取消、结果上限；v1 不接文件内容扫描 |
| `docs/global-search-workbench-design.md` | **行为规格** | 类别、结果、预览、最近、缓存策略 |

#### mydb 侧改动文件

- 新增 `src/lib/search-index.ts`：`SearchResult` 类型、类别、过滤解析、字段/上下文、打分、索引构建/更新、最近目标存储。
- 新增 `src/lib/search-cache.ts`：按连接指纹保存对象/字段/注释快照到 `localStorage` `mydb.searchIndex.v1`；30 天过期；删除连接时清理。
- 重写 `src/components/GlobalSearchDialog.vue`（当前 313 行，仅当前连接）：三栏、类别、预览、键盘、最近。
- 修改 `src/components/CommandPalette.vue`：保留命令注册表，作为“命令”来源；或把命令列表抽到 `src/lib/command-palette.ts` 供全局搜索复用。
- 修改 `src/App.vue`：
  - 全局搜索入口与 `Cmd+K` 绑定（当前在命令面板项，约 7392–7396 行）；
  - 打开目标的路由：连接切换、库/schema 切换、表/结构/字段定位、SQL 文件打开；
  - 把 `databaseObjects` / `tables` / `scopeColumns` 写入索引；连接删除时清理缓存。
- 修改 `src-tauri/src/commands/search.rs`（可选 v1.1）：增加 `search_all_objects` 或扩展 `search_scope_objects`，返回 `comment`/`table`/`kind`；限制 200 条、超时、取消；不建立远程连接时由前端索引兜底。
- 修改 `src/lib/types.ts`：`ScopeSearchHit` 增加 `comment?`、`table?`、`source?`。
- 修改 `src/lib/api.ts`：新增/扩展命令封装。
- 修改 `src/styles.css`。
- 不改数据库。

#### 实施步骤

1. 移植搜索核心：结果类型、类别、过滤语法、匹配打分、上下文/注释字段；去掉 vue-i18n/Pinia/shadcn 依赖。
2. 在 `App.vue` 构建当前连接索引：`tables` + `databaseObjects` + `scopeColumns` + 命令 + 打开标签；写入缓存；监听连接/对象刷新更新。
3. 实现缓存：连接指纹（id + driver + host + db/schema），30 天过期，版本号；损坏回退空索引。
4. 重写对话框：三栏、类别栏、结果列表、预览、键盘、最近目标；窄窗降级为上下布局。
5. 接入默认动作与 `App.vue` 现有打开函数；打开前校验连接/对象；失败给可读提示。
6. 可选 v1.1：扩展 `search.rs` 支持注释/跨连接远程搜索；默认只搜已加载，用户可点“搜索全部连接”触发（带进度/取消）。
7. 验收。

#### 验收步骤

1. 5 个连接（至少 2 个已连接、1 个未连接）下，`Cmd+K` 能搜到连接、库、表、视图、字段、注释、命令、最近 SQL 文件；结果数量与类别栏一致。
2. 过滤语法 `kind:column`、`db:app`、`schema:public`、`comment:结算`、`conn:prod` 生效；未知过滤词作为普通文本。
3. 选中结果右栏预览正确；Enter 打开数据/结构/连接/命令；`Cmd+Enter` 第二动作；失效对象提示且不崩溃。
4. 最近目标保存 12 条、30 天过期；删除连接后不再出现；重启恢复。
5. 搜索阶段不建立新连接、不执行 SQL、不写历史；打开未连接目标时才连接。
6. 窄窗口（960×600）三栏降级可用；键盘全流程；暗色/浅色。
7. `npm run check` 通过；跨连接远程搜索（若做）在 MySQL/PG/SQLite 各验证一次。

#### 风险与回退

- **元数据不完整**：v1 只搜已加载/缓存，结果标注来源；用户点“搜索全部连接”才远程加载，避免误以为全量。
- **跨连接打开副作用**：会切换当前连接/库/schema，可能影响事务；打开前检查目标连接未提交事务/运行中查询，必要时提示。
- **缓存膨胀**：只存名称/类型/注释/scope，不存数据行；限制 30 天/每连接 20k 对象；超出截断并提示。
- **与命令面板冲突**：统一入口，保留命令类别；`Shift+Cmd+K` 片段库不变；更新快捷键速查与 README。
- **回退**：保留旧 `CommandPalette.vue` 作为命令类别 fallback；`Cmd+K` 可切回旧面板一个版本。

---

### 6.5 P0-5 表数据导入向导增强（多文件 / 编码 / 行范围 / 模板 / 建表）

- **优先级**：P0
- **预估**：1.5 个开发会话
- **依赖**：`ImportWizardDialog.vue`、`src-tauri/src/commands/import_wizard.rs`、`src/lib/types.ts`、`src/lib/api.ts`、`TableDataView.vue`、`ObjectBrowser.vue`
- **去重关系**：扩展 F-11 / E-04；不重复对象右键“导入数据”、不重复数据库导出；导入仍走现有事务/错误策略。

#### 用户场景

业务每月给 10 个 CSV（UTF-8/GBK 混用），每个文件对应一张表，前两行是说明、第三行才是表头；用户现在只能一个文件一个文件选、手动改编码（不支持）、不能跳过前两行、不能保存列映射，也不能在目标表不存在时建表。希望一次选多个文件、批量映射、逐文件显示进度/失败、失败可继续。

#### 交互

1. 入口：表数据工具栏“导入数据…”、对象树表右键“导入数据…”、文件菜单“导入数据…”；支持多选文件（CSV/JSON/XLSX）。
2. 文件列表：每行显示文件名、格式、工作表（XLSX）、目标表、状态（待处理/导入中/成功/失败/跳过）、已导入/失败行数；支持全选/反选、批量设置目标表、移除。
3. 解析选项（可批量应用）：
   - 编码：自动（BOM/UTF-8 优先）、UTF-8、GBK/GB18030、UTF-16LE/BE、Latin-1；
   - 分隔符：自动/逗号/分号/制表符/竖线/自定义；
   - 表头：有无、标题行、数据起始行、最后数据行（0=到末尾）、预览行数；
   - 值处理：trim、空串转 NULL、JSON 形状（自动/对象行/数组行）、工作表；
   - 目标：已有表 / 新建表（复用建表设计器或按源列推断基础类型）。
4. 列映射：自动同名/忽略大小写；手动映射；保存为模板（按目标表/驱动），下次自动套用；必填未映射阻止导入。
5. 执行：逐文件、逐行；事务模式（整体回滚/遇错停止/跳过错误）沿用现有；显示进度、可取消；失败文件保留错误摘要，可重试/跳过。
6. 新建表：v1 只支持“按源列推断基础类型 + 主键可选”，生成 DDL 预览，用户确认后创建；复杂默认值/索引/外键不做（提示用建表设计器）。

#### 复用的 DBX 文件 / 模块

| DBX 文件 | 复用方式 | 说明 |
|---|---|---|
| `apps/desktop/src/components/import/TableImportDialog.vue` | **交互参考 + 重写** | 多文件/批量/编码/行范围/模板/生成列/建表/状态 |
| `apps/desktop/src/lib/table/tableImport.ts` | **参考/部分移植** | 解析选项、映射校验、进度、错误策略 |
| `apps/desktop/src/lib/table/importMappingTemplates.ts` | **直接移植 + 改存储** | 映射模板保存/应用 |
| `crates/dbx-core/src/data/table_import/*` | **参考** | 编码、分隔符、行范围、批量；mydb 用自己的 Rust 实现 |
| `docs/content/docs/table-import.mdx` | **行为规格** | 目标模式、编码、行范围、值处理、建表、失败继续 |

#### mydb 侧改动文件

- 修改 `src/components/ImportWizardDialog.vue`：从单文件改为文件列表 + 批量选项 + 逐文件状态；保留现有预览/映射/执行逻辑，抽成每文件任务。
- 修改 `src/lib/types.ts`：
  - `ImportOptions` 增加 `encoding: "auto" | "utf-8" | "gbk" | "utf-16le" | "utf-16be" | "latin-1"`、`headerRow?: number`、`dataStartRow?: number`、`dataEndRow?: number`、`trim?: boolean`、`jsonShape?: "auto" | "objects" | "array"`；
  - 增加 `ImportFileTask` / `ImportBatchSummary` 类型。
- 修改 `src-tauri/src/commands/import_wizard.rs`：
  - `read_csv` 支持编码解码（新增 `encoding_rs` 依赖，Apache-2.0/MIT）；BOM 检测；
  - `read_csv` / `read_json` / `read_xlsx` 支持行范围（表头行/数据起止）；
  - 预览与执行共用同一解析选项，保证预览=实际；
  - 批量执行可由前端循环调用现有 `execute_import_file`，或新增 `execute_import_batch`（推荐前端循环 + 每文件 operationId，便于取消/进度）。
- 修改 `src-tauri/Cargo.toml`：`encoding_rs = "0.8"`（若采用）。
- 修改 `src/lib/api.ts`：`previewImportFile` / `executeImportFile` 参数带 encoding/row range；批量封装。
- 修改 `src/components/TableDataView.vue`、`src/App.vue`、`src/components/ObjectBrowser.vue`：入口支持多文件选择、传递目标表/初始连接。
- 新增 `src/lib/import-templates.ts`：映射模板 localStorage `mydb.importTemplates.v1`。
- 修改 `src/styles.css`。
- 可选新增 `src-tauri/src/commands/import_wizard.rs::create_table_from_import`（或复用现有建表命令），v1 可只做前端 DDL 预览 + 现有 `createTable`。

#### 实施步骤

1. 扩展类型与后端解析选项；先用单元测试覆盖 UTF-8 BOM、GBK、UTF-16、表头行/数据起止、空串/NULL、trim。
2. 重构对话框为“文件列表 + 每文件任务”；抽取现有单文件逻辑为 `createTask(file)`、`previewTask`、`executeTask`。
3. 批量选项应用、目标表批量设置、映射模板保存/应用；必填未映射高亮。
4. 执行队列：逐文件执行，状态/进度/失败摘要；取消当前文件并停止后续（或继续，用户可选）；失败文件可重试。
5. 新建表：按源列推断类型 + 主键选择 + DDL 预览 + 确认创建；创建失败阻止该文件导入。
6. 验收与真实文件回归。

#### 验收步骤

1. 一次选择 3 个 CSV（UTF-8、GBK、UTF-16LE 各一），分别映射到 3 张表；批量设置编码后全部成功，行数与源一致。
2. 表头在第 3 行、数据从第 4 行开始、最后一行限制；预览与实际导入一致；空串/NULL/trim 正确。
3. 保存映射模板 → 关闭 → 重新打开同表文件 → 自动套用；删除模板生效；不同驱动/表隔离。
4. 目标表不存在时按源列建表（基础类型 + 可选主键），DDL 预览确认后创建；复杂类型/默认值提示用建表设计器。
5. 第 2 个文件故意错误（必填未映射/类型错误）：错误文件失败、其他文件继续；进度/摘要准确；取消后不再导入后续文件。
6. 只读连接阻止导入；导入过程可取消；失败行策略（回滚/停止/跳过）符合现有行为。
7. `npm run check`；`cargo test --manifest-path src-tauri/Cargo.toml`；在 SQLite/MySQL/PG 各导入一次。

#### 风险与回退

- **编码检测不可靠**：默认“自动”只信 BOM + UTF-8 校验，失败回退 UTF-8 并提示用户选择；不猜测 GBK 以外的本地编码。
- **批量内存/磁盘**：逐文件解析，不一次性加载全部；限制单文件 100 MB / 20 万行（沿用/明确）。
- **建表类型推断**：只做基础类型（文本/整数/小数/布尔/日期时间），不推断长度/精度/默认值；DDL 预览必须确认。
- **失败一致性**：批量不是全局事务；每文件独立事务/错误策略，摘要明确“已成功的文件不会回滚”。
- **回退**：保留单文件导入路径；批量 UI 可关闭；`encoding_rs` 可移除（回退 UTF-8）。

---

---

## 7. 代码复用与许可

> 本节回答三个问题：DBX 各目录能不能复制？复制时必须保留什么？mydb 的 Apache-2.0 发布会不会受影响？

### 7.1 DBX 仓库许可清单（按目录）

| 目录 / 组件 | 许可证 | 说明与复制注意 |
|---|---|---|
| 根 `LICENSE` | Apache-2.0 | 允许复制、修改、商用、分发；必须保留许可证与 NOTICE、标注修改、不得附加限制 |
| 根 `NOTICE` | Apache-2.0 归属声明 | 必须随复制代码/二进制保留；内容见 7.3 |
| `crates/*`（27 个 crate） | Apache-2.0 | 各 `Cargo.toml` 的 `license = "Apache-2.0"`；复制 crate 需保留其 `Cargo.toml` 许可字段与源文件头（如有） |
| `src-tauri/` | Apache-2.0 | 同上 |
| `apps/desktop/` | Apache-2.0（根 `package.json` 声明；private） | 前端源码可复制；但组件内可能缺少逐文件版权头，仍建议在 NOTICE/目录 README 统一归属 |
| `packages/cli`、`packages/mcp-server`、`packages/plugin-cli`、`packages/mongo-shell` | Apache-2.0 | `package.json` 明确 `license: Apache-2.0`；`cli-*` / `mcp-*` / `plugin-cli-*` 平台包同为 Apache-2.0 |
| `plugins/sdk/*` | Apache-2.0 | Rust crate `license = "Apache-2.0"`；`dev-host` package.json 未写 license，按根仓库 Apache-2.0 处理，复制前补声明 |
| `plugins/jdbc/` | Apache-2.0（根仓库） | Java 依赖 Jackson / SLF4J / commons-lang3 / Maven Resolver 均为 Apache-2.0 或 MIT；仓库内只有 Gradle wrapper JAR（Apache-2.0），不包含厂商 JDBC 驱动 |
| `plugins/connection-types/` | Apache-2.0（根仓库） | 88 个 YAML 连接描述与 110 个档案可复制；但其中的产品名/图标可能涉及第三方商标，图标素材不要直接复用 |
| `agents/` 自有代码 | Apache-2.0（根仓库） | Go/Java Agent 源码可复制；`agents/go-common` 下第三方库另见下一条 |
| `agents/go-common/go-gssapi` | Apache-2.0 | 保留其 LICENSE |
| `agents/go-common/iotdb-client-go` | Apache-2.0 | 保留 LICENSE + NOTICE |
| `agents/go-common/gohive` | MIT | 保留 MIT 版权与许可文本 |
| `agents/go-common/gosasl` | MIT | 保留 MIT 版权与许可文本 |
| `agents/drivers/*/libs/*.jar` | **专有/厂商许可（非 Apache-2.0）** | 至少包含 `gbase-connector-java-9.5.0.10-build1-bin.jar`、`oscarJDBC8.jar`、`CacheDB.jar`、`uxdbjdbc-2.1.2.3p.jre8.jar`、`inceptor-sdk-transwarp-6.1.0-SNAPSHOT.jar`、`gbase8c-jdbc-3.0.0B02.jar`、`sundb8-1.0.2.jar`；**禁止复制/再分发**，fork 时必须删除或改为用户自行安装 |
| `vendor/ctor` | Apache-2.0 OR MIT | 保留 `LICENSE-APACHE` + `LICENSE-MIT` |
| `vendor/dirs-sys` | MIT OR Apache-2.0 | 保留双许可 |
| `vendor/tauri-plugin-single-instance` | Apache-2.0 OR MIT | 保留双许可 |
| `vendor/tauri-plugin-updater` | Apache-2.0 OR MIT | 保留 `LICENSE.spdx` + 双许可 |
| `vendor/tiberius` | MIT OR Apache-2.0 | 保留双许可 |
| `vendor/webview2-com-sys` | MIT | 保留 MIT 许可与版权 |
| `vendor/wry` | Apache-2.0 OR MIT | 保留 `LICENSE.spdx` + 双许可 |
| `vendor/pageant` | Apache-2.0（Cargo 声明） | 仓库内未看到独立 LICENSE 文件；复制前从上游 crates.io 取回 Apache-2.0 文本并保留 |
| `vendor/rumqttc` | Apache-2.0（Cargo 声明） | 同上，仓库内未看到独立 LICENSE 文件 |
| `docs/` 文档与截图 | 根仓库 Apache-2.0（推定），但素材可能另有版权 | 文档文字可参考；Logo、产品截图、赞助商图片、社区二维码、合作伙伴商标**不要复制** |
| `.github/`、`deploy/` | Apache-2.0（根仓库） | 可参考 CI/Docker 配置；但签名、发布密钥、镜像地址、赞助商配置不要复制 |
| 第三方 npm/Cargo 依赖 | 各自许可（以 lockfile 为准） | 复制 DBX 代码时可能引入新依赖；mydb 需自行审计，不能假定全部 Apache-2.0 |

**是否发现 GPL/AGPL？** 在根 `LICENSE`、各 `Cargo.toml`、`package.json`、`vendor/*/LICENSE*` 中没有发现 GPL/AGPL 声明；但这**不等于全仓库无 GPL**：Go 依赖、生成的 JAR、文档素材、示例数据仍需逐文件/逐依赖审计。已确认的主要非宽松项是 `agents/drivers/*/libs` 的厂商 JAR。

### 7.2 复制 DBX 代码时必须做的事（Apache-2.0 合规清单）

1. **保留 `LICENSE`**：mydb 已有 Apache-2.0 `LICENSE`，无需替换；复制文件仍受 Apache-2.0 约束。
2. **保留 `NOTICE`**：把 DBX 的 `NOTICE` 内容加入 mydb 的 `NOTICE` 或 `THIRD_PARTY_NOTICES.md`；如果发布二进制，安装包/关于页/文档中也要可访问。
3. **标注修改**：Apache-2.0 §4(b) 要求修改过的文件带显著修改说明。建议在每个复制/修改的文件头加：
   ```text
   Portions derived from DBX (https://github.com/t8y2/dbx),
   Copyright DBX contributors, licensed under Apache-2.0.
   Modified for mydb on 2026-11-30: <一句话说明>.
   ```
4. **保留版权头**：原文件已有版权/许可头的，不要删除；没有的，在目录级 `THIRD_PARTY_NOTICES.md` 统一归属。
5. **保留第三方许可**：复制 `vendor/`、`agents/go-common` 内容时，同时保留其 `LICENSE*` / `NOTICE*`；MIT 要求保留版权与许可文本。
6. **不复制商标/品牌**：DBX 名称、Logo、图标、产品截图、赞助商素材、社区二维码、合作伙伴商标不在此许可范围（Apache-2.0 §6）。mydb 只在自己的品牌下发布。
7. **不复制专有 JAR**：`agents/drivers/*/libs/*.jar` 不能进入 mydb 仓库或安装包；如需要，改为运行时由用户安装并提示许可。
8. **不暗示官方关联**：不要写“DBX 官方”“DBX 团队推荐”等；只能写“部分实现参考/改编自 DBX（Apache-2.0）”。
9. **发布物附 NOTICE**：macOS `.app` 的 Resources、Windows 安装目录、关于对话框、README/发布说明至少一处包含 NOTICE 与第三方许可清单。
10. **保留专利授权**：Apache-2.0 含专利许可；不要附加限制性条款；如修改代码，仍受同一许可约束。
11. **逐文件审计**：复制前确认目标文件没有单独的第三方版权头/不同许可；尤其 `apps/desktop/src/lib` 中可能内嵌第三方算法。
12. **更新 mydb 声明**：当前 `README.md` 写“本项目为独立实现，不包含 DBX 源码”，一旦复制代码必须改为“包含改编自 DBX 的 Apache-2.0 代码，见 NOTICE”；`docs/PM-REQUIREMENTS-2026-11-30-batch8.md` 的“不复制源码”边界也需在实施时更新，否则文档自相矛盾。

### 7.3 NOTICE 模板（建议加入 mydb 根目录 `NOTICE`）

```text
mydb
Copyright 2026 mydb contributors

This product includes software derived from DBX
(https://github.com/t8y2/dbx), licensed under the Apache License, Version 2.0.

DBX NOTICE (retained verbatim):

PL/SQL debugging contributions

The PL/SQL debugger incorporates work by Ziyu Yang (yangziyu1230) from:
https://github.com/yangziyu1230/dbx
Oracle: 2b4b67eb668f685c9e1972b190abccd063191060 (upstream PR #12067)
OceanBase Oracle: 1f0aed7f502997ac171e9f70f90619347ddc2767

The DBMS_DEBUG call sequences were adapted by that contribution from OceanBase
Developer Center (ODC V3.3.2.1), https://github.com/oceanbase/odc, Apache-2.0.
DBX's integration replaces the persistent helper package with anonymous system
package calls and adds shared desktop/Web session ownership and lifecycle handling.

These contributions are distributed under the Apache License, Version 2.0.
See LICENSE.

Additional third-party notices:
- Portions of vendor/* are distributed under MIT and/or Apache-2.0; see the
  respective LICENSE files.
- agents/go-common/gohive and agents/go-common/gosasl are MIT-licensed.
- agents/go-common/go-gssapi and agents/go-common/iotdb-client-go are
  Apache-2.0-licensed; see their LICENSE/NOTICE files.
```

> 说明：如果只复制了少量纯函数（如 `dataGridCopyExtractor.ts` 的格式规则），仍建议保留上述归属；如果复制了 PL/SQL 调试器相关代码，NOTICE 中的 Ziyu Yang / OceanBase ODC 段落必须保留。

### 7.4 技术栈对比与复用分级

| 层 | DBX | mydb | 直接复制可行性 | 建议 |
|---|---|---|---|---|
| 框架 | Tauri 2 | Tauri 2 | 高 | 可参考命令/窗口/更新实现 |
| 前端 | Vue 3 + TS | Vue 3 + TS | 高 | 纯逻辑可移植 |
| UI | shadcn-vue + Tailwind + reka-ui + `@lucide/vue` | 自定义 CSS + 自绘 `Icon.vue` | 低 | **不直接复制 Vue 组件**；参考交互，用 mydb 样式重写 |
| 状态 | Pinia stores | `App.vue` refs/props + 局部状态 | 低 | 组件复制需重写状态接入 |
| i18n | vue-i18n + 14 语言 | 中文硬编码 | 低 | 先做 i18n 框架，再考虑复用 locale |
| 编辑器 | CodeMirror 6 + 大量扩展 | CodeMirror 6 + 少量扩展 | 中 | 选择性移植扩展/算法，不整体替换 `SqlEditor.vue` |
| 数据网格 | 自研 Canvas `DataGrid.vue`（超大组件） | DOM 表格 `ResultGrid.vue` / `TableDataView.vue` | 低 | **只参考行为**；整体替换风险极高 |
| Rust 后端 | 27 crates + src-tauri，模块化 | 单体 `commands/` + `db/` | 中 | 纯函数/算法可移植；crate 级复用先做依赖图 |
| 驱动 | sqlx / tiberius / redis / mongodb / 自研协议 | sqlx / redis / mongodb | 中 | 新驱动逐个评估，不整体搬 DBX 驱动层 |
| 平台 | MCP / CLI / Web / Docker / 插件 | 无 | 低 | 单独立项，不从 mydb 主仓直接复制 |

#### 复用分级表

| 类型 | 典型文件 | 建议 | 适配成本 |
|---|---|---|---:|
| 纯 TS 算法/格式 | `dataGridCopyExtractor.ts`、`binaryHexViewer.ts`、`quickSearch.ts`、`sqlFormatterConfig.ts`、`textDiff` | **直接移植 + 改类型/去 i18n** | S–M |
| 纯 TS UI 辅助 | `cellDetailPresentation.ts`、`cellImageUrl.ts`、`safeHtmlPreview.ts` | **直接移植 + 改类型** | S |
| Vue 展示组件 | `DataGridCellDetailHexViewer.vue`、`JsonTree.vue` | **改写为 mydb 自定义 CSS** | M |
| Vue 复杂组件 | `DataGrid.vue`、`QuickOpenDialog.vue`、`TableStructureEditor.vue` | **只参考行为，不复制** | L–XL |
| Rust 纯函数 | `sql_editability.rs`、`data_grid_sql.rs`、`formats` | **移植/重写为 mydb 模块** | M–L |
| Rust crate | `dbx-sql-core`、`dbx-formats`、`dbx-sql-dialect` | **先做依赖图 spike**；能抽则抽，不能抽则重写 | L |
| Agent / JDBC | `agents/`、`plugins/jdbc` | **单独立项**，不进入 mydb 主仓 | XL |
| i18n locale | `i18n/locales/*.ts` | 先建框架，再复制词条做术语表；不直接替换中文硬编码 | L |
| 文档/行为规格 | `docs/content/docs/*.mdx` | **可自由参考**，用自己的话写进 mydb 文档 | S |
| 品牌/素材 | Logo、截图、赞助商图、二维码 | **禁止复制** | — |

### 7.5 对 mydb（Apache-2.0）发布的影响

- **许可证兼容**：mydb 是 Apache-2.0，复制 Apache-2.0 代码天然兼容；复制 MIT 代码需保留 MIT 声明；复制专有 JAR 不兼容（禁止）。
- **发布物**：源码仓库保留 `LICENSE` + `NOTICE` + `THIRD_PARTY_NOTICES.md`；二进制安装包在 About/Resources 中提供 NOTICE；GitHub Release 说明附“Third-party notices”。
- **版本与 CHANGELOG**：每次复制代码的改动在 `CHANGELOG.md` 的 `[Unreleased]` 的「内部」中记录来源与修改点；不要只写“优化”。
- **README**：如果复制代码，必须移除“不包含 DBX 源码”的表述，改为“部分实现改编自 DBX（Apache-2.0），见 NOTICE”；否则对外声明与事实不符。
- **品牌**：mydb 名称、图标、About、官网、Release 不得使用 DBX 商标；可以写“参考 DBX 的功能设计”。
- **专利/贡献者**：保留 Apache-2.0 专利授权；不要删除原作者版权头；新增代码由 mydb 贡献者按 Apache-2.0 发布。

### 7.6 建议的复制边界（按批次）

| 批次 | 可复制 | 只参考 | 禁止 |
|---|---|---|---|
| P0-1 复制格式 | `dataGridCopyExtractor.ts` 的格式规则/选项（改写） | `DataGridExtractorDialog.vue` 交互 | DBX Logo/文案 |
| P0-2 单元格详情 | `binaryHexViewer.ts`、`cellDetailPresentation.ts`、`safeHtmlPreview.ts`（改写） | `DataGridCellDetailDialog.vue` 布局 | 厂商二进制解析库（未审计） |
| P0-3 格式化 | `sqlFormatterConfig.ts` 的选项 schema（改写） | `SqlFormatterSettingsPanel.vue` 交互、`layout/*` | 整体 `DataGrid`/`QueryEditor` |
| P0-4 全局搜索 | `quickSearch.ts` 的过滤/打分（改写） | `QuickOpenDialog.vue` 三栏交互 | 整体组件、i18n locale |
| P0-5 导入 | `tableImport.ts` 的选项/模板思路（改写） | `TableImportDialog.vue` 交互 | 厂商 JDBC JAR |

---

## 8. 风险与开放问题

### 8.1 产品与范围风险

1. **183 条 / 153 个缺口，永远追不完**：必须有批次纪律；每批最多 5 项，巨型工程单独立项；否则会变成“什么都做一点、什么都不完整”。
2. **“完全 copy DBX”与 mydb 轻量定位冲突**：100+ 驱动、JRE、Web/Docker、插件市场会把安装包、内存、攻击面、维护成本推高一个数量级。需要用户明确：要的是“功能尽量像”，还是“产品变成 DBX”。
3. **用户可能只想要少数高频功能**：P0 五项是安全起点；后续按真实使用反馈排序，不按 DBX 功能表机械推进。

### 8.2 技术与架构风险

1. **UI 体系不兼容**：DBX 组件依赖 shadcn-vue/Tailwind/reka-ui/vue-i18n/Pinia；直接复制会导致两套样式、两套状态、两套 i18n。默认只参考交互，重写为 mydb 组件。
2. **数据网格是深水区**：DBX `DataGrid.vue` 是超大组件（Canvas、编辑、筛选、复制、导出、插件解码等耦合）；mydb 是 DOM 表格。不要整体替换；按能力逐项增强。
3. **Rust 单体 vs 27 crates**：DBX 的 crate 拆分适合平台化，mydb 单体更适合轻量；抽取 crate 前先做依赖图，避免为了复用引入大量 `dbx-types`/`dbx-core`。
4. **驱动差异**：MySQL/PG/SQLite 的 SQL 方言、类型、DDL、事务、错误码差异大；每个新能力都要三驱动回归；新驱动另立项。
5. **性能**：全局搜索索引、Hex/大值、结果网格、元数据缓存都可能拖慢启动/内存；需要上限、懒加载、取消与分页。

### 8.3 许可与合规风险

1. **专有 JAR**：`agents/drivers/*/libs/*.jar` 是最大红线；fork 或复制 Agent 时必须删除/改为用户安装。
2. **NOTICE 遗漏**：复制代码但不加 NOTICE/版权头，违反 Apache-2.0 §4；发布物必须可访问 NOTICE。
3. **商标/素材**：DBX 名称、Logo、截图、赞助商素材不能复制；Apache-2.0 §6 不授予商标权。
4. **第三方依赖**：复制 DBX 代码可能带入新的 npm/Cargo 依赖；需逐项审计许可证，不能假定全部宽松。
5. **README 声明冲突**：当前 mydb README 明确“不包含 DBX 源码”；复制后必须更新，否则对外陈述不实。

### 8.4 数据与安全风险

1. **查询结果直接编辑**（P1-1）：单表判定错误可能改错行；必须有 PK/rowid/ctid、SQL 预览、事务、只读/生产拦截、影响行数校验。
2. **WHERE 批量更新**（P1-2）：可能更新大量行；必须预览 SQL、影响行数、事务/回滚、二次确认。
3. **二进制下载/导入**（P0-2）：可能泄露敏感数据；读取不写日志，导入必须 `ensure_writable`，路径由用户选择。
4. **全局搜索**（P0-4）：跨连接打开可能切换当前连接/库，影响未提交事务；必须检查并提示。
5. **AI/MCP/Agent**（后续）：写权限、提示注入、密钥、数据外发；默认只读、显式审批、生产禁用写。
6. **云同步**（S11）：凭据、冲突、加密；默认关闭，用户显式开启。

### 8.5 测试与回归风险

1. **没有 CI**：mydb 依赖本地 pre-commit/手工回归；每批必须写清真实数据库回归清单，不能只跑 `npm run check`。
2. **测试数据**：需要 SQLite/MySQL/PostgreSQL/Redis/MongoDB 的固定样例；建议用 Docker Compose（参考 DBX `deploy/database/` 的思路，但不要直接复制其配置）。
3. **大结果/大文件**：需要 10 万行、100 MB CSV、1 MB BLOB、1,000 节点 JSON 等压力样例。
4. **跨平台**：macOS 为主，但 Windows/Linux 的字体、剪贴板、文件路径、路径分隔符要回归。

### 8.6 上游漂移风险

1. DBX 迭代很快（调研当天仍有提交）；复制代码会迅速过时。建议复制时记录 commit `a9c4973`，并在文件头写来源版本；后续只按需回看，不追全量。
2. DBX 的 i18n/组件/类型会变；直接复制组件会在升级时产生冲突。纯函数/算法更稳定。
3. 如果未来仍想 fork，越晚成本越高；应在产品决策阶段一次性决定，不要“先复制一点再说”。

### 8.7 开放问题（需要用户确认）

1. **产品目标**：是“mydb 继续轻量，功能尽量对齐”，还是“做一个 DBX 等价产品（可换品牌/架构）”？本文件按前者推荐。
2. **驱动优先级**：如果必须加驱动，优先哪些？国产库（达梦/金仓/神通）、SQL Server、Oracle、DuckDB、ClickHouse？这决定 S1 的范围。
3. **AI 边界**：是否允许 AI Agent 自动执行 SQL/工具？是否允许 MCP/CLI 写库？生产环境是否一律只读？
4. **i18n 范围**：先中英，还是一次性 14 语言？是否接受机器翻译 + 人工校对？
5. **发布形态**：是否要 Web/Docker/CLI/MCP？如果要，是否接受独立仓库/独立发布物？
6. **代码复制边界**：是否接受在 mydb 仓库中保留 DBX 来源文件头与 NOTICE？是否接受 README 改为“包含改编代码”？

---

## 9. 验收与治理

### 9.1 每批完成定义（Definition of Done）

- 功能：本文列出的用户行为全部可用；空状态、错误、只读、禁用原因都有文案。
- 代码：`npm run check` 通过；涉及 Rust 时 `cargo test --manifest-path src-tauri/Cargo.toml` 通过；没有新增未使用依赖。
- 回归：至少 SQLite + MySQL + PostgreSQL 手工验证；涉及 Redis/Mongo 的项加对应实例；涉及文件/编码的项加 Windows 路径/编码用例。
- 文档：`CHANGELOG.md` 的 `[Unreleased]` 一条一项；如复制 DBX 代码，写清来源 commit 与修改点；必要时更新 README/本文件。
- 许可：复制代码的项在 `THIRD_PARTY_NOTICES.md` / 文件头有归属；没有复制禁止素材。
- 体验：键盘可操作、暗色/浅色、960×600 窄窗不崩；不引入阻塞式弹窗。

### 9.2 批次验收表（模板）

| 项 | 验收问题 | 通过标准 |
|---|---|---|
| 用户场景 | 用户能否在不看文档的情况下完成目标？ | 入口可见、文案清楚、错误可恢复 |
| 数据正确性 | 结果/SQL/文件是否与预期一致？ | 固定样例逐字符/逐行比对 |
| 安全 | 只读/生产/危险操作是否拦截？ | 后端命令层拦截，前端提示 |
| 性能 | 大结果/大文件是否卡顿？ | 明确上限、进度、取消 |
| 兼容 | 三驱动/跨平台是否回归？ | 手工清单全部通过 |
| 许可 | 是否复制了代码/素材？ | NOTICE/文件头/禁止项检查 |

### 9.3 变更记录与 backlog 规则

- 本文件是规划文档，不替代 `CHANGELOG.md` / `docs/BACKLOG.md`；实施完成后按仓库约定更新。
- 每批开始前先读 `git status --short`、`git log --oneline -5`、`CHANGELOG.md` 的 `[Unreleased]`，确认其他入口的改动。
- 普通提交不修改版本号；只有用户明确说「更新版本」时才提升版本并把 `[Unreleased]` 移入新版本小节。
- 不自动提交、不打包、不覆盖 `/Applications/mydb.app`，除非用户明确指令。

### 9.4 度量指标（建议）

- 每批交付项数 / 计划项数。
- P0/P1 项的真实数据库回归通过率。
- 结果网格/表数据复制、导入、搜索的使用频率（如用户愿意提供反馈）。
- 崩溃/卡顿/数据错误工单数。
- 复制代码的 NOTICE 覆盖率（应为 100%）。

---

## 附录 A：DBX 代码地图（按模块）

| 模块 | 主要目录 / 文件 |
|---|---|
| 桌面壳 | `apps/desktop/src/App.vue`、`StartupGate.vue`、`components/layout/*` |
| 连接 | `components/connection/*`、`stores/connectionStore.ts`、`src-tauri/src/commands/connection.rs` |
| 驱动 | `crates/dbx-driver-*`、`crates/dbx-drivers/src/db/*`、`agents/*` |
| 对象树 | `components/sidebar/*`、`components/objects/*`、`lib/sidebar/*`、`lib/metadata/*` |
| 编辑器 | `components/editor/*`、`lib/editor/*`、`lib/sql/*` |
| 数据网格 | `components/grid/*`、`lib/dataGrid/*` |
| 表结构 | `components/structure/*`、`crates/dbx-core/src/schema/*` |
| 导入导出 | `components/import/*`、`components/export/*`、`lib/import/*`、`lib/export/*`、`crates/dbx-core/src/data/*` |
| 传输/对比 | `components/transfer/*`、`components/diff/*`、`commands/transfer.rs`、`schema_diff.rs`、`data_compare.rs` |
| 备份 | `components/backup/*`、`crates/dbx-core/src/scheduled_backup/*`、`background_backup.rs` |
| ER/血缘 | `components/diagram/*`、`components/lineage/*`、`lib/diagram/*`、`lib/graph/*` |
| AI | `components/editor/AiAssistant.vue`、`lib/ai/*`、`crates/dbx-ai-provider`、`commands/ai.rs` |
| MCP | `crates/dbx-mcp`、`packages/mcp-server`、`components/settings/Mcp*` |
| CLI | `crates/dbx-cli`、`packages/cli` |
| Web/Docker | `crates/dbx-web`、`deploy/*` |
| 插件 | `crates/dbx-plugin-runtime`、`plugins/*`、`commands/plugins.rs` |
| 专用工作区 | `components/{redis,mongo,document,mq,mqtt,nacos,consul,kv,zookeeper,etcd,vector,hbase,solr,dolt,meilisearch,elasticsearch}/*` |
| 设置/主题/i18n | `components/settings/*`、`components/editor/EditorSettingsDialog.vue`、`i18n/locales/*`、`lib/settings/*` |
| 更新/诊断 | `commands/update*`、`commands/diagnostics.rs`、`commands/support_info.rs`、`lib/updates/*` |
| 文档 | `docs/content/docs/*.mdx`、`README.md`、`docs/*.md` |

## 附录 B：mydb 模块地图（改动落点）

| 模块 | 主要目录 / 文件 |
|---|---|
| 壳/布局 | `src/App.vue`、`src/components/AppMenuBar.vue`、`src/lib/layout.ts`、`src/styles.css` |
| 连接 | `src/components/ConnectionDialog.vue`、`ConnectionTransferDialog.vue`、`src-tauri/src/commands/connections.rs`、`src-tauri/src/ssh.rs` |
| 对象树 | `src/components/ObjectBrowser.vue`、`ObjectCategoryGroups.vue`、`src-tauri/src/commands/database.rs` |
| 编辑器/查询 | `src/components/QueryWorkspace.vue`、`SqlEditor.vue`、`src-tauri/src/commands/query.rs`、`src/lib/sql-*.ts` |
| 结果网格 | `src/components/ResultGrid.vue`、`src/lib/result-*.ts`、`grid-*.ts` |
| 表数据 | `src/components/TableDataView.vue`、`src/lib/clipboard-table.ts`、`src-tauri/src/commands/data.rs` |
| 表结构 | `src/components/TableStructureView.vue`、`CreateTableDialog.vue`、`ColumnEditorDialog.vue`、`IndexEditorDialog.vue`、`ForeignKeyEditorDialog.vue` |
| 同步/传输 | `src/components/SchemaSyncDialog.vue`、`DataSyncDialog.vue`、`DataTransferDialog.vue`、`src-tauri/src/commands/{sync,data_sync,transfer}.rs` |
| 导入导出/备份 | `src/components/ImportWizardDialog.vue`、`TableDataExportDialog.vue`、`DatabaseExportDialog.vue`、`BackupSettingsDialog.vue`、`src-tauri/src/commands/{import_wizard,export,backup}.rs` |
| ER/文档 | `src/components/ErDiagram.vue`、`DatabaseDocsDialog.vue`、`src-tauri/src/commands/docs.rs` |
| Redis/Mongo | `src/components/RedisWorkspace.vue`、`MongoWorkspace.vue`、`src-tauri/src/commands/{redis,mongo,mongo_console}.rs` |
| 服务器 | `src/components/ServerActivityDialog.vue`、`ServerUsersPanel.vue`、`ServerGrantDialog.vue`、`src-tauri/src/commands/server.rs` |
| AI | `src/components/AiSqlDialog.vue`、`src/lib/ai-*.ts`、`src-tauri/src/commands/ai.rs` |
| 设置/主题 | `src/components/SettingsDialog.vue`、`ShortcutHelpDialog.vue`、`src/lib/{theme,shortcuts}.ts` |
| 搜索 | `src/components/GlobalSearchDialog.vue`、`CommandPalette.vue`、`src-tauri/src/commands/search.rs` |

## 附录 C：调研证据与复核命令

```bash
# DBX 规模
cd /tmp/dbx-reference
find apps/desktop/src -type f | wc -l                     # 4293
find apps/desktop/src/components -name '*.vue' | wc -l     # 595
find crates src-tauri/src -name '*.rs' | wc -l             # 954
grep -c 'commands::' src-tauri/src/lib.rs                  # 856
find agents/drivers -mindepth 1 -maxdepth 1 -type d | wc -l # 54
find plugins/connection-types -maxdepth 1 -name '*.yaml' | wc -l # 88
grep -c '^  - id:' plugins/connection-types/profiles/catalog.yaml # 110
ls apps/desktop/src/i18n/locales/*.ts | wc -l              # 39（含专用文件；主语言 14）

# mydb 规模
cd /Users/Mengqi/Desktop/conding/mydb
find src -name '*.vue' | wc -l                             # 85
find src -name '*.ts' | wc -l                              # 64
find src-tauri/src -name '*.rs' | wc -l                    # 44
grep -c 'commands::' src-tauri/src/lib.rs                  # 157
npm run check
cargo test --manifest-path src-tauri/Cargo.toml
```

> 注意：上述统计是调研时快照；实现前重新执行，避免基线漂移。

## 附录 D：术语表

| 术语 | 含义 |
|---|---|
| Copy Extractor | 结果网格/表数据的高级复制格式系统，支持 TSV/CSV/JSON/SQL/HTML/Markdown 等 |
| Query Editability | 判断一条 SELECT 是否可安全映射回单表进行编辑 |
| Field Lineage | 字段级血缘：列来自哪些表/视图/例程/查询 |
| Schema Diff | 结构对比，生成从源到目标的迁移 SQL |
| Data Compare | 数据对比，按主键生成 INSERT/UPDATE/DELETE 同步计划 |
| MCP | Model Context Protocol，供 AI Agent 访问数据库的协议 |
| Agent Driver | DBX 的独立进程驱动，通过 JSON-RPC 与桌面通信，常用 JDBC/Go |
| Plugin Runtime | DBX 的 `.dbxp` 插件运行时，支持 sidecar 与沙箱 UI |
| Smart Copy | 根据选区（单列 vs 多列）自动选择合适格式的复制模式 |

---

## 结语

DBX 值得学的是**工作流闭环**：连接 → 对象 → 编辑 → 结果 → 传输 → 对比 → 备份 → AI/MCP；不是把 183 个入口逐个搬过来。mydb 最合理的路径是：**用 P0 五项把“复制、查看、格式化、找对象、导数据”做扎实，再用 P1/P2 补“编辑、对比、恢复、监控”，巨型工程单独立项**。如果用户最终要的是“DBX 等价产品”，请把 fork 作为独立产品决策，而不是 mydb 的下一批需求。

本文件只写规划，未修改任何代码、CHANGELOG、BACKLOG 或其他文件；实施时请按仓库约定更新 `CHANGELOG.md` 的 `[Unreleased]`。



