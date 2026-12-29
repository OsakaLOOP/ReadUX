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

pub fn build_morphemes_and_gaps(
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
        if let Some(query) = crate::morphology::potential_lemma(token)
            .or_else(|| crate::morphology::short_causative_lemma(token))
            .or_else(|| crate::morphology::modernized_lookup_form(token))
        {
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
    let normalized_tokens = crate::dialect_preprocess::normalize_source_tokens(&source.tokens);
    let tokens = normalized_tokens.as_ref();
    let (morphemes, _gaps) = build_morphemes_and_gaps(text, &chars, tokens)?;
    let source_alignment =
        crate::source_alignment::SourceAlignmentIndex::build(&morphemes, complete_sources);
    let base_morphology = crate::morphology::collect_with_alignment(
        tokens,
        &morphemes,
        complete_sources,
        &source_alignment,
    )?;
    let mut pipeline = crate::disambiguation::Pipeline::new(engine);
    let phrase = crate::phrase::analyze_with_pipeline(
        text,
        tokens,
        &morphemes,
        &base_morphology,
        &source_alignment,
        &mut pipeline,
    );
    Ok(LayerB1Base {
        schema: LAYER_B1_SCHEMA.into(),
        text: text.clone(),
        source_tokens: tokens.to_vec(),
        morphemes,
        base_morphology,
        phrase,
        l9_alignment: source_alignment.to_l9_compact(),
        l7_sentences: pipeline.artifact.sentences,
        l7_decisions: pipeline.artifact.decisions,
        has_external_sources: !complete_sources.is_empty(),
    })
}

/// L0–L7 + 基础构词/文节/语法投影的中间装配结构，供 `readux-construction` 叠加 L9/L10 并合成 `UnifiedDocument`。
pub struct PreL9Assembly {
    pub id: String,
    pub text: String,
    pub characters: usize,
    pub preparation: crate::prepare::PreparationMap,
    pub author_ruby: Vec<crate::prepare::RubyAnnotation>,
    pub source: SourceAnalysis,
    pub routing: RegisterRouting,
    pub ruby_validations: Vec<RubyValidation>,
    pub morphemes: Vec<MorphemeToken>,
    pub gaps: Vec<TextGap>,
    pub structure: crate::structure::StructureArtifact,
    pub formation: crate::formation::FormationArtifact,
    pub bunsetsu: crate::bunsetsu::BunsetsuArtifact,
    pub clause: crate::clause::ClauseArtifact,
    pub dictionary_candidates: crate::lexical::DictionaryCandidateArtifact,
    pub grammar: crate::grammar::GrammarArtifact,
    pub expression: crate::expression::ExpressionArtifact,
    pub projection: crate::projection::ProjectionArtifact,
    pub morphology: crate::morphology::MorphologyArtifact,
    pub phrase: crate::phrase::PhraseArtifact,
    pub source_alignment: crate::source_alignment::SourceAlignmentIndex,
    pub structure_diagnostics: Vec<crate::syntax::AlignmentDiagnostic>,
    pub provider_token_alignments: Vec<crate::alignment::TokenAlignmentArtifact>,
    pub external_sources: Vec<crate::external::SourceArtifact>,
    pub structure_graph: crate::structure_graph::StructureGraph,
}

struct PreL9StructureContext {
    id: String,
    characters: usize,
    morphemes: Vec<MorphemeToken>,
    gaps: Vec<TextGap>,
    ruby_validations: Vec<RubyValidation>,
    structure: crate::structure::StructureArtifact,
    structure_diagnostics: Vec<crate::syntax::AlignmentDiagnostic>,
    provider_token_alignments: Vec<crate::alignment::TokenAlignmentArtifact>,
    structure_graph: crate::structure_graph::StructureGraph,
}

fn compute_structure_context(
    prepared: &PreparedText,
    source: &SourceAnalysis,
    external: &[crate::syntax::SyntaxArtifact],
    complete_sources: &[crate::external::SourceArtifact],
) -> Result<PreL9StructureContext, String> {
    let text = &prepared.text;
    let chars: Vec<char> = text.chars().collect();
    let mut id_hasher = crate::external::FastHasher128::new();
    id_hasher.update_str("readux.unified-document.v10");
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
            .any(|s| s.provider.id == artifact.provider.id)
        {
            provider_token_alignments
                .push(crate::alignment::align_artifact_without_groups(artifact, &morphemes));
        } else {
            provider_token_alignments.push(crate::alignment::align_artifact(artifact, &morphemes));
        }
    }
    for alignment in &mut provider_token_alignments {
        if let Some(src) = complete_sources
            .iter()
            .find(|s| s.provider.id == alignment.external_provider)
        {
            alignment.groups = crate::alignment_group::from_source(src, &morphemes);
        }
    }
    let precomputed_groups: std::collections::HashMap<
        &str,
        &[crate::alignment_group::AlignmentGroup],
    > = provider_token_alignments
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
    Ok(PreL9StructureContext {
        id,
        characters: chars.len(),
        morphemes,
        gaps,
        ruby_validations,
        structure,
        structure_diagnostics,
        provider_token_alignments,
        structure_graph,
    })
}

