import assert from "node:assert/strict";
import test from "node:test";
import {
  assignArcEndpointAnchors,
  buildL7CorpusIndex,
  buildSentenceScopeTrays,
  buildUnifiedSyntaxEdges,
  distributeCenteredOffsets,
  fitArcPillLabel,
  layoutBottomTrayLanes,
  layoutCrossLineProxyArc,
  layoutTopArcLanes,
  layoutUnifiedBottomTrays,
  resolveBunsetsuVisualRole,
  truncateProxySourceLabel,
} from "./l7Model.ts";
import { CASE_ROLE_META, MODIFICATION_META, ROOT_ROLE_META, formatPosChinese } from "./l7Taxonomy.ts";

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

test("过滤语法活用型 fixed_group 并统一弧线起始活用、独立中间助词与目标主辞范围", () => {
  // 句子：「『わたしは好きで独りでいる。あの頃の何人か検索してみると、」
  // 覆盖：开引号裁剪 + 形动「で」独立 + 「の」独立 + 「か」独立 + 补助「てみる」进起始活用而「と」独立 + 「ている/たところで」过滤 fixed
  const text = "『わたしは好きで独り。あの頃の何人か検索してみると、";
  const specs = [
    ["『", "補助記号", "PUNCT", "quote_open"],
    ["わたし", "代名詞", "PRON", null],
    ["は", "助詞", "ADP", "topic_focus"],
    ["好き", "形状詞", "ADJ", "na_adjective"],
    ["で", "助動詞", "AUX", "na_inflection"],
    ["独り", "名詞", "NOUN", "adverbial"],
    ["。", "補助記号", "PUNCT", "period"],
    ["あの", "連体詞", "DET", null],
    ["頃", "名詞", "NOUN", "adverbial"],
    ["の", "助詞", "ADP", "case"],
    ["何人", "名詞", "NOUN", "common"],
    ["か", "助詞", "ADP", "case"],
    ["検索", "名詞", "VERB", "sahen"],
    ["し", "動詞", "AUX", "tense_modal"],
    ["て", "助詞", "SCONJ", "connective"],
    ["みる", "動詞", "VERB", "auxiliary_verb"],
    ["と", "助詞", "SCONJ", "connective"],
    ["、", "補助記号", "PUNCT", "comma"],
  ];
  let cursor = 0;
  const morphemes = specs.map(([surface, pos0], idx) => {
    const start = cursor;
    const end = cursor + surface.length;
    cursor = end;
    return {
      id: `m${idx}`,
      source_index: idx,
      surface,
      char_range: [start, end],
      pos: [pos0, null, null, null],
      lemma: surface,
      reading: null,
      query_forms: [],
    };
  });
  const tokenIdentities = specs.map(([surface, , udPos, subkind], idx) => {
    const fixed_group =
      idx === 14 || idx === 15
        ? {
            head_morpheme_index: 14,
            member_morpheme_indices: [14, 15],
            surface: "てみる",
            group_kind: "compound_connective",
          }
        : idx === 10
          ? {
              head_morpheme_index: 10,
              member_morpheme_indices: [10],
              surface: "にとって",
              group_kind: "compound_case",
            }
          : null;
    return {
      morpheme_index: idx,
      ginza_token_id: null,
      char_range: morphemes[idx].char_range,
      bunsetu_position: null,
      bunsetu_bi_label: null,
      norm_form: surface,
      identity: {
        ud_pos: udPos,
        subkind,
        fixed_group,
        entity_label: null,
        evidence: [],
        candidate_identities: [],
        status: "observed",
      },
    };
  });

  const bRange = (from, to) => [morphemes[from].char_range[0], morphemes[to].char_range[1]];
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
          morphemes,
          morphology: { schema: "v1", chains: [], occurrences: [], diagnostics: [] },
          phrase: {
            schema: "readux.phrase-artifact.v1",
            token_identities: tokenIdentities,
            word_formations: [],
            quote_scopes: [],
            logical_sentences: [
              { id: "ls0", char_range: [0, text.length], text_ranges: [[0, text.length]], bunsetsu_ids: ["nb0", "nb1", "nb2", "nb3", "nb4", "nb5", "nb6"], root_bunsetsu_id: "nb6", reconstructed: false, diagnostics: [] },
            ],
            bunsetsu: [
              {
                id: "nb0",
                char_range: bRange(0, 2),
                morpheme_indices: [0, 1, 2],
                ginza_token_ids: [],
                head_morpheme_range: bRange(1, 1),
                head_morpheme_indices: [1],
                head_chain_id: null,
                head_identity: { ud_pos: "PRON", subkind: null, fixed_group: null, entity_label: null, evidence: [], candidate_identities: [], status: "observed" },
                attachments: { case_morpheme_indices: [2], connective_morpheme_indices: [], auxiliary_morpheme_indices: [], discourse_conjunction_indices: [], final_particle_indices: [], punctuation_indices: [0] },
                is_predicate: false,
                dep_target_bunsetsu_id: "nb1",
                dep_label: "nsubj",
                adjustments: [],
                status: "observed",
              },
              {
                id: "nb1",
                char_range: bRange(3, 4),
                morpheme_indices: [3, 4],
                ginza_token_ids: [],
                head_morpheme_range: bRange(3, 3),
                head_morpheme_indices: [3],
                head_chain_id: null,
                head_identity: { ud_pos: "ADJ", subkind: "na_adjective", fixed_group: null, entity_label: null, evidence: [], candidate_identities: [], status: "observed" },
                attachments: { case_morpheme_indices: [], connective_morpheme_indices: [], auxiliary_morpheme_indices: [4], discourse_conjunction_indices: [], final_particle_indices: [], punctuation_indices: [] },
                is_predicate: false,
                dep_target_bunsetsu_id: "nb2",
                dep_label: "advcl",
                adjustments: [],
                status: "observed",
              },
              {
                id: "nb2",
                char_range: bRange(5, 6),
                morpheme_indices: [5, 6],
                ginza_token_ids: [],
                head_morpheme_range: bRange(5, 5),
                head_morpheme_indices: [5],
                head_chain_id: null,
                head_identity: { ud_pos: "NOUN", subkind: "adverbial", fixed_group: null, entity_label: null, evidence: [], candidate_identities: [], status: "observed" },
                attachments: { case_morpheme_indices: [], connective_morpheme_indices: [], auxiliary_morpheme_indices: [], discourse_conjunction_indices: [], final_particle_indices: [], punctuation_indices: [6] },
                is_predicate: false,
                dep_target_bunsetsu_id: null,
                dep_label: null,
                adjustments: [],
                status: "observed",
              },
              {
                id: "nb3",
                char_range: bRange(7, 7),
                morpheme_indices: [7],
                ginza_token_ids: [],
                head_morpheme_range: bRange(7, 7),
                head_morpheme_indices: [7],
                head_chain_id: null,
                head_identity: { ud_pos: "DET", subkind: null, fixed_group: null, entity_label: null, evidence: [], candidate_identities: [], status: "observed" },
                attachments: { case_morpheme_indices: [], connective_morpheme_indices: [], auxiliary_morpheme_indices: [], discourse_conjunction_indices: [], final_particle_indices: [], punctuation_indices: [] },
                is_predicate: false,
                dep_target_bunsetsu_id: "nb4",
                dep_label: "det",
                adjustments: [],
                status: "observed",
              },
              {
                id: "nb4",
                char_range: bRange(8, 9),
                morpheme_indices: [8, 9],
                ginza_token_ids: [],
                head_morpheme_range: bRange(8, 8),
                head_morpheme_indices: [8],
                head_chain_id: null,
                head_identity: { ud_pos: "NOUN", subkind: "adverbial", fixed_group: null, entity_label: null, evidence: [], candidate_identities: [], status: "observed" },
                attachments: { case_morpheme_indices: [9], connective_morpheme_indices: [], auxiliary_morpheme_indices: [], discourse_conjunction_indices: [], final_particle_indices: [], punctuation_indices: [] },
                is_predicate: false,
                dep_target_bunsetsu_id: "nb5",
                dep_label: "nmod",
                adjustments: [],
                status: "observed",
              },
              {
                id: "nb5",
                char_range: bRange(10, 11),
                morpheme_indices: [10, 11],
                ginza_token_ids: [],
                head_morpheme_range: bRange(10, 10),
                head_morpheme_indices: [10],
                head_chain_id: null,
                head_identity: { ud_pos: "NOUN", subkind: "common", fixed_group: null, entity_label: null, evidence: [], candidate_identities: [], status: "observed" },
                attachments: { case_morpheme_indices: [11], connective_morpheme_indices: [], auxiliary_morpheme_indices: [], discourse_conjunction_indices: [], final_particle_indices: [], punctuation_indices: [] },
                is_predicate: false,
                dep_target_bunsetsu_id: "nb6",
                dep_label: "obl",
                adjustments: [],
                status: "observed",
              },
              {
                id: "nb6",
                char_range: bRange(12, 17),
                morpheme_indices: [12, 13, 14, 15, 16, 17],
                ginza_token_ids: [],
                head_morpheme_range: bRange(12, 12),
                head_morpheme_indices: [12],
                head_chain_id: null,
                head_identity: { ud_pos: "VERB", subkind: "sahen", fixed_group: null, entity_label: null, evidence: [], candidate_identities: [], status: "observed" },
                attachments: { case_morpheme_indices: [], connective_morpheme_indices: [14, 15, 16], auxiliary_morpheme_indices: [13], discourse_conjunction_indices: [], final_particle_indices: [], punctuation_indices: [17] },
                is_predicate: true,
                dep_target_bunsetsu_id: "nb2",
                dep_label: "advcl",
                adjustments: [],
                status: "observed",
              },
            ],
            clauses: [],
            phrases: [],
            modifications: [
              {
                id: "mod0",
                modifier_id: "nb1",
                head_id: "nb2",
                modifier_range: bRange(3, 4),
                modifier_constituent_ranges: [bRange(0, 4)],
                head_range: bRange(5, 5),
                method: "clausal_adverbial",
                marker_surface: null,
                evidence: [],
                status: "observed",
              },
              {
                id: "mod1",
                modifier_id: "nb4",
                head_id: "nb5",
                modifier_range: bRange(8, 9),
                modifier_constituent_ranges: [bRange(7, 9)],
                head_range: bRange(10, 10),
                method: "no_attributive",
                marker_surface: "の",
                evidence: [],
                status: "observed",
              },
              {
                id: "mod2",
                modifier_id: "nb6",
                head_id: "nb2",
                modifier_range: bRange(12, 17),
                modifier_constituent_ranges: [bRange(10, 17)],
                head_range: bRange(5, 5),
                method: "clausal_adverbial",
                marker_surface: "と",
                evidence: [],
                status: "observed",
              },
            ],
            case_relations: [
              {
                id: "cr0",
                argument_bunsetsu_id: "nb5",
                argument_phrase_id: null,
                argument_char_range: bRange(10, 10),
                marker_kind: "simple_case",
                marker_surface: "か",
                marker_morpheme_indices: [11],
                role: "oblique",
                predicate_bunsetsu_id: "nb6",
                clause_id: null,
                entity_label: null,
                evidence: [],
                status: "observed",
              },
            ],
          },
        },
      },
    },
  ]);

  // 1. 语法活用型 fixed_group（てみる）被过滤，真正功能组（にとって）保留
  assert.deepEqual(
    index.fixedGroups.map((fg) => fg.surface),
    ["にとって"],
  );

  // 2. 「『わたしは好きで」裁剪开引号『与独立标记「で」
  assert.equal(index.modifications[0].fullModifierSurface, "わたしは好き");
  assert.deepEqual(index.modifications[0].markerRanges, [bRange(4, 4)]);

  // 3. 「あの頃の」剥离「の」作为独立中间标记
  assert.equal(index.modifications[1].fullModifierSurface, "あの頃");
  assert.deepEqual(index.modifications[1].markerRanges, [bRange(9, 9)]);

  // 4. 「何人か検索してみると、」延伸至补助活用「てみる」结束，独立提取「と」且剔除逗号
  assert.equal(index.modifications[2].fullModifierSurface, "何人か検索してみる");
  assert.deepEqual(index.modifications[2].markerRanges, [bRange(16, 16)]);

  // 5. case_relation「何人か」保留连体修饰前项「あの頃の」并剥离「か」进入 markerRanges
  assert.equal(index.caseRelations[0].fullArgumentSurface, "あの頃の何人");
  assert.deepEqual(index.caseRelations[0].markerRanges, [bRange(11, 11)]);
});

