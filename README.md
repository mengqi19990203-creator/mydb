# mydb

mydb 是一个桌面数据库客户端，支持 SQLite、MySQL / MariaDB、PostgreSQL、MongoDB 和 Redis。

平时同时用几种数据库时，不用为每一种装一个客户端，也不用在多个窗口之间复制 SQL。连接、查询、改数据、看结构、导入导出都放在一个窗口里完成。应用本地运行，没有服务端、账号体系或遥测。

技术栈是 Tauri 2 + Rust + Vue 3，SQL 编辑器用 CodeMirror 6，SQL 数据库访问用 SQLx。

![mydb 界面](docs/screenshots/ai-sql-assistant.png)

## 功能

- **连接**：SQLite、MySQL / MariaDB、PostgreSQL、MongoDB、Redis（单机 / Cluster / Sentinel），支持 SSH 隧道（Redis 仅单机）、SSL/TLS、连接分组、生产环境标记、只读模式和危险 SQL 确认。
- **查询**：CodeMirror SQL 编辑器，按数据库切换方言，表名 / 字段补全；多标签、分屏、多语句执行、手动事务、执行历史、参数、格式化和静态检查。
- **结果**：排序、筛选、冻结 / 隐藏列、结果固定与对比、转置、列剖析、图表；导出 CSV / JSON / Markdown / SQL / XLSX，支持按列脱敏。
- **表数据**：分页、筛选、行内编辑、批量修改、撤销 / 重做；修改可预览 SQL 后一次提交；CSV / JSON / Excel 导入，当前页或全量导出。
- **结构与对象**：数据库 / 模式 / 表 / 视图 / 例程分层浏览，支持多选批量操作；表结构、索引、外键和 DDL 修改，建表设计器、ER 图、数据库文档，以及 MySQL / PostgreSQL 服务器活动。
- **同步与备份**：结构同步、按主键的数据同步、数据传输、逻辑备份和定时备份。
- **AI 助手**：支持 Claude、OpenAI、DeepSeek、Ollama 及兼容服务，生成、解释、优化、修复 SQL、Redis 和 mongosh 命令；结果只进入编辑器，不自动执行。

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
