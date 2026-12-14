/**
 * 在本地开发与新 worktree 初始化阶段安装 Lefthook Git 钩子；
 * CI 环境或非 Git 目录自动跳过。
 */
import { spawnSync } from "node:child_process";
import { existsSync } from "node:fs";
import { resolve } from "node:path";

const root = resolve(import.meta.dirname, "..");
if (process.env.CI || process.env.LEFTHOOK === "0" || !existsSync(resolve(root, ".git"))) {
  process.exit(0);
}

const bin = resolve(root, "node_modules", ".bin", process.platform === "win32" ? "lefthook.cmd" : "lefthook");
if (!existsSync(bin)) {
  process.exit(0);
}

const result = spawnSync(bin, ["install"], {
  cwd: root,
  stdio: "inherit",
  shell: process.platform === "win32",
});
process.exit(result.status ?? 0);
