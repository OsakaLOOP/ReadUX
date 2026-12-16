import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { gzipSync } from "node:zlib";

import { resolveCargoTargetDir } from "./cargo_target.mjs";

const ROOT = resolve(import.meta.dirname, "..");
const TARGET_DIR = resolveCargoTargetDir(ROOT);
const WASM_PATH = resolve(TARGET_DIR, "wasm32-unknown-unknown/wasm-release/readux_wasm.wasm");
const WEB_OUT = resolve(ROOT, "src/wasm/pkg");
const NODE_OUT = resolve(TARGET_DIR, "wasm-pkg-node");

function run(cmd, args, envExtra = {}) {
  console.log(`> ${cmd} ${args.join(" ")}`);
  execFileSync(cmd, args, {
    cwd: ROOT,
    stdio: "inherit",
    env: { ...process.env, ...envExtra },
  });
}

function hasCommand(cmd) {
  try {
    execFileSync(process.platform === "win32" ? "where" : "which", [cmd], { stdio: "ignore" });
    return true;
  } catch {
    return false;
  }
}

const extraEnv = process.env.RUSTFLAGS
  ? {
      RUSTFLAGS: process.env.RUSTFLAGS.includes("target-feature=+simd128")
        ? process.env.RUSTFLAGS
        : `${process.env.RUSTFLAGS} -C target-feature=+simd128`,
    }
  : {};

run(
  "cargo",
  ["build", "-p", "readux-wasm", "--target", "wasm32-unknown-unknown", "--profile", "wasm-release"],
  extraEnv,
);

mkdirSync(WEB_OUT, { recursive: true });
mkdirSync(NODE_OUT, { recursive: true });

run("wasm-bindgen", ["--target", "web", "--out-dir", WEB_OUT, WASM_PATH]);
run("wasm-bindgen", ["--target", "nodejs", "--out-dir", NODE_OUT, WASM_PATH]);
writeFileSync(resolve(NODE_OUT, "package.json"), JSON.stringify({ type: "commonjs" }, null, 2));

if (hasCommand("wasm-opt")) {
  for (const outDir of [WEB_OUT, NODE_OUT]) {
    const bgWasm = resolve(outDir, "readux_wasm_bg.wasm");
    if (existsSync(bgWasm)) {
      run("wasm-opt", ["-O3", "--enable-simd", bgWasm, "-o", bgWasm]);
    }
  }
}

const webWasm = resolve(WEB_OUT, "readux_wasm_bg.wasm");
if (existsSync(webWasm)) {
  const rawBytes = statSync(webWasm).size;
  const gzBytes = gzipSync(readFileSync(webWasm)).length;
  console.log(
    `WASM 构建完成：raw=${(rawBytes / 1024 / 1024).toFixed(2)} MiB (${rawBytes} bytes), gzip=${(gzBytes / 1024).toFixed(1)} KiB`,
  );
}
