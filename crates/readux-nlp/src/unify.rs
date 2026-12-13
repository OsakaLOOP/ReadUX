use crate::model::*;
use crate::prepare::PreparedText;
use crate::ruby::validate_ruby;
use crate::structure::StructureProvider;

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
    let mut gaps = Vec::new();
    let mut morphemes = Vec::new();
    let mut end = 0;
    for token in &source.tokens {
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
