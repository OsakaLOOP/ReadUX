import test from "node:test";
import assert from "node:assert/strict";
import {
  MAX_PAGED_LENS_SETTLED_ALIGNS,
  MAX_PAGED_STRUT_SETTLE_PASSES,
  computePagedLineGapAdjustments,
  findOrRegisterPagedLineSlot,
  hasPageSimplifiedDecorations,
  isRectInClipBounds,
  resolvePagedColBucket,
  resolvePagedStrutSettleDecision,
  shouldApplyPagedLensTransform,
  shouldMountPagedSyntaxOverlay,
  shouldSuppressPagedParticlePopover,
} from "./syntaxHelpers.ts";

function makeMinimalCorpus() {
  return {
    version: 3,
    textLength: 20,
    sentences: [],
    bunsetsu: [],
    clauses: [],
    modifications: [],
    caseRelations: [],
    coordinations: [],
    phrases: [],
    constructions: [
      {
        unitId: "u0",
        unitIndex: 0,
        id: "occ0",
        globalKey: "u0:occ0",
        ruleId: "g3.wake_ga_nai",
        entryId: "construction.wake_ga_nai",
        category: "functional_predicate",
        status: "observed",
        fullSpanRange: [2, 10],
        skeletonRanges: [[5, 10]],
        morphemeIndices: [1, 2],
        slots: [],
        variantIds: [],
        evidence: [],
        supersededByGlobalKey: null,
      },
    ],
    relationExplanations: [
      {
        unitId: "u0",
        unitIndex: 0,
        id: "rel0",
        globalKey: "u0:rel0",
        targetKind: "case_relation",
        l7RefId: "cr0",
        entryId: "relation.stack.ni_ha",
        shortLabel: "对比",
        refinedRoleTitle: "格关系与主题对比",
        preservesL7Label: false,
        status: "observed",
        representativeSurface: "には",
        representativeRange: [12, 14],
        representativeMorphemeIndices: [4, 5],
        sourceSurface: "彼",
        sourceRange: [11, 12],
        sourceMorphemeIndices: [3],
        targetSurface: "難しい",
        targetRange: [14, 17],
        targetMorphemeIndices: [6],
        particleStack: [
          {
            surface: "に",
            lemma: "に",
            role: "case",
            roleLabel: "格关系",
            entryId: "relation.case.ni",
            charRange: [12, 13],
            morphemeIndices: [4],
          },
          {
            surface: "は",
            lemma: "は",
            role: "topic_contrast",
            roleLabel: "主题与对比",
            entryId: "relation.case.ha",
            charRange: [13, 14],
            morphemeIndices: [5],
          },
        ],
        relatedL4OperatorIds: [],
        candidateSenseIds: [],
        evidence: [],
      },
    ],
    morphologyGroups: [],
    grammarIndex: new Map(),
    primaryEdgeBySrc: new Map(),
    edgeByKey: new Map(),
    sentenceByKey: new Map(),
    bunsetsuByKey: new Map(),
    clauseByKey: new Map(),
    phenomena: new Map(),
  };
}

test("分页阅读器简化正文装饰仅在开启下划线开关、关闭弧线且页内命中高信息量复合对象时启用", () => {
  const corpus = makeMinimalCorpus();
  assert.equal(hasPageSimplifiedDecorations(corpus, [0, 20], false, false), false);
  assert.equal(hasPageSimplifiedDecorations(corpus, [0, 20], false, true), true);
  assert.equal(hasPageSimplifiedDecorations(corpus, [0, 20], true, true), false);
  assert.equal(hasPageSimplifiedDecorations(corpus, [17, 20], false, true), false);
});

test("分页阅读器关闭弧线时若页内存在简化装饰仍挂载叠加层 SVG", () => {
  const corpus = makeMinimalCorpus();
  assert.equal(
    shouldMountPagedSyntaxOverlay({
      corpus,
      syntaxEnabled: false,
      diagramOpen: false,
      hasActiveSentence: false,
      hasHoveredRanges: false,
      hasActiveConstruction: false,
      hasSimplifiedDecorations: true,
    }),
    true,
  );
  assert.equal(
    shouldMountPagedSyntaxOverlay({
      corpus,
      syntaxEnabled: false,
      diagramOpen: false,
      hasActiveSentence: false,
      hasHoveredRanges: false,
      hasActiveConstruction: false,
      hasSimplifiedDecorations: false,
    }),
    false,
  );
});

