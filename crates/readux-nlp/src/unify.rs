use crate::model::*;
use crate::prepare::PreparedText;
use crate::ruby::validate_ruby;
use crate::structure::StructureProvider;
use serde::{Deserialize, Serialize};

pub const LAYER_B1_SCHEMA: &str = "readux.layer-b1.v1";

/// L1–L7 词法与句法基座快照：完全脱离 L9 构式与关系目录，可跨 L9 规则迭代缓存复用。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LayerB1Base {
    pub schema: String,
    pub text: String,
    pub source_tokens: Vec<ProviderToken>,
    pub morphemes: Vec<MorphemeToken>,
    pub base_morphology: crate::morphology::MorphologyArtifact,
    pub phrase: crate::phrase::PhraseArtifact,
    pub l9_alignment: crate::source_alignment::SourceAlignmentIndex,
    pub l7_sentences: Vec<crate::disambiguation::SentenceInput>,
    pub l7_decisions: Vec<crate::disambiguation::DecisionRecord>,
    pub has_external_sources: bool,
}

fn build_morphemes_and_gaps(
    text: &str,
    chars: &[char],
    tokens: &[ProviderToken],
) -> Result<(Vec<MorphemeToken>, Vec<TextGap>), String> {
    let mut gaps = Vec::new();
    let mut morphemes = Vec::with_capacity(tokens.len());
    let mut end = 0;
    for token in tokens {
        let [start, next] = token.char_range;
        if start < end
            || next <= start
            || next > chars.len()
            || chars[start..next].iter().collect::<String>() != token.surface
        {
            return Err(format!("来源 token {} 的字符范围与原文不符", token.index));
        }
        if start > end {
            gaps.push(TextGap {
                char_range: [end, start],
                surface: chars[end..start].iter().collect(),
            });
        }
        let value = |index: usize| token.fields[index].value.clone();
        let mut forms: Vec<QueryForm> = Vec::new();
        for (kind, form, reading, field) in [
            ("observed", Some(token.surface.clone()), value(20), "kana"),
            ("base", value(10), value(21), "kanaBase"),
            ("lemma", value(7), value(6), "lForm"),
        ] {
            if let Some(form) = form.filter(|f| !f.trim().is_empty()) {
                if !forms.iter().any(|f| f.form == form) {
                    forms.push(QueryForm {
                        kind: kind.into(),
                        form,
                        reading_field: reading.as_ref().map(|_| field.into()),
                        reading,
                    });
                }
            }
        }
        if let Some(query) = crate::morphology::potential_lemma(token) {
            forms.retain(|form| form.form != query.form);
            forms.insert(0, query);
        }
        morphemes.push(MorphemeToken {
            id: format!("m{}", token.index),
            source_index: token.index,
            surface: token.surface.clone(),
            char_range: token.char_range,
            pos: std::array::from_fn(value),
            lemma: value(7),
            reading: value(20),
            query_forms: forms,
        });
        end = next;
    }
    if end < chars.len() {
        gaps.push(TextGap {
            char_range: [end, chars.len()],
            surface: chars[end..].iter().collect(),
        });
    }
    let _ = text;
    Ok((morphemes, gaps))
}

/// 仅执行 L1–L7（来源对齐、L4 活用状态机、L7 文节/小句/基础格关系与 L7 依附裁决）并产出可缓存的 `LayerB1Base`。
pub fn build_layer_b1(
    prepared: &PreparedText,
    source: &SourceAnalysis,
    complete_sources: &[crate::external::SourceArtifact],
    engine: &mut dyn crate::disambiguation::DisambiguationEngine,
) -> Result<LayerB1Base, String> {
    let text = &prepared.text;
    let chars: Vec<char> = text.chars().collect();
    let (morphemes, _gaps) = build_morphemes_and_gaps(text, &chars, &source.tokens)?;
    let source_alignment =
        crate::source_alignment::SourceAlignmentIndex::build(&morphemes, complete_sources);
    let base_morphology = crate::morphology::collect_with_alignment(
        &source.tokens,
        &morphemes,
        complete_sources,
        &source_alignment,
    )?;
    let mut pipeline = crate::disambiguation::Pipeline::new(engine);
    let phrase = crate::phrase::analyze_with_pipeline(
        text,
        &source.tokens,
        &morphemes,
        &base_morphology,
        &source_alignment,
        &mut pipeline,
    );
    Ok(LayerB1Base {
        schema: LAYER_B1_SCHEMA.into(),
        text: text.clone(),
        source_tokens: source.tokens.clone(),
        morphemes,
        base_morphology,
        phrase,
        l9_alignment: source_alignment.to_l9_compact(),
        l7_sentences: pipeline.artifact.sentences,
        l7_decisions: pipeline.artifact.decisions,
        has_external_sources: !complete_sources.is_empty(),
    })
}