test("统一关系边、主辞配色不被谓语覆盖、句根柔和红与范围托盘真实嵌套（限界まで潜った例句）", () => {
  const text = "わたしは限界まで潜った水中から顔を上げるみたいに「あのさ！」と、大きな声を出した。";
  // 按文节构造与真实分析同构的语素、文节、格关系、修饰、词组与小句
  const segs = [
    { id: "nb0", head: "わたし", att: "は", pos: "PRON", sub: null, isPred: false, dep: "nsubj", tgt: "nb9" },
    { id: "nb1", head: "限界", att: "まで", pos: "NOUN", sub: "common", isPred: false, dep: "obl", tgt: "nb2" },
    { id: "nb2", head: "潜っ", att: "た", pos: "VERB", sub: "main", isPred: true, dep: "acl", tgt: "nb3" },
    { id: "nb3", head: "水中", att: "から", pos: "NOUN", sub: "common", isPred: false, dep: "obl", tgt: "nb5" },
    { id: "nb4", head: "顔", att: "を", pos: "NOUN", sub: "common", isPred: false, dep: "obj", tgt: "nb5" },
    { id: "nb5", head: "上げる", att: "みたいに", pos: "VERB", sub: "main", isPred: true, dep: "advcl", tgt: "nb9" },
    { id: "nb6", head: "「あのさ！」", att: "と、", pos: "INTJ", sub: null, isPred: false, dep: "discourse", tgt: "nb9" },
    { id: "nb7", head: "大きな", att: "", pos: "ADJ", sub: "adnominal", isPred: false, dep: "amod", tgt: "nb8" },
    { id: "nb8", head: "声", att: "を", pos: "NOUN", sub: "common", isPred: false, dep: "obj", tgt: "nb9" },
    { id: "nb9", head: "出し", att: "た。", pos: "VERB", sub: "main", isPred: true, dep: "ROOT", tgt: null },
  ];

  const morphemes = [];
  const tokenIdentities = [];
  const bunsetsu = [];
  let cursor = 0;

  for (const s of segs) {
    const start = cursor;
    const headEnd = start + s.head.length;
    const mIndices = [];
    const headIdx = morphemes.length;
    morphemes.push({
      id: `m${headIdx}`,
      source_index: headIdx,
      surface: s.head,
      char_range: [start, headEnd],
      pos: [s.pos === "VERB" ? "動詞" : "名詞", null, null, null],
      lemma: s.head,
      reading: null,
      query_forms: [],
    });
    tokenIdentities.push({
      morpheme_index: headIdx,
      ginza_token_id: null,
      char_range: [start, headEnd],
      bunsetu_position: "SEM_HEAD",
      bunsetu_bi_label: "B",
      norm_form: s.head,
      identity: {
        ud_pos: s.pos,
        subkind: s.sub,
        fixed_group: null,
        entity_label: null,
        evidence: [],
        candidate_identities: [],
        status: "observed",
      },
    });
    mIndices.push(headIdx);

    let end = headEnd;
    if (s.att) {
      for (const ch of s.att) {
        const isPunct = ch === "。" || ch === "、";
        const mIdx = morphemes.length;
        morphemes.push({
          id: `m${mIdx}`,
          source_index: mIdx,
          surface: ch,
          char_range: [end, end + ch.length],
          pos: [isPunct ? "補助記号" : "助詞", null, null, null],
          lemma: ch,
          reading: null,
          query_forms: [],
        });
        tokenIdentities.push({
          morpheme_index: mIdx,
          ginza_token_id: null,
          char_range: [end, end + ch.length],
          bunsetu_position: "FUNC",
          bunsetu_bi_label: "I",
          norm_form: ch,
          identity: {
            ud_pos: isPunct ? "PUNCT" : "ADP",
            subkind: isPunct ? "period" : "case",
            fixed_group: null,
            entity_label: null,
            evidence: [],
            candidate_identities: [],
            status: "observed",
          },
        });
        mIndices.push(mIdx);
        end += ch.length;
      }
    }
    cursor = end;
    bunsetsu.push({
      id: s.id,
      char_range: [start, end],
      morpheme_indices: mIndices,
      ginza_token_ids: [],
      head_morpheme_range: [start, headEnd],
      head_morpheme_indices: [headIdx],
      head_chain_id: null,
      head_identity: {
        ud_pos: s.pos,
        subkind: s.sub,
        fixed_group: null,
        entity_label: null,
        evidence: [],
        candidate_identities: [],
        status: "observed",
      },
      attachments: {
        case_morpheme_indices: [],
        connective_morpheme_indices: [],
        auxiliary_morpheme_indices: [],
        discourse_conjunction_indices: [],
        final_particle_indices: [],
        punctuation_indices: [],
      },
      is_predicate: s.isPred,
      dep_target_bunsetsu_id: s.tgt,
      dep_label: s.dep,
      adjustments: [],
      status: "observed",
    });
  }

  const r = (i) => bunsetsu[i].char_range;
  const h = (i) => bunsetsu[i].head_morpheme_range;

  const index = buildL7CorpusIndex(text, [
    {
      plan: { id: "u0", anchor: { char_range: [0, text.length] }, context_range: [0, text.length] },
      update: {
        unit_id: "u0",
        document: {
          text,
          source: { tokens: [] },
          morphemes,
          morphology: { schema: "v1", chains: [], occurrences: [], diagnostics: [] },
          phrase: {
            schema: "readux.phrase-artifact.v1",
            token_identities: tokenIdentities,
            word_formations: [],
            quote_scopes: [],
            logical_sentences: [
              {
                id: "ls0",
                char_range: [0, text.length],
                text_ranges: [[0, text.length]],
                bunsetsu_ids: segs.map((s) => s.id),
                root_bunsetsu_id: "nb9",
                reconstructed: false,
                diagnostics: [],
              },
            ],
            bunsetsu,
            clauses: [
              {
                id: "sc0",
                kind: "adnominal",
                logical_sentence_id: "ls0",
                quote_scope_id: null,
                parent_clause_id: "sc1",
                head_bunsetsu_id: "nb2",
                member_bunsetsu_ids: ["nb1", "nb2"],
                text_ranges: [[r(1)[0], r(2)[1]]],
                connective_surface: null,
                status: "observed",
              },
              {
                id: "sc1",
                kind: "adverbial",
                logical_sentence_id: "ls0",
                quote_scope_id: null,
                parent_clause_id: "sc2",
                head_bunsetsu_id: "nb5",
                // 刻意复现后端只包含直属成员、丢失「限界まで潜った」开头的原始数据
                member_bunsetsu_ids: ["nb3", "nb4", "nb5"],
                text_ranges: [[r(3)[0], r(5)[1]]],
                connective_surface: "みたいに",
                status: "observed",
              },
              {
                id: "sc2",
                kind: "main",
                logical_sentence_id: "ls0",
                quote_scope_id: null,
                parent_clause_id: null,
                head_bunsetsu_id: "nb9",
                member_bunsetsu_ids: ["nb0", "nb6", "nb7", "nb8", "nb9"],
                text_ranges: [r(0), [r(6)[0], r(9)[1]]],
                connective_surface: null,
                status: "observed",
              },
            ],
            phrases: [
              {
                id: "ph0",
                kind: "nominal_phrase",
                head_bunsetsu_id: "nb3",
                member_bunsetsu_ids: ["nb1", "nb2", "nb3"],
                child_phrase_ids: [],
                char_range: [r(1)[0], h(3)[1]],
                overall_identity: { ud_pos: "NOUN", subkind: "common", fixed_group: null, entity_label: null, evidence: [], candidate_identities: [], status: "observed" },
                status: "observed",
              },
              {
                id: "ph1",
                kind: "clausal_modifier",
                head_bunsetsu_id: "nb5",
                member_bunsetsu_ids: ["nb3", "nb4", "nb5"],
                child_phrase_ids: [],
                char_range: [r(3)[0], r(5)[1]],
                overall_identity: { ud_pos: "ADV", subkind: null, fixed_group: null, entity_label: null, evidence: [], candidate_identities: [], status: "observed" },
                status: "observed",
              },
              {
                id: "ph2",
                kind: "nominal_phrase",
                head_bunsetsu_id: "nb8",
                member_bunsetsu_ids: ["nb7", "nb8"],
                child_phrase_ids: [],
                char_range: [r(7)[0], h(8)[1]],
                overall_identity: { ud_pos: "NOUN", subkind: "common", fixed_group: null, entity_label: null, evidence: [], candidate_identities: [], status: "observed" },
                status: "observed",
              },
            ],
            modifications: [
              {
                id: "mod0",
                modifier_id: "nb2",
                head_id: "nb3",
                modifier_range: r(2),
                modifier_constituent_ranges: [[r(1)[0], r(2)[1]]],
                head_range: h(3),
                method: "adnominal_clause",
                marker_surface: null,
                evidence: [],
                status: "observed",
              },
              {
                id: "mod1",
                modifier_id: "nb5",
                head_id: "nb9",
                modifier_range: r(5),
                modifier_constituent_ranges: [[r(1)[0], r(5)[1]]],
                head_range: h(9),
                method: "adjectival_continuative",
                marker_surface: "に",
                evidence: [],
                status: "observed",
              },
              {
                id: "mod2",
                modifier_id: "nb7",
                head_id: "nb8",
                modifier_range: r(7),
                modifier_constituent_ranges: [r(7)],
                head_range: h(8),
                method: "determiner",
                marker_surface: null,
                evidence: [],
                status: "observed",
              },
            ],
            case_relations: [
              { id: "cr0", argument_bunsetsu_id: "nb0", argument_phrase_id: null, argument_char_range: h(0), marker_kind: "topic_focus", marker_surface: "は", marker_morpheme_indices: [], role: "subject", predicate_bunsetsu_id: "nb9", clause_id: "sc2", entity_label: null, evidence: [], status: "observed" },
              { id: "cr1", argument_bunsetsu_id: "nb1", argument_phrase_id: null, argument_char_range: h(1), marker_kind: "topic_focus", marker_surface: "まで", marker_morpheme_indices: [], role: "topic", predicate_bunsetsu_id: "nb2", clause_id: "sc0", entity_label: null, evidence: [], status: "observed" },
              { id: "cr2", argument_bunsetsu_id: "nb3", argument_phrase_id: "ph0", argument_char_range: [r(1)[0], h(3)[1]], marker_kind: "simple_case", marker_surface: "から", marker_morpheme_indices: [], role: "oblique", predicate_bunsetsu_id: "nb5", clause_id: "sc1", entity_label: null, evidence: [], status: "observed" },
              { id: "cr3", argument_bunsetsu_id: "nb4", argument_phrase_id: null, argument_char_range: h(4), marker_kind: "simple_case", marker_surface: "を", marker_morpheme_indices: [], role: "direct_object", predicate_bunsetsu_id: "nb5", clause_id: "sc1", entity_label: null, evidence: [], status: "observed" },
              { id: "cr4", argument_bunsetsu_id: "nb6", argument_phrase_id: null, argument_char_range: h(6), marker_kind: "simple_case", marker_surface: "と", marker_morpheme_indices: [], role: "quote_complement", predicate_bunsetsu_id: "nb9", clause_id: "sc2", entity_label: null, evidence: [], status: "observed" },
              { id: "cr5", argument_bunsetsu_id: "nb8", argument_phrase_id: "ph2", argument_char_range: [r(7)[0], h(8)[1]], marker_kind: "simple_case", marker_surface: "を", marker_morpheme_indices: [], role: "direct_object", predicate_bunsetsu_id: "nb9", clause_id: "sc2", entity_label: null, evidence: [], status: "observed" },
            ],
          },
        },
      },
    },
  ]);

  // 1. 统一关系边与主辞配色：潜った 必须按连体修饰渲染紫色，出した 为柔和红句根且附属不含句号
  const { edges, primaryEdgeBySrc } = buildUnifiedSyntaxEdges({
    bunsetsu: index.bunsetsu,
    caseRelations: index.caseRelations,
    modifications: index.modifications,
    bunsetsuByKey: index.bunsetsuByKey,
  });
  assert.equal(edges.length, 9);

  const mogutta = index.bunsetsu[2];
  const moguttaRole = resolveBunsetsuVisualRole(mogutta, primaryEdgeBySrc.get(mogutta.globalKey));
  assert.equal(moguttaRole.color, MODIFICATION_META.adnominal_clause.color);
  assert.equal(moguttaRole.roleLabel, "连体句");

  const dashita = index.bunsetsu[9];
  const dashitaRole = resolveBunsetsuVisualRole(dashita, primaryEdgeBySrc.get(dashita.globalKey));
  assert.equal(dashitaRole.color, ROOT_ROLE_META.color);
  assert.equal(dashitaRole.isRoot, true);
  assert.equal(dashitaRole.roleLabel, "句根");
  // 附属区间剔除末尾句号「。」
  assert.equal(text.slice(dashita.globalAttachmentRange[0], dashita.globalAttachmentRange[1]), "た");

  const watashi = index.bunsetsu[0];
  const watashiRole = resolveBunsetsuVisualRole(watashi, primaryEdgeBySrc.get(watashi.globalKey));
  assert.equal(watashiRole.color, CASE_ROLE_META.subject.color);
  assert.equal(formatPosChinese(watashi.head_identity.ud_pos, watashi.head_identity.subkind), "代名词");

  // 2. 统一范围托盘：剔除重复「从修」、状语保持自身小句切边界、按 连体 -> 名组 -> 状语及主句 分层
  const trays = buildSentenceScopeTrays({
    sentence: index.logicalSentences[0],
    bunsetsu: index.bunsetsu,
    clauses: index.clauses,
    phrases: index.phrases,
    modifications: index.modifications,
    caseRelations: index.caseRelations,
  });

  // 重复的 clausal_modifier 已被剔除，共 5 个有效范围
  assert.equal(trays.length, 5);
  assert.equal(trays.some((t) => t.kind === "clausal_modifier"), false);

  const byKey = new Map(trays.map((t) => [t.key, t]));
  const adnom = byKey.get("scope-cl:u0:sc0");
  const nomWater = byKey.get("scope-ph:u0:ph0");
  const nomVoice = byKey.get("scope-ph:u0:ph2");
  const adv = byKey.get("scope-cl:u0:sc1");
  const main = byKey.get("scope-cl:u0:sc2");

  // 状语/接续从句严格保持自身小句切边界（「水中から顔を上げるみたいに」），不再向外拓展吞并左侧连体成分
  assert.equal(text.slice(adv.charRanges[0][0], adv.charRanges[0][1]), "水中から顔を上げるみたいに");
  // 同行内嵌包裹：连体(0) 与 名组(0) 共享首层，状语(1) 及 主句(1) 位于第 2 层
  assert.equal(adnom.lane, 0);
  assert.equal(adnom.wrappedByPhraseKey, nomWater.key);
  assert.equal(nomWater.lane, 0);
  assert.equal(nomWater.wrappedClauseKey, adnom.key);
  assert.equal(nomVoice.lane, 0);
  assert.equal(adv.lane, 1);
  assert.equal(main.lane, 1);
  // 主句两段之间夹有嵌入从句，标记为需下方绕行
  assert.deepEqual(main.gapHasEmbeddedClause, [true]);

  // 3. 统一底部托盘视觉行紧缩：文节占 lane 0，配对包裹的 连体/名组 同处 lane 1，状语与主句同处 lane 2
  const { lanesById, rowCountByLine } = layoutUnifiedBottomTrays([
    { id: "nb0", groupId: "nb0", layer: "bunsetsu", lineIndex: 0, left: 0, right: 50, logicalLane: 0 },
    { id: "adnom", groupId: "adnom", layer: "scope", lineIndex: 0, left: 50, right: 150, logicalLane: 0, wrappedPairGroupId: "nomWater" },
    { id: "nomWater", groupId: "nomWater", layer: "scope", lineIndex: 0, left: 50, right: 190, logicalLane: 0, wrappedPairGroupId: "adnom" },
    { id: "adv", groupId: "adv", layer: "scope", lineIndex: 0, left: 50, right: 320, logicalLane: 1 },
    { id: "main0", groupId: "main", layer: "scope", lineIndex: 0, left: 0, right: 50, logicalLane: 1 },
    { id: "main1", groupId: "main", layer: "scope", lineIndex: 0, left: 320, right: 480, logicalLane: 1 },
  ]);
  assert.equal(lanesById.get("nb0"), 0);
  assert.equal(lanesById.get("adnom"), 1);
  assert.equal(lanesById.get("nomWater"), 1);
  assert.equal(lanesById.get("adv"), 2);
  assert.equal(lanesById.get("main0"), 2);
  assert.equal(lanesById.get("main1"), 2);
  assert.equal(rowCountByLine.get(0), 3);
});

