import assert from "node:assert/strict";
import test from "node:test";
import { BookPaginationIndex } from "./paginator.ts";
import {
  collectSectionUnitLookups,
  computeCrossSectionPrefetchRange,
  projectBlockInlines,
  splitTextForAutoTcy,
} from "./sectionProjection.ts";

test("projectBlockInlines 保留作者注音、行内语义标记与分析期词典胶囊坐标", () => {
  const lookups = [
    {
      unitId: "u1",
      artifactRevision: 1,
      contextOffset: 0,
      range: [0, 12],
      document: {
        text: "走って行った。",
        morphemes: [
          {
            id: 0,
            surface: "走っ",
            reading: "ハシッ",
            base_form: "走る",
            pos: ["動詞", "一般", "*", "*"],
            char_range: [0, 2],
          },
          {
            id: 1,
            surface: "て",
            reading: "テ",
            base_form: "て",
            pos: ["助詞", "接続助詞", "*", "*"],
            char_range: [2, 3],
          },
          {
            id: 2,
            surface: "行っ",
            reading: "イッ",
            base_form: "行く",
            pos: ["動詞", "非自立可能", "*", "*"],
            char_range: [3, 5],
          },
        ],
        morphology: { chains: [] },
        formation: { nodes: [] },
        ruby_validations: [],
      },
      group: {
        outer_targets: [
          {
            id: "t1",
            parent_outer_id: null,
            char_range: [0, 2],
            surface: "走っ",
            morpheme_ids: [0],
            lexical_core_ids: [],
            source_formation_ids: [],
            lookup_forms: [{ kind: "canonical", form: "走る", reading: "ハシル" }],
            reading_evidence: ["ハシル"],
            decision: "queryable",
            reason: "content",
          },
        ],
        inner_targets: [],
        grammar_targets: [],
        coverage_status: "ready",
      },
      capsules: [{ id: "u1:t1", range: [0, 2] }],
      morphology: [],
      kanjiReadings: [
        { range: [0, 2], reading: "はしっ" },
        { range: [3, 5], reading: "いっ" },
      ],
    },
  ];

  const segments = projectBlockInlines(
    [
      {
        kind: "ruby",
        runs: [{ base: "走っ", reading: "かけっ", charRange: [0, 2] }],
        charRange: [0, 2],
      },
      { kind: "text", text: "て行った。", charRange: [2, 7] },
      {
        kind: "mark",
        marks: ["bouten"],
        charRange: [7, 9],
        children: [{ kind: "text", text: "強調", charRange: [7, 9] }],
      },
      {
        kind: "link",
        isFootnoteRef: true,
        targetSectionId: "notes",
        targetAnchorId: "fn1",
        charRange: [9, 11],
        children: [{ kind: "text", text: "*1", charRange: [9, 11] }],
      },
    ],
    lookups,
    "p1",
  );

  assert.equal(segments[0].kind, "capsules");
  const allParts = segments[0].capsules.flatMap((c) => c.parts);
  // 作者注音优先保留为 author，不被分析注音覆盖
  assert.equal(allParts[0].reading, "かけっ");
  assert.equal(allParts[0].rubySource, "author");
  assert.equal(allParts[0].hit?.target.id, "t1");
  // 未标注作者注音的后续汉字保留 analysis 注音
  const ikuPart = allParts.find((p) => p.text === "行っ");
  assert.equal(ikuPart?.reading, "いっ");
  assert.equal(ikuPart?.rubySource, "analysis");

  assert.equal(segments[1].kind, "mark");
  assert.deepEqual(segments[1].marks, ["bouten"]);
  assert.equal(segments[2].kind, "link");
  assert.equal(segments[2].isFootnoteRef, true);
});

test("splitTextForAutoTcy 识别两位数字与双感叹/疑问组合", () => {
  assert.deepEqual(splitTextForAutoTcy("第12章!?"), [
    { text: "第", tcy: false },
    { text: "12", tcy: true },
    { text: "章", tcy: false },
    { text: "!?", tcy: true },
  ]);
  assert.deepEqual(splitTextForAutoTcy("2026年"), [
    { text: "2026年", tcy: false },
  ]);
});

