# mydb

mydb 是一个桌面数据库客户端，支持 SQLite、MySQL / MariaDB、PostgreSQL、MongoDB 和 Redis。

平时同时用几种数据库时，不用为每一种装一个客户端，也不用在多个窗口之间复制 SQL。连接、查询、改数据、看结构、导入导出都放在一个窗口里完成。应用本地运行，没有服务端、账号体系或遥测。

技术栈是 Tauri 2 + Rust + Vue 3，SQL 编辑器用 CodeMirror 6，SQL 数据库访问用 SQLx。

![mydb 界面](docs/screenshots/ai-sql-assistant.png)

## 功能

### 连接

- SQLite、MySQL / MariaDB、PostgreSQL、MongoDB、Redis。
- Redis 支持单机、Cluster 和 Sentinel。
- 连接分组、颜色、搜索和常用对象置顶。
- 生产环境标记、只读模式，危险 SQL 执行前二次确认。
- MySQL / PostgreSQL / MongoDB / Redis 支持 SSH 隧道和 SSL/TLS。
- 数据库密码、MongoDB URI、SSH 口令和 AI Key 可以选择保存在系统钥匙串。
- 连接信息可以复制为 URL、JDBC、DSN、命令行等格式。

### 查询

- 按数据库切换 SQL 方言，提供当前库 / 模式的表名和字段补全。
- 多标签、右侧分屏、独立查询窗口，标签可以拖动、固定和恢复。
- 多语句执行、脚本模式、手动事务、执行历史。
- 支持 `:name` 和 `?` 参数。
- SQL 片段、格式化、静态检查、命令面板和对象跳转。
- 查询可以随时停止，默认 60 秒超时。

### 结果

- 表格排序、筛选、查找、冻结列、隐藏列、列宽调整、矩形选择和汇总。
- 结果固定与对比、转置、列剖析。
- 柱状图、折线图、饼图。
- 导出 CSV、JSON、Markdown、SQL INSERT、XLSX。
- 导出时可以按列配置脱敏规则。
- 双击查看长文本、JSON 等大字段。

### 表数据

- 分页、排序、WHERE 筛选，支持多列排序和命名视图。
- 行内编辑、新增、删除、批量修改、撤销 / 重做。
- 修改先进入待提交区，可以预览 SQL 后一次提交。
- CSV / JSON / Excel 导入，支持列映射和错误处理策略。
- 当前页、选中行或全部匹配数据导出。
- 外键关联跳转、行详情、大字段查看。
- 测试数据生成和可视化查询构建器。

### 结构与对象

- 按数据库 / 模式 / 表 / 视图 / 例程 / 触发器 / 索引分层浏览。
- 对象多选和批量操作，常用对象置顶。
- 表结构、索引、外键和 DDL 查看与修改。
- 新建表设计器，支持复合主键、默认值、注释、索引和外键。
- ER 图、对象定义编辑、数据库文档导出。
- MySQL / PostgreSQL 服务器活动：进程、用户和授权管理。

### 同步与备份

- 结构同步：比较两个库或模式，生成并应用迁移 SQL。
- 数据同步：按主键比较，生成 INSERT / UPDATE / DELETE 后预览执行。
- 数据传输：按同名字段复制表数据。
- 逻辑备份和定时备份计划。

### AI 助手

- 支持 Claude、OpenAI、DeepSeek、Ollama 和兼容 OpenAI 的服务。
- 可以生成、解释、优化和修复 SQL、Redis 命令、mongosh 命令。
- API Key 存在系统钥匙串；生成结果只进入编辑器，不会自动执行。

## 下载

到 [Releases](https://github.com/mengqi19990203-creator/mydb/releases) 下载：

- macOS：universal `.dmg`，支持 Apple Silicon 和 Intel。
- Windows：NSIS 安装包 `*-setup.exe`。

安装包目前没有做代码签名。macOS 首次打开需要右键选择「打开」，或者执行：

```sh
xattr -dr com.apple.quarantine /Applications/mydb.app
```

Windows 会提示 SmartScreen，选择「更多信息 → 仍要运行」。

每个 Release 附带 `SHA256SUMS.txt`，下载后可以校验。

## 本地构建

需要 Node.js 24+、Rust 1.88+；macOS 还需要 Xcode Command Line Tools。

```sh
npm install
npm run tauri:dev    # 开发
npm run tauri:build  # 打包
npm run check        # 前端类型检查 + Rust 编译检查
```

Rust 测试：

```sh
cd src-tauri && cargo test
```

仓库带了一份示例 SQLite 数据库的建表脚本：

```sh
sqlite3 examples/demo.db < examples/seed.sql
```

然后在应用里打开 `examples/demo.db`。

更新记录见 [CHANGELOG.md](CHANGELOG.md)，架构说明见 [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)。

## 安全

mydb 没有服务端，也不做遥测。除了你主动发起的 AI 请求，数据库内容不会离开本机。密码和密钥存在系统钥匙串，不写配置文件；只读连接在命令层拦截写入。

完整说明见 [SECURITY.md](SECURITY.md)。

## 许可

架构思路参考 [DBX](https://github.com/t8y2/dbx)。项目使用 Apache-2.0 许可证，见 [LICENSE](LICENSE)。