test("连续嵌套名词词组（如连续の修饰）仅保留外围，夹有从句交替的名词词组予以保留", () => {
  const mkB = (id, s, e, surf) => ({
    id,
    unitId: "u0",
    unitIndex: 0,
    globalKey: `u0:${id}`,
    char_range: [s, e],
    globalRange: [s, e],
    globalHeadRange: [s, e],
    globalAttachmentRange: null,
    morpheme_indices: [],
    ginza_token_ids: [],
    head_morpheme_range: [s, e],
    head_morpheme_indices: [],
    head_chain_id: null,
    head_identity: { ud_pos: "NOUN", subkind: "common", fixed_group: null, entity_label: null, evidence: [], candidate_identities: [], status: "observed" },
    attachments: { case_morpheme_indices: [], connective_morpheme_indices: [], auxiliary_morpheme_indices: [], discourse_conjunction_indices: [], final_particle_indices: [], punctuation_indices: [] },
    is_predicate: false,
    dep_target_bunsetsu_id: null,
    dep_label: null,
    adjustments: [],
    status: "observed",
    surface: surf,
    headSurface: surf,
    headBaseSurface: surf,
    attachmentSurface: "",
    targetGlobalKey: null,
    constituentRanges: [[s, e]],
    constituentMarkerRanges: [],
    constituentSurface: surf,
  });

  // 场景 A：会話を中断した八つの目がこちらを向く。（「会話を中断した八つ」⊂「会話を中断した八つの目」应只保留外围一个名组）
  const bsA = [
    mkB("b0", 0, 3, "会話を"),
    mkB("b1", 3, 7, "中断した"),
    mkB("b2", 7, 10, "八つの"),
    mkB("b3", 10, 12, "目が"),
    mkB("b4", 12, 16, "こちらを"),
    mkB("b5", 16, 19, "向く。"),
  ];
  const lsA = {
    id: "lsA",
    unitId: "u0",
    unitIndex: 0,
    globalKey: "u0:lsA",
    char_range: [0, 19],
    text_ranges: [[0, 19]],
    bunsetsu_ids: bsA.map((b) => b.id),
    root_bunsetsu_id: "b5",
    reconstructed: false,
    diagnostics: [],
    globalRange: [0, 19],
    globalTextRanges: [[0, 19]],
    bunsetsuGlobalKeys: bsA.map((b) => b.globalKey),
    rootGlobalKey: "u0:b5",
    surface: "会話を中断した八つの目がこちらを向く。",
  };
  const traysA = buildSentenceScopeTrays({
    sentence: lsA,
    bunsetsu: bsA,
    clauses: [
      {
        id: "c0", unitId: "u0", unitIndex: 0, globalKey: "u0:c0", kind: "adnominal",
        logical_sentence_id: "lsA", logicalSentenceGlobalKey: "u0:lsA", quote_scope_id: null, quoteScopeGlobalKey: null,
        parent_clause_id: "c1", parentGlobalKey: "u0:c1", head_bunsetsu_id: "b1", headGlobalKey: "u0:b1",
        member_bunsetsu_ids: ["b0", "b1"], memberGlobalKeys: ["u0:b0", "u0:b1"],
        text_ranges: [[0, 7]], globalTextRanges: [[0, 7]], globalRange: [0, 7], segments: ["会話を中断した"],
        connective_surface: null, status: "observed",
      },
      {
        id: "c1", unitId: "u0", unitIndex: 0, globalKey: "u0:c1", kind: "main",
        logical_sentence_id: "lsA", logicalSentenceGlobalKey: "u0:lsA", quote_scope_id: null, quoteScopeGlobalKey: null,
        parent_clause_id: null, parentGlobalKey: null, head_bunsetsu_id: "b5", headGlobalKey: "u0:b5",
        member_bunsetsu_ids: ["b2", "b3", "b4", "b5"], memberGlobalKeys: ["u0:b2", "u0:b3", "u0:b4", "u0:b5"],
        text_ranges: [[7, 19]], globalTextRanges: [[7, 19]], globalRange: [7, 19], segments: ["八つの目がこちらを向く。"],
        connective_surface: null, status: "observed",
      },
    ],
    phrases: [
      {
        id: "p_inner", unitId: "u0", unitIndex: 0, globalKey: "u0:p_inner", kind: "nominal_phrase",
        head_bunsetsu_id: "b2", headGlobalKey: "u0:b2",
        member_bunsetsu_ids: ["b0", "b1", "b2"], memberGlobalKeys: ["u0:b0", "u0:b1", "u0:b2"],
        child_phrase_ids: [], childGlobalKeys: [], char_range: [0, 9], globalRange: [0, 9], surface: "会話を中断した八つ",
        overall_identity: { ud_pos: "NOUN", subkind: "common", fixed_group: null, entity_label: null, evidence: [], candidate_identities: [], status: "observed" },
        status: "observed",
      },
      {
        id: "p_outer", unitId: "u0", unitIndex: 0, globalKey: "u0:p_outer", kind: "nominal_phrase",
        head_bunsetsu_id: "b3", headGlobalKey: "u0:b3",
        member_bunsetsu_ids: ["b0", "b1", "b2", "b3"], memberGlobalKeys: ["u0:b0", "u0:b1", "u0:b2", "u0:b3"],
        child_phrase_ids: ["p_inner"], childGlobalKeys: ["u0:p_inner"], char_range: [0, 11], globalRange: [0, 11], surface: "会話を中断した八つの目",
        overall_identity: { ud_pos: "NOUN", subkind: "common", fixed_group: null, entity_label: null, evidence: [], candidate_identities: [], status: "observed" },
        status: "observed",
      },
    ],
    modifications: [],
    caseRelations: [],
  });

  const phraseKeysA = traysA.filter((t) => t.source === "phrase").map((t) => t.key);
  assert.deepEqual(phraseKeysA, ["scope-ph:u0:p_outer"]);

  // 场景 B：人気のない踊り場についた途端（名组 -> 连体 -> 名组 中间夹有连体从句，两层名组均应保留）
  const bsB = [
    mkB("d0", 0, 3, "人気の"),
    mkB("d1", 3, 5, "ない"),
    mkB("d2", 5, 9, "踊り場に"),
    mkB("d3", 9, 12, "ついた"),
    mkB("d4", 12, 15, "途端、"),
  ];
  const lsB = {
    id: "lsB", unitId: "u0", unitIndex: 0, globalKey: "u0:lsB",
    char_range: [0, 15], text_ranges: [[0, 15]], bunsetsu_ids: bsB.map((b) => b.id),
    root_bunsetsu_id: "d4", reconstructed: false, diagnostics: [],
    globalRange: [0, 15], globalTextRanges: [[0, 15]], bunsetsuGlobalKeys: bsB.map((b) => b.globalKey),
    rootGlobalKey: "u0:d4", surface: "人気のない踊り場についた途端、",
  };
  const traysB = buildSentenceScopeTrays({
    sentence: lsB,
    bunsetsu: bsB,
    clauses: [
      {
        id: "cl0", unitId: "u0", unitIndex: 0, globalKey: "u0:cl0", kind: "adnominal",
        logical_sentence_id: "lsB", logicalSentenceGlobalKey: "u0:lsB", quote_scope_id: null, quoteScopeGlobalKey: null,
        parent_clause_id: "cl1", parentGlobalKey: "u0:cl1", head_bunsetsu_id: "d1", headGlobalKey: "u0:d1",
        member_bunsetsu_ids: ["d0", "d1"], memberGlobalKeys: ["u0:d0", "u0:d1"],
        text_ranges: [[0, 5]], globalTextRanges: [[0, 5]], globalRange: [0, 5], segments: ["人気のない"],
        connective_surface: null, status: "observed",
      },
      {
        id: "cl1", unitId: "u0", unitIndex: 0, globalKey: "u0:cl1", kind: "adnominal",
        logical_sentence_id: "lsB", logicalSentenceGlobalKey: "u0:lsB", quote_scope_id: null, quoteScopeGlobalKey: null,
        parent_clause_id: null, parentGlobalKey: null, head_bunsetsu_id: "d3", headGlobalKey: "u0:d3",
        member_bunsetsu_ids: ["d2", "d3"], memberGlobalKeys: ["u0:d2", "u0:d3"],
        text_ranges: [[5, 12]], globalTextRanges: [[5, 12]], globalRange: [5, 12], segments: ["踊り場についた"],
        connective_surface: null, status: "observed",
      },
    ],
    phrases: [
      {
        id: "pb0", unitId: "u0", unitIndex: 0, globalKey: "u0:pb0", kind: "nominal_phrase",
        head_bunsetsu_id: "d2", headGlobalKey: "u0:d2",
        member_bunsetsu_ids: ["d0", "d1", "d2"], memberGlobalKeys: ["u0:d0", "u0:d1", "u0:d2"],
        child_phrase_ids: [], childGlobalKeys: [], char_range: [0, 8], globalRange: [0, 8], surface: "人気のない踊り場",
        overall_identity: { ud_pos: "NOUN", subkind: "common", fixed_group: null, entity_label: null, evidence: [], candidate_identities: [], status: "observed" },
        status: "observed",
      },
      {
        id: "pb1", unitId: "u0", unitIndex: 0, globalKey: "u0:pb1", kind: "nominal_phrase",
        head_bunsetsu_id: "d4", headGlobalKey: "u0:d4",
        member_bunsetsu_ids: ["d0", "d1", "d2", "d3", "d4"], memberGlobalKeys: ["u0:d0", "u0:d1", "u0:d2", "u0:d3", "u0:d4"],
        child_phrase_ids: ["pb0"], childGlobalKeys: ["u0:pb0"], char_range: [0, 14], globalRange: [0, 14], surface: "人気のない踊り場についた途端",
        overall_identity: { ud_pos: "NOUN", subkind: "common", fixed_group: null, entity_label: null, evidence: [], candidate_identities: [], status: "observed" },
        status: "observed",
      },
    ],
    modifications: [],
    caseRelations: [],
  });

  const phraseKeysB = traysB.filter((t) => t.source === "phrase").map((t) => t.key);
  assert.deepEqual(phraseKeysB, ["scope-ph:u0:pb0", "scope-ph:u0:pb1"]);
  // 「人気のない踊り場」⊂「人気のない踊り場についた途端」4 层交替嵌套压缩为上下 2 行包裹对
  const byKeyB = new Map(traysB.map((t) => [t.key, t]));
  assert.equal(byKeyB.get("scope-ph:u0:pb0").wrappedClauseKey, "scope-cl:u0:cl0");
  assert.equal(byKeyB.get("scope-ph:u0:pb0").lane, 0);
  assert.equal(byKeyB.get("scope-cl:u0:cl0").lane, 0);
  assert.equal(byKeyB.get("scope-ph:u0:pb1").wrappedClauseKey, "scope-cl:u0:cl1");
  assert.equal(byKeyB.get("scope-ph:u0:pb1").lane, 1);
  assert.equal(byKeyB.get("scope-cl:u0:cl1").lane, 1);
});

