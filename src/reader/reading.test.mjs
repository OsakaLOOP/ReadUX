import assert from "node:assert/strict";
import test from "node:test";
import { DEFAULT_READER_APPEARANCE, normalizeAppearance, readingEstimate } from "./reading.ts";

test("阅读排版设置始终限制在可用范围", () => {
  assert.deepEqual(normalizeAppearance({ fontSize: 100, lineHeight: 0, paragraphGap: 18 }), {
    ...DEFAULT_READER_APPEARANCE,
    fontSize: 32,
    lineHeight: 1.5,
    paragraphGap: 18,
    contentWidth: 760,
  });
});

test("墨水屏主题强制禁用翻页动画并归一化新增字段", () => {
  const normalized = normalizeAppearance({
    theme: "eink",
    pageAnimation: "slide",
    letterSpacing: 0.5,
    pageMarginX: 10,
    pageMarginY: 200,
    viewMode: "scroll",
    writingMode: "vertical-rl",
    columnMode: "double",
    fontFamily: "mincho",
    rubyMode: "author",
  });
  assert.equal(normalized.theme, "eink");
  assert.equal(normalized.pageAnimation, "none");
  assert.equal(normalized.letterSpacing, 0.12);
  assert.equal(normalized.pageMarginX, 24);
  assert.equal(normalized.pageMarginY, 88);
  assert.equal(normalized.viewMode, "scroll");
  assert.equal(normalized.writingMode, "vertical-rl");
  assert.equal(normalized.columnMode, "double");
  assert.equal(normalized.fontFamily, "mincho");
  assert.equal(normalized.rubyMode, "author");
});

test("阅读预计完成按剩余正文字符计算", () => {
  const estimate = readingEstimate(400, 1200, new Date("2026-07-20T10:00:00"));
  assert.equal(estimate.percent, 1 / 3);
  assert.equal(estimate.remainingMinutes, 2);
  assert.match(estimate.completionLabel, /10:02|10：02/);
});