test("分页叠加层视口裁剪过滤离屏缓冲矩形", () => {
  const clip = { left: 36, right: 711, top: 96, bottom: 914 };
  assert.equal(
    isRectInClipBounds({ left: 40, right: 120, top: 200, bottom: 225, width: 80, height: 25 }, clip),
    true,
  );
  assert.equal(
    isRectInClipBounds({ left: 40, right: 120, top: 920, bottom: 945, width: 80, height: 25 }, clip),
    false,
  );
  assert.equal(
    isRectInClipBounds({ left: 730, right: 810, top: 120, bottom: 145, width: 80, height: 25 }, clip),
    false,
  );
  assert.equal(
    isRectInClipBounds({ left: 40, right: 40, top: 200, bottom: 225, width: 0, height: 25 }, clip),
    false,
  );
});

test("分页叠加层双栏模式隔离左右栏行槽而单栏右半行不拆分", () => {
  const slots = [];
  const leftBucket = resolvePagedColBucket({
    writingMode: "horizontal-tb",
    columnCount: 2,
    rectLeft: 50,
    rectRight: 180,
    clipLeft: 36,
    clipWidth: 675,
  });
  const rightBucket = resolvePagedColBucket({
    writingMode: "horizontal-tb",
    columnCount: 2,
    rectLeft: 420,
    rectRight: 560,
    clipLeft: 36,
    clipWidth: 675,
  });
  assert.equal(leftBucket, 0);
  assert.equal(rightBucket, 1);

  const l0 = findOrRegisterPagedLineSlot(slots, leftBucket, 120);
  const r0 = findOrRegisterPagedLineSlot(slots, rightBucket, 120);
  assert.notEqual(l0, r0);
  assert.deepEqual(slots, [
    { colBucket: 0, center: 120 },
    { colBucket: 1, center: 120 },
  ]);

  // 单栏模式下位于右半行宽度的片段仍归入同一 0 号桶与同一行号
  const singleRightBucket = resolvePagedColBucket({
    writingMode: "horizontal-tb",
    columnCount: 1,
    rectLeft: 420,
    rectRight: 560,
    clipLeft: 36,
    clipWidth: 675,
  });
  assert.equal(singleRightBucket, 0);
  const singleSlots = [];
  const s0 = findOrRegisterPagedLineSlot(singleSlots, 0, 120);
  const s1 = findOrRegisterPagedLineSlot(singleSlots, singleRightBucket, 122);
  assert.equal(s0, s1);
  assert.equal(singleSlots.length, 1);
});

test("分页叠加层双栏行间空隙仅在同栏相邻行间计算且右栏首行独立校验顶部留白", () => {
  const lineBlocks = [
    { colBucket: 0, center: 100 }, // 0: 左栏第 1 行
    { colBucket: 0, center: 200 }, // 1: 左栏末行
    { colBucket: 1, center: 100 }, // 2: 右栏首行
    { colBucket: 1, center: 200 }, // 3: 右栏第 2 行
  ];
  const perBunsetsuStartReach = new Map([
    ["b1", new Map([[2, 34]])],
  ]);
  const perBunsetsuEndReach = new Map([
    ["b1", new Map([[1, 28]])],
  ]);
  const { abovePxByLine, belowPxByLine } = computePagedLineGapAdjustments({
    lineBlocks,
    sentenceLineIndices: new Set([1, 2]),
    sentKeys: ["b1"],
    perBunsetsuStartReach,
    perBunsetsuEndReach,
    lineHasRuby: new Map(),
    naturalHalfLeading: 10,
    naturalLineGap: 20,
  });

  // 左栏末行(1)与右栏首行(2)不得跨栏配对累加；右栏首行(2)应独立获得顶部留白
  assert.equal(belowPxByLine.get(1), 32);
  assert.equal(abovePxByLine.get(2), 38);
  assert.equal(abovePxByLine.has(1), false);
  assert.equal(belowPxByLine.has(2), false);
});

