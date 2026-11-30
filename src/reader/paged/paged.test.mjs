import assert from "node:assert/strict";
import test from "node:test";

import {
  alignVerticalParagraphGap,
  logicalToPhysicalPoint,
  mapPhysicalDirectionToPageDelta,
  pageTranslateX,
  quantizeVerticalPageWidth,
  rectToLogical,
  resolveColumnCount,
} from "./axis.ts";
import { classifyPointerMove, classifyTap, WheelTurnController } from "./gestures.ts";
import { ReadingHistoryStack } from "./history.ts";
import {
  BookPaginationIndex,
  computeHorizontalPages,
  computeVerticalPages,
  findPageIndexByCharOffset,
} from "./paginator.ts";

test("axis 竖排列宽量化、物理位移与逻辑坐标互逆映射", () => {
  const q = quantizeVerticalPageWidth(800, 20, 2.0); // linePitch = 40 -> 20 cols = 800
  assert.equal(q.linePitch, 40);
  assert.equal(q.columnsPerPage, 20);
  assert.equal(q.pageWidth, 800);
  assert.equal(q.extraPaddingX, 0);

  const q2 = quantizeVerticalPageWidth(815, 20, 2.0); // 20 cols = 800, extra = 7.5
  assert.equal(q2.columnsPerPage, 20);
  assert.equal(q2.pageWidth, 800);
  assert.equal(q2.extraPaddingX, 7.5);
  assert.equal(alignVerticalParagraphGap(22, 40), 40);

  assert.equal(pageTranslateX(500, "ltr"), -500);
  assert.equal(pageTranslateX(500, "rtl"), 500);
  assert.equal(mapPhysicalDirectionToPageDelta("left", "rtl"), 1);
  assert.equal(mapPhysicalDirectionToPageDelta("right", "rtl"), -1);
  assert.equal(mapPhysicalDirectionToPageDelta("right", "ltr"), 1);
  assert.equal(resolveColumnCount("auto", 1200, "horizontal-tb"), 2);
  assert.equal(resolveColumnCount("auto", 900, "horizontal-tb"), 1);
  assert.equal(resolveColumnCount("double", 1200, "vertical-rl"), 1);

  const logical = rectToLogical(
    { left: 100, right: 140, top: 20, bottom: 220, width: 40, height: 200 },
    "vertical-rl",
  );
  assert.deepEqual(logical, {
    inlineStart: 20,
    inlineEnd: 220,
    blockStart: -140,
    blockEnd: -100,
  });
  assert.deepEqual(logicalToPhysicalPoint(logical.inlineStart, logical.blockStart, "vertical-rl"), {
    x: 140,
    y: 20,
  });
});

test("paginator 横排分页、竖排防半列裁切、二分寻页与全书估算缓存", () => {
  const hPages = computeHorizontalPages(1660, 800, 60, [0, 300], [
    { left: 10, right: 300, charStart: 0, charEnd: 150 },
    { left: 880, right: 1200, charStart: 150, charEnd: 300 },
  ]);
  assert.equal(hPages.length, 2);
  assert.equal(hPages[1].offsetPx, 860);
  assert.equal(findPageIndexByCharOffset(hPages, 0), 0);
  assert.equal(findPageIndexByCharOffset(hPages, 150), 1);
  assert.equal(findPageIndexByCharOffset(hPages, 299), 1);

  // 竖排：stageRight = 1000, pageWidth = 200
  // 元素 1 占 [860, 1000] (宽 140)，元素 2 占 [760, 860] (宽 100，跨过 800 边界 -> 应整体推入下一页 offsetPx = 140)
  const vPages = computeVerticalPages(1000, 240, 200, [0, 100], [
    { left: 860, right: 1000, charStart: 0, charEnd: 60 },
    { left: 760, right: 860, charStart: 60, charEnd: 100 },
  ]);
  assert.equal(vPages.length, 2);
  assert.equal(vPages[0].offsetPx, 0);
  assert.equal(vPages[1].offsetPx, 140);
  assert.deepEqual(vPages[1].charRange, [60, 100]);

  const index = new BookPaginationIndex([
    { id: "s1", role: "content", charRange: [0, 1000], blocks: [] },
    { id: "s2", role: "content", charRange: [1000, 2000], blocks: [] },
  ], 500);
  assert.equal(index.getTotalPages(), 4);
  assert.equal(index.toGlobalPageIndex(1, 0), 2);
  assert.equal(index.fromGlobalPageIndex(3).sectionIndex, 1);
  assert.equal(index.findSectionIndexByCharOffset(1200), 1);
});

test("gestures 正文查词优先、边缘热区 RTL/LTR 映射、拖选与滚轮冷却", () => {
  const rtlCfg = {
    progression: "rtl",
    viewportWidth: 1000,
    tapZoneTurnPage: true,
    wheelTurnPage: true,
    immersiveChrome: true,
  };
  assert.deepEqual(
    classifyTap({ clientX: 50, viewportLeft: 0, hitTextOrCapsule: true }, rtlCfg),
    { kind: "lookup" },
  );
  assert.deepEqual(
    classifyTap({ clientX: 50, viewportLeft: 0, hitTextOrCapsule: false }, rtlCfg),
    { kind: "turn", delta: 1 },
  );
  assert.deepEqual(
    classifyTap({ clientX: 950, viewportLeft: 0, hitTextOrCapsule: false }, rtlCfg),
    { kind: "turn", delta: -1 },
  );
  assert.deepEqual(
    classifyTap({ clientX: 500, viewportLeft: 0, hitTextOrCapsule: false }, rtlCfg),
    { kind: "toggle-chrome" },
  );

  assert.deepEqual(
    classifyPointerMove(
      { dx: 8, dy: 0, durationMs: 50, pointerType: "mouse", startedOnText: true, shiftKey: false },
      rtlCfg,
    ),
    { kind: "drag-merge" },
  );
  assert.deepEqual(
    classifyPointerMove(
      { dx: 8, dy: 0, durationMs: 50, pointerType: "mouse", startedOnText: true, shiftKey: true },
      rtlCfg,
    ),
    { kind: "shift-select" },
  );

  const wheel = new WheelTurnController();
  assert.equal(wheel.handleWheel(0, 30, 1000, rtlCfg), 0);
  assert.equal(wheel.handleWheel(0, 35, 1020, rtlCfg), 1);
  assert.equal(wheel.handleWheel(0, 100, 1100, rtlCfg), 0); // 冷却期内忽略
  assert.equal(wheel.handleWheel(0, -70, 1300, rtlCfg), -1);
});

test("ReadingHistoryStack 支持去重入栈、后退与前进", () => {
  const history = new ReadingHistoryStack();
  assert.equal(history.canBack, false);
  history.push({ charOffset: 100, label: "第一章" });
  history.push({ charOffset: 110, label: "微调忽略" });
  history.push({ charOffset: 500, label: "第二章" });

  const prev = history.back({ charOffset: 900 });
  assert.equal(prev?.charOffset, 500);
  assert.equal(history.canForward, true);

  const next = history.forward({ charOffset: 500 });
  assert.equal(next?.charOffset, 900);
});
