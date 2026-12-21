import assert from "node:assert/strict";
import test from "node:test";
import { isFullTierKnowledgePack } from "../knowledgePack.ts";
import {
  CONSTRUCTION_CATALOG_REVISION,
  CONSTRUCTION_ENTRIES_SCHEMA,
  buildConstructionFullPresentation,
  buildConstructionPresentationView,
  buildRelationPresentationView,
  collectSimplifiedGrammarDecorations,
  getCategoryUserLabel,
  getClauseRelationLabel,
  getConstructionEntry,
  listAllConstructionEntries,
  projectUnitClauseRelations,
  projectUnitConstructions,
  projectUnitMorphologyGroups,
  projectUnitRelationExplanations,
  projectUnitSuppressedRelations,
  resolveConstructionFocus,
  resolveUnifiedGrammarFocus,
  splitMixedCjkSegments,
} from "./index.ts";
import { morphologySentenceParts } from "../morphologyBubble.ts";
import { layoutSentenceChain } from "../morphologyGraph.ts";
import { readerMorphologyHits } from "../lookupPresentation.ts";
import {
  buildSentenceScopeTrays,
  buildUnifiedSyntaxEdges,
} from "../syntax/model.ts";

test("正式构式词条包加载完整且满足文案纯净度红线", () => {
  assert.equal(CONSTRUCTION_ENTRIES_SCHEMA, "readux.construction-entries.v3");
  assert.ok(CONSTRUCTION_CATALOG_REVISION.length >= 8);
  const all = listAllConstructionEntries();
  if (isFullTierKnowledgePack()) {
    assert.ok(all.length >= 220, `正式构式词条应包含扩展后全量条目（当前 ${all.length} 条）`);
    const honorific = getConstructionEntry("construction.o_ni_naru");
    assert.ok(honorific);
    assert.equal(
      getCategoryUserLabel("functional_predicate", honorific.category_label_override),
      "敬语框架",
    );
    assert.equal(honorific.register, "敬语");
  } else {
    assert.ok(all.length >= 20, `Free 基线构式词条应包含核心条目（当前 ${all.length} 条）`);
    assert.ok(getConstructionEntry("relation.case.ga"));
    assert.ok(getConstructionEntry("construction.tame"));
  }

  const forbidden = /(GiNZA|UniDic|\bUD\b|Pass\s*[123]|\bG[1-7]\b|\bL[4789]\b|same_lemma|\{variant_note\}|\{tail_note\})/i;
  for (const entry of all) {
    assert.ok(!/[（(][^）)]*[\u3040-\u30ff〜][^）)]*[）)]/.test(entry.function_title), `${entry.id} 标题不得重复日语形`);
    assert.ok(!entry.composition_pattern.includes("["), `${entry.id} 构成模板不得含方括号`);
    assert.ok(!entry.composition_pattern.includes("+"), `${entry.id} 构成模板应使用全角＋`);
    assert.ok(!forbidden.test(entry.summary.generic), `${entry.id} generic 泄露内部术语`);
    assert.ok(!forbidden.test(entry.summary.contextual_template), `${entry.id} contextual 泄露内部术语`);
    for (const note of [...entry.usage_notes, ...entry.contrast_notes]) {
      assert.ok(!forbidden.test(note), `${entry.id} 说明泄露内部术语：${note}`);
    }
  }
});

test("构式投影区分情形 A 本体命中、呼应框架自动升级与情形 B 引数入口", { skip: !isFullTierKnowledgePack() }, () => {
  const projected = projectUnitConstructions("u0", [0, 40], 10, [
    {
      id: "const:g1.ni_tsuite:4:9",
      rule_id: "g1.ni_tsuite",
      entry_id: "construction.ni_tsuite",
      pass: "pass1_local_core",
      category: "compound_postposition",
      status: "observed",
      actual_surface: "についての",
      skeleton_ranges: [[4, 9]],
      full_span_range: [0, 9],
      morpheme_indices: [1, 2, 3, 4],
      constituents: [],
      slots: [
        { name: "antecedent", role: "argument", surface: "環境問題", char_range: [0, 4], morpheme_indices: [0] },
        { name: "skeleton", role: "skeleton", surface: "についての", char_range: [4, 9], morpheme_indices: [1, 2, 3, 4] },
      ],
      variant_ids: ["adnominal"],
      tail_inflection: null,
      matched_connection_id: "nom_no",
      resolved_sense_id: null,
      candidate_sense_ids: [],
      related_occurrence_ids: [],
      supersedes_occurrence_ids: [],
      superseded_by_occurrence_id: null,
      shadowed_l4_operator_ids: ["op_fake"],
      clause_folding_hint: null,
      refined_role: "主题对象",
      evidence: [],
    },
    {
      id: "const:g3.towa_kagiranai:20:26",
      rule_id: "g3.towa_kagiranai",
      entry_id: "construction.towa_kagiranai",
      pass: "pass1_local_core",
      category: "functional_predicate",
      status: "observed",
      actual_surface: "とは限らない",
      skeleton_ranges: [[20, 26]],
      full_span_range: [15, 26],
      morpheme_indices: [8, 9, 10],
      constituents: [],
      slots: [
        { name: "antecedent", role: "argument", surface: "成功する", char_range: [15, 20], morpheme_indices: [7] },
      ],
      variant_ids: [],
      tail_inflection: null,
      matched_connection_id: "clause",
      resolved_sense_id: null,
      candidate_sense_ids: [],
      related_occurrence_ids: [],
      supersedes_occurrence_ids: [],
      superseded_by_occurrence_id: "const:g4.kanarazushimo_towa_kagiranai:10:26",
      shadowed_l4_operator_ids: [],
      clause_folding_hint: null,
      refined_role: "未必限定",
      evidence: [],
    },
    {
      id: "const:g4.kanarazushimo_towa_kagiranai:10:26",
      rule_id: "g4.kanarazushimo_towa_kagiranai",
      entry_id: "construction.kanarazushimo_towa_kagiranai",
      pass: "pass3_correlative_frame",
      category: "correlative_frame",
      status: "observed",
      actual_surface: "必ずしも … とは限らない",
      skeleton_ranges: [[10, 14], [20, 26]],
      full_span_range: [10, 26],
      morpheme_indices: [5, 8, 9, 10],
      constituents: [],
      slots: [
        { name: "head", role: "skeleton", surface: "必ずしも", char_range: [10, 14], morpheme_indices: [5] },
        { name: "mid", role: "argument", surface: "成功する", char_range: [15, 20], morpheme_indices: [7] },
        { name: "tail", role: "skeleton", surface: "とは限らない", char_range: [20, 26], morpheme_indices: [8, 9, 10] },
      ],
      variant_ids: [],
      tail_inflection: null,
      matched_connection_id: "corr",
      resolved_sense_id: null,
      candidate_sense_ids: [],
      related_occurrence_ids: ["const:g3.towa_kagiranai:20:26"],
      supersedes_occurrence_ids: ["const:g3.towa_kagiranai:20:26"],
      superseded_by_occurrence_id: null,
      shadowed_l4_operator_ids: [],
      clause_folding_hint: null,
      refined_role: "部分否定呼应",
      evidence: [],
    },
  ]);

  const byKey = new Map(projected.all.map((o) => [o.globalKey, o]));

  // 情形 A：点击「についての」本体（全局坐标 [14, 19]）
  const hitA = resolveConstructionFocus(projected.active, byKey, [14, 17]);
  assert.ok(hitA.primary);
  assert.equal(hitA.primaryHitRole, "skeleton");
  assert.equal(hitA.primary.functionTitle, "主题与对象");
  assert.equal(hitA.primary.canonicalForm, "〜について");
  assert.equal(hitA.primary.categoryLabel, "复合格助词");
  assert.equal(hitA.primary.registerLabel, "");
  assert.equal(hitA.primary.morphologyLine, "についての · 连体形");
  assert.equal(hitA.primary.connections.find((c) => c.matched)?.id, "nom_no");
  assert.deepEqual(
    hitA.primary.compositionTokens.map((t) => t.text),
    ["環境問題", "＋", "についての"],
  );

  // 情形 B：点击「環境問題」引数（全局坐标 [10, 14]）
  const hitB = resolveConstructionFocus(projected.active, byKey, [10, 14]);
  assert.equal(hitB.primary, null);
  assert.equal(hitB.argumentEntries.length, 1);
  assert.equal(hitB.argumentEntries[0].canonicalForm, "〜について");

  // 自动升级覆盖：点击被覆盖的「とは限らない」（全局坐标 [30, 36]）应呈现完整呼应框架
  const hitUpgraded = resolveConstructionFocus(projected.active, byKey, [30, 36]);
  assert.ok(hitUpgraded.primary);
  assert.equal(hitUpgraded.primary.ruleId, "g4.kanarazushimo_towa_kagiranai");
  assert.equal(hitUpgraded.primary.skeletonRanges.length, 2);
});

