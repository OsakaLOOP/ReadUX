import assert from "node:assert/strict";
import test from "node:test";
import { buildL7CorpusIndex, distributeCenteredOffsets, layoutBottomTrayLanes } from "./l7Model.ts";

test("单入边严格对齐目标中心", () => {
  const xs = distributeCenteredOffsets(381.47, 48.22, 1, {
    stepPx: 3.8,
    maxSpanPx: 10,
    maxWidthRatio: 0.36,
  });
  assert.deepEqual(xs, [381.47]);
});

test("多入边集中在目标中心窄带内对称错开且不偏向首尾", () => {
  const xs2 = distributeCenteredOffsets(381.47, 48.22, 2, {
    stepPx: 3.8,
    maxSpanPx: 10,
    maxWidthRatio: 0.36,
  });
  assert.equal(xs2.length, 2);
  assert.ok(Math.abs((xs2[0] + xs2[1]) / 2 - 381.47) < 1e-6);
  assert.ok(Math.abs(xs2[1] - xs2[0] - 3.8) < 1e-6);

  const xs3 = distributeCenteredOffsets(674.78, 32.28, 3, {
    stepPx: 3.8,
    maxSpanPx: 10,
    maxWidthRatio: 0.36,
  });
  assert.equal(xs3.length, 3);
  assert.ok(Math.abs(xs3[1] - 674.78) < 1e-6);
  assert.ok(xs3[2] - xs3[0] <= 10 + 1e-6);
});

test("窄单字目标受最大宽度比例限制而不溢出语素中心带", () => {
  const xs = distributeCenteredOffsets(100, 13.3, 4, {
    stepPx: 3.8,
    maxSpanPx: 10,
    maxWidthRatio: 0.36,
  });
  assert.equal(xs.length, 4);
  assert.ok(xs[0] >= 100 - 13.3 * 0.18 - 1e-6);
  assert.ok(xs[3] <= 100 + 13.3 * 0.18 + 1e-6);
});

test("文节托盘固定排在单行且各层按明确顺序紧凑顺延", () => {
  const { lanesById, rowCountByLine } = layoutBottomTrayLanes([
    // 首尾紧挨的文节应全部保持在同一行 lane=0
    { id: "nb0", layer: "bunsetsu", lineIndex: 0, left: 0, right: 60 },
    { id: "nb1", layer: "bunsetsu", lineIndex: 0, left: 60, right: 110 },
    { id: "nb2", layer: "bunsetsu", lineIndex: 0, left: 110, right: 165 },
    // 闭合词组嵌套时仅在词组层内部防冲突分配子轨道（lane=1 与 lane=2）
    { id: "ph0", layer: "phrases", lineIndex: 0, left: 0, right: 110 },
    { id: "ph1", layer: "phrases", lineIndex: 0, left: 0, right: 165 },
    // 首尾相接的非重叠状语小句应同行显示（同在 lane=3），仅与主句真正重叠时才错行
    { id: "cl_adv1", layer: "clauses", lineIndex: 0, left: 0, right: 70 },
    { id: "cl_adv2", layer: "clauses", lineIndex: 0, left: 70, right: 130 },
    { id: "cl_main", layer: "clauses", lineIndex: 0, left: 0, right: 165 },
    // 第 1 行仅开启了小句时应紧贴正文从 lane=0 开始，不留空轨道
    { id: "cl1", layer: "clauses", lineIndex: 1, left: 10, right: 90 },
  ]);

  assert.equal(lanesById.get("nb0"), 0);
  assert.equal(lanesById.get("nb1"), 0);
  assert.equal(lanesById.get("nb2"), 0);
  assert.equal(lanesById.get("ph0"), 1);
  assert.equal(lanesById.get("ph1"), 2);
  assert.equal(lanesById.get("cl_adv1"), 3);
  assert.equal(lanesById.get("cl_adv2"), 3);
  assert.equal(lanesById.get("cl_main"), 4);
  assert.equal(lanesById.get("cl1"), 0);
  assert.equal(rowCountByLine.get(0), 5);
  assert.equal(rowCountByLine.get(1), 1);
});