test("相邻首尾相接弧线共享底层高度，跨接穿插弧线逐层上移且短跨度标签不溢出", () => {
  // 模拟「ようやく(30) 視界(75) 開け(125) 気(170) し(202)」
  const edges = [
    { key: "e_adv", srcNodeKey: "b0", tgtNodeKey: "b2", srcCenterX: 30, srcWidth: 48, tgtCenterX: 125, tgtWidth: 32 },
    { key: "e_subj1", srcNodeKey: "b1", tgtNodeKey: "b2", srcCenterX: 75, srcWidth: 28, tgtCenterX: 125, tgtWidth: 32 },
    { key: "e_acl", srcNodeKey: "b2", tgtNodeKey: "b3", srcCenterX: 125, srcWidth: 32, tgtCenterX: 170, tgtWidth: 16 },
    { key: "e_subj2", srcNodeKey: "b3", tgtNodeKey: "b4", srcCenterX: 170, srcWidth: 16, tgtCenterX: 202, tgtWidth: 16 },
  ];
  const anchors = assignArcEndpointAnchors(edges);

  // 相邻节点端口分居左右中心两侧：視界->開け 的落点严格在 開け->気 起点的左侧
  assert.ok(anchors.get("e_subj1").x2 < anchors.get("e_acl").x1);
  assert.ok(anchors.get("e_acl").x2 < anchors.get("e_subj2").x1);

  const labels = {
    e_adv: { fullLabel: "副修", roleShort: "副修" },
    e_subj1: { fullLabel: "主语 が", roleShort: "主语" },
    e_acl: { fullLabel: "连体句", roleShort: "连体句" },
    e_subj2: { fullLabel: "主语 が", roleShort: "主语" },
  };
  const pillSpecs = Object.fromEntries(
    edges.map((e) => {
      const a = anchors.get(e.key);
      return [
        e.key,
        fitArcPillLabel({
          ...labels[e.key],
          spanPx: Math.abs(a.x2 - a.x1),
          baseFontSize: 9.2,
        }),
      ];
    }),
  );

  // 短跨度「気 -> し」（约 28px）应自动省略助词收敛为「主语」或更紧凑标签，避免溢出两侧竖线
  const subj2Span = Math.abs(anchors.get("e_subj2").x2 - anchors.get("e_subj2").x1);
  assert.ok(pillSpecs.e_subj2.pillW <= subj2Span - 2, `短跨度胶囊不应溢出 (${pillSpecs.e_subj2.pillW} <= ${subj2Span - 2})`);

  const lanes = layoutTopArcLanes(
    edges.map((e) => {
      const a = anchors.get(e.key);
      return {
        key: e.key,
        lineIndex: 0,
        x1: a.x1,
        x2: a.x2,
        pillW: pillSpecs[e.key].pillW,
      };
    }),
  );

  // 相邻不穿插的 視界->開け、開け->気、気->し 应齐平于 lane 0；跨接的 ようやく->開け 升至 lane 1
  assert.equal(lanes.get("e_subj1"), 0);
  assert.equal(lanes.get("e_acl"), 0);
  assert.equal(lanes.get("e_subj2"), 0);
  assert.equal(lanes.get("e_adv"), 1);

  // 验证极窄与宽跨度标签分级自适应
  const wide = fitArcPillLabel({ fullLabel: "斜格 で", roleShort: "斜格", spanPx: 80 });
  assert.equal(wide.label, "斜格 で");
  const tight = fitArcPillLabel({ fullLabel: "主语 が", roleShort: "主语", spanPx: 26 });
  assert.equal(tight.label, "主语");
  assert.ok(tight.pillW <= 24);
  const ultraTight = fitArcPillLabel({ fullLabel: "状修 で", roleShort: "状修", spanPx: 16 });
  assert.equal(ultraTight.label, "状");
  assert.ok(ultraTight.pillW <= 14);
});

