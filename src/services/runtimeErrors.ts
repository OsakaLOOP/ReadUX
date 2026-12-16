import { shallowRef, type App } from "vue";
import {
  buildRuntimeErrorReport,
  type RuntimeErrorReport,
  type RuntimeErrorSource,
} from "../utils/runtimeErrorFormat";

export const latestRuntimeError = shallowRef<RuntimeErrorReport | null>(null);

/** 从 Vue 组件实例中提取可读组件名称。 */
export function resolveVueComponentName(instance: unknown): string {
  if (!instance || typeof instance !== "object") return "";
  const inst = instance as {
    $options?: { name?: string; __name?: string };
    $?: { type?: { name?: string; __name?: string } };
  };
  return (
    inst.$options?.name ||
    inst.$options?.__name ||
    inst.$?.type?.__name ||
    inst.$?.type?.name ||
    ""
  );
}

/** 记录一条前端运行时异常到全局响应式状态。 */
export function recordRuntimeError(
  source: RuntimeErrorSource,
  err: unknown,
  detail = "",
): RuntimeErrorReport {
  const report = buildRuntimeErrorReport(source, err, detail);
  latestRuntimeError.value = report;
  return report;
}

/** 清除当前全局运行时异常状态。 */
export function clearRuntimeError() {
  latestRuntimeError.value = null;
}

/** 安装 Vue 全局异常与浏览器未捕获异常监听，返回卸载清理函数。 */
export function installGlobalErrorHandlers(app: App): () => void {
  const prevErrorHandler = app.config.errorHandler;
  app.config.errorHandler = (err, instance, info) => {
    const comp = resolveVueComponentName(instance);
    const detail = [comp ? `组件: ${comp}` : "", info ? `阶段: ${info}` : ""]
      .filter(Boolean)
      .join(" · ");
    recordRuntimeError("vue-app", err, detail);
    console.error("[ReadUX:VueError]", detail || info, err);
    if (typeof prevErrorHandler === "function") {
      prevErrorHandler(err, instance, info);
    }
  };

  const onWindowError = (event: ErrorEvent) => {
    const loc = event.filename ? `${event.filename}:${event.lineno}:${event.colno}` : "";
    recordRuntimeError("window-error", event.error ?? event.message, loc);
  };

  const onUnhandledRejection = (event: PromiseRejectionEvent) => {
    recordRuntimeError("unhandled-rejection", event.reason, "Promise 未捕获拒绝");
  };

  window.addEventListener("error", onWindowError);
  window.addEventListener("unhandledrejection", onUnhandledRejection);

  return () => {
    window.removeEventListener("error", onWindowError);
    window.removeEventListener("unhandledrejection", onUnhandledRejection);
  };
}
