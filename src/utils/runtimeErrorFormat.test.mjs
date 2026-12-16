import assert from "node:assert/strict";
import test from "node:test";
import {
  buildRuntimeErrorReport,
  extractErrorInfo,
  formatRuntimeErrorText,
} from "./runtimeErrorFormat.ts";

test("extractErrorInfo extracts message and stack from Error, string, and plain objects", () => {
  const err = new TypeError("Cannot read properties of undefined (reading 'status_counts')");
  const info = extractErrorInfo(err);
  assert.equal(info.message, "Cannot read properties of undefined (reading 'status_counts')");
  assert.match(info.stack, /TypeError/);

  assert.deepEqual(extractErrorInfo("IPC timeout"), { message: "IPC timeout", stack: "" });
  assert.deepEqual(extractErrorInfo({ code: 500, message: "bad payload" }), {
    message: "bad payload",
    stack: "",
  });
});

test("buildRuntimeErrorReport and formatRuntimeErrorText preserve diagnostic fields", () => {
  const report = buildRuntimeErrorReport(
    "vue-render",
    new Error("render boom"),
    "组件: AnnotationWorkspace · 阶段: render function",
    "2026-12-16T02:45:00.000Z",
  );
  const text = formatRuntimeErrorText(report);
  assert.match(text, /组件渲染/);
  assert.match(text, /2026-12-16T02:45:00\.000Z/);
  assert.match(text, /render boom/);
  assert.match(text, /AnnotationWorkspace/);
  assert.match(text, /堆栈:/);
});