test("统一关系边为悬停目标提供实际视觉角色配色而非固定橙色", () => {
  const mkB = (id, s, e, surf, depLabel, targetId) => ({
    id,
    unitId: "u0",
    unitIndex: 0,
    globalKey: `u0:${id}`,
    char_range: [s, e],
    globalRange: [s, e],
    globalHeadRange: [s, e],
    globalAttachmentRange: null,
    morpheme_indices: [],
    ginza_token_ids: [],
    head_morpheme_range: [s, e],
    head_morpheme_indices: [],
    head_chain_id: null,
    head_identity: { ud_pos: "VERB", subkind: null, fixed_group: null, entity_label: null, evidence: [], candidate_identities: [], status: "observed" },
    attachments: { case_morpheme_indices: [], connective_morpheme_indices: [], auxiliary_morpheme_indices: [], discourse_conjunction_indices: [], final_particle_indices: [], punctuation_indices: [] },
    is_predicate: depLabel === "ROOT" || depLabel === "acl",
    dep_target_bunsetsu_id: targetId,
    dep_label: depLabel,
    adjustments: [],
    status: "observed",
    surface: surf,
    headSurface: surf,
    headBaseSurface: surf,
    attachmentSurface: "",
    targetGlobalKey: targetId ? `u0:${targetId}` : null,
    constituentRanges: [[s, e]],
    constituentMarkerRanges: [],
    constituentSurface: surf,
  });
  const b0 = mkB("b0", 0, 2, "視界", "nsubj", "b1");
  const b1 = mkB("b1", 3, 6, "開けた", "acl", "b2");
  const b2 = mkB("b2", 6, 8, "気が", "nsubj", "b3");
  const b3 = mkB("b3", 8, 10, "した", "ROOT", null);
  const { edges } = buildUnifiedSyntaxEdges({
    bunsetsu: [b0, b1, b2, b3],
    caseRelations: [
      {
        id: "cr0", unitId: "u0", unitIndex: 0, globalKey: "u0:cr0",
        role: "subject", marker_kind: "case_particle", marker_surface: "が",
        argument_bunsetsu_id: "b0", argumentBunsetsuGlobalKey: "u0:b0",
        argument_phrase_id: null, argumentPhraseGlobalKey: null,
        predicate_bunsetsu_id: "b1", predicateBunsetsuGlobalKey: "u0:b1",
        clause_id: null, clauseGlobalKey: null,
        argument_char_range: [0, 2], globalArgumentRange: [0, 2], globalArgumentAnchorRange: [0, 2],
        fullArgumentRanges: [[0, 2]], markerRanges: [],
        predicate_char_range: [3, 6], globalPredicateRange: [3, 6],
        argumentSurface: "視界", fullArgumentSurface: "視界", predicateSurface: "開けた",
        evidence: [], status: "observed",
      },
      {
        id: "cr1", unitId: "u0", unitIndex: 0, globalKey: "u0:cr1",
        role: "subject", marker_kind: "case_particle", marker_surface: "が",
        argument_bunsetsu_id: "b2", argumentBunsetsuGlobalKey: "u0:b2",
        argument_phrase_id: null, argumentPhraseGlobalKey: null,
        predicate_bunsetsu_id: "b3", predicateBunsetsuGlobalKey: "u0:b3",
        clause_id: null, clauseGlobalKey: null,
        argument_char_range: [6, 8], globalArgumentRange: [6, 8], globalArgumentAnchorRange: [6, 8],
        fullArgumentRanges: [[6, 8]], markerRanges: [],
        predicate_char_range: [8, 10], globalPredicateRange: [8, 10],
        argumentSurface: "気", fullArgumentSurface: "気", predicateSurface: "した",
        evidence: [], status: "observed",
      },
    ],
    modifications: [
      {
        id: "m0", unitId: "u0", unitIndex: 0, globalKey: "u0:m0",
        method: "adnominal_clause", marker_surface: null,
        modifier_bunsetsu_id: "b1", modifierGlobalKey: "u0:b1",
        head_bunsetsu_id: "b2", headGlobalKey: "u0:b2",
        modifier_range: [3, 6], globalModifierRange: [3, 6], globalModifierAnchorRange: [3, 6],
        modifier_constituent_ranges: [[3, 6]], fullModifierRanges: [[3, 6]], markerRanges: [],
        head_range: [6, 8], globalHeadRange: [6, 8], globalHeadAnchorRange: [6, 8],
        modifierSurface: "開けた", fullModifierSurface: "開けた", headSurface: "気",
        evidence: [], status: "observed",
      },
    ],
  });
  const edgeToRoot = edges.find((e) => e.tgtKey === "u0:b3");
  const edgeToAclPred = edges.find((e) => e.tgtKey === "u0:b1");
  assert.equal(edgeToRoot.targetColor, ROOT_ROLE_META.color);
  assert.equal(edgeToAclPred.targetColor, MODIFICATION_META.adnominal_clause.color);
  assert.equal(edgeToRoot.srcHeadSurface, "気が");
  assert.equal(edgeToRoot.sourceColor, CASE_ROLE_META.subject.color);
  assert.equal(edgeToAclPred.srcHeadSurface, "視界");
});