fn build_pre_l9_assembly(
    ctx: PreL9StructureContext,
    prepared: &PreparedText,
    source: SourceAnalysis,
    routing: RegisterRouting,
    complete_sources: &[crate::external::SourceArtifact],
    morphology: crate::morphology::MorphologyArtifact,
    phrase: crate::phrase::PhraseArtifact,
    source_alignment: crate::source_alignment::SourceAlignmentIndex,
) -> Result<PreL9Assembly, String> {
    let text = &prepared.text;
    let mut formation = crate::formation::collect_formations_with_sources(
        text,
        &ctx.morphemes,
        &ctx.structure,
        complete_sources,
    )?;
    crate::formation::attach_words_with_formations(
        text,
        &ctx.morphemes,
        &morphology,
        &phrase.word_formations,
        &mut formation,
    );
    let is_syntax_import_only = !complete_sources.is_empty()
        && complete_sources
            .iter()
            .all(|s| s.provider.model == "syntax_import");
    let bunsetsu = if is_syntax_import_only {
        crate::bunsetsu::collect_bunsetsu(text, &ctx.morphemes, &ctx.structure, &formation)?
    } else {
        crate::bunsetsu::from_phrase_artifact(&phrase, &formation)
    };
    let clause = if is_syntax_import_only {
        crate::clause::collect_clauses(text, &ctx.morphemes, &ctx.structure)?
    } else {
        crate::clause::from_phrase_artifact(&phrase)
    };
    let mut dictionary_candidates =
        crate::lexical::collect_dictionary_candidates(text, &ctx.morphemes, &formation)?;
    crate::lexical::add_morphology_candidates(&mut dictionary_candidates, &morphology);
    let grammar = crate::grammar::collect_functional_candidates(&source.tokens, &ctx.morphemes)?;
    let expression = crate::expression::empty();
    let projection = crate::projection::from_layers(&grammar, &expression);
    Ok(PreL9Assembly {
        id: ctx.id,
        text: text.into(),
        characters: ctx.characters,
        preparation: prepared.mapping.clone(),
        author_ruby: prepared.annotations.clone(),
        source,
        routing,
        ruby_validations: ctx.ruby_validations,
        morphemes: ctx.morphemes,
        gaps: ctx.gaps,
        structure: ctx.structure,
        formation,
        bunsetsu,
        clause,
        dictionary_candidates,
        grammar,
        expression,
        projection,
        morphology,
        phrase,
        source_alignment,
        structure_diagnostics: ctx.structure_diagnostics,
        provider_token_alignments: ctx.provider_token_alignments,
        external_sources: complete_sources.to_vec(),
        structure_graph: ctx.structure_graph,
    })
}

