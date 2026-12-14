/**
 * 无打包资源与前端构建前提下执行 Tauri 宿主编译检查（兼容 CI 与新 worktree）。
 *
 * 用法：node scripts/check_tauri.mjs [cargo check 附加参数...]
 */
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync } from "node:fs";
import { resolve } from "node:path";

const root = resolve(import.meta.dirname, "..");
const distDir = resolve(root, "dist");
if (!existsSync(distDir)) {
  mkdirSync(distDir, { recursive: true });
}

const extraArgs = process.argv.slice(2);
const tauriConfig = process.env.TAURI_CONFIG || JSON.stringify({ bundle: { resources: [] } });
const result = spawnSync("cargo", ["check", "-p", "tauri-app", ...extraArgs], {
  cwd: root,
  stdio: "inherit",
  env: {
    ...process.env,
    TAURI_CONFIG: tauriConfig,
  },
});

process.exit(result.status ?? 1);