test("跨行长弧线目标端代理布局自适应左右翻转、窄幅降级与无交叉轨道分配", () => {
  // 1. 常规目标在行中/右侧：出发词胶囊优先置于目标左侧（[会話] — [直宾 を] —┐ ↓）
  const leftProxy = layoutCrossLineProxyArc({
    x2: 260,
    containerWidth: 780,
    srcHeadSurface: "会話",
    fullLabel: "直宾 を",
    roleShort: "直宾",
  });
  assert.equal(leftProxy.side, "left");
  assert.equal(leftProxy.chipLabel, "会話");
  assert.equal(leftProxy.pillSpec.label, "直宾 を");
  assert.ok(leftProxy.chipX >= 4);
  assert.ok(leftProxy.chipConnX < leftProxy.pillX - leftProxy.pillSpec.pillW / 2);
  assert.ok(leftProxy.pillX + leftProxy.pillSpec.pillW / 2 < 260);

  // 2. 目标靠近行首（如第二行首「中断」x2=20）：左侧空间不足时自动翻转至目标右侧
  const rightProxy = layoutCrossLineProxyArc({
    x2: 20,
    containerWidth: 780,
    srcHeadSurface: "会話",
    fullLabel: "直宾 を",
    roleShort: "直宾",
  });
  assert.equal(rightProxy.side, "right");
  assert.equal(rightProxy.pillSpec.label, "直宾 を");
  assert.ok(20 < rightProxy.pillX - rightProxy.pillSpec.pillW / 2);
  assert.ok(rightProxy.pillX + rightProxy.pillSpec.pillW / 2 < rightProxy.chipConnX);
  assert.ok(rightProxy.occMaxX <= 776);

  // 3. 极窄容器自动压缩标签并保持不越界
  const narrowProxy = layoutCrossLineProxyArc({
    x2: 18,
    containerWidth: 112,
    srcHeadSurface: "とても長い表現です",
    fullLabel: "直宾 を",
    roleShort: "直宾",
  });
  assert.equal(truncateProxySourceLabel("とても長い表現です", 7), "とても長い表…");
  assert.ok(narrowProxy.occMinX >= 4);
  assert.ok(narrowProxy.occMaxX <= 108);
  assert.ok(narrowProxy.pillSpec.pillW <= fitArcPillLabel({ fullLabel: "直宾 を", roleShort: "直宾", spanPx: 999 }).pillW);

  // 4. 端口分配与上方轨道联合验证：跨行代理与同行「连体句」不交叉，且避开底层同目标同行弧线
  const anchors = assignArcEndpointAnchors([
    {
      key: "same_acl",
      srcNodeKey: "1:chudan",
      tgtNodeKey: "1:yattsu",
      srcCenterX: 20,
      srcWidth: 36,
      tgtCenterX: 78,
      tgtWidth: 28,
    },
    {
      key: "cross_obj:tgt",
      srcNodeKey: "__cross_proxy__:cross_obj",
      tgtNodeKey: "1:chudan",
      srcCenterX: rightProxy.chipX + rightProxy.chipW / 2,
      srcWidth: rightProxy.chipW,
      tgtCenterX: 20,
      tgtWidth: 36,
    },
  ]);
  const crossTgtX2 = anchors.get("cross_obj:tgt").x2;
  const aclSrcX1 = anchors.get("same_acl").x1;
  assert.ok(crossTgtX2 < aclSrcX1, `更高跨行代理落点(${crossTgtX2})应在低层向右出边(${aclSrcX1})左侧以避免竖线穿越横梁`);

  const lanes = layoutTopArcLanes([
    { key: "same_acl", lineIndex: 1, x1: aclSrcX1, x2: anchors.get("same_acl").x2, pillW: 36, crossLine: false },
    { key: "same_subj", lineIndex: 1, x1: 128, x2: 240, pillW: 40, crossLine: false },
    { key: "cross_obj:tgt", lineIndex: 1, x1: rightProxy.occMinX, x2: rightProxy.occMaxX, pillW: rightProxy.pillSpec.pillW, crossLine: true },
  ]);
  assert.equal(lanes.get("same_acl"), 0);
  assert.equal(lanes.get("same_subj"), 0);
  assert.equal(lanes.get("cross_obj:tgt"), 1);
});

