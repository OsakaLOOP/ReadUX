import { execFileSync } from "node:child_process";
import { existsSync } from "node:fs";
import { dirname, isAbsolute, resolve } from "node:path";

/**
 * 解析工作区共享 Cargo target 目录（优先使用 CARGO_TARGET_DIR，否则回退主工作区 target）。
 */
export function resolveCargoTargetDir(repoRoot) {
  const envDir = (process.env.CARGO_TARGET_DIR || "").trim();
  if (envDir) {
    return resolve(repoRoot, envDir);
  }
  try {
    const commonRaw = execFileSync("git", ["-C", repoRoot, "rev-parse", "--git-common-dir"], {
      encoding: "utf8",
      stdio: ["ignore", "pipe", "ignore"],
    }).trim();
    if (commonRaw) {
      const commonDir = isAbsolute(commonRaw) ? commonRaw : resolve(repoRoot, commonRaw);
      const mainRoot = dirname(commonDir);
      if (existsSync(mainRoot)) {
        return resolve(mainRoot, "target");
      }
    }
  } catch {
    // 忽略 git 不可用情况，回退当前仓库 target。
  }
  return resolve(repoRoot, "target");
}