test("分页叠加层撑杆多轮收敛在上限轮次停止继续下发变更并直接提交 DOM 一致坐标", () => {
  for (let pass = 0; pass < MAX_PAGED_STRUT_SETTLE_PASSES; pass++) {
    assert.deepEqual(
      resolvePagedStrutSettleDecision({
        isHoverPreview: false,
        strutsChanged: true,
        settlePass: pass,
      }),
      {
        shouldEmitStruts: true,
        shouldScheduleNextPass: true,
        shouldCommitOverlay: false,
      },
    );
  }
  assert.deepEqual(
    resolvePagedStrutSettleDecision({
      isHoverPreview: false,
      strutsChanged: true,
      settlePass: MAX_PAGED_STRUT_SETTLE_PASSES,
    }),
    {
      shouldEmitStruts: false,
      shouldScheduleNextPass: false,
      shouldCommitOverlay: true,
    },
  );
  assert.deepEqual(
    resolvePagedStrutSettleDecision({
      isHoverPreview: true,
      strutsChanged: true,
      settlePass: 0,
    }),
    {
      shouldEmitStruts: false,
      shouldScheduleNextPass: false,
      shouldCommitOverlay: true,
    },
  );
});

test("分页阅读器停靠栏已呈现 L9 完整语法解释时抑制旧静态助词弹窗", () => {
  assert.equal(
    shouldSuppressPagedParticlePopover({
      docked: true,
      resolution: {
        mode: "full",
        full: { kind: "relation" },
      },
    }),
    true,
  );
  assert.equal(
    shouldSuppressPagedParticlePopover({
      docked: true,
      resolution: {
        mode: "full",
        full: { kind: "construction" },
      },
    }),
    true,
  );
  assert.equal(
    shouldSuppressPagedParticlePopover({
      docked: true,
      resolution: {
        mode: "full",
        full: { kind: "morphology_group" },
      },
    }),
    true,
  );
  assert.equal(
    shouldSuppressPagedParticlePopover({
      docked: true,
      resolution: {
        mode: "brief",
        full: null,
      },
    }),
    false,
  );
  assert.equal(
    shouldSuppressPagedParticlePopover({
      docked: false,
      resolution: {
        mode: "full",
        full: { kind: "relation" },
      },
    }),
    false,
  );
});

test("分页叠加层视口裁剪过滤离屏缓冲矩形", () => {
  const clip = { left: 36, right: 711, top: 96, bottom: 914 };
  assert.equal(
    isRectInClipBounds({ left: 40, right: 120, top: 200, bottom: 225, width: 80, height: 25 }, clip),
    true,
  );
  assert.equal(
    isRectInClipBounds({ left: 40, right: 120, top: 920, bottom: 945, width: 80, height: 25 }, clip),
    false,
  );
  assert.equal(
    isRectInClipBounds({ left: 730, right: 810, top: 120, bottom: 145, width: 80, height: 25 }, clip),
    false,
  );
  assert.equal(
    isRectInClipBounds({ left: 40, right: 40, top: 200, bottom: 225, width: 0, height: 25 }, clip),
    false,
  );
});

test("分页叠加层双栏模式隔离左右栏行槽而单栏右半行不拆分", () => {
  const slots = [];
  const leftBucket = resolvePagedColBucket({
    writingMode: "horizontal-tb",
    columnCount: 2,
    rectLeft: 50,
    rectRight: 180,
    clipLeft: 36,
    clipWidth: 675,
  });
  const rightBucket = resolvePagedColBucket({
    writingMode: "horizontal-tb",
    columnCount: 2,
    rectLeft: 420,
    rectRight: 560,
    clipLeft: 36,
    clipWidth: 675,
  });
  assert.equal(leftBucket, 0);
  assert.equal(rightBucket, 1);

  const l0 = findOrRegisterPagedLineSlot(slots, leftBucket, 120);
  const r0 = findOrRegisterPagedLineSlot(slots, rightBucket, 120);
  assert.notEqual(l0, r0);
  assert.deepEqual(slots, [
    { colBucket: 0, center: 120 },
    { colBucket: 1, center: 120 },
  ]);

  // 单栏模式下位于右半行宽度的片段仍归入同一 0 号桶与同一行号
  const singleRightBucket = resolvePagedColBucket({
    writingMode: "horizontal-tb",
    columnCount: 1,
    rectLeft: 420,
    rectRight: 560,
    clipLeft: 36,
    clipWidth: 675,
  });
  assert.equal(singleRightBucket, 0);
  const singleSlots = [];
  const s0 = findOrRegisterPagedLineSlot(singleSlots, 0, 120);
  const s1 = findOrRegisterPagedLineSlot(singleSlots, singleRightBucket, 122);
  assert.equal(s0, s1);
  assert.equal(singleSlots.length, 1);
});

