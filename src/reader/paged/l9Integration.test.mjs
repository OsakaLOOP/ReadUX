import test from "node:test";
import assert from "node:assert/strict";
import {
  hasPageSimplifiedDecorations,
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

test("分页阅读器简化正文装饰仅在关闭弧线且页内命中高信息量复合对象时启用", () => {
  const corpus = makeMinimalCorpus();
  assert.equal(hasPageSimplifiedDecorations(corpus, [0, 20], false), true);
  assert.equal(hasPageSimplifiedDecorations(corpus, [0, 20], true), false);
  assert.equal(hasPageSimplifiedDecorations(corpus, [17, 20], false), false);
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

test("分页阅读器停靠栏已呈现 L9 关系完整解释时抑制旧静态助词弹窗", () => {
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
