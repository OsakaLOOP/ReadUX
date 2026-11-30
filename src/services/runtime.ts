import { isTauri } from "@tauri-apps/api/core";

export type ReaduxRuntimeKind = "tauri" | "static-test" | "web-wasm";

function resolveWebMode(): ReaduxRuntimeKind {
  if (isTauri()) return "tauri";

  if (typeof window !== "undefined") {
    const param = new URLSearchParams(window.location.search).get("runtime");
    if (param === "wasm" || param === "web") return "web-wasm";
    if (param === "snapshot" || param === "static") return "static-test";
  }

  const envMode = import.meta.env.VITE_READUX_WEB_MODE;
  if (envMode === "wasm") return "web-wasm";
  if (envMode === "snapshot") return "static-test";

  // 保持原有 frontend/static/l7-inspector 与默认静态测试构建独立不受影响；
  // 正式静态 Web 构建通过 `--mode web` 或 `VITE_READUX_WEB_MODE=wasm` 激活 WASM 模式。
  if (import.meta.env.MODE === "web") return "web-wasm";
  if (import.meta.env.PROD || import.meta.env.MODE === "frontend" || import.meta.env.MODE === "static") {
    return "static-test";
  }
  return "tauri";
}

export const readuxRuntime: ReaduxRuntimeKind = resolveWebMode();
export const isTauriRuntime = readuxRuntime === "tauri";
export const isStaticTestMode = readuxRuntime === "static-test";
export const isWebWasmMode = readuxRuntime === "web-wasm";
/** 桌面端与正式 Web WASM 均具备本地词法/后处理能力，支持手动选区实时分析。 */
export const hasLocalNlpRuntime = isTauriRuntime || isWebWasmMode;
