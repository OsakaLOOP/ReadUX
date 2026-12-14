/**
 * Git 本地门禁与 CI 增量检查工具。
 *
 * 用法：
 *   node scripts/check_git_gates.mjs --large-files [files...]
 *   node scripts/check_git_gates.mjs --rustfmt-staged
 *   node scripts/check_git_gates.mjs --rustfmt-changed [base_ref]
 *   node scripts/check_git_gates.mjs --commit-msg <commit_msg_file>
 */
import { execFileSync, spawnSync } from "node:child_process";
import { existsSync, readFileSync, statSync } from "node:fs";
import { resolve } from "node:path";

const ROOT = resolve(import.meta.dirname, "..");
const MAX_STAGED_BYTES = 5 * 1024 * 1024;
const ALLOWED_TYPES = new Set([
  "feat",
  "fix",
  "docs",
  "style",
  "refactor",
  "perf",
  "test",
  "build",
  "ci",
  "chore",
  "revert",
]);
const ALLOWED_SCOPES = new Set([
  "morphology",
  "l9-catalog",
  "readux-nlp",
  "readux-core",
  "wasm",
  "desktop",
  "reader-grammar",
  "reader-ui",
  "annotation",
  "system1",
  "dev-tools",
  "ci",
  "docs",
]);

function gitLines(args) {
  const out = execFileSync("git", ["-C", ROOT, ...args], { encoding: "utf8" });
  return out
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter(Boolean);
}

function checkLargeFiles(files) {
  const targets =
    files.length > 0
      ? files
      : gitLines(["diff", "--cached", "--name-only", "--diff-filter=ACMR"]);
  const oversized = [];
  for (const rel of targets) {
    const abs = resolve(ROOT, rel);
    if (!existsSync(abs)) continue;
    const size = statSync(abs).size;
    if (size > MAX_STAGED_BYTES) {
      oversized.push(`${rel} (${(size / 1024 / 1024).toFixed(2)} MiB)`);
    }
  }
  if (oversized.length > 0) {
    console.error("拦截超限大文件（上限 5 MiB，请移至 Release resources-v1 或 .gitignore）：");
    for (const item of oversized) console.error(`  - ${item}`);
    process.exit(1);
  }
}

function isRustfmtCleanText(content) {
  const res = spawnSync("rustfmt", ["--edition", "2021", "--check"], {
    cwd: ROOT,
    input: content,
    encoding: "utf8",
  });
  return res.status === 0;
}

function runRustfmtCheck(files, baseRef = "HEAD") {
  const existing = files.filter((rel) => rel.endsWith(".rs") && existsSync(resolve(ROOT, rel)));
  if (existing.length === 0) return;
  const failures = [];
  for (const rel of existing) {
    const abs = resolve(ROOT, rel);
    const current = readFileSync(abs, "utf8");
    if (isRustfmtCleanText(current)) continue;
    // 仅对新增文件或基线原本符合 rustfmt 的文件强制阻断，避免修改历史大文件时引入无关全量重排 diff。
    const baseProbe = spawnSync("git", ["-C", ROOT, "show", `${baseRef}:${rel}`], {
      encoding: "utf8",
      maxBuffer: 16 * 1024 * 1024,
    });
    const isNewFile = baseProbe.status !== 0;
    const baseWasClean = !isNewFile && isRustfmtCleanText(baseProbe.stdout ?? "");
    if (isNewFile || baseWasClean) {
      failures.push(rel);
    }
  }
  if (failures.length > 0) {
    execFileSync("rustfmt", ["--edition", "2021", "--check", ...failures], {
      cwd: ROOT,
      stdio: "inherit",
    });
  }
}

function checkCommitMsg(filePath) {
  if (!filePath) {
    console.error("缺少 commit message 文件路径");
    process.exit(2);
  }
  const raw = readFileSync(filePath, "utf8");
  const lines = raw
    .split(/\r?\n/)
    .filter((line) => !line.startsWith("#"))
    .join("\n")
    .trim();
  if (!lines) {
    console.error("Commit 说明不能为空。");
    process.exit(1);
  }
  const subject = lines.split(/\r?\n/, 1)[0].trim();
  if (/^(Merge |Revert "|fixup! |squash! )/.test(subject)) return;

  const match = /^([a-z]+)(?:\(([^)]+)\))?(!)?: (.+)$/.exec(subject);
  if (!match) {
    console.error("Commit 格式不规范，须符合：<type>(<scope>): <简明中文说明>");
    console.error(`  当前内容：${subject}`);
    console.error(`  允许 type：${[...ALLOWED_TYPES].join(", ")}`);
    console.error(`  允许 scope：${[...ALLOWED_SCOPES].join(", ")}`);
    process.exit(1);
  }
  const [, type, scope] = match;
  if (!ALLOWED_TYPES.has(type)) {
    console.error(`未知 Commit type「${type}」，允许值：${[...ALLOWED_TYPES].join(", ")}`);
    process.exit(1);
  }
  if (scope && !ALLOWED_SCOPES.has(scope)) {
    console.error(`Commit scope「${scope}」不在收敛白名单中。`);
    console.error(`  允许 scope：${[...ALLOWED_SCOPES].join(", ")}`);
    process.exit(1);
  }
}

function resolveBaseRef(preferred) {
  for (const candidate of [preferred, "origin/master", "HEAD~1"]) {
    if (!candidate) continue;
    const probe = spawnSync("git", ["-C", ROOT, "rev-parse", "--verify", candidate], {
      stdio: "ignore",
    });
    if (probe.status === 0) return candidate;
  }
  return null;
}

const args = process.argv.slice(2);
const mode = args[0];
if (mode === "--large-files") {
  checkLargeFiles(args.slice(1));
} else if (mode === "--rustfmt-staged") {
  runRustfmtCheck(gitLines(["diff", "--cached", "--name-only", "--diff-filter=ACMR", "--", "*.rs"]), "HEAD");
} else if (mode === "--rustfmt-changed") {
  const base = resolveBaseRef(args[1]);
  if (base) {
    runRustfmtCheck(gitLines(["diff", "--name-only", "--diff-filter=ACMR", `${base}..HEAD`, "--", "*.rs"]), base);
  }
} else if (mode === "--commit-msg") {
  checkCommitMsg(args[1]);
} else {
  console.error("未知参数，请使用 --large-files | --rustfmt-staged | --rustfmt-changed | --commit-msg");
  process.exit(2);
}