test("computeCrossSectionPrefetchRange 在章首与章末跨越到相邻章节预取", () => {
  const sections = [
    { id: "s1", role: "content", charRange: [0, 1000], blocks: [] },
    { id: "s2", role: "content", charRange: [1000, 2000], blocks: [] },
    { id: "s3", role: "content", charRange: [2000, 3000], blocks: [] },
  ];
  const index = new BookPaginationIndex(sections, 500);
  const s2Pages = [
    { pageIndexInSection: 0, offsetPx: 0, widthPx: 600, charRange: [1000, 1500] },
    { pageIndexInSection: 1, offsetPx: 600, widthPx: 600, charRange: [1500, 2000] },
  ];
  index.setMeasuredSection("s2", s2Pages, "sig");

  // 位于 s2 第 0 页（前 2 页跨回 s1，后 2 页跨入 s3）
  const range = computeCrossSectionPrefetchRange(sections, 1, s2Pages, 0, index, 400);
  assert.equal(range[0], 200); // 1000 - 2 * 400
  assert.equal(range[1], 2400); // 2000 + 1 * 400
});

test("collectSectionUnitLookups 以 context_range[0] 为坐标基并按 anchor 归属裁剪重叠上下文", () => {
  const session = {
    schema: "readux.document-session.v1",
    session_id: "s1",
    text_version: "v1",
    generation: 1,
    revision: 1,
    paused: false,
    progress: { total: 1, basic: 1, complete: 1, failed: 0, pending: 0, analysis: { complete: 1, total: 1 }, cache: { complete: 0, total: 0 } },
    plan: {
      schema: "readux.document-plan.v1",
      id: "p1",
      text_version: "v1",
      prepared: { text: "あいう漢字えおか", annotations: [], mapping: { origins: [0, 1, 2, 3, 4, 5, 6, 7] } },
      routing: { requested: "auto", resolved: "local", providers: [] },
      units: [
        {
          id: "u2",
          anchor: { document_id: "p1", text_version: "v1", char_range: [3, 6], text_sha256: "h" },
          // context_range 比 anchor.char_range 提前 3 个字符
          context_range: [0, 8],
          source_range: [0, 8],
        },
      ],
    },
    units: {
      u2: {
        unit_id: "u2",
        stage: "complete",
        analysis_complete: true,
        analysis_runs: 1,
        cache_reads: 0,
        artifact_revision: 1,
        cache_hit: false,
        providers: [],
        timing: null,
        error: null,
        document: {
          text: "あいう漢字えおか",
          characters: 8,
          morphemes: [
            // 上下文前导区的汉字不应进入本单元归属
            { id: 0, surface: "前", reading: "マエ", base_form: "前", pos: ["名詞", "普通名詞", "*", "*"], char_range: [0, 1] },
            // 锚点内的汉字（context 坐标 [3, 5] -> 全局坐标 [3, 5]）
            { id: 1, surface: "漢字", reading: "カンジ", base_form: "漢字", pos: ["名詞", "普通名詞", "*", "*"], char_range: [3, 5] },
          ],
          morphology: { chains: [] },
          formation: { nodes: [] },
          ruby_validations: [],
        },
        lookup: {
          outer_targets: [
            {
              id: "t-ctx",
              parent_outer_id: null,
              char_range: [0, 1],
              surface: "前",
              morpheme_ids: [0],
              lexical_core_ids: [],
              source_formation_ids: [],
              lookup_forms: [],
              reading_evidence: [],
              decision: "queryable",
              reason: "context",
            },
            {
              id: "t-anchor",
              parent_outer_id: null,
              char_range: [3, 5],
              surface: "漢字",
              morpheme_ids: [1],
              lexical_core_ids: [],
              source_formation_ids: [],
              lookup_forms: [{ kind: "canonical", form: "漢字", reading: "カンジ" }],
              reading_evidence: ["カンジ"],
              decision: "queryable",
              reason: "content",
            },
          ],
          inner_targets: [],
          grammar_targets: [],
          coverage_status: "ready",
        },
      },
    },
  };

  const lookups = collectSectionUnitLookups(session, [0, 8]);
  assert.equal(lookups.length, 1);
  assert.equal(lookups[0].contextOffset, 0);
  assert.deepEqual(lookups[0].kanjiReadings, [{ range: [3, 5], reading: "かんじ" }]);

  const segs = projectBlockInlines([{ kind: "text", text: "あいう漢字えおか", charRange: [0, 8] }], lookups, "b1");
  assert.equal(segs[0].kind, "capsules");
  const parts = segs[0].capsules.flatMap((c) => c.parts);
  const kanjiPart = parts.find((p) => p.text === "漢字");
  assert.equal(kanjiPart?.reading, "かんじ");
  assert.equal(kanjiPart?.hit?.target.id, "t-anchor");
  const prefixPart = parts.find((p) => p.text === "あいう");
  assert.equal(prefixPart?.hit, null);
});
