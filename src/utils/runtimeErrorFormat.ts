export type RuntimeErrorSource =
  | "vue-render"
  | "vue-app"
  | "window-error"
  | "unhandled-rejection";

export interface RuntimeErrorReport {
  source: RuntimeErrorSource;
  message: string;
  detail: string;
  stack: string;
  timestamp: string;
}

const SOURCE_LABELS: Record<RuntimeErrorSource, string> = {
  "vue-render": "组件渲染",
  "vue-app": "应用运行",
  "window-error": "脚本异常",
  "unhandled-rejection": "未处理异步异常",
};

/** 从任意未知异常对象中提取可读消息与堆栈文本。 */
export function extractErrorInfo(err: unknown): { message: string; stack: string } {
  if (err instanceof Error) {
    return {
      message: err.message || err.name || "未知错误",
      stack: err.stack || `${err.name}: ${err.message}`,
    };
  }
  if (typeof err === "string") {
    return { message: err || "未知错误", stack: "" };
  }
  if (err && typeof err === "object") {
    const rec = err as Record<string, unknown>;
    const msg = typeof rec.message === "string" ? rec.message : JSON.stringify(err);
    const stack = typeof rec.stack === "string" ? rec.stack : "";
    return { message: msg || "未知错误", stack };
  }
  return { message: String(err), stack: "" };
}

/** 构造结构化前端错误报告。 */
export function buildRuntimeErrorReport(
  source: RuntimeErrorSource,
  err: unknown,
  detail = "",
  timestamp = new Date().toISOString(),
): RuntimeErrorReport {
  const { message, stack } = extractErrorInfo(err);
  return {
    source,
    message,
    detail: detail.trim(),
    stack: stack.trim(),
    timestamp,
  };
}

/** 将错误报告格式化为便于复制排查的纯文本。 */
export function formatRuntimeErrorText(report: RuntimeErrorReport): string {
  const lines = [
    `[ReadUX 前端异常] ${SOURCE_LABELS[report.source] ?? report.source}`,
    `时间: ${report.timestamp}`,
    `消息: ${report.message}`,
  ];
  if (report.detail) {
    lines.push(`上下文: ${report.detail}`);
  }
  if (report.stack) {
    lines.push("堆栈:");
    lines.push(report.stack);
  }
  return lines.join("\n");
}