test("感叹与填充等独立语仅产出独立插入标注且不连向其他语素，剩余兜底显示为未知关联", () => {
  const mkB = (id, s, e, surf, udPos, subkind, depLabel, targetId, isPred = false) => ({
    id,
    unitId: "u0",
    unitIndex: 0,
    globalKey: `u0:${id}`,
    char_range: [s, e],
    globalRange: [s, e],
    globalHeadRange: [s, e],
    globalAttachmentRange: null,
    morpheme_indices: [],
    ginza_token_ids: [],
    head_morpheme_range: [s, e],
    head_morpheme_indices: [],
    head_chain_id: null,
    head_identity: { ud_pos: udPos, subkind, fixed_group: null, entity_label: null, evidence: [], candidate_identities: [], status: "observed" },
    attachments: { case_morpheme_indices: [], connective_morpheme_indices: [], auxiliary_morpheme_indices: [], discourse_conjunction_indices: [], final_particle_indices: [], punctuation_indices: [] },
    is_predicate: isPred,
    dep_target_bunsetsu_id: targetId,
    dep_label: depLabel,
    adjustments: [],
    status: "observed",
    surface: surf,
    headSurface: surf,
    headBaseSurface: surf,
    attachmentSurface: "",
    targetGlobalKey: targetId ? `u0:${targetId}` : null,
    constituentRanges: [[s, e]],
    constituentMarkerRanges: [],
    constituentSurface: surf,
  });

  const bAno = mkB("b0", 0, 3, "あの、", "ADJ", "adnominal", "dep", "b3");
  const bEto = mkB("b1", 3, 6, "えと、", "INTJ", "filler", "dep", "b3");
  const bDakara = mkB("b2", 6, 10, "だから、", "CCONJ", "discourse", "dep", "b3");
  const bRoot = mkB("b3", 10, 14, "食べてて", "VERB", "main", "ROOT", null, true);

  const { edges, independentMarkers, independentByKey } = buildUnifiedSyntaxEdges({
    bunsetsu: [bAno, bEto, bDakara, bRoot],
    caseRelations: [],
    modifications: [],
  });

  assert.equal(independentMarkers.length, 2);
  assert.deepEqual(
    independentMarkers.map((m) => [m.bunsetsuKey, m.label]),
    [["u0:b0", "填充"], ["u0:b1", "填充"]],
  );
  // 感叹与填充独立语不得再生成连向「食べてて」的连线
  assert.equal(edges.some((e) => e.srcKey === "u0:b0" || e.srcKey === "u0:b1"), false);
  // 剩余未覆盖的非独立语 dep 边显示为「未知关联」
  assert.equal(edges.length, 1);
  assert.equal(edges[0].srcKey, "u0:b2");
  assert.equal(edges[0].label, "未知关联");
  // 独立语视觉角色优先采用独立语样式
  const etoRole = resolveBunsetsuVisualRole(bEto, null, independentByKey.get("u0:b1"));
  assert.equal(etoRole.roleLabel, "填充");
  assert.equal(etoRole.hasRole, true);
});

