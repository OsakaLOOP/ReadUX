import assert from "node:assert/strict";
import test from "node:test";
import { computeCoreViewportRange } from "./viewportRange.ts";

function textRow(start, end) {
  return {
    key: `paragraph-${start}`,
    kind: "text",
    paragraph: { id: `p-${start}`, kind: "paragraph", text: "x", charRange: [start, end] },
  };
}

function imageRow(offset) {
  return {
    key: `img-${offset}`,
    kind: "image",
    layout: "single",
    items: [{ image: { id: `img-${offset}`, src: "a.png", charOffset: offset } }],
  };
}

test("续读收敛前固定锚定 initialOffset 起算，不向前减 768", () => {
  const rows = [textRow(0, 500), textRow(500, 1000), textRow(1000, 2000)];
  const range = computeCoreViewportRange({
    offsetRestored: false,
    initialOffset: 1000,
    currentOffset: 0,
    scrollTop: 0,
    clientHeight: 800,
    textLength: 5000,
    rows,
    virtualItems: [{ index: 0, start: 0, end: 100 }],
  });
  assert.deepEqual(range, [1000, 2536]);
});

test("核心可视范围严格剔除屏幕外 overscan 行且不向前扩展", () => {
  const rows = [
    textRow(0, 400),
    textRow(400, 800),
    textRow(800, 1200),
    textRow(1200, 1600),
  ];
  // index 0 在 scrollTop 上方（overscan），index 3 在视口下方（overscan），仅 index 1..2 真实可见
  const virtualItems = [
    { index: 0, start: 0, end: 200 },
    { index: 1, start: 200, end: 500 },
    { index: 2, start: 500, end: 850 },
    { index: 3, start: 850, end: 1200 },
  ];
  const range = computeCoreViewportRange({
    offsetRestored: true,
    initialOffset: 0,
    currentOffset: 400,
    scrollTop: 220,
    clientHeight: 600,
    textLength: 2000,
    rows,
    virtualItems,
  });
  assert.deepEqual(range, [400, 1200]);
});

test("可视区全为图片行时顺延至紧随其后的首段正文", () => {
  const rows = [imageRow(0), imageRow(0), textRow(0, 320)];
  const range = computeCoreViewportRange({
    offsetRestored: true,
    initialOffset: 0,
    currentOffset: 0,
    scrollTop: 0,
    clientHeight: 700,
    textLength: 320,
    rows,
    virtualItems: [
      { index: 0, start: 0, end: 300 },
      { index: 1, start: 300, end: 600 },
    ],
  });
  assert.deepEqual(range, [0, 320]);
});