impl PreL9Assembly {
    /// 从尚未执行 L10 `apply_voice` 覆写的 `PreL9Assembly` 提取可缓存的 `LayerB1Base`。
    pub fn snapshot_layer_b1(
        &self,
        l7_sentences: &[crate::disambiguation::SentenceInput],
        l7_decisions: &[crate::disambiguation::DecisionRecord],
    ) -> LayerB1Base {
        LayerB1Base {
            schema: LAYER_B1_SCHEMA.into(),
            text: self.text.clone(),
            source_tokens: self.source.tokens.clone(),
            morphemes: self.morphemes.clone(),
            base_morphology: self.morphology.clone(),
            phrase: self.phrase.clone(),
            l9_alignment: self.source_alignment.to_l9_compact(),
            l7_sentences: l7_sentences.to_vec(),
            l7_decisions: l7_decisions.to_vec(),
            has_external_sources: !self.external_sources.is_empty(),
        }
    }
}

/// 执行 L0–L7 全套纯结构、词法、对齐与词典候选装配，返回 `PreL9Assembly` 与可继续推进的 L7/L10 `Pipeline`。
pub fn assemble_pre_l9<'a>(
    prepared: &PreparedText,
    mut source: SourceAnalysis,
    routing: RegisterRouting,
    external: &[crate::syntax::SyntaxArtifact],
    complete_sources: &[crate::external::SourceArtifact],
    engine: &'a mut dyn crate::disambiguation::DisambiguationEngine,
) -> Result<(PreL9Assembly, crate::disambiguation::Pipeline<'a>), String> {
    crate::dialect_preprocess::normalize_source_analysis(&mut source);
    let ctx = compute_structure_context(prepared, &source, external, complete_sources)?;
    let source_alignment =
        crate::source_alignment::SourceAlignmentIndex::build(&ctx.morphemes, complete_sources);
    let morphology = crate::morphology::collect_with_alignment(
        &source.tokens,
        &ctx.morphemes,
        complete_sources,
        &source_alignment,
    )?;
    let mut pipeline = crate::disambiguation::Pipeline::new(engine);
    let phrase = crate::phrase::analyze_with_pipeline(
        &prepared.text,
        &source.tokens,
        &ctx.morphemes,
        &morphology,
        &source_alignment,
        &mut pipeline,
    );
    let assembly = build_pre_l9_assembly(
        ctx,
        prepared,
        source,
        routing,
        complete_sources,
        morphology,
        phrase,
        source_alignment,
    )?;
    Ok((assembly, pipeline))
}

/// 复用已缓存的 `LayerB1Base` 跳过 L4 与 L7，快速装配完整阅读器 `PreL9Assembly`。
pub fn assemble_pre_l9_from_b1<'a>(
    prepared: &PreparedText,
    mut source: SourceAnalysis,
    routing: RegisterRouting,
    external: &[crate::syntax::SyntaxArtifact],
    complete_sources: &[crate::external::SourceArtifact],
    b1: &LayerB1Base,
    engine: &'a mut dyn crate::disambiguation::DisambiguationEngine,
) -> Result<(PreL9Assembly, crate::disambiguation::Pipeline<'a>), String> {
    crate::dialect_preprocess::normalize_source_analysis(&mut source);
    let ctx = compute_structure_context(prepared, &source, external, complete_sources)?;
    let pipeline = crate::disambiguation::Pipeline::from_l7_snapshot(
        engine,
        b1.l7_sentences.clone(),
        b1.l7_decisions.clone(),
    );
    let assembly = build_pre_l9_assembly(
        ctx,
        prepared,
        source,
        routing,
        complete_sources,
        b1.base_morphology.clone(),
        b1.phrase.clone(),
        b1.l9_alignment.clone(),
    )?;
    Ok((assembly, pipeline))
}