test("格连体修饰、相邻并列箭头投射及并列词组独立分支与顿号分句截断", () => {
  const text = "平和を維持し、戦争と、武力による威嚇又は武力の行使は解決する。";
  const segs = [
    ["b0", 0, 3, "平和を", false, "b1", "obj", "NOUN"],
    ["b1", 3, 7, "維持し、", true, "b6", "advcl", "VERB"],
    ["b2", 7, 10, "戦争と、", false, "b6", "nmod", "NOUN"],
    ["b3", 10, 14, "武力による", false, "b4", "nmod", "NOUN"],
    ["b4", 14, 16, "威嚇", false, "b6", "nmod", "NOUN"],
    ["b5", 16, 18, "又は", false, "b6", "cc", "CCONJ"],
    ["b6", 18, 21, "武力の", false, "b7", "nmod", "NOUN"],
    ["b7", 21, 25, "行使は", false, "b8", "nsubj", "NOUN"],
    ["b8", 25, 30, "解決する。", true, null, "ROOT", "VERB"],
  ];
  const bunsetsu = segs.map(([id, s, e, surf, isPred, tgt, dep, udPos]) => ({
    id,
    unitId: "u0",
    unitIndex: 0,
    globalKey: `u0:${id}`,
    char_range: [s, e],
    globalRange: [s, e],
    globalHeadRange: [s, e],
    globalAttachmentRange: null,
    morpheme_indices: [],
    ginza_token_ids: [],
    head_morpheme_range: [s, e],
    head_morpheme_indices: [],
    head_chain_id: null,
    head_identity: {
      ud_pos: udPos,
      subkind: udPos === "CCONJ" ? "coordinating" : "common",
      fixed_group: null,
      entity_label: null,
      evidence: [],
      candidate_identities: [],
      status: "observed",
    },
    attachments: {
      case_morpheme_indices: [],
      connective_morpheme_indices: [],
      auxiliary_morpheme_indices: [],
      discourse_conjunction_indices: [],
      final_particle_indices: [],
      punctuation_indices: [],
    },
    is_predicate: isPred,
    dep_target_bunsetsu_id: tgt,
    dep_label: dep,
    adjustments: [],
    status: "observed",
    surface: surf,
    headSurface: surf,
    headBaseSurface: surf,
    attachmentSurface: "",
    targetGlobalKey: tgt ? `u0:${tgt}` : null,
    constituentRanges: [[s, e]],
    constituentMarkerRanges: [],
    constituentSurface: surf,
  }));

  const modifications = [
    {
      id: "m0", unitId: "u0", unitIndex: 0, globalKey: "u0:m0",
      method: "case_attributive", marker_surface: "による",
      modifier_id: "b3", head_id: "b4",
      modifierGlobalKey: "u0:b3", headGlobalKey: "u0:b4",
      modifier_range: [10, 14], globalModifierRange: [10, 14], globalModifierAnchorRange: [10, 14],
      modifier_constituent_ranges: [[10, 14]], fullModifierRanges: [[10, 14]], markerRanges: [],
      head_range: [14, 16], globalHeadRange: [14, 16], globalHeadAnchorRange: [14, 16],
      modifierSurface: "武力による", fullModifierSurface: "武力による", headSurface: "威嚇",
      evidence: [], status: "observed",
    },
    {
      id: "m1", unitId: "u0", unitIndex: 0, globalKey: "u0:m1",
      method: "no_attributive", marker_surface: "の",
      modifier_id: "b6", head_id: "b7",
      modifierGlobalKey: "u0:b6", headGlobalKey: "u0:b7",
      modifier_range: [18, 21], globalModifierRange: [18, 21], globalModifierAnchorRange: [18, 21],
      modifier_constituent_ranges: [[18, 21]], fullModifierRanges: [[18, 21]], markerRanges: [],
      head_range: [21, 25], globalHeadRange: [21, 25], globalHeadAnchorRange: [21, 25],
      modifierSurface: "武力の", fullModifierSurface: "武力の", headSurface: "行使は",
      evidence: [], status: "observed",
    },
  ];
  const coordinations = [
    {
      id: "c0", unitId: "u0", unitIndex: 0, globalKey: "u0:c0",
      left_bunsetsu_id: "b2", right_bunsetsu_id: "b4",
      leftGlobalKey: "u0:b2", rightGlobalKey: "u0:b4",
      marker_surface: "と", phrase_id: "ph2", phraseGlobalKey: "u0:ph2",
      evidence: [], status: "observed",
    },
    {
      id: "c1", unitId: "u0", unitIndex: 0, globalKey: "u0:c1",
      left_bunsetsu_id: "b4", right_bunsetsu_id: "b5",
      leftGlobalKey: "u0:b4", rightGlobalKey: "u0:b5",
      marker_surface: null, phrase_id: "ph2", phraseGlobalKey: "u0:ph2",
      evidence: [], status: "observed",
    },
    {
      id: "c2", unitId: "u0", unitIndex: 0, globalKey: "u0:c2",
      left_bunsetsu_id: "b5", right_bunsetsu_id: "b7",
      leftGlobalKey: "u0:b5", rightGlobalKey: "u0:b7",
      marker_surface: null, phrase_id: "ph2", phraseGlobalKey: "u0:ph2",
      evidence: [], status: "observed",
    },
  ];

  const { edges } = buildUnifiedSyntaxEdges({
    bunsetsu,
    caseRelations: [],
    modifications,
    coordinations,
  });

  const bySrc = new Map(edges.map((e) => [e.srcKey, e]));
  assert.equal(bySrc.get("u0:b3").label, "格连体 による");
  assert.equal(bySrc.get("u0:b3").color, MODIFICATION_META.case_attributive.color);
  assert.equal(bySrc.get("u0:b2").label, "并列 と");
  assert.equal(bySrc.get("u0:b2").tgtKey, "u0:b4");
  assert.equal(bySrc.get("u0:b4").label, "并列");
  assert.equal(bySrc.get("u0:b4").tgtKey, "u0:b5");
  assert.equal(bySrc.get("u0:b5").label, "并列");
  assert.equal(bySrc.get("u0:b5").tgtKey, "u0:b7");

  // 范围托盘：并列词组内保留各自独立的名词词组分支，且连体从句不越过「維持し、」顿号分句
  const sentence = {
    id: "ls0", unitId: "u0", unitIndex: 0, globalKey: "u0:ls0",
    char_range: [0, text.length], globalRange: [0, text.length],
    text_ranges: [[0, text.length]], globalTextRanges: [[0, text.length]],
    bunsetsu_ids: segs.map(([id]) => id), bunsetsuGlobalKeys: segs.map(([id]) => `u0:${id}`),
    root_bunsetsu_id: "b8", rootGlobalKey: "u0:b8", reconstructed: false, diagnostics: [], surface: text,
  };
  const phrases = [
    {
      id: "ph0", unitId: "u0", unitIndex: 0, globalKey: "u0:ph0", kind: "nominal_phrase",
      overall_identity: { ud_pos: "NOUN", subkind: "common", fixed_group: null, entity_label: null, evidence: [], candidate_identities: [], status: "observed" },
      head_bunsetsu_id: "b4", headGlobalKey: "u0:b4",
      member_bunsetsu_ids: ["b3", "b4"], memberGlobalKeys: ["u0:b3", "u0:b4"],
      child_phrase_ids: [], childGlobalKeys: [],
      char_range: [10, 16], globalRange: [10, 16], surface: "武力による威嚇", status: "observed",
    },
    {
      id: "ph1", unitId: "u0", unitIndex: 0, globalKey: "u0:ph1", kind: "nominal_phrase",
      overall_identity: { ud_pos: "NOUN", subkind: "common", fixed_group: null, entity_label: null, evidence: [], candidate_identities: [], status: "observed" },
      head_bunsetsu_id: "b7", headGlobalKey: "u0:b7",
      member_bunsetsu_ids: ["b6", "b7"], memberGlobalKeys: ["u0:b6", "u0:b7"],
      child_phrase_ids: [], childGlobalKeys: [],
      char_range: [18, 24], globalRange: [18, 24], surface: "武力の行使", status: "observed",
    },
    {
      id: "ph2", unitId: "u0", unitIndex: 0, globalKey: "u0:ph2", kind: "coordination_phrase",
      overall_identity: { ud_pos: "NOUN", subkind: "common", fixed_group: null, entity_label: null, evidence: [], candidate_identities: [], status: "observed" },
      head_bunsetsu_id: "b7", headGlobalKey: "u0:b7",
      member_bunsetsu_ids: ["b2", "b3", "b4", "b5", "b6", "b7"],
      memberGlobalKeys: ["u0:b2", "u0:b3", "u0:b4", "u0:b5", "u0:b6", "u0:b7"],
      child_phrase_ids: ["ph0", "ph1"], childGlobalKeys: ["u0:ph0", "u0:ph1"],
      char_range: [7, 24], globalRange: [7, 24], surface: "戦争と、武力による威嚇又は武力の行使", status: "observed",
    },
  ];
  const trays = buildSentenceScopeTrays({
    sentence,
    bunsetsu,
    clauses: [],
    phrases,
    modifications,
    caseRelations: [],
  });
  const trayKeys = new Set(trays.map((t) => t.key));
  assert.ok(trayKeys.has("scope-ph:u0:ph0"), "并列词组内部独立名词词组「武力による威嚇」应予以保留");
  assert.ok(trayKeys.has("scope-ph:u0:ph1"), "并列词组内部独立名词词组「武力の行使」应予以保留");
  assert.ok(trayKeys.has("scope-ph:u0:ph2"), "外层并列词组应保留");
});