test("分页叠加层双栏行间空隙仅在同栏相邻行间计算且右栏首行独立校验顶部留白", () => {
  const lineBlocks = [
    { colBucket: 0, center: 100 }, // 0: 左栏第 1 行
    { colBucket: 0, center: 200 }, // 1: 左栏末行
    { colBucket: 1, center: 100 }, // 2: 右栏首行
    { colBucket: 1, center: 200 }, // 3: 右栏第 2 行
  ];
  const perBunsetsuStartReach = new Map([
    ["b1", new Map([[2, 34]])],
  ]);
  const perBunsetsuEndReach = new Map([
    ["b1", new Map([[1, 28]])],
  ]);
  const { abovePxByLine, belowPxByLine } = computePagedLineGapAdjustments({
    lineBlocks,
    sentenceLineIndices: new Set([1, 2]),
    sentKeys: ["b1"],
    perBunsetsuStartReach,
    perBunsetsuEndReach,
    lineHasRuby: new Map(),
    naturalHalfLeading: 10,
    naturalLineGap: 20,
  });

  // 左栏末行(1)与右栏首行(2)不得跨栏配对累加；右栏首行(2)应独立获得顶部留白
  assert.equal(belowPxByLine.get(1), 32);
  assert.equal(abovePxByLine.get(2), 38);
  assert.equal(abovePxByLine.has(1), false);
  assert.equal(belowPxByLine.has(2), false);
});

test("分页叠加层撑杆多轮收敛在上限轮次停止继续下发变更并直接提交 DOM 一致坐标", () => {
  for (let pass = 0; pass < MAX_PAGED_STRUT_SETTLE_PASSES; pass++) {
    assert.deepEqual(
      resolvePagedStrutSettleDecision({
        isHoverPreview: false,
        strutsChanged: true,
        settlePass: pass,
      }),
      {
        shouldEmitStruts: true,
        shouldScheduleNextPass: true,
        shouldCommitOverlay: false,
      },
    );
  }
  assert.deepEqual(
    resolvePagedStrutSettleDecision({
      isHoverPreview: false,
      strutsChanged: true,
      settlePass: MAX_PAGED_STRUT_SETTLE_PASSES,
    }),
    {
      shouldEmitStruts: false,
      shouldScheduleNextPass: false,
      shouldCommitOverlay: true,
    },
  );
  assert.deepEqual(
    resolvePagedStrutSettleDecision({
      isHoverPreview: true,
      strutsChanged: true,
      settlePass: 0,
    }),
    {
      shouldEmitStruts: false,
      shouldScheduleNextPass: false,
      shouldCommitOverlay: true,
    },
  );
});

test("分页句法视窗二次对齐在达到上限或 1px 亚像素抖动时停止触发重绘回环", () => {
  assert.equal(
    shouldApplyPagedLensTransform({
      prevX: 0,
      prevY: -120,
      nextX: 0,
      nextY: -120,
      fromSettled: false,
      settledAlignCount: 0,
    }),
    false,
  );
  assert.equal(
    shouldApplyPagedLensTransform({
      prevX: 0,
      prevY: -120,
      nextX: 0,
      nextY: -121,
      fromSettled: false,
      settledAlignCount: 5,
    }),
    true,
  );
  assert.equal(
    shouldApplyPagedLensTransform({
      prevX: 0,
      prevY: -120,
      nextX: 0,
      nextY: -121,
      fromSettled: true,
      settledAlignCount: 0,
    }),
    true,
  );
  assert.equal(
    shouldApplyPagedLensTransform({
      prevX: 0,
      prevY: -121,
      nextX: 0,
      nextY: -120,
      fromSettled: true,
      settledAlignCount: 1,
    }),
    false,
  );
  assert.equal(
    shouldApplyPagedLensTransform({
      prevX: 0,
      prevY: -121,
      nextX: 0,
      nextY: -145,
      fromSettled: true,
      settledAlignCount: 1,
    }),
    true,
  );
  assert.equal(
    shouldApplyPagedLensTransform({
      prevX: 0,
      prevY: -145,
      nextX: 0,
      nextY: -160,
      fromSettled: true,
      settledAlignCount: MAX_PAGED_LENS_SETTLED_ALIGNS,
    }),
    false,
  );
});