test("多义分支：已判定单义静默输出正文，Candidate 仅附候选备选", { skip: !isFullTierKnowledgePack() }, () => {
  const baseOcc = {
    globalKey: "u0:c1",
    unitId: "u0",
    id: "c1",
    ruleId: "g3.you_to_suru",
    entryId: "construction.you_to_suru",
    pass: "pass1_local_core",
    category: "functional_predicate",
    status: "observed",
    actualSurface: "としていた",
    skeletonRanges: [[5, 10]],
    fullSpanRange: [0, 10],
    tailRange: [7, 10],
    slots: [
      { name: "antecedent", role: "argument", surface: "沈もう", char_range: [0, 3], globalRange: [0, 3], morpheme_indices: [0] },
    ],
    variantIds: [],
    tailInflection: {
      surface: "ていた",
      char_range: [7, 10],
      globalRange: [7, 10],
      morpheme_indices: [3, 4],
      steps: [],
      summary_label: "进行 · 过去",
    },
    matchedConnectionId: "vol",
    resolvedSenseId: "imminent",
    candidateSenseIds: ["attempt"],
    relatedGlobalKeys: [],
    supersedesGlobalKeys: [],
    supersededByGlobalKey: null,
    shadowedL4OperatorIds: [],
    clauseFoldingHint: null,
    refinedRole: "尝试即将",
  };

  const resolvedView = buildConstructionPresentationView(baseOcc, "skeleton");
  assert.ok(resolvedView);
  assert.equal(resolvedView.isAmbiguous, false);
  assert.equal(resolvedView.candidateSenses.length, 0);
  assert.match(resolvedView.summaryText, /沈もう/);
  assert.equal(resolvedView.morphologyLine, "としていた · 进行 · 过去");

  const candView = buildConstructionPresentationView({ ...baseOcc, status: "candidate" }, "skeleton");
  assert.ok(candView);
  assert.equal(candView.isAmbiguous, true);
  assert.equal(candView.candidateSenses.length, 1);
  assert.equal(candView.candidateSenses[0].id, "attempt");

  const splitFilteredView = buildConstructionPresentationView(
    {
      ...baseOcc,
      status: "candidate",
      candidateSenseIds: ["attempt", "literal_split"],
    },
    "skeleton",
  );
  assert.ok(splitFilteredView);
  assert.equal(splitFilteredView.candidateSenses.some((c) => c.id === "literal_split"), false);
  assert.equal(splitFilteredView.candidateSenses.length, 1);

  const splitFullView = buildConstructionFullPresentation(
    {
      ...baseOcc,
      status: "candidate",
      candidateSenseIds: ["literal_split"],
    },
    "skeleton",
  );
  assert.ok(splitFullView);
  assert.equal(splitFullView.isAmbiguous, false);
  assert.equal(splitFullView.candidateSenses.length, 0);

  const projectedWithSplit = projectUnitConstructions("u_split", [0, 10], 0, [
    {
      id: "const:g3.wake_dewa_nai:0:6",
      rule_id: "g3.wake_dewa_nai",
      entry_id: "construction.wake_dewa_nai",
      pass: "pass1_local_core",
      category: "functional_predicate",
      status: "observed",
      actual_surface: "わけではない",
      skeleton_ranges: [[0, 6]],
      full_span_range: [0, 6],
      morpheme_indices: [0, 1, 2],
      constituents: [],
      slots: [],
      variant_ids: [],
      tail_inflection: null,
      inflection: null,
      matched_connection_id: null,
      resolved_sense_id: "literal_split",
      candidate_sense_ids: [],
      related_occurrence_ids: [],
      supersedes_occurrence_ids: [],
      superseded_by_occurrence_id: "split:literal",
      shadowed_l4_operator_ids: [],
      clause_folding_hint: null,
      refined_role: null,
      evidence: [],
    },
  ]);
  assert.equal(projectedWithSplit.active.length, 0);
  assert.equal(projectedWithSplit.all.length, 0);
});

test("L4 阴影屏蔽：构式内部伪活用算子被过滤，非屏蔽尾活用保留", () => {
  const doc = {
    text: "彼にとっては",
    morphemes: [],
    source: { tokens: [] },
    formation: { nodes: [] },
    phrase: { token_identities: [] },
    morphology: {
      schema: "v1",
      diagnostics: [],
      chains: [
        {
          chain_id: "ch0",
          anchor_morpheme: 1,
          anchor_range: [2, 6],
          morpheme_range: [1, 4],
          char_range: [2, 6],
          role: "lexical",
          base_lexeme: "取る",
          surface_form: "とっては",
          dictionary_form: "取る",
          lemma_form: "取る",
          lookup_form: "取る",
          display_form: "取る",
          parent_chain_id: null,
          source_ranges: [[2, 6]],
          operators: [
            {
              operator_id: "op_shadowed_tewa",
              kind: "tewa_connection",
              source_morpheme_range: [2, 4],
              char_range: [4, 6],
              input_state: "",
              output_state: "",
              concept_id: "c",
              confidence: 1,
              evidence: [],
              candidates: [],
              label: "条件",
              description: "ては",
              state_before: { category: "動詞", form: "te", conjugation_type: "", conjugation_form: "" },
              state_after: { category: "動詞", form: "other", conjugation_type: "", conjugation_form: "" },
              normalized_form: null,
            },
            {
              operator_id: "op_tail_past",
              kind: "past",
              source_morpheme_range: [3, 4],
              char_range: [5, 6],
              input_state: "",
              output_state: "",
              concept_id: "c2",
              confidence: 1,
              evidence: [],
              candidates: [],
              label: "过去",
              description: "た",
              state_before: { category: "動詞", form: "continuative", conjugation_type: "", conjugation_form: "" },
              state_after: { category: "動詞", form: "terminal", conjugation_type: "", conjugation_form: "" },
              normalized_form: null,
            },
          ],
          connection_forms: [],
          evidence: [],
          morpheme_indices: [1, 2, 3],
          core_morpheme_indices: [1],
          final_state: { category: "動詞", form: "other", conjugation_type: "", conjugation_form: "" },
          query_forms: [],
          source_evidence: [],
          status: "observed",
          terminal: false,
        },
      ],
      occurrences: [
        {
          id: "occ_fake",
          chain_id: "ch0",
          operator_ids: ["op_shadowed_tewa"],
          kind: "tewa_connection",
          char_range: [4, 6],
          context_range: [2, 6],
          morpheme_indices: [2, 3],
          candidates: [],
          status: "observed",
          source_evidence: [],
          hit_ranges: [[4, 6]],
        },
        {
          id: "occ_tail",
          chain_id: "ch0",
          operator_ids: ["op_tail_past"],
          kind: "past",
          char_range: [5, 6],
          context_range: [2, 6],
          morpheme_indices: [3],
          candidates: [],
          status: "observed",
          source_evidence: [],
          hit_ranges: [[5, 6]],
        },
      ],
    },
    construction: {
      schema: "readux.construction-artifact.v2",
      occurrences: [],
      morpheme_index: {},
      category_index: {},
      shadowed_l4_operator_ids: ["op_shadowed_tewa"],
    },
  };

  const targets = [
    { id: "t0", char_range: [2, 6], lexical_core_ids: ["ch0"], source_formation_ids: [] },
  ];
  const hits = readerMorphologyHits(targets, doc);
  assert.ok(!hits.some((h) => h.detail.id === "occ_fake"), "被 L9 屏蔽的伪活用算子不得出现在 hits 中");
  assert.ok(hits.some((h) => h.detail.id === "occ_tail"), "非屏蔽的尾部外延活用应保留");
});

