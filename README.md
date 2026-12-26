# mydb

在同一个桌面客户端里管理 SQLite、MySQL / MariaDB、PostgreSQL、MongoDB 和 Redis。无需注册，连接配置保存在本机。

**[下载 macOS / Windows 版](https://github.com/mengqi19990203-creator/mydb/releases/latest)** · [更新记录](CHANGELOG.md) · [安全说明](SECURITY.md)

macOS 选通用版 `.dmg`，Windows 选 `-setup.exe`。当前安装包未签名。

![mydb 查询工作区与 SQL 助手](docs/screenshots/ai-sql-assistant.png)

## 日常使用

- **对比查询结果**　固定第一次查询的结果，修改 SQL 再运行，选「与当前结果对比」查看差异。
- **批量改表数据**　在表格里编辑多行，预览 SQL 后再提交。连接生产库时可开启只读模式。
- **排查 SQL 报错**　可选的 AI 助手能解释错误并建议改法，生成的语句由你决定是否执行。

## 本地试用

准备 Node.js 24+、Rust 1.88+ 和对应平台的 Tauri 2 构建环境，在仓库根目录运行以下命令。

```sh
npm ci
npm run tauri:dev
```

没有现成的数据库？另开终端，在仓库根目录用 [示例脚本](examples/seed.sql) 创建一个 SQLite 示例库。

```sh
test ! -e examples/demo.db && sqlite3 examples/demo.db < examples/seed.sql
```

在 mydb 中打开 `examples/demo.db`，执行 `SELECT * FROM active_users;` 即可看到每位用户的订单数。

[架构说明](docs/ARCHITECTURE.md) · [Apache-2.0](LICENSE) · [第三方代码与致谢](NOTICE)
