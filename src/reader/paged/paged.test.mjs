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
import { resolveFootnoteTarget } from "./footnote.ts";
import { classifyPointerMove, classifyTap, WheelTurnController } from "./gestures.ts";
import { ReadingHistoryStack } from "./history.ts";
import {
  BookPaginationIndex,
  PagedAnchorTracker,
  computeHorizontalPages,
  computeVerticalPages,
  findPageIndexByCharOffset,
  splitOversizedSections,
} from "./paginator.ts";
import { PagedSlideController, resolveSlideTurnTiming } from "./slideScheduler.ts";
import {
  claimCustomHighlightsOwner,
  clearCustomHighlightsForOwner,
  partitionCrossPageScalars,
  scalarLength,
  scalarToUtf16Offset,
} from "./domRange.ts";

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
    classifyTap({ clientX: 50, viewportLeft: 0, hitTextOrCapsule: true, pointerType: "touch" }, rtlCfg),
    { kind: "lookup" },
  );
  assert.deepEqual(
    classifyTap({ clientX: 50, viewportLeft: 0, hitTextOrCapsule: false, pointerType: "touch" }, rtlCfg),
    { kind: "turn", delta: 1 },
  );
  assert.deepEqual(
    classifyTap({ clientX: 950, viewportLeft: 0, hitTextOrCapsule: false, pointerType: "touch" }, rtlCfg),
    { kind: "turn", delta: -1 },
  );
  // 桌面鼠标点击空白边缘不触发热区翻页，存在可关闭浮层时先消费点击
  assert.deepEqual(
    classifyTap({ clientX: 50, viewportLeft: 0, hitTextOrCapsule: false, pointerType: "mouse" }, { ...rtlCfg, immersiveChrome: false }),
    { kind: "none" },
  );
  assert.deepEqual(
    classifyTap({ clientX: 50, viewportLeft: 0, hitTextOrCapsule: false, pointerType: "touch", hasDismissibleOverlay: true }, rtlCfg),
    { kind: "none" },
  );
  assert.deepEqual(
    classifyTap({ clientX: 500, viewportLeft: 0, hitTextOrCapsule: false, pointerType: "touch" }, rtlCfg),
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

test("splitOversizedSections 按块边界拆分超长分节并保留原坐标与脚注解析", () => {
  const normalSec = {
    id: "sec-normal",
    role: "content",
    charRange: [0, 500],
    blocks: [
      {
        kind: "paragraph",
        id: "b-0",
        charRange: [0, 500],
        inlines: [{ kind: "text", text: "x", charRange: [0, 500] }],
      },
    ],
  };

  const largeBlocks = Array.from({ length: 10 }, (_, idx) => {
    const start = 1000 + idx * 1000;
    const end = start + 950;
    return {
      kind: "paragraph",
      id: `lb-${idx}`,
      charRange: [start, end],
      anchorIds: idx === 7 ? ["fn-target"] : undefined,
      inlines: [{ kind: "text", text: "a", charRange: [start, end] }],
    };
  });
  const largeSec = {
    id: "sec-large",
    role: "content",
    charRange: [1000, 10950],
    blocks: largeBlocks,
  };

  const split = splitOversizedSections([normalSec, largeSec], { maxChars: 3500, maxBlocks: 50 });
  assert.equal(split[0], normalSec);
  assert.ok(split.length > 2);
  assert.equal(split[1].id, "sec-large#part-1");
  assert.equal(split[1].charRange[0], 1000);
  assert.equal(split[split.length - 1].charRange[1], 10950);

  const fn = resolveFootnoteTarget(split, 0, "sec-large", "fn-target");
  assert.ok(fn);
  assert.equal(fn.targetCharOffset, 8000);
  assert.equal(fn.blocks[0].id, "lb-7");
});

test("BookPaginationIndex 测量更新与前缀和缓存保持全书页码查询一致", () => {
  const index = new BookPaginationIndex([
    { id: "s1", role: "content", charRange: [0, 1000], blocks: [] },
    { id: "s2", role: "content", charRange: [1000, 2000], blocks: [] },
    { id: "s3", role: "content", charRange: [2000, 3000], blocks: [] },
  ], 500);
  assert.equal(index.getTotalPages(), 6);
  assert.equal(index.toGlobalPageIndex(2, 1), 5);
  assert.deepEqual(index.fromGlobalPageIndex(4), {
    sectionIndex: 2,
    pageIndexInSection: 0,
    estimatedCharOffset: 2000,
  });

  // 实测 s1 为 3 页，应刷新全局前缀和偏移
  index.setMeasuredSection("s1", [
    { pageIndexInSection: 0, offsetPx: 0, widthPx: 500, charRange: [0, 330] },
    { pageIndexInSection: 1, offsetPx: 500, widthPx: 500, charRange: [330, 660] },
    { pageIndexInSection: 2, offsetPx: 1000, widthPx: 500, charRange: [660, 1000] },
  ], "sig-1");
  assert.equal(index.toGlobalPageIndex(0, 2), 2);
  assert.equal(index.toGlobalPageIndex(1, 0), 3);
  assert.equal(index.fromGlobalPageIndex(2).estimatedCharOffset, 660);
});

test("PagedSlideController 在单次翻页平滑过渡并在连续按键时按触发频率均等收敛", () => {
  const timingSingle = resolveSlideTurnTiming({
    nowMs: 1000,
    lastTurnAtMs: null,
    smoothedIntervalMs: null,
    repeat: false,
    animation: "slide",
  });
  assert.equal(timingSingle.continuous, false);
  assert.equal(timingSingle.durationMs, 140);

  // 连续 33ms 键盘重复触发时，单步收敛时长应严格小于触发间隔以防止累积滞后
  const timingRepeat = resolveSlideTurnTiming({
    nowMs: 1033,
    lastTurnAtMs: 1000,
    smoothedIntervalMs: null,
    repeat: true,
    animation: "slide",
  });
  assert.equal(timingRepeat.continuous, true);
  assert.ok(timingRepeat.durationMs >= 16 && timingRepeat.durationMs < 33);

  let clock = 0;
  let nextId = 1;
  const scheduled = new Map();
  const renders = [];
  let settledCount = 0;

  const ctrl = new PagedSlideController({
    now: () => clock,
    requestFrame: (cb) => {
      const id = nextId++;
      scheduled.set(id, cb);
      return id;
    },
    cancelFrame: (id) => {
      scheduled.delete(id);
    },
    onRender: (x) => renders.push(x),
    onSettled: () => { settledCount += 1; },
  });

  const stepFrames = (targetMs) => {
    while (clock < targetMs) {
      clock = Math.min(targetMs, clock + 16);
      const callbacks = [...scheduled.values()];
      scheduled.clear();
      for (const cb of callbacks) cb(clock);
    }
  };

  // 1) 单次连按（repeat: false，间隔 60ms）：首击 140ms 平滑过渡，后续按 60ms 收敛节奏稳步插值到达目标页位
  for (let page = 1; page <= 4; page++) {
    ctrl.turnTo(-page * 800, { animation: "slide", repeat: false });
    stepFrames(clock + 60);
    if (page === 1) {
      assert.ok(ctrl.currentX < 0 && ctrl.currentX > -800);
    } else {
      assert.equal(ctrl.currentX, -page * 800);
    }
  }
  assert.equal(settledCount, 3);
  assert.ok(renders.some((x) => x < -800 && x > -1600));

  // 2) 长按 repeat: true 应同步立即提交每页位姿，避免 rAF 在连按间隙被取消导致画布静默
  const renderCountBeforeRepeat = renders.length;
  ctrl.turnTo(-4000, { animation: "slide", repeat: true });
  assert.equal(ctrl.currentX, -4000);
  assert.equal(renders.length, renderCountBeforeRepeat + 1);
  assert.equal(ctrl.active, false);

  // 3) 若上一帧 rAF 一帧都未执行即被新调用打断，也应立即直写提交，防止饥饿
  ctrl.turnTo(-4800, { animation: "slide", repeat: false });
  assert.equal(ctrl.active, true);
  ctrl.turnTo(-5600, { animation: "slide", repeat: false });
  assert.equal(ctrl.currentX, -5600);
  assert.equal(ctrl.active, false);

  // 4) 非 slide 模式应立即跳转
  ctrl.turnTo(-6400, { animation: "none" });
  assert.equal(ctrl.currentX, -6400);
  assert.equal(ctrl.active, false);
});

test("paginator 亚像素分桶、空页跳过与未测量分节页码估算", () => {
  // stride = 800 + 48 = 848；第 2 页起始处存在 -0.4px 亚像素偏移（847.6），仍应归入第 2 页
  const hPages = computeHorizontalPages(1648, 800, 48, [0, 200], [
    { left: 0, right: 400, charStart: 0, charEnd: 100 },
    { left: 847.6, right: 1200, charStart: 100, charEnd: 200 },
  ]);
  assert.deepEqual(hPages[0].charRange, [0, 100]);
  assert.deepEqual(hPages[1].charRange, [100, 200]);
  assert.equal(findPageIndexByCharOffset(hPages, 100), 1);

  // 空页边界跳过：offset 100 位于空页 [100, 100] 与正文页 [100, 200] 交界处时应命中正文页
  const withEmpty = [
    { pageIndexInSection: 0, offsetPx: 0, widthPx: 800, charRange: [0, 100] },
    { pageIndexInSection: 1, offsetPx: 848, widthPx: 800, charRange: [100, 100] },
    { pageIndexInSection: 2, offsetPx: 1696, widthPx: 800, charRange: [100, 200] },
  ];
  assert.equal(findPageIndexByCharOffset(withEmpty, 100), 2);

  // 未测量分节按字符比例估算页码，已测量分节切换为实测精确页索引
  const index = new BookPaginationIndex([
    { id: "s1", role: "content", charRange: [0, 1000], blocks: [] },
    { id: "s2", role: "content", charRange: [1000, 3000], blocks: [] },
  ], 500);
  assert.equal(index.findPageIndexInSectionByCharOffset(1, 1100), 0);
  assert.equal(index.findPageIndexInSectionByCharOffset(1, 2500), 3);

  index.setMeasuredSection("s2", [
    { pageIndexInSection: 0, offsetPx: 0, widthPx: 500, charRange: [1000, 1800] },
    { pageIndexInSection: 1, offsetPx: 500, widthPx: 500, charRange: [1800, 3000] },
  ], "sig-1");
  assert.equal(index.findPageIndexInSectionByCharOffset(1, 2500), 1);
});

test("domRange 二分跨页切分、码点换算与双实例高亮持有者仲裁", () => {
  const sample = "𠮷野の風";
  assert.equal(scalarLength(sample), 4);
  assert.equal(scalarToUtf16Offset(sample, 1), 2);
  assert.equal(scalarToUtf16Offset(sample, 3), 4);

  const pieces = partitionCrossPageScalars(100, 112, (offset) => {
    if (offset < 104) return 0;
    if (offset < 109) return 1;
    return 2;
  });
  assert.deepEqual(pieces, [
    { charStart: 100, charEnd: 104, bin: 0 },
    { charStart: 104, charEnd: 109, bin: 1 },
    { charStart: 109, charEnd: 112, bin: 2 },
  ]);

  const registry = new Map();
  const mainOwner = Symbol("main");
  const lensOwner = Symbol("lens");

  claimCustomHighlightsOwner(mainOwner, registry);
  registry.set("readux-search-hit", { id: "main-hit" });

  // 透镜层接管并写入高亮后，旧主画布的清理调用不应误清透镜高亮
  claimCustomHighlightsOwner(lensOwner, registry);
  registry.set("readux-search-hit", { id: "lens-hit" });
  assert.equal(clearCustomHighlightsForOwner(mainOwner, registry), false);
  assert.deepEqual(registry.get("readux-search-hit"), { id: "lens-hit" });

  // 主画布重新接管后，透镜层卸载清理亦不应误清主画布高亮
  claimCustomHighlightsOwner(mainOwner, registry);
  registry.set("readux-search-hit", { id: "main-hit-2" });
  assert.equal(clearCustomHighlightsForOwner(lensOwner, registry), false);
  assert.deepEqual(registry.get("readux-search-hit"), { id: "main-hit-2" });

  assert.equal(clearCustomHighlightsForOwner(mainOwner, registry), true);
  assert.equal(registry.has("readux-search-hit"), false);
});

test("PagedAnchorTracker 保持偏移决定页码，开关侧边栏不漂移且翻页/聚焦一致", () => {
  const fullPages = [
    { pageIndexInSection: 0, offsetPx: 0, widthPx: 800, charRange: [0, 800] },
    { pageIndexInSection: 1, offsetPx: 848, widthPx: 800, charRange: [800, 1600] },
    { pageIndexInSection: 2, offsetPx: 1696, widthPx: 800, charRange: [1600, 2400] },
  ];
  const narrowPages = [
    { pageIndexInSection: 0, offsetPx: 0, widthPx: 400, charRange: [0, 350] },
    { pageIndexInSection: 1, offsetPx: 448, widthPx: 400, charRange: [350, 720] },
    // 窄页 2 起点 720 前移至全宽第 0 页尾端，但包含第 1 页前半的 850
    { pageIndexInSection: 2, offsetPx: 896, widthPx: 400, charRange: [720, 1120] },
    { pageIndexInSection: 3, offsetPx: 1344, widthPx: 400, charRange: [1120, 1520] },
    { pageIndexInSection: 4, offsetPx: 1792, widthPx: 400, charRange: [1520, 1920] },
  ];

  // 1. 全宽第 1 页点词 -> 开启侧边栏 -> 未翻页退出 -> 仍回到全宽第 1 页
  const tracker = new PagedAnchorTracker(800);
  assert.equal(tracker.followFocus([850, 854], fullPages[1].charRange), true);
  assert.equal(tracker.offset, 850);
  assert.equal(tracker.isImageOnly, false);
  const narrowIdx = findPageIndexByCharOffset(narrowPages, tracker.offset);
  assert.equal(narrowIdx, 2);
  // 退出侧边栏重排时不以窄页起点 720 反写偏移，故全宽仍定位于第 1 页
  assert.equal(findPageIndexByCharOffset(fullPages, tracker.offset), 1);

  // 2. 开启侧边栏期间向前翻页后退出 -> 偏移已同步到新窄页，退出落到对应全宽页
  tracker.syncToPage(narrowPages, 4); // 1520
  assert.equal(tracker.offset, 1520);
  assert.equal(findPageIndexByCharOffset(fullPages, tracker.offset), 1);
  // 再于新窄页点选词条，偏移跟随焦点走并可定位到第 2 页
  assert.equal(tracker.followFocus([1650, 1654], narrowPages[4].charRange), true);
  assert.equal(tracker.offset, 1650);
  assert.equal(findPageIndexByCharOffset(fullPages, tracker.offset), 2);

  // 3. 离页词条（如侧边栏联查或 [0,0] 搜索）不得劫持当前页锚点
  assert.equal(tracker.followFocus([0, 0], narrowPages[4].charRange), false);
  assert.equal(tracker.followFocus([200, 205], narrowPages[4].charRange), false);
  assert.equal(tracker.offset, 1650);

  // 4. 跨页首词条截断至当前页起点，防止退回前一页
  const pageStartTracker = new PagedAnchorTracker(800);
  assert.equal(pageStartTracker.followFocus([796, 804], fullPages[1].charRange), true);
  assert.equal(pageStartTracker.offset, 800);
});

test("纯图片页识别与跨重排定位（含连续插图与图文混排区分）", () => {
  // 1. 独立纯图章节（无正文范围）
  const coverPages = computeHorizontalPages(800, 800, 48, [0, 0], [], [
    { left: 100, right: 700, charOffset: 0 },
  ]);
  assert.equal(coverPages.length, 1);
  assert.equal(coverPages[0].imageOnly, true);
  assert.equal(coverPages[0].imageAnchorOffset, 0);

  // 2. 正文章节内：正文 + 连续 2 张纯图页 + 正文（第 3 页图文混排不算纯图页）
  const fullWithImages = computeHorizontalPages(
    3344,
    800,
    48,
    [0, 1600],
    [
      { left: 10, right: 600, charStart: 0, charEnd: 780 },
      { left: 2600, right: 3200, charStart: 800, charEnd: 1600 },
    ],
    [
      { left: 900, right: 1500, charOffset: 800 },
      { left: 1750, right: 2350, charOffset: 800 },
      { left: 2600, right: 2800, charOffset: 800 },
    ],
  );
  assert.equal(fullWithImages.length, 4);
  assert.equal(fullWithImages[0].imageOnly, undefined);
  assert.equal(fullWithImages[1].imageOnly, true);
  assert.equal(fullWithImages[1].imageAnchorOffset, 800);
  assert.equal(fullWithImages[2].imageOnly, true);
  assert.equal(fullWithImages[2].imageAnchorOffset, 800);
  assert.equal(fullWithImages[3].imageOnly, undefined);

  // 窄屏重排后前置正文末字符从 780 变为 740，两张纯图页仍保留 imageAnchorOffset=800
  const narrowWithImages = computeHorizontalPages(
    2192,
    400,
    48,
    [0, 1600],
    [
      { left: 10, right: 350, charStart: 0, charEnd: 400 },
      { left: 460, right: 800, charStart: 400, charEnd: 740 },
      { left: 1850, right: 2150, charStart: 800, charEnd: 1600 },
    ],
    [
      { left: 920, right: 1280, charOffset: 800 },
      { left: 1380, right: 1740, charOffset: 800 },
    ],
  );
  assert.equal(narrowWithImages.length, 5);
  assert.equal(narrowWithImages[2].imageOnly, true);
  assert.equal(narrowWithImages[3].imageOnly, true);
  assert.equal(narrowWithImages[4].imageOnly, undefined);

  // 停留在第 1 张纯图页 -> 重排仍落回第 1 张纯图页
  const imgTracker = new PagedAnchorTracker(0);
  imgTracker.syncToPage(fullWithImages, 1);
  assert.equal(imgTracker.isImageOnly, true);
  assert.equal(imgTracker.imageOrdinal, 0);
  assert.equal(
    findPageIndexByCharOffset(narrowWithImages, imgTracker.offset, { imageOnlyOrdinal: imgTracker.imageOrdinal }),
    2,
  );

  // 翻到第 2 张纯图页 -> 重排仍落回第 2 张纯图页
  imgTracker.syncToPage(fullWithImages, 2);
  assert.equal(imgTracker.isImageOnly, true);
  assert.equal(imgTracker.imageOrdinal, 1);
  assert.equal(
    findPageIndexByCharOffset(narrowWithImages, imgTracker.offset, { imageOnlyOrdinal: imgTracker.imageOrdinal }),
    3,
  );

  // 翻到后续正文页或显式跳转至 800 -> 自动跳过纯图页落入正文页
  imgTracker.syncToPage(fullWithImages, 3);
  assert.equal(imgTracker.isImageOnly, false);
  assert.equal(imgTracker.imageOrdinal, null);
  assert.equal(
    findPageIndexByCharOffset(narrowWithImages, imgTracker.offset, { imageOnlyOrdinal: imgTracker.imageOrdinal }),
    4,
  );
  imgTracker.setExplicit(800);
  assert.equal(
    findPageIndexByCharOffset(narrowWithImages, imgTracker.offset, { imageOnlyOrdinal: imgTracker.imageOrdinal }),
    4,
  );

  // 3. 竖排模式纯图页识别
  const vPages = computeVerticalPages(1000, 600, 200, [0, 200], [
    { left: 860, right: 1000, charStart: 0, charEnd: 60 },
    { left: 620, right: 780, atomic: true, isImage: true, imageCharOffset: 60 },
    { left: 420, right: 580, charStart: 60, charEnd: 200 },
  ]);
  assert.equal(vPages.length, 3);
  assert.equal(vPages[0].imageOnly, undefined);
  assert.equal(vPages[1].imageOnly, true);
  assert.equal(vPages[1].imageAnchorOffset, 60);
  assert.equal(vPages[2].imageOnly, undefined);
});