/// 基于缓存的 `LayerB1Base` 仅重跑 L9 构式/关系识别与 L10 消歧裁决（跳过 L4/L7、`formation` 与词典候选构建）。
pub fn run_l9_disambiguation_only(
    b1: &LayerB1Base,
    engine: &mut dyn crate::disambiguation::DisambiguationEngine,
) -> (
    crate::construction::ConstructionArtifact,
    crate::disambiguation::DisambiguationArtifact,
) {
    let mut pipeline = crate::disambiguation::Pipeline::from_l7_snapshot(
        engine,
        b1.l7_sentences.clone(),
        b1.l7_decisions.clone(),
    );
    let construction = crate::construction::analyze_with_pipeline(
        &b1.text,
        &b1.source_tokens,
        &b1.morphemes,
        &b1.base_morphology,
        &b1.phrase,
        &b1.l9_alignment,
        Some(&mut pipeline),
    );
    // 标注仅需要消歧裁决列表（含 L4 voice 裁决点，不修改 b1 本身）
    let mut morph_tmp = b1.base_morphology.clone();
    pipeline.apply_voice(&mut morph_tmp);
    (construction, pipeline.artifact)
}

pub fn unify(
    prepared: &PreparedText,
    source: SourceAnalysis,
    routing: RegisterRouting,
) -> Result<UnifiedDocument, String> {
    unify_with_external(prepared, source, routing, &[])
}

/// 原生 provider 接收预处理后的原文；UniDic 只在结构合并后映射范围和查询字段。
pub fn unify_with_native<P: crate::native::NativeStructureProvider>(
    prepared: &PreparedText,
    source: SourceAnalysis,
    routing: RegisterRouting,
    provider: &P,
) -> Result<UnifiedDocument, String> {
    let document = unify(prepared, source, routing)?;
    let input = crate::native::NativeProviderInput::from_document(&document);
    let artifact = provider.analyze(input).map_err(|diagnostic| {
        serde_json::to_string(&diagnostic).unwrap_or_else(|_| "native provider failed".into())
    })?;
    unify_with_external(prepared, document.source, document.routing, &[artifact])
}

/// 在统一词元结果上追加外部结构证据；每个 provider 的范围和对齐诊断保持可追溯。
pub fn unify_with_external(
    prepared: &PreparedText,
    source: SourceAnalysis,
    routing: RegisterRouting,
    external: &[crate::syntax::SyntaxArtifact],
) -> Result<UnifiedDocument, String> {
    let imported: Vec<_> = external
        .iter()
        .map(|a| crate::external::SourceArtifact::from_syntax(a, &prepared.text))
        .collect::<Result<_, _>>()?;
    assemble(prepared, source, routing, external, &imported, &mut crate::disambiguation::NoOpDisambiguationEngine)
}

pub fn unify_with_sources(
    prepared: &PreparedText,
    source: SourceAnalysis,
    routing: RegisterRouting,
    external: &[crate::external::SourceArtifact],
) -> Result<UnifiedDocument, String> {
    let text_chars = prepared.text.chars().count();
    for artifact in external {
        artifact.validate_lightweight(text_chars)?;
    }
    unify_with_verified_sources(prepared, source, routing, external)
}

/// 当外部 `SourceArtifact` 已在调用方完成 `validate(&prepared.text)` 时直接组装，避免重复验证。
pub fn unify_with_verified_sources(
    prepared: &PreparedText,
    source: SourceAnalysis,
    routing: RegisterRouting,
    external: &[crate::external::SourceArtifact],
) -> Result<UnifiedDocument, String> {
    unify_with_engine(prepared, source, routing, external, &mut crate::disambiguation::NoOpDisambiguationEngine)
}