test("L7 协同修订：移除构式骨架内部 UD 箭头、保留并精化外部边、折叠双层从句且不新增构式托盘", () => {
  // 句子模拟：「投げ出す [0..4]」「わけには [4..8]」「いかない [8..12]」
  // UD 内部产出 わけには -> いかない（应屏蔽），内容边 投げ出す -> わけには（应保留）
  const makeBunsetsu = (key, start, end, surface, targetKey, depLabel, isPred = false) => ({
    globalKey: key,
    unitId: "u0",
    unitIndex: 0,
    id: key,
    char_range: [start, end],
    globalRange: [start, end],
    morpheme_indices: [0],
    ginza_token_ids: [],
    head_morpheme_range: [start, end],
    globalHeadRange: [start, end],
    head_morpheme_indices: [0],
    head_chain_id: null,
    head_identity: {
      ud_pos: isPred ? "VERB" : "NOUN",
      subkind: null,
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
    dep_target_bunsetsu_id: targetKey,
    targetGlobalKey: targetKey,
    dep_label: depLabel,
    adjustments: [],
    status: "observed",
    surface,
    headSurface: surface,
    headBaseSurface: surface,
    attachmentSurface: "",
    globalAttachmentRange: null,
    constituentRanges: [[start, end]],
    constituentMarkerRanges: [],
    constituentSurface: surface,
  });

  const bContent = makeBunsetsu("u0:b0", 0, 4, "投げ出す", "u0:b1", "acl", true);
  const bSkel1 = makeBunsetsu("u0:b1", 4, 8, "わけには", "u0:b2", "obl", false);
  const bSkel2 = makeBunsetsu("u0:b2", 8, 12, "いかない", null, "ROOT", true);

  const sentence = {
    globalKey: "u0:s0",
    unitId: "u0",
    unitIndex: 0,
    id: "s0",
    char_range: [0, 12],
    globalRange: [0, 12],
    text_ranges: [[0, 12]],
    globalTextRanges: [[0, 12]],
    bunsetsu_ids: ["b0", "b1", "b2"],
    bunsetsuGlobalKeys: ["u0:b0", "u0:b1", "u0:b2"],
    root_bunsetsu_id: "b2",
    rootGlobalKey: "u0:b2",
    reconstructed: false,
    diagnostics: [],
    surface: "投げ出すわけにはいかない",
  };

  const construction = {
    globalKey: "u0:const:wake",
    unitId: "u0",
    id: "const:wake",
    ruleId: "g3.wake_niwa_ikanai",
    entryId: "construction.wake_niwa_ikanai",
    pass: "pass1_local_core",
    category: "functional_predicate",
    status: "observed",
    actualSurface: "わけにはいかない",
    skeletonRanges: [[4, 12]],
    fullSpanRange: [0, 12],
    tailRange: null,
    slots: [
      { name: "antecedent", role: "argument", surface: "投げ出す", char_range: [0, 4], globalRange: [0, 4], morpheme_indices: [0] },
    ],
    variantIds: [],
    tailInflection: null,
    matchedConnectionId: "verb_plain",
    resolvedSenseId: null,
    candidateSenseIds: [],
    relatedGlobalKeys: [],
    supersedesGlobalKeys: [],
    supersededByGlobalKey: null,
    shadowedL4OperatorIds: [],
    clauseFoldingHint: {
      outerClauseGlobalKey: "u0:cl_main",
      innerClauseGlobalKey: "u0:cl_inner",
      globalFoldedRange: [0, 12],
      label: "情理不可",
    },
    refinedRole: "情理不可",
  };

  const edgeRes = buildUnifiedSyntaxEdges({
    bunsetsu: [bContent, bSkel1, bSkel2],
    caseRelations: [],
    modifications: [],
    constructions: [construction],
  });

  assert.ok(
    !edgeRes.edges.some((e) => e.srcKey === "u0:b1" && e.tgtKey === "u0:b2"),
    "构式骨架内部 UD 箭头（わけには -> いかない）必须被直接移除",
  );
  assert.ok(
    edgeRes.edges.some((e) => e.srcKey === "u0:b0" && e.tgtKey === "u0:b1"),
    "内容与构式骨架之间的连接箭头（投げ出す -> わけには）应当保留",
  );

  // 测试从句折叠且不新增额外构式托盘
  const clauses = [
    {
      globalKey: "u0:cl_main",
      unitId: "u0",
      unitIndex: 0,
      id: "cl_main",
      kind: "main",
      logical_sentence_id: "s0",
      logicalSentenceGlobalKey: "u0:s0",
      quote_scope_id: null,
      quoteScopeGlobalKey: null,
      parent_clause_id: null,
      parentGlobalKey: null,
      head_bunsetsu_id: "b2",
      headGlobalKey: "u0:b2",
      member_bunsetsu_ids: ["b1", "b2"],
      memberGlobalKeys: ["u0:b1", "u0:b2"],
      text_ranges: [[4, 12]],
      globalTextRanges: [[4, 12]],
      globalRange: [4, 12],
      connective_surface: null,
      status: "observed",
      surface: "わけにはいかない",
    },
    {
      globalKey: "u0:cl_inner",
      unitId: "u0",
      unitIndex: 0,
      id: "cl_inner",
      kind: "adnominal",
      logical_sentence_id: "s0",
      logicalSentenceGlobalKey: "u0:s0",
      quote_scope_id: null,
      quoteScopeGlobalKey: null,
      parent_clause_id: "cl_main",
      parentGlobalKey: "u0:cl_main",
      head_bunsetsu_id: "b0",
      headGlobalKey: "u0:b0",
      member_bunsetsu_ids: ["b0"],
      memberGlobalKeys: ["u0:b0"],
      text_ranges: [[0, 4]],
      globalTextRanges: [[0, 4]],
      globalRange: [0, 4],
      connective_surface: null,
      status: "observed",
      surface: "投げ出す",
    },
  ];

  const trays = buildSentenceScopeTrays({
    sentence,
    bunsetsu: [bContent, bSkel1, bSkel2],
    clauses,
    phrases: [],
    modifications: [],
    caseRelations: [],
    constructions: [construction],
  });

  assert.equal(trays.length, 1, "机械双层从句应折叠为单一主句托盘，且不额外叠加构式托盘");
  assert.equal(trays[0].key, "scope-cl:u0:cl_main");
  assert.deepEqual(trays[0].charRanges, [[0, 12]]);
});

test("统一复句关系投影与 L4 接续边精化（既定发现）", { skip: !isFullTierKnowledgePack() }, () => {
  assert.equal(getClauseRelationLabel("discovery"), "既定发现");
  assert.ok(getConstructionEntry("construction.wake_da"), "应包含 construction.wake_da 词条");
  assert.ok(getConstructionEntry("construction.tte_adnominal"), "应包含 construction.tte_adnominal 词条");

  const rels = projectUnitClauseRelations("u0", [0, 30], 5, [
    {
      id: "crel:l4:sc0:3:4",
      source: "l4_connective",
      kind: "discovery",
      role_label: "既定发现",
      status: "observed",
      candidate_kinds: ["conditional"],
      sub_clause_id: "sc0",
      host_clause_id: "sc1",
      marker_surface: "と",
      marker_range: [3, 4],
      sub_range: [0, 4],
      host_range: [4, 9],
      occurrence_id: null,
    },
  ]);
  assert.equal(rels.length, 1);
  assert.deepEqual(rels[0].markerRange, [8, 9]);

  const bSub = {
    globalKey: "u0:b0",
    unitId: "u0",
    unitIndex: 0,
    id: "b0",
    char_range: [0, 4],
    globalRange: [5, 9],
    head_morpheme_range: [0, 3],
    globalHeadRange: [5, 8],
    morpheme_indices: [0, 1],
    head_morpheme_indices: [0],
    ginza_token_ids: [],
    head_chain_id: null,
    head_identity: { ud_pos: "VERB", subkind: "main", fixed_group: null, entity_label: null, evidence: [], candidate_identities: [], status: "observed" },
    attachments: { particles: ["と"], auxiliaries: [], suffixes: [], punctuation: [] },
    is_predicate: true,
    dep_target_bunsetsu_id: "b1",
    depTargetGlobalKey: "u0:b1",
    dep_label: "advcl",
    adjustments: [],
    status: "observed",
    surface: "開けると",
    headSurface: "開ける",
    constituentSurface: "開けると",
  };
  const bHost = {
    ...bSub,
    globalKey: "u0:b1",
    id: "b1",
    char_range: [4, 9],
    globalRange: [9, 14],
    head_morpheme_range: [4, 9],
    globalHeadRange: [9, 14],
    attachments: { particles: [], auxiliaries: ["た"], suffixes: [], punctuation: [] },
    dep_target_bunsetsu_id: null,
    depTargetGlobalKey: null,
    dep_label: "root",
    surface: "雨が降った",
    headSurface: "雨が降った",
    constituentSurface: "雨が降った",
  };
  const mod = {
    globalKey: "u0:m0",
    unitId: "u0",
    unitIndex: 0,
    id: "m0",
    modifier_id: "b0",
    modifierGlobalKey: "u0:b0",
    head_id: "b1",
    headGlobalKey: "u0:b1",
    modifier_range: [0, 4],
    globalModifierRange: [5, 9],
    modifier_constituent_ranges: [[0, 4]],
    globalModifierConstituentRanges: [[5, 9]],
    head_range: [4, 9],
    globalHeadRange: [9, 14],
    method: "clausal_adverbial",
    marker_surface: "と",
    evidence: [],
    status: "observed",
  };

  const { edges } = buildUnifiedSyntaxEdges({
    bunsetsu: [bSub, bHost],
    caseRelations: [],
    modifications: [mod],
    clauseRelations: rels,
  });
  assert.equal(edges.length, 1);
  assert.equal(edges[0].roleShort, "既定发现");
  assert.equal(edges[0].label, "既定发现");
});

test("统一焦点仲裁遵循代表>活用>组成，并支持助词叠加栈、简化装饰与连续活用同行布局", { skip: !isFullTierKnowledgePack() }, () => {
  const relProj = projectUnitRelationExplanations("u0", [0, 20], 0, [
    {
      id: "rel:case:0",
      target_kind: "case_relation",
      l7_ref_id: "case:0",
      entry_id: "relation.stack.to_dake_ha",
      short_label: "对比",
      refined_role_title: "排他共同主题",
      preserves_l7_label: false,
      status: "observed",
      resolved_sense_id: null,
      candidate_sense_ids: [],
      representative_surface: "とだけは",
      representative_range: [1, 5],
      representative_morpheme_indices: [1, 2, 3],
      source_surface: "彼",
      source_range: [0, 1],
      source_morpheme_indices: [0],
      target_surface: "話さない",
      target_range: [5, 9],
      target_morpheme_indices: [4],
      particle_stack: [
        { surface: "と", lemma: "と", role: "case", role_label: "格关系", entry_id: "relation.case.to", char_range: [1, 2], morpheme_indices: [1] },
        { surface: "だけ", lemma: "だけ", role: "limitative", role_label: "范围限定", entry_id: null, char_range: [2, 4], morpheme_indices: [2] },
        { surface: "は", lemma: "は", role: "topic_contrast", role_label: "主题与对比", entry_id: "relation.case.ha", char_range: [4, 5], morpheme_indices: [3] },
      ],
      related_l4_operator_ids: [],
      related_occurrence_id: null,
      clause_relation_kind: null,
      evidence: [],
    },
    {
      id: "rel:case:1",
      target_kind: "case_relation",
      l7_ref_id: "case:1",
      entry_id: "relation.case.ga",
      short_label: "主语",
      refined_role_title: "动作主体",
      preserves_l7_label: true,
      status: "observed",
      resolved_sense_id: "subject_agent",
      candidate_sense_ids: [],
      representative_surface: "が",
      representative_range: [10, 11],
      representative_morpheme_indices: [6],
      source_surface: "雨",
      source_range: [9, 10],
      source_morpheme_indices: [5],
      target_surface: "降る",
      target_range: [11, 13],
      target_morpheme_indices: [7],
      particle_stack: [
        { surface: "が", lemma: "が", role: "case", role_label: "格关系", entry_id: "relation.case.ga", char_range: [10, 11], morpheme_indices: [6] },
      ],
      related_l4_operator_ids: [],
      related_occurrence_id: null,
      clause_relation_kind: null,
      evidence: [],
    },
  ]);

  const mgProj = projectUnitMorphologyGroups("u0", [0, 20], 0, [
    {
      id: "mgrp:c0:0:2",
      rule_id: "e1.te_ita",
      chain_id: "c0",
      encloses_operator_ids: ["c0:op1", "c0:op2"],
      char_range: [13, 16],
      morpheme_indices: [8, 9],
      surface: "ていた",
      entry_id: "mgroup.te_ita",
      group_kind: "aspect_tense",
      row_label: "过去持续",
      status: "observed",
      resolved_sense_id: "past_progressive",
      candidate_sense_ids: [],
      evidence: [],
    },
  ]);

  const relByKey = new Map(relProj.all.map((r) => [r.globalKey, r]));
  const mgByKey = new Map(mgProj.all.map((g) => [g.globalKey, g]));

  // 1. 点击助词叠加栈代表词「とだけは」-> 直接进入完整解释态并携带 3 层叠加栈
  const repRes = resolveUnifiedGrammarFocus({
    relationExplanations: relProj.active,
    relationByKey: relByKey,
    morphologyGroups: mgProj.active,
    morphologyGroupByKey: mgByKey,
    focusRange: [1, 5],
  });
  assert.equal(repRes.mode, "full");
  assert.equal(repRes.full?.kind, "relation");
  assert.equal(repRes.full?.particleStack.length, 3);

  // 2. 点击论元实词「彼」-> 进入简要提示态
  const compRes = resolveUnifiedGrammarFocus({
    relationExplanations: relProj.active,
    relationByKey: relByKey,
    morphologyGroups: mgProj.active,
    morphologyGroupByKey: mgByKey,
    focusRange: [0, 1],
  });
  assert.equal(compRes.mode, "brief");
  assert.ok(compRes.briefHints.length >= 1);
  assert.equal(compRes.briefHints[0].globalKey, "u0:rel:case:0");

  // 3. 点击连续活用「ていた」-> 进入完整解释态（第二梯队）
  const mgRes = resolveUnifiedGrammarFocus({
    relationExplanations: relProj.active,
    relationByKey: relByKey,
    morphologyGroups: mgProj.active,
    morphologyGroupByKey: mgByKey,
    focusRange: [13, 16],
  });
  assert.equal(mgRes.mode, "full");
  assert.equal(mgRes.full?.kind, "morphology_group");
  assert.equal(mgRes.full?.entryId, "mgroup.te_ita");

  // 4. 简化正文装饰仅标记助词叠加栈与多步连续活用，跳过普通单格助词「が」
  const decs = collectSimplifiedGrammarDecorations({
    constructions: [],
    relationExplanations: relProj.active,
    morphologyGroups: mgProj.active,
  });
  assert.equal(decs.length, 2);
  assert.ok(decs.some((d) => d.category === "stack" && d.grammarKey === "u0:rel:case:0"));
  assert.ok(decs.some((d) => d.category === "morphology_group" && d.grammarKey === "u0:mgrp:c0:0:2"));

  // 5. 连续活用整行分组在 layoutSentenceChain 中保持同行并生成 rowGroups 外框
  const mockChain = {
    chain_id: "c0",
    anchor_morpheme: 0,
    anchor_range: [0, 2],
    morpheme_range: [0, 4],
    char_range: [0, 6],
    role: "lexical",
    base_lexeme: "降る",
    surface_form: "降っていた",
    dictionary_form: "降る",
    lemma_form: "降る",
    lookup_form: "降る",
    display_form: "降る",
    parent_chain_id: null,
    source_ranges: [[0, 6]],
    operators: [
      {
        operator_id: "c0:op0",
        kind: "te_connection",
        source_morpheme_range: [1, 2],
        char_range: [2, 3],
        input_state: "",
        output_state: "",
        concept_id: "te_connection",
        confidence: 1,
        evidence: [],
        candidates: [],
        label: "て形",
        description: "",
        state_before: { category: "動詞", form: "continuative", conjugation_type: "", conjugation_form: "" },
        state_after: { category: "動詞", form: "te", conjugation_type: "", conjugation_form: "" },
        normalized_form: "て",
        connection: null,
      },
      {
        operator_id: "c0:op1",
        kind: "te_iru",
        source_morpheme_range: [2, 3],
        char_range: [3, 4],
        input_state: "",
        output_state: "",
        concept_id: "te_iru",
        confidence: 1,
        evidence: [],
        candidates: [],
        label: "ている",
        description: "",
        state_before: { category: "動詞", form: "te", conjugation_type: "", conjugation_form: "" },
        state_after: { category: "動詞", form: "continuative", conjugation_type: "", conjugation_form: "" },
        normalized_form: "いる",
        connection: null,
      },
      {
        operator_id: "c0:op2",
        kind: "past",
        source_morpheme_range: [3, 4],
        char_range: [4, 5],
        input_state: "",
        output_state: "",
        concept_id: "past",
        confidence: 1,
        evidence: [],
        candidates: [],
        label: "た",
        description: "",
        state_before: { category: "動詞", form: "continuative", conjugation_type: "", conjugation_form: "" },
        state_after: { category: "動詞", form: "terminal", conjugation_type: "", conjugation_form: "" },
        normalized_form: "た",
        connection: null,
      },
    ],
    connection_forms: [],
    evidence: [],
    morpheme_indices: [0, 1, 2, 3],
    core_morpheme_indices: [0],
    final_state: { category: "動詞", form: "terminal", conjugation_type: "", conjugation_form: "" },
    query_forms: [],
    source_evidence: [],
    status: "observed",
    terminal: true,
  };
  const mockDoc = {
    morphemes: [
      { id: "m0", source_index: 0, surface: "降っ", char_range: [0, 2], pos: ["動詞", "一般", null, null], lemma: "降る", reading: null, query_forms: [] },
      { id: "m1", source_index: 1, surface: "て", char_range: [2, 3], pos: ["助詞", "接続助詞", null, null], lemma: "て", reading: null, query_forms: [] },
      { id: "m2", source_index: 2, surface: "い", char_range: [3, 4], pos: ["動詞", "非自立可能", null, null], lemma: "居る", reading: null, query_forms: [] },
      { id: "m3", source_index: 3, surface: "た", char_range: [4, 5], pos: ["助動詞", null, null, null], lemma: "た", reading: null, query_forms: [] },
    ],
    source: { tokens: [] },
    morphology: { schema: "readux.morphology-artifact.v3", chains: [mockChain], occurrences: [], diagnostics: [] },
    construction: {
      schema: "readux.construction-artifact.v3",
      occurrences: [],
      relation_explanations: [],
      morphology_groups: [
        {
          id: "mgrp:c0:0:3",
          rule_id: "e1.te_ita",
          chain_id: "c0",
          encloses_operator_ids: ["c0:op0", "c0:op1", "c0:op2"],
          char_range: [2, 5],
          morpheme_indices: [1, 2, 3],
          surface: "ていた",
          entry_id: "mgroup.te_ita",
          group_kind: "aspect_tense",
          row_label: "过去持续",
          status: "observed",
          resolved_sense_id: "past_progressive",
          candidate_sense_ids: [],
          evidence: [],
        },
      ],
      morpheme_index: {},
      category_index: {},
      shadowed_l4_operator_ids: [],
    },
  };
  const parts = morphologySentenceParts(mockChain.operators[1], mockChain, mockDoc);
  const groupedParts = parts.filter((p) => p.groupId === "mgrp:c0:0:3");
  assert.equal(groupedParts.length, 3);
  assert.equal(groupedParts[0].breakBefore, true);
  assert.equal(groupedParts[1].breakBefore, false);
  assert.equal(groupedParts[2].breakBefore, false);
  const layout = layoutSentenceChain(parts);
  assert.equal(layout.rowGroups?.length, 1);
  assert.equal(layout.rowGroups?.[0].label, "过去持续");
});

test("含显式「と」的副修关系点击标记词直达完整解释，点击词干呈简要提示", { skip: !isFullTierKnowledgePack() }, () => {
  const relProj = projectUnitRelationExplanations("u0", [0, 10], 0, [
    {
      id: "rel:mod:0",
      target_kind: "modification",
      l7_ref_id: "mod:0",
      entry_id: "relation.mod.adverbial_to",
      short_label: "副修",
      refined_role_title: "状态修饰",
      preserves_l7_label: true,
      status: "observed",
      resolved_sense_id: null,
      candidate_sense_ids: [],
      representative_surface: "と",
      representative_range: [4, 5],
      representative_morpheme_indices: [1],
      source_surface: "のたのた",
      source_range: [0, 4],
      source_morpheme_indices: [0],
      target_surface: "到達",
      target_range: [5, 7],
      target_morpheme_indices: [2],
      particle_stack: [],
      related_l4_operator_ids: [],
      related_occurrence_id: null,
      clause_relation_kind: null,
      evidence: ["rule:r2.mod.adverbial_to"],
    },
  ]);
  const relByKey = new Map(relProj.all.map((r) => [r.globalKey, r]));

  const hitTo = resolveUnifiedGrammarFocus({
    relationExplanations: relProj.active,
    relationByKey: relByKey,
    focusRange: [4, 5],
  });
  assert.equal(hitTo.mode, "full");
  assert.equal(hitTo.full?.entryId, "relation.mod.adverbial_to");
  assert.deepEqual(hitTo.full?.compositionTokens.map((t) => t.text), ["のたのた", "＋", "と", "→", "到達"]);

  const hitAdv = resolveUnifiedGrammarFocus({
    relationExplanations: relProj.active,
    relationByKey: relByKey,
    focusRange: [0, 4],
  });
  assert.equal(hitAdv.mode, "brief");
  assert.equal(hitAdv.briefHints[0]?.globalKey, "u0:rel:mod:0");
});

test("连体修饰句代表锚点位于完整从句内部时芯片不重复，且中日混排正确分段", () => {
  const relProj = projectUnitRelationExplanations("u0", [0, 20], 0, [
    {
      id: "rel:mod:0",
      target_kind: "modification",
      l7_ref_id: "mod:0",
      entry_id: "relation.mod.adnominal_clause",
      short_label: "连体句",
      refined_role_title: "内关系定语从句",
      preserves_l7_label: true,
      status: "observed",
      resolved_sense_id: "inner_clause",
      candidate_sense_ids: [],
      representative_surface: "取り込んだ",
      representative_range: [3, 8],
      representative_morpheme_indices: [2, 3],
      source_surface: "酸素を取り込んだ",
      source_range: [0, 8],
      source_morpheme_indices: [0, 1, 2, 3],
      target_surface: "細胞",
      target_range: [12, 14],
      target_morpheme_indices: [6],
      particle_stack: [],
      related_l4_operator_ids: [],
      related_occurrence_id: null,
      clause_relation_kind: null,
      evidence: ["rule:r2.mod.adnominal_clause"],
    },
  ]);

  const view = buildRelationPresentationView(relProj.active[0]);
  assert.ok(view);
  assert.deepEqual(
    view.compositionTokens.map((t) => t.text),
    ["酸素を取り込んだ", "→", "細胞"],
  );

  const relByKey = new Map(relProj.all.map((r) => [r.globalKey, r]));
  const hitPred = resolveUnifiedGrammarFocus({
    relationExplanations: relProj.active,
    relationByKey: relByKey,
    focusRange: [3, 8],
  });
  assert.equal(hitPred.mode, "full");
  assert.equal(hitPred.full?.entryId, "relation.mod.adnominal_clause");

  assert.deepEqual(
    splitMixedCjkSegments("「細胞」作为从句「取り込んだ」的内部论元，受该小句限定。", ["酸素を取り込んだ", "細胞"]),
    [
      { text: "「", lang: "zh-CN" },
      { text: "細胞", lang: "ja" },
      { text: "」作为从句「", lang: "zh-CN" },
      { text: "取り込んだ", lang: "ja" },
      { text: "」的内部论元，受该小句限定。", lang: "zh-CN" },
    ],
  );
  assert.deepEqual(
    splitMixedCjkSegments("作「主语(が)」"),
    [
      { text: "作「主语(", lang: "zh-CN" },
      { text: "が", lang: "ja" },
      { text: ")」", lang: "zh-CN" },
    ],
  );
  assert.deepEqual(
    splitMixedCjkSegments("→ 細胞", ["細胞"]),
    [
      { text: "→ ", lang: "zh-CN" },
      { text: "細胞", lang: "ja" },
    ],
  );
  assert.deepEqual(
    splitMixedCjkSegments("过去持续（ていた）"),
    [
      { text: "过去持续（", lang: "zh-CN" },
      { text: "ていた", lang: "ja" },
      { text: "）", lang: "zh-CN" },
    ],
  );
  assert.deepEqual(
    splitMixedCjkSegments("动作主体"),
    [{ text: "动作主体", lang: "zh-CN" }],
  );
  assert.deepEqual(
    splitMixedCjkSegments("助词叠加组合"),
    [{ text: "助词叠加组合", lang: "zh-CN" }],
  );
  assert.deepEqual(
    splitMixedCjkSegments("〜次第"),
    [{ text: "〜次第", lang: "ja" }],
  );
  assert.deepEqual(
    splitMixedCjkSegments("〜と＋提示／限定"),
    [
      { text: "〜と", lang: "ja" },
      { text: "＋提示／限定", lang: "zh-CN" },
    ],
  );
});

test("构式活用档案调度：原形无变形标签、活用形动态高亮接续并附带情景用法", { skip: !isFullTierKnowledgePack() }, () => {
  // 1. E1 みたいだ：终结形（原型）不显示箭头变形；连用中顿（みたいで）显示变形、调度用法并高亮对应接续
  const mgProj = projectUnitMorphologyGroups("u0", [0, 30], 0, [
    {
      id: "mgrp:0:0:2",
      rule_id: "e1.mitai_modality_form",
      chain_id: "c0",
      encloses_operator_ids: ["op1", "op2"],
      char_range: [0, 4],
      morpheme_indices: [1, 2],
      surface: "みたいだ",
      entry_id: "mgroup.mitai_modality_form",
      group_kind: "evaluative_auxiliary",
      row_label: "口语比况",
      status: "observed",
      resolved_sense_id: null,
      candidate_sense_ids: [],
      inflection: {
        pos: "na_adj",
        pos_label: "ナ形容词",
        base_form: "〜みたいだ",
        inflected_surface: "みたいだ",
        form_key: "terminal",
        form_label: "终结形",
        is_inflected: false,
        steps: [],
      },
      evidence: [],
    },
    {
      id: "mgrp:1:0:2",
      rule_id: "e1.mitai_modality_form",
      chain_id: "c1",
      encloses_operator_ids: ["op3", "op4"],
      char_range: [10, 14],
      morpheme_indices: [5, 6],
      surface: "みたいで",
      entry_id: "mgroup.mitai_modality_form",
      group_kind: "evaluative_auxiliary",
      row_label: "口语比况",
      status: "observed",
      resolved_sense_id: null,
      candidate_sense_ids: [],
      inflection: {
        pos: "na_adj",
        pos_label: "ナ形容词",
        base_form: "〜みたいだ",
        inflected_surface: "みたいで",
        form_key: "te_continuative",
        form_label: "连用中顿",
        is_inflected: true,
        steps: [],
      },
      evidence: [],
    },
  ]);

  const mgByKey = new Map(mgProj.all.map((g) => [g.globalKey, g]));
  const baseRes = resolveUnifiedGrammarFocus({
    morphologyGroups: mgProj.active,
    morphologyGroupByKey: mgByKey,
    focusRange: [0, 4],
  });
  assert.equal(baseRes.mode, "full");
  assert.equal(baseRes.full?.canonicalForm, "〜みたいだ");
  assert.equal(baseRes.full?.morphologyLine, "ナ形容词 · 终结形");
  assert.equal(baseRes.full?.inflectionDetail?.isInflected, false);
  assert.equal(baseRes.full?.connections.find((c) => c.matched)?.id, "pred");

  const teRes = resolveUnifiedGrammarFocus({
    morphologyGroups: mgProj.active,
    morphologyGroupByKey: mgByKey,
    focusRange: [10, 14],
  });
  assert.equal(teRes.mode, "full");
  assert.equal(teRes.full?.morphologyLine, "ナ形容词 · 连用中顿 · みたいだ → みたいで");
  assert.equal(teRes.full?.inflectionDetail?.formTitle, "连用中顿");
  assert.ok(teRes.full?.inflectionDetail?.syntaxRole.includes("みたいで"));
  assert.ok(teRes.full?.contextualUsage.includes("みたいで"));
  assert.equal(teRes.full?.connections.find((c) => c.matched)?.id, "te");

  // 2. G7 気になる -> 気になっている（动词持续体）
  const constProj = projectUnitConstructions("u1", [0, 20], 0, [
    {
      id: "const:g7.ki_ni_naru:2:9",
      rule_id: "g7.ki_ni_naru",
      entry_id: "construction.ki_ni_naru",
      pass: "pass2_cross_bunsetsu",
      category: "idiomatic_collocation",
      status: "observed",
      actual_surface: "気になっている",
      skeleton_ranges: [[2, 9]],
      full_span_range: [2, 9],
      morpheme_indices: [1, 2, 3, 4, 5],
      constituents: [],
      slots: [
        { name: "arg", role: "skeleton", surface: "気に", char_range: [2, 4], morpheme_indices: [1, 2] },
        { name: "pred", role: "skeleton", surface: "なっている", char_range: [4, 9], morpheme_indices: [3, 4, 5] },
      ],
      variant_ids: [],
      tail_inflection: null,
      inflection: {
        pos: "verb",
        pos_label: "动词",
        base_form: "気になる",
        inflected_surface: "気になっている",
        form_key: "progressive",
        form_label: "持续体",
        is_inflected: true,
        steps: [],
      },
      matched_connection_id: "colloc",
      resolved_sense_id: null,
      candidate_sense_ids: [],
      related_occurrence_ids: [],
      supersedes_occurrence_ids: [],
      superseded_by_occurrence_id: null,
      shadowed_l4_operator_ids: [],
      clause_folding_hint: null,
      refined_role: "惯用搭配",
      evidence: [],
    },
  ]);
  const view = buildConstructionPresentationView(constProj.active[0], "skeleton");
  assert.ok(view);
  assert.equal(view.morphologyLine, "动词 · 持续体 · 気になる → 気になっている");
  assert.ok(view.contextualUsage.includes("気になっている"));
  assert.ok(view.inflectionDetail?.syntaxRole.includes("ている"));
});

function mkSyntaxBunsetsu(id, s, e, hs, he, surf, udPos, depLabel, tgtId, isPred = false, attRange = null) {
  return {
    globalKey: `u0:${id}`,
    unitId: "u0",
    unitIndex: 0,
    id,
    char_range: [s, e],
    globalRange: [s, e],
    head_morpheme_range: [hs, he],
    globalHeadRange: [hs, he],
    globalAttachmentRange: attRange,
    morpheme_indices: [],
    head_morpheme_indices: [],
    ginza_token_ids: [],
    head_chain_id: null,
    head_identity: { ud_pos: udPos, subkind: null, fixed_group: null, entity_label: null, evidence: [], candidate_identities: [], status: "observed" },
    attachments: {
      case_morpheme_indices: [],
      connective_morpheme_indices: [],
      auxiliary_morpheme_indices: [],
      discourse_conjunction_indices: [],
      final_particle_indices: [],
      punctuation_indices: [],
    },
    is_predicate: isPred,
    dep_target_bunsetsu_id: tgtId,
    targetGlobalKey: tgtId ? `u0:${tgtId}` : null,
    dep_label: depLabel,
    adjustments: [],
    status: "observed",
    surface: surf,
    headSurface: surf,
    headBaseSurface: surf,
    attachmentSurface: "",
    constituentRanges: [[s, e]],
    constituentMarkerRanges: [],
    constituentSurface: surf,
  };
}

test("L9 呼应框架替代 L7 副修边并生成自身关系边，且过滤重复/被替代提示", { skip: !isFullTierKnowledgePack() }, () => {
  const mkB = mkSyntaxBunsetsu;

  // 1. 「きっと真唯が綺麗すぎるからなのだろう……」：L7 副修应被替换为 G4 推量呼应边；G2 强烈逆接不被旧 格叠加 覆写
  const b0 = mkB("nb0", 0, 8, 0, 2, "同性だというのに", "NOUN", "obl", "nb8", false, [3, 8]);
  b0.headSurface = "同性";
  b0.attachmentSurface = "だというのに";
  const b6 = mkB("nb6", 8, 11, 8, 11, "きっと", "ADV", "advmod", "nb8", false);
  const b8 = mkB("nb8", 11, 23, 11, 13, "綺麗すぎるからなのだろう", "ADJ", "ROOT", null, true);
  b8.headSurface = "綺麗";

  const constructions = projectUnitConstructions("u0", [0, 25], 0, [
    {
      id: "const:g2.toiu_noni:3:8",
      rule_id: "g2.toiu_noni",
      entry_id: "construction.toiu_noni",
      pass: "pass1_local_core",
      category: "clausal_connective",
      status: "observed",
      actual_surface: "というのに",
      skeleton_ranges: [[3, 8]],
      full_span_range: [0, 8],
      morpheme_indices: [2, 3, 4],
      constituents: [],
      slots: [{ name: "antecedent", role: "argument", surface: "同性だ", char_range: [0, 3], morpheme_indices: [0, 1] }],
      variant_ids: [],
      tail_inflection: null,
      inflection: null,
      matched_connection_id: null,
      resolved_sense_id: null,
      candidate_sense_ids: [],
      related_occurrence_ids: [],
      supersedes_occurrence_ids: [],
      superseded_by_occurrence_id: null,
      shadowed_l4_operator_ids: [],
      clause_folding_hint: null,
      refined_role: "强烈逆接",
      evidence: [],
    },
    {
      id: "const:g4.tabun_conjecture:8:23",
      rule_id: "g4.tabun_conjecture",
      entry_id: "construction.tabun_conjecture",
      pass: "pass3_correlative_frame",
      category: "correlative_frame",
      status: "observed",
      actual_surface: "きっと … 綺麗すぎるからなのだろう",
      skeleton_ranges: [[8, 11], [11, 23]],
      full_span_range: [8, 23],
      morpheme_indices: [5, 6],
      constituents: [],
      slots: [
        { name: "head", role: "skeleton", surface: "きっと", char_range: [8, 11], morpheme_indices: [5] },
        { name: "tail", role: "skeleton", surface: "綺麗すぎるからなのだろう", char_range: [11, 23], morpheme_indices: [6] },
      ],
      variant_ids: [],
      tail_inflection: null,
      inflection: null,
      matched_connection_id: null,
      resolved_sense_id: null,
      candidate_sense_ids: [],
      related_occurrence_ids: [],
      supersedes_occurrence_ids: [],
      superseded_by_occurrence_id: null,
      shadowed_l4_operator_ids: [],
      clause_folding_hint: null,
      refined_role: "推量呼应",
      evidence: [],
    },
  ]);

  // 模拟旧缓存中仍残留的 副修 与 格叠加 RelationExplanation
  const rels = projectUnitRelationExplanations("u0", [0, 25], 0, [
    {
      id: "rel:cr0",
      target_kind: "case_relation",
      l7_ref_id: "cr0",
      entry_id: "relation.stack.general",
      short_label: "格叠加",
      refined_role_title: "多层助词组合",
      preserves_l7_label: false,
      status: "observed",
      resolved_sense_id: null,
      candidate_sense_ids: [],
      representative_surface: "というのに",
      representative_range: [3, 8],
      representative_morpheme_indices: [2, 3, 4],
      source_surface: "同性だ",
      source_range: [0, 3],
      source_morpheme_indices: [0, 1],
      target_surface: "綺麗",
      target_range: [11, 13],
      target_morpheme_indices: [6],
      particle_stack: [],
      related_l4_operator_ids: [],
      related_occurrence_id: null,
      clause_relation_kind: null,
      evidence: [],
    },
    {
      id: "rel:mod0",
      target_kind: "modification",
      l7_ref_id: "mod0",
      entry_id: "relation.mod.adverbial_direct",
      short_label: "副修",
      refined_role_title: "副词直接修饰",
      preserves_l7_label: true,
      status: "observed",
      resolved_sense_id: null,
      candidate_sense_ids: [],
      representative_surface: "きっと",
      representative_range: [8, 11],
      representative_morpheme_indices: [5],
      source_surface: "きっと",
      source_range: [8, 11],
      source_morpheme_indices: [5],
      target_surface: "綺麗",
      target_range: [11, 13],
      target_morpheme_indices: [6],
      particle_stack: [],
      related_l4_operator_ids: [],
      related_occurrence_id: null,
      clause_relation_kind: null,
      evidence: [],
    },
  ]);

  const edgeRes = buildUnifiedSyntaxEdges({
    bunsetsu: [b0, b6, b8],
    caseRelations: [
      {
        globalKey: "u0:cr0",
        unitId: "u0",
        unitIndex: 0,
        id: "cr0",
        argument_bunsetsu_id: "nb0",
        argumentBunsetsuGlobalKey: "u0:nb0",
        argument_phrase_id: null,
        argumentPhraseGlobalKey: null,
        argument_char_range: [0, 2],
        marker_kind: "compound_case",
        marker_surface: "というのに",
        marker_morpheme_indices: [],
        role: "compound_oblique",
        predicate_bunsetsu_id: "nb8",
        predicateBunsetsuGlobalKey: "u0:nb8",
        clause_id: null,
        clauseGlobalKey: null,
        entity_label: null,
        evidence: [],
        status: "observed",
        globalArgumentRange: [0, 2],
        globalArgumentAnchorRange: [0, 2],
        fullArgumentRanges: [[0, 8]],
        markerRanges: [[3, 8]],
        globalPredicateRange: [11, 13],
        argumentSurface: "同性",
        fullArgumentSurface: "同性だというのに",
        predicateSurface: "綺麗",
      },
    ],
    modifications: [
      {
        globalKey: "u0:mod0",
        unitId: "u0",
        unitIndex: 0,
        id: "mod0",
        modifier_id: "nb6",
        modifierGlobalKey: "u0:nb6",
        head_id: "nb8",
        headGlobalKey: "u0:nb8",
        modifier_range: [8, 11],
        globalModifierRange: [8, 11],
        globalModifierAnchorRange: [8, 11],
        modifier_constituent_ranges: [[8, 11]],
        fullModifierRanges: [[8, 11]],
        markerRanges: [],
        head_range: [11, 13],
        globalHeadRange: [11, 13],
        globalHeadAnchorRange: [11, 13],
        modifierSurface: "きっと",
        fullModifierSurface: "きっと",
        headSurface: "綺麗",
        evidence: [],
        status: "observed",
        method: "adverbial_direct",
        marker_surface: null,
      },
    ],
    constructions: constructions.active,
    relationExplanations: rels.active,
  });

  const kittoEdge = edgeRes.edges.find((e) => e.srcKey === "u0:nb6");
  assert.ok(kittoEdge, "きっと 应生成 L9 呼应关系边");
  assert.equal(kittoEdge.kind, "construction");
  assert.equal(kittoEdge.roleShort, "推量呼应");
  assert.equal(kittoEdge.label, "推量呼应");
  assert.equal(kittoEdge.grammarKey, "u0:const:g4.tabun_conjecture:8:23");
  assert.equal(edgeRes.edges.some((e) => e.roleShort === "副修"), false, "不得保留错误的 副修 边");

  const toiuEdge = edgeRes.edges.find((e) => e.srcKey === "u0:nb0");
  assert.equal(toiuEdge?.label, "强烈逆接", "G2 构式标签不得被子域 B 格叠加 覆写");
  assert.equal(toiuEdge?.grammarKey, "u0:const:g2.toiu_noni:3:8");

  // 点击 きっと 时主卡为 推量呼应，且相关语法不得再出现 副修
  const constByKey = new Map(constructions.all.map((o) => [o.globalKey, o]));
  const relByKey = new Map(rels.all.map((r) => [r.globalKey, r]));
  const focusKitto = resolveUnifiedGrammarFocus({
    constructions: constructions.active,
    constructionByKey: constByKey,
    relationExplanations: rels.active,
    relationByKey: relByKey,
    focusRange: [8, 11],
  });
  assert.equal(focusKitto.mode, "full");
  assert.equal(focusKitto.full?.functionTitle, "推量呼应");
  assert.equal(
    focusKitto.allBriefHints.some((h) => h.roleLabel.includes("副修")),
    false,
    "防御性屏蔽被 G4 替代的旧 副修 提示",
  );

  // 2. L7 缺失直连边时（如无 GiNZA 场景），G4 仍应生成自身呼应关系边
  const bNoDepHead = mkB("b20", 0, 3, 0, 3, "きっと", "ADV", null, null, false);
  const bNoDepTail = mkB("b21", 3, 9, 3, 5, "綺麗だろう", "ADJ", "ROOT", null, true);
  const noDepEdgeRes = buildUnifiedSyntaxEdges({
    bunsetsu: [bNoDepHead, bNoDepTail],
    caseRelations: [],
    modifications: [],
    constructions: projectUnitConstructions("u0", [0, 10], 0, [
      {
        id: "const:g4.tabun_conjecture:0:9",
        rule_id: "g4.tabun_conjecture",
        entry_id: "construction.tabun_conjecture",
        pass: "pass3_correlative_frame",
        category: "correlative_frame",
        status: "observed",
        actual_surface: "きっと … 綺麗だろう",
        skeleton_ranges: [[0, 3], [3, 9]],
        full_span_range: [0, 9],
        morpheme_indices: [0, 1],
        constituents: [],
        slots: [],
        variant_ids: [],
        tail_inflection: null,
        inflection: null,
        matched_connection_id: null,
        resolved_sense_id: null,
        candidate_sense_ids: [],
        related_occurrence_ids: [],
        supersedes_occurrence_ids: [],
        superseded_by_occurrence_id: null,
        shadowed_l4_operator_ids: [],
        clause_folding_hint: null,
        refined_role: "推量呼应",
        evidence: [],
      },
    ]).active,
  });
  assert.equal(noDepEdgeRes.edges.length, 1);
  assert.equal(noDepEdgeRes.edges[0].kind, "construction");
  assert.equal(noDepEdgeRes.edges[0].srcKey, "u0:b20");
  assert.equal(noDepEdgeRes.edges[0].tgtKey, "u0:b21");
  assert.equal(noDepEdgeRes.edges[0].label, "推量呼应");
});

test("buildUnifiedSyntaxEdges 支持 L9 suppressed_relations 抑制与 divert_to 分流转交", () => {
  const mkB = mkSyntaxBunsetsu;
  const b0 = mkB("nb0", 0, 3, 0, 2, "瀟洒と", "ADJ", "obl", "nb1", false);
  const b1 = mkB("nb1", 3, 5, 3, 5, "した", "VERB", "ROOT", null, true);
  const b2 = mkB("nb2", 5, 8, 5, 7, "若くは", "ADJ", "obl", "nb3", false);
  const b3 = mkB("nb3", 8, 10, 8, 10, "ない", "ADJ", "ROOT", null, true);
  const supProj = projectUnitSuppressedRelations("u0", [0, 12], 0, [
    {
      l7_ref_id: "cr0",
      rule_id: "r1.case.to",
      entry_id: "relation.case.to",
      suppressed_by: "suppress.to.keijoushi_stative_suru",
      divert_to: "modification.adverbial_direct",
      representative_range: [2, 3],
      representative_surface: "と",
    },
    {
      l7_ref_id: "cr1",
      rule_id: "r1.case.ha",
      entry_id: "relation.case.ha",
      suppressed_by: "suppress.ha.chain_internal_insertion",
      divert_to: null,
      representative_range: [7, 8],
      representative_surface: "は",
    },
  ]);
  const res = buildUnifiedSyntaxEdges({
    bunsetsu: [b0, b1, b2, b3],
    caseRelations: [
      {
        globalKey: "u0:cr0",
        unitId: "u0",
        unitIndex: 0,
        id: "cr0",
        argument_bunsetsu_id: "nb0",
        argumentBunsetsuGlobalKey: "u0:nb0",
        argument_phrase_id: null,
        argumentPhraseGlobalKey: null,
        argument_char_range: [0, 2],
        marker_kind: "simple_case",
        marker_surface: "と",
        marker_morpheme_indices: [],
        role: "oblique",
        predicate_bunsetsu_id: "nb1",
        predicateBunsetsuGlobalKey: "u0:nb1",
        clause_id: null,
        clauseGlobalKey: null,
        entity_label: null,
        evidence: [],
        status: "observed",
        globalArgumentRange: [0, 2],
        globalArgumentAnchorRange: [0, 2],
        fullArgumentRanges: [[0, 2]],
        markerRanges: [[2, 3]],
        globalPredicateRange: [3, 5],
        argumentSurface: "瀟洒",
        fullArgumentSurface: "瀟洒",
        predicateSurface: "した",
      },
      {
        globalKey: "u0:cr1",
        unitId: "u0",
        unitIndex: 0,
        id: "cr1",
        argument_bunsetsu_id: "nb2",
        argumentBunsetsuGlobalKey: "u0:nb2",
        argument_phrase_id: null,
        argumentPhraseGlobalKey: null,
        argument_char_range: [5, 7],
        marker_kind: "topic_focus",
        marker_surface: "は",
        marker_morpheme_indices: [],
        role: "topic",
        predicate_bunsetsu_id: "nb3",
        predicateBunsetsuGlobalKey: "u0:nb3",
        clause_id: null,
        clauseGlobalKey: null,
        entity_label: null,
        evidence: [],
        status: "observed",
        globalArgumentRange: [5, 7],
        globalArgumentAnchorRange: [5, 7],
        fullArgumentRanges: [[5, 7]],
        markerRanges: [[7, 8]],
        globalPredicateRange: [8, 10],
        argumentSurface: "若く",
        fullArgumentSurface: "若く",
        predicateSurface: "ない",
      },
    ],
    modifications: [],
    suppressedRelations: supProj.active,
  });
  assert.equal(res.edges.length, 1, "cr1 应被纯抑制（且不退化为 dep 边），cr0 应转交为 副修 边");
  assert.equal(res.edges[0].kind, "mod");
  assert.equal(res.edges[0].modMethod, "adverbial_direct");
  assert.equal(res.edges[0].label, "副修 と");
});
