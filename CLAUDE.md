# mydb — 仓库约定

Tauri 2 + Rust + Vue 3 数据库客户端。完整项目说明见用户全局 `~/CLAUDE.md` 的 mydb 小节；本文件只放本仓库必须遵守的硬性规则。

## 变更记录（每次改动都要记）

- 每次改动完成后（无论来自终端 Claude Code，还是 VS Code 扩展里的 Claude 会话），立即写入 `CHANGELOG.md` 的 `[Unreleased]`：按「新增 / 修复 / 优化 / 内部」归类，一条改动一条记录，写清模块、行为变化和原因；用户不可见的内部重构也至少一行。
- 不要把多条无关改动合并成一条模糊记录；也不要漏掉「顺手修掉」的小问题。
- 普通提交不修改版本号：`package.json`、`src-tauri/Cargo.toml`、`src-tauri/tauri.conf.json`、`package-lock.json` 保持原值；只有用户明确说「更新版本」时才提升版本，并把 `[Unreleased]` 整体移入带日期的新版本小节。

## 提交与发布

- 用户未明确要求时，不自动提交、不打包、不覆盖 `/Applications/mydb.app`。
- 「更新app」：只打包并覆盖安装，不做提交/推送。
- 「合并代码」：先核对 `[Unreleased]` 已覆盖本次全部改动，再提交（Conventional Commits）并推送到 `origin`，随后执行「更新app」的打包、覆盖与校验。
- 详细步骤、验证清单与安装包流程见 `~/CLAUDE.md` 的 mydb 小节。

## 本仓库常用检查

- 前端：`npm run check`
- Rust：`. "$HOME/.cargo/env" && cd src-tauri && cargo test`
