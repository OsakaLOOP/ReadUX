/**
 * 低噪音 Node 测试包装器：
 * - 全部通过时仅输出 1 行汇总，避免上百条通过用例刷屏占用上下文；
 * - 存在失败时输出失败用例块与原始错误详情，并保持非零退出码。
 */
import { spawnSync } from "node:child_process";

const args = process.argv.slice(2);
let stripTypes = false;
const preloadModules = [];
const patterns = [];

for (let i = 0; i < args.length; i += 1) {
  const arg = args[i];
  if (arg === "--strip-types") {
    stripTypes = true;
  } else if (arg === "--import" && i + 1 < args.length) {
    preloadModules.push(args[++i]);
  } else {
    patterns.push(arg);
  }
}

if (patterns.length === 0) {
  console.error("用法: node scripts/run_node_tests.mjs [--strip-types] [--import <mod>] <test-glob-or-file...>");
  process.exit(2);
}

const nodeArgs = ["--test", "--test-reporter=tap"];
if (stripTypes) {
  nodeArgs.push("--experimental-strip-types");
}
for (const mod of preloadModules) {
  nodeArgs.push("--import", mod);
}
nodeArgs.push(...patterns);

const result = spawnSync(process.execPath, nodeArgs, {
  encoding: "utf8",
  maxBuffer: 16 * 1024 * 1024,
});

const stdout = result.stdout ?? "";
const stderr = result.stderr ?? "";
const lines = stdout.split(/\r?\n/);

const stats = {};
for (const line of lines) {
  const m = /^#\s+(tests|pass|fail|cancelled|skipped|todo|duration_ms)\s+([0-9.]+)/.exec(line);
  if (m) {
    stats[m[1]] = Number(m[2]);
  }
}

if (result.status === 0) {
  const total = stats.tests ?? "?";
  const pass = stats.pass ?? "?";
  const skipped = stats.skipped ?? 0;
  const dur = typeof stats.duration_ms === "number" ? `${(stats.duration_ms / 1000).toFixed(2)}s` : "?";
  const skipNote = skipped > 0 ? `, ${skipped} skipped` : "";
  console.log(`PASS: ${pass}/${total} passed${skipNote} (${dur})`);
  process.exit(0);
}

// 失败时提取 not ok 用例块及 stderr 关键错误
const failureLines = [];
let capturing = false;
for (const line of lines) {
  if (/^\s*not ok\b/.test(line)) {
    capturing = true;
    failureLines.push(line);
    continue;
  }
  if (capturing) {
    if (/^\s*ok\b/.test(line) || /^1\.\.\d+/.test(line)) {
      capturing = false;
    } else {
      failureLines.push(line);
    }
  }
}

if (failureLines.length > 0) {
  console.error(failureLines.join("\n"));
} else if (stdout.trim()) {
  console.error(stdout.trim());
}

if (stderr.trim()) {
  const filteredErr = stderr
    .split(/\r?\n/)
    .filter((l) => !l.includes("ExperimentalWarning: SQLite"))
    .join("\n")
    .trim();
  if (filteredErr) {
    console.error(filteredErr);
  }
}

const total = stats.tests ?? "?";
const pass = stats.pass ?? "?";
const fail = stats.fail ?? "?";
console.error(`FAIL: ${pass}/${total} passed, ${fail} failed`);
process.exit(result.status ?? 1);