test("活用动词与形容词文节主辞还原为原型且不误改复合名词", () => {
  const text = "潜ったし一足飛びに";
  const index = buildL7CorpusIndex(text, [
    {
      plan: {
        id: "u0",
        anchor: { char_range: [0, text.length] },
        context_range: [0, text.length],
      },
      update: {
        unit_id: "u0",
        document: {
          text,
          source: { tokens: [] },
          morphemes: [
            {
              id: "m0",
              source_index: 0,
              surface: "潜っ",
              char_range: [0, 2],
              pos: ["動詞", "一般", null, null],
              lemma: "潜る",
              reading: "モグッ",
              query_forms: [
                { kind: "observed", form: "潜っ", reading: "モグッ", reading_field: "kana" },
                { kind: "base", form: "潜る", reading: "モグル", reading_field: "kanaBase" },
              ],
            },
            {
              id: "m1",
              source_index: 1,
              surface: "た",
              char_range: [2, 3],
              pos: ["助動詞", null, null, null],
              lemma: "た",
              reading: "タ",
              query_forms: [],
            },
            {
              id: "m2",
              source_index: 2,
              surface: "し",
              char_range: [3, 4],
              pos: ["動詞", "非自立可能", null, null],
              lemma: "為る",
              reading: "シ",
              query_forms: [
                { kind: "observed", form: "し", reading: "シ", reading_field: "kana" },
                { kind: "base", form: "する", reading: "スル", reading_field: "kanaBase" },
              ],
            },
            {
              id: "m3",
              source_index: 3,
              surface: "一足",
              char_range: [4, 6],
              pos: ["名詞", "普通名詞", "一般", null],
              lemma: "一足",
              reading: "ヒトアシ",
              query_forms: [],
            },
            {
              id: "m4",
              source_index: 4,
              surface: "飛び",
              char_range: [6, 8],
              pos: ["名詞", "普通名詞", "一般", null],
              lemma: "飛ぶ",
              reading: "トビ",
              query_forms: [],
            },
            {
              id: "m5",
              source_index: 5,
              surface: "に",
              char_range: [8, 9],
              pos: ["助詞", "格助詞", null, null],
              lemma: "に",
              reading: "ニ",
              query_forms: [],
            },
          ],
          morphology: {
            schema: "v1",
            chains: [
              {
                chain_id: "morphology:m0",
                anchor_morpheme: 0,
                dictionary_form: "潜る",
                display_form: "潜る",
              },
              {
                chain_id: "morphology:m2",
                anchor_morpheme: 2,
                dictionary_form: "する",
                display_form: "する",
              },
            ],
            occurrences: [],
            diagnostics: [],
          },
          phrase: {
            schema: "readux.phrase-artifact.v1",
            token_identities: [],
            word_formations: [],
            quote_scopes: [],
            logical_sentences: [],
            bunsetsu: [
              {
                id: "nb0",
                char_range: [0, 3],
                morpheme_indices: [0, 1],
                ginza_token_ids: [],
                head_morpheme_range: [0, 2],
                head_morpheme_indices: [0],
                head_chain_id: "morphology:m0",
                head_identity: { ud_pos: "VERB", subkind: "main", fixed_group: null, entity_label: null, evidence: [], candidate_identities: [], status: "observed" },
                attachments: { case_morpheme_indices: [], connective_morpheme_indices: [], auxiliary_morpheme_indices: [1], discourse_conjunction_indices: [], final_particle_indices: [], punctuation_indices: [] },
                is_predicate: true,
                dep_target_bunsetsu_id: null,
                dep_label: null,
                adjustments: [],
                status: "observed",
              },
              {
                id: "nb1",
                char_range: [3, 4],
                morpheme_indices: [2],
                ginza_token_ids: [],
                head_morpheme_range: [3, 4],
                head_morpheme_indices: [2],
                head_chain_id: "morphology:m2",
                head_identity: { ud_pos: "VERB", subkind: "main", fixed_group: null, entity_label: null, evidence: [], candidate_identities: [], status: "observed" },
                attachments: { case_morpheme_indices: [], connective_morpheme_indices: [], auxiliary_morpheme_indices: [], discourse_conjunction_indices: [], final_particle_indices: [], punctuation_indices: [] },
                is_predicate: true,
                dep_target_bunsetsu_id: null,
                dep_label: null,
                adjustments: [],
                status: "observed",
              },
              {
                id: "nb2",
                char_range: [4, 9],
                morpheme_indices: [3, 4, 5],
                ginza_token_ids: [],
                head_morpheme_range: [4, 8],
                head_morpheme_indices: [3, 4],
                head_chain_id: null,
                head_identity: { ud_pos: "NOUN", subkind: "common", fixed_group: null, entity_label: null, evidence: [], candidate_identities: [], status: "observed" },
                attachments: { case_morpheme_indices: [5], connective_morpheme_indices: [], auxiliary_morpheme_indices: [], discourse_conjunction_indices: [], final_particle_indices: [], punctuation_indices: [] },
                is_predicate: false,
                dep_target_bunsetsu_id: null,
                dep_label: null,
                adjustments: [],
                status: "observed",
              },
            ],
            clauses: [],
            phrases: [],
            modifications: [],
            case_relations: [],
          },
        },
      },
    },
  ]);

  assert.equal(index.bunsetsu[0].headSurface, "潜っ");
  assert.equal(index.bunsetsu[0].headBaseSurface, "潜る");
  assert.equal(index.bunsetsu[1].headSurface, "し");
  assert.equal(index.bunsetsu[1].headBaseSurface, "する");
  assert.equal(index.bunsetsu[2].headSurface, "一足飛び");
  assert.equal(index.bunsetsu[2].headBaseSurface, "一足飛び");
});
