#!/usr/bin/env node
// 生成 Tauri 更新清单 latest.json。
// 用法：node scripts/make-latest-json.mjs <资产目录> <tag> <owner/repo> [说明文件]
//
// 资产目录里应包含已上传的签名产物：
//   macOS  *.app.tar.gz 及同名 .sig（universal 包同时供 darwin-aarch64/x86_64）
//   Windows *-setup.exe 及同名 .sig
// 若没有任何签名产物（例如未配置签名密钥的构建），直接跳过并返回 0。
import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";

const [distArg, tag, repo, notesArg] = process.argv.slice(2);
if (!distArg || !tag || !repo) {
  console.error(
    "用法: node scripts/make-latest-json.mjs <dist> <tag> <owner/repo> [notes]",
  );
  process.exit(2);
}

const version = tag.replace(/^v/, "");
const files = readdirSync(distArg).sort();
const notes =
  notesArg && existsSync(notesArg)
    ? readFileSync(notesArg, "utf8").trim()
    : "";

function pick(pattern, label) {
  const matches = files.filter((name) => pattern.test(name));
  if (matches.length > 1) {
    console.error(`${label} 存在多个候选：${matches.join(", ")}`);
    process.exit(1);
  }
  return matches[0] ?? null;
}

function entry(name) {
  const signaturePath = path.join(distArg, `${name}.sig`);
  if (!existsSync(signaturePath)) {
    console.error(`缺少签名文件：${signaturePath}`);
    process.exit(1);
  }
  return {
    signature: readFileSync(signaturePath, "utf8").trim(),
    url: `https://github.com/${repo}/releases/download/${tag}/${encodeURIComponent(name)}`,
  };
}

const platforms = {};
const macAsset = pick(/\.app\.tar\.gz$/, "macOS 更新包");
if (macAsset) {
  const value = entry(macAsset);
  platforms["darwin-aarch64"] = value;
  platforms["darwin-x86_64"] = { ...value };
}
const winAsset = pick(/-setup\.exe$/, "Windows 更新包");
if (winAsset) {
  platforms["windows-x86_64"] = entry(winAsset);
}

if (!Object.keys(platforms).length) {
  console.log("没有找到签名更新产物，跳过 latest.json");
  process.exit(0);
}

const manifest = {
  version,
  notes,
  pub_date: new Date().toISOString(),
  platforms,
};
const target = path.join(distArg, "latest.json");
writeFileSync(target, `${JSON.stringify(manifest, null, 2)}\n`);
console.log(`已写入 ${target}（${version}，${Object.keys(platforms).join(", ")}）`);