pub fn unify_with_engine(
    prepared: &PreparedText,
    source: SourceAnalysis,
    routing: RegisterRouting,
    external: &[crate::external::SourceArtifact],
    engine: &mut dyn crate::disambiguation::DisambiguationEngine,
) -> Result<UnifiedDocument, String> {
    let syntax: Vec<_> = external.iter().map(|artifact| artifact.syntax()).collect();
    assemble(prepared, source, routing, &syntax, external, engine)
}

fn assemble(
    prepared: &PreparedText,
    source: SourceAnalysis,
    routing: RegisterRouting,
    external: &[crate::syntax::SyntaxArtifact],
    complete_sources: &[crate::external::SourceArtifact],
    engine: &mut dyn crate::disambiguation::DisambiguationEngine,
) -> Result<UnifiedDocument, String> {
    let text = &prepared.text;
    let chars: Vec<char> = text.chars().collect();
    let mut id_hasher = crate::external::FastHasher128::new();
    id_hasher.update_str(SCHEMA);
    for run in &source.runs {
        id_hasher.update_str(&run.provider.id);
        id_hasher.update_str(&run.provider.dictionary_sha256);
        id_hasher.update_usize(run.char_range[0]);
        id_hasher.update_usize(run.char_range[1]);
    }
    id_hasher.update_str(&prepared.mapping.source_sha256);
    id_hasher.update_str(text);
    let id = id_hasher.finish_hex();
    let (morphemes, gaps) = build_morphemes_and_gaps(text, &chars, &source.tokens)?;
    let ruby_validations = validate_ruby(
        &chars,
        &source.tokens,
        &prepared.annotations,
        &prepared.mapping,
    );
    let mut structure = crate::structure::LocalBoundaryProvider.analyze(text);
    let mut structure_diagnostics = Vec::new();
    let mut provider_token_alignments = Vec::new();
    for artifact in external {
        if artifact.schema != crate::syntax::SCHEMA || artifact.text_characters != chars.len() {
            return Err("来源协议或字符数不匹配".into());
        }
        let (merged, diagnostics) =
            crate::structure::merge_external_trusted(structure, artifact, chars.len())?;
        structure = merged;
        structure_diagnostics.extend(diagnostics);
        if complete_sources
            .iter()
            .any(|source| source.provider.id == artifact.provider.id)
        {
            provider_token_alignments
                .push(crate::alignment::align_artifact_without_groups(artifact, &morphemes));
        } else {
            provider_token_alignments.push(crate::alignment::align_artifact(artifact, &morphemes));
        }
    }
    for alignment in &mut provider_token_alignments {
        if let Some(source) = complete_sources
            .iter()
            .find(|source| source.provider.id == alignment.external_provider)
        {
            alignment.groups = crate::alignment_group::from_source(source, &morphemes);
        }
    }
    let precomputed_groups: std::collections::HashMap<&str, &[crate::alignment_group::AlignmentGroup]> =
        provider_token_alignments
            .iter()
            .map(|a| (a.external_provider.as_str(), a.groups.as_slice()))
            .collect();
    let structure_graph = crate::structure_graph::build_with_precomputed(
        &id,
        text,
        &chars,
        &morphemes,
        complete_sources,
        &precomputed_groups,
        true,
    )?;
    if complete_sources
        .iter()
        .any(|s| s.provider.model != "syntax_import")
    {
        structure_graph.apply_selection(&mut structure);
    }
    let source_alignment =
        crate::source_alignment::SourceAlignmentIndex::build(&morphemes, complete_sources);
    let mut morphology = crate::morphology::collect_with_alignment(
        &source.tokens,
        &morphemes,
        complete_sources,
        &source_alignment,
    )?;
    let mut pipeline = crate::disambiguation::Pipeline::new(engine);
    let phrase = crate::phrase::analyze_with_pipeline(
        text,
        &source.tokens,
        &morphemes,
        &morphology,
        &source_alignment,
        &mut pipeline,
    );
    let construction = crate::construction::analyze_with_pipeline(
        text,
        &source.tokens,
        &morphemes,
        &morphology,
        &phrase,
        &source_alignment,
        Some(&mut pipeline),
    );
    pipeline.apply_voice(&mut morphology);
    let mut formation = crate::formation::collect_formations_with_sources(
        text,
        &morphemes,
        &structure,
        complete_sources,
    )?;
    crate::formation::attach_words_with_formations(
        text,
        &morphemes,
        &morphology,
        &phrase.word_formations,
        &mut formation,
    );
    let is_syntax_import_only = !complete_sources.is_empty()
        && complete_sources
            .iter()
            .all(|s| s.provider.model == "syntax_import");
    let bunsetsu = if is_syntax_import_only {
        crate::bunsetsu::collect_bunsetsu(text, &morphemes, &structure, &formation)?
    } else {
        crate::bunsetsu::from_phrase_artifact(&phrase, &formation)
    };
    let clause = if is_syntax_import_only {
        crate::clause::collect_clauses(text, &morphemes, &structure)?
    } else {
        crate::clause::from_phrase_artifact(&phrase)
    };
    let mut dictionary_candidates =
        crate::lexical::collect_dictionary_candidates(text, &morphemes, &formation)?;
    crate::lexical::add_morphology_candidates(&mut dictionary_candidates, &morphology);
    let grammar = crate::grammar::collect_functional_candidates(&source.tokens, &morphemes)?;
    let expression = crate::expression::empty();
    let projection = crate::projection::from_layers(&grammar, &expression);
    Ok(UnifiedDocument {
        schema: SCHEMA.into(),
        id,
        text: text.into(),
        characters: chars.len(),
        preparation: prepared.mapping.clone(),
        author_ruby: prepared.annotations.clone(),
        source,
        routing,
        ruby_validations,
        morphemes,
        gaps,
        structure,
        formation,
        bunsetsu,
        clause,
        dictionary_candidates,
        grammar,
        expression,
        projection,
        morphology,
        phrase,
        construction,
        disambiguation: pipeline.artifact,
        application: Default::default(),
        structure_diagnostics,
        provider_token_alignments,
        external_sources: complete_sources.to_vec(),
        structure_graph,
        stage_timings: Vec::new(),
        elapsed_ms: 0.0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::disambiguation::{
        DecisionOutcome, DecisionPoint, DecisionTarget, DisambiguationEngine, SentenceInput,
    };

    fn make_unidic_provider_tokens(
        specs: &[(&str, &str, &str, &str, &str, &str, &str)],
    ) -> (String, SourceAnalysis) {
        let mut text = String::new();
        let mut tokens = Vec::new();
        let mut char_cursor = 0usize;
        let mut byte_cursor = 0usize;
        for (idx, &(surf, pos1, pos2, pos3, ctype, cform, lemma)) in specs.iter().enumerate() {
            let char_len = surf.chars().count();
            let byte_len = surf.len();
            text.push_str(surf);
            let mut cols = vec!["*"; 29];
            cols[0] = pos1;
            cols[1] = if pos2.is_empty() { "*" } else { pos2 };
            cols[2] = if pos3.is_empty() { "*" } else { pos3 };
            cols[4] = if ctype.is_empty() { "*" } else { ctype };
            cols[5] = if cform.is_empty() { "*" } else { cform };
            cols[7] = lemma;
            cols[8] = surf;
            cols[10] = lemma;
            let raw = cols.join(",");
            tokens.push(ProviderToken {
                index: idx,
                surface: surf.to_string(),
                char_range: [char_cursor, char_cursor + char_len],
                byte_range: [byte_cursor, byte_cursor + byte_len],
                lexicon_type: "system".into(),
                left_id: 0,
                right_id: 0,
                word_cost: 0,
                total_cost: 0,
                raw_feature: raw.clone(),
                fields: crate::sources::parse_fields(&raw, false).unwrap(),
            });
            char_cursor += char_len;
            byte_cursor += byte_len;
        }
        let meta = ProviderMetadata {
            id: "unidic-cwj".into(),
            version: "test".into(),
            dictionary_sha256: "test".into(),
            field_schema: "unidic-29".into(),
            max_grouping_length: 0,
            ignore_space: false,
        };
        let source = SourceAnalysis {
            runs: vec![SourceRun {
                provider: meta,
                char_range: [0, char_cursor],
                token_range: [0, tokens.len()],
            }],
            tokens,
        };
        (text, source)
    }

    fn run_unify(
        specs: &[(&str, &str, &str, &str, &str, &str, &str)],
        engine: &mut dyn DisambiguationEngine,
    ) -> UnifiedDocument {
        let (text, source) = make_unidic_provider_tokens(specs);
        let prepared = crate::prepare::prepare_text(&text);
        let routing = crate::routing::select_register(&prepared.text, Register::Cwj);
        unify_with_engine(&prepared, source, routing, &[], engine).unwrap()
    }

    #[test]
    fn wagahai_ha_leak_regression_excludes_non_topic_ha() {
        let cases: &[(&str, &[(&str, &str, &str, &str, &str, &str, &str)], &[&str])] = &[
            (
                "挑撥するのはよくない。",
                &[
                    ("挑撥", "名詞", "普通名詞", "サ変可能", "", "", "挑撥"),
                    ("する", "動詞", "非自立可能", "", "サ行変格", "連体形-一般", "為る"),
                    ("の", "助詞", "準体助詞", "", "", "", "の"),
                    ("は", "助詞", "係助詞", "", "", "", "は"),
                    ("よく", "形容詞", "一般", "", "形容詞", "連用形-ウ音便", "良い"),
                    ("ない", "形容詞", "非自立可能", "", "形容詞", "終止形-一般", "無い"),
                    ("。", "補助記号", "句点", "", "", "", "。"),
                ],
                &["relation.stack.no_case"],
            ),
            (
                "投げ出されては困る。",
                &[
                    ("投げ出さ", "動詞", "一般", "", "五段-サ行", "未然形-一般", "投げ出す"),
                    ("れ", "助動詞", "", "", "助動詞-レル", "連用形-一般", "れる"),
                    ("て", "助詞", "接続助詞", "", "", "", "て"),
                    ("は", "助詞", "係助詞", "", "", "", "は"),
                    ("困る", "動詞", "一般", "", "五段-ラ行", "終止形-一般", "困る"),
                    ("。", "補助記号", "句点", "", "", "", "。"),
                ],
                &["relation.mod.conditional_clause"],
            ),
            (
                "若くはない。",
                &[
                    ("若く", "形容詞", "一般", "", "形容詞", "連用形-一般", "若い"),
                    ("は", "助詞", "係助詞", "", "", "", "は"),
                    ("ない", "形容詞", "非自立可能", "", "形容詞", "終止形-一般", "無い"),
                    ("。", "補助記号", "句点", "", "", "", "。"),
                ],
                &[],
            ),
            (
                "取れん事はない。",
                &[
                    ("取れ", "動詞", "一般", "", "下一段-ラ行", "未然形-一般", "取れる"),
                    ("ん", "助動詞", "", "", "助動詞-ヌ", "連体形-撥音便", "ず"),
                    ("事", "名詞", "普通名詞", "一般", "", "", "事"),
                    ("は", "助詞", "係助詞", "", "", "", "は"),
                    ("ない", "形容詞", "非自立可能", "", "形容詞", "終止形-一般", "無い"),
                    ("。", "補助記号", "句点", "", "", "", "。"),
                ],
                &[],
            ),
            (
                "教師ほどつらいものはない。",
                &[
                    ("教師", "名詞", "普通名詞", "一般", "", "", "教師"),
                    ("ほど", "助詞", "副助詞", "", "", "", "ほど"),
                    ("つらい", "形容詞", "一般", "", "形容詞", "連体形-一般", "辛い"),
                    ("もの", "名詞", "普通名詞", "サ変可能", "", "", "物"),
                    ("は", "助詞", "係助詞", "", "", "", "は"),
                    ("ない", "形容詞", "非自立可能", "", "形容詞", "終止形-一般", "無い"),
                    ("。", "補助記号", "句点", "", "", "", "。"),
                ],
                &["construction.hodo_nai"],
            ),
            (
                "猫には相違ない。",
                &[
                    ("猫", "名詞", "普通名詞", "一般", "", "", "猫"),
                    ("に", "助詞", "格助詞", "", "", "", "に"),
                    ("は", "助詞", "係助詞", "", "", "", "は"),
                    ("相違", "名詞", "普通名詞", "サ変可能", "", "", "相違"),
                    ("ない", "形容詞", "非自立可能", "", "形容詞", "終止形-一般", "無い"),
                    ("。", "補助記号", "句点", "", "", "", "。"),
                ],
                &[],
            ),
            (
                "食べる為には生きる。",
                &[
                    ("食べる", "動詞", "一般", "", "下一段-バ行", "連体形-一般", "食べる"),
                    ("為", "名詞", "普通名詞", "副詞可能", "", "", "為"),
                    ("に", "助詞", "格助詞", "", "", "", "に"),
                    ("は", "助詞", "係助詞", "", "", "", "は"),
                    ("生きる", "動詞", "一般", "", "下一段-カ行", "終止形-一般", "生きる"),
                    ("。", "補助記号", "句点", "", "", "", "。"),
                ],
                &["construction.tame"],
            ),
        ];

        for &(label, specs, expected_entries) in cases {
            let mut engine = crate::disambiguation::NoOpDisambiguationEngine;
            let doc = run_unify(specs, &mut engine);
            let has_case_ha = doc
                .construction
                .relation_explanations
                .iter()
                .any(|r| r.entry_id == "relation.case.ha");
            assert!(
                !has_case_ha,
                "{label} 不得混入 relation.case.ha：{:?}",
                doc.construction.relation_explanations
            );
            for expected in expected_entries {
                assert!(
                    doc.construction
                        .relation_explanations
                        .iter()
                        .any(|r| r.entry_id == *expected),
                    "{label} 应命中 {expected}：{:?}",
                    doc.construction.relation_explanations
                );
            }
        }

        let mut engine = crate::disambiguation::NoOpDisambiguationEngine;
        let adv_ha_doc = run_unify(
            &[
                ("上手", "名詞", "普通名詞", "形状詞可能", "", "", "上手"),
                ("に", "助動詞", "", "", "助動詞-ダ", "連用形-ニ", "だ"),
                ("は", "助詞", "係助詞", "", "", "", "は"),
                ("書け", "動詞", "一般", "", "下一段-カ行", "未然形-一般", "書く"),
                ("ない", "助動詞", "", "", "助動詞-ナイ", "終止形-一般", "ない"),
                ("。", "補助記号", "句点", "", "", "", "。"),
            ],
            &mut engine,
        );
        assert!(
            adv_ha_doc.construction.relation_explanations.iter().any(|r| {
                r.entry_id == "relation.case.ha"
                    && r.resolved_sense_id.as_deref() == Some("negation_focus")
            }),
            "「上手には書けない。」应收编至 relation.case.ha::negation_focus：{:?}",
            adv_ha_doc.construction.relation_explanations
        );
    }

    struct LiteralSplitMockEngine;
    impl DisambiguationEngine for LiteralSplitMockEngine {
        fn resolve(
            &mut self,
            _sentence: &SentenceInput,
            points: &[DecisionPoint],
        ) -> Vec<DecisionOutcome> {
            points
                .iter()
                .filter_map(|p| match &p.target {
                    DecisionTarget::L9Construction { .. }
                        if p.options.iter().any(|o| o.option_id == "literal_split") =>
                    {
                        Some(DecisionOutcome {
                            decision_id: p.decision_id.clone(),
                            selected_option_id: "literal_split".into(),
                            confidence: 0.95,
                            option_scores: Vec::new(),
                            resolved_by: "mock_split".into(),
                        })
                    }
                    _ => None,
                })
                .collect()
        }
    }

    #[test]
    fn literal_split_disambiguation_hides_construction_unshadows_l4_and_restores_relations() {
        let specs: &[(&str, &str, &str, &str, &str, &str, &str)] = &[
            ("猫", "名詞", "普通名詞", "一般", "", "", "猫"),
            ("に", "助詞", "格助詞", "", "", "", "に"),
            ("は", "助詞", "係助詞", "", "", "", "は"),
            ("相違", "名詞", "普通名詞", "サ変可能", "", "", "相違"),
            ("ない", "形容詞", "非自立可能", "", "形容詞", "終止形-一般", "無い"),
            ("。", "補助記号", "句点", "", "", "", "。"),
        ];

        // 1. 默认通道：构式存活、屏蔽内部 L4、抑制底层 relation.stack.ni_ha 且仅构式入队
        let mut noop = crate::disambiguation::NoOpDisambiguationEngine;
        let doc_default = run_unify(specs, &mut noop);
        let occ_default = doc_default
            .construction
            .occurrences
            .iter()
            .find(|o| o.rule_id == "g3.ni_sooi_nai")
            .expect("默认应识别 g3.ni_sooi_nai");
        assert!(occ_default.superseded_by_occurrence_id.is_none());
        assert!(!doc_default.construction.shadowed_l4_operator_ids.is_empty());
        assert!(
            doc_default.construction.relation_explanations.is_empty(),
            "构式生效时底层 relation.stack.ni_ha 应处于休眠缓冲：{:?}",
            doc_default.construction.relation_explanations
        );
        assert!(
            !doc_default.disambiguation.decisions.iter().any(|d| matches!(
                &d.point.target,
                DecisionTarget::L9Relation { entry_id, .. } if entry_id == "relation.stack.ni_ha"
            )),
            "构式生效时底层 relation.stack.ni_ha 不应提前进入消歧队列"
        );

        // 2. 拆分通道：模型以 >= 0.85 置信度选出 literal_split -> 构式隐藏、L4 去屏蔽、底层关系与消歧点恢复
        let mut split_engine = LiteralSplitMockEngine;
        let doc_split = run_unify(specs, &mut split_engine);
        let occ_split = doc_split
            .construction
            .occurrences
            .iter()
            .find(|o| o.rule_id == "g3.ni_sooi_nai")
            .expect("拆分后原始 occurrence 保留审计标记");
        assert_eq!(
            occ_split.superseded_by_occurrence_id.as_deref(),
            Some("split:literal")
        );
        assert_eq!(
            occ_split.resolved_sense_id.as_deref(),
            Some("literal_split")
        );
        assert!(
            doc_split.construction.shadowed_l4_operator_ids.is_empty(),
            "拆分后必须释放 shadowed_l4_operator_ids：{:?}",
            doc_split.construction.shadowed_l4_operator_ids
        );
        assert!(
            doc_split.construction.grammar_index.values().all(|refs| {
                refs.iter().all(|r| r.target_id != occ_split.id)
            }),
            "拆分后构式不得进入 grammar_index"
        );
        assert!(
            doc_split.construction.morpheme_index.values().all(|refs| {
                refs.iter().all(|r| r.occurrence_id != occ_split.id)
            }),
            "拆分后构式不得进入 morpheme_index"
        );
        assert!(
            doc_split
                .construction
                .relation_explanations
                .iter()
                .any(|r| r.entry_id == "relation.stack.ni_ha"),
            "拆分后应从休眠缓冲恢复 relation.stack.ni_ha：{:?}",
            doc_split.construction.relation_explanations
        );
        assert!(
            doc_split.disambiguation.decisions.iter().any(|d| matches!(
                &d.point.target,
                DecisionTarget::L9Relation { entry_id, .. } if entry_id == "relation.stack.ni_ha"
            )),
            "拆分后恢复的关系应参与第二段消歧队列"
        );
    }

    #[test]
    fn literal_split_non_ha_suppresses_and_restores_inbound_adnominal_modification() {
        let real_specs: &[(&str, &str, &str, &str, &str, &str, &str)] = &[
            ("降る", "動詞", "一般", "", "五段-ラ行", "連体形-一般", "降る"),
            ("恐れ", "名詞", "普通名詞", "一般", "", "", "恐れ"),
            ("が", "助詞", "格助詞", "", "", "", "が"),
            ("ある", "動詞", "非自立可能", "", "五段-ラ行", "終止形-一般", "有る"),
            ("。", "補助記号", "句点", "", "", "", "。"),
        ];

        // 1. 默认通道：g3.osore_ga_aru 生效时，内部 relation.case.ga 被抑制进休眠缓冲
        let mut noop = crate::disambiguation::NoOpDisambiguationEngine;
        let doc_default = run_unify(real_specs, &mut noop);
        assert!(
            doc_default
                .construction
                .occurrences
                .iter()
                .any(|o| o.rule_id == "g3.osore_ga_aru" && o.superseded_by_occurrence_id.is_none()),
            "应命中 g3.osore_ga_aru：{:?}",
            doc_default.construction.occurrences
        );
        assert!(
            !doc_default
                .construction
                .relation_explanations
                .iter()
                .any(|r| r.entry_id == "relation.case.ga"),
            "构式生效时内部 relation.case.ga 不得并行泄漏：{:?}",
            doc_default.construction.relation_explanations
        );
        assert!(
            !doc_default.disambiguation.decisions.iter().any(|d| matches!(
                &d.point.target,
                DecisionTarget::L9Relation { entry_id, .. }
                    if entry_id == "relation.case.ga"
            )),
            "构式生效时内部 relation.case.ga 不得进入消歧队列"
        );

        // 2. 拆分通道：选出 literal_split 后，g3.osore_ga_aru 隐藏且底层 relation.case.ga 恢复并进入第二阶段消歧
        let mut split_engine = LiteralSplitMockEngine;
        let doc_split = run_unify(real_specs, &mut split_engine);
        let occ_split = doc_split
            .construction
            .occurrences
            .iter()
            .find(|o| o.rule_id == "g3.osore_ga_aru")
            .expect("拆分后应保留 g3.osore_ga_aru 审计记录");
        assert_eq!(
            occ_split.superseded_by_occurrence_id.as_deref(),
            Some("split:literal")
        );
        assert!(
            doc_split
                .construction
                .relation_explanations
                .iter()
                .any(|r| r.entry_id == "relation.case.ga"),
            "拆分后应从休眠缓冲恢复 relation.case.ga：{:?}",
            doc_split.construction.relation_explanations
        );
        assert!(
            doc_split.disambiguation.decisions.iter().any(|d| matches!(
                &d.point.target,
                DecisionTarget::L9Relation { entry_id, .. }
                    if entry_id == "relation.case.ga"
            )),
            "恢复后的 relation.case.ga 应参与第二阶段消歧"
        );
    }

    #[test]
    fn layer_b1_split_matches_full_unify_disambiguation() {
        let (text, source) = make_unidic_provider_tokens(&[
            ("猫", "名詞", "普通名詞", "一般", "", "", "猫"),
            ("は", "助詞", "係助詞", "", "", "", "は"),
            ("家", "名詞", "普通名詞", "一般", "", "", "家"),
            ("で", "助詞", "格助詞", "", "", "", "で"),
            ("本", "名詞", "普通名詞", "一般", "", "", "本"),
            ("を", "助詞", "格助詞", "", "", "", "を"),
            ("読む", "動詞", "一般", "", "五段-マ行", "終止形-一般", "読む"),
            ("。", "補助記号", "句点", "", "", "", "。"),
        ]);
        let prepared = crate::prepare::prepare_text(&text);
        let routing = crate::routing::select_register(&text, Register::Cwj);

        let mut engine_full = crate::disambiguation::NoOpDisambiguationEngine;
        let full = unify_with_engine(&prepared, source.clone(), routing, &[], &mut engine_full)
            .expect("完整组装应成功");

        let mut engine_b1 = crate::disambiguation::NoOpDisambiguationEngine;
        let b1 = build_layer_b1(&prepared, &source, &[], &mut engine_b1).expect("B1 构建应成功");
        let encoded = serde_json::to_vec(&b1).expect("B1 应可序列化");
        let decoded: LayerB1Base = serde_json::from_slice(&encoded).expect("B1 应可反序列化");

        let mut engine_l9 = crate::disambiguation::NoOpDisambiguationEngine;
        let (c_split, d_split) = run_l9_disambiguation_only(&decoded, &mut engine_l9);

        assert_eq!(
            full.construction.relation_explanations.len(),
            c_split.relation_explanations.len()
        );
        assert_eq!(
            full.disambiguation.decisions.len(),
            d_split.decisions.len()
        );
        for (a, b) in full
            .disambiguation
            .decisions
            .iter()
            .zip(d_split.decisions.iter())
        {
            assert_eq!(a.point.anchor_id, b.point.anchor_id);
            assert_eq!(a.point.analysis_sig, b.point.analysis_sig);
            assert_eq!(a.point.decision_id, b.point.decision_id);
        }
    }
}
