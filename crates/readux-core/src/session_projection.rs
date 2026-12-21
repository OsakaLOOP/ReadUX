//! 会话输出裁剪投影：供桌面端 `document_session` 与浏览器端 `readux-wasm` 共用，
//! 清理主阅读器未消费的冗余词法列、全量结构图与外部全量节点，降低序列化与传输载荷。

use crate::dictionary::targets::LookupTargetGroup;
use readux_construction::model::UnifiedDocument;

/// 裁剪 `LookupTargetGroup` 中主阅读器无需直接消费的候选列表、证据链与 `matrix_request` 详情。
pub fn project_lookup_group(group: &LookupTargetGroup) -> LookupTargetGroup {
    let mut slim = group.clone();
    slim.candidate_targets.clear();
    for target in slim
        .outer_targets
        .iter_mut()
        .chain(slim.inner_targets.iter_mut())
    {
        target.pos_evidence.clear();
        target.metadata_hints.clear();
        if let Some(mr) = target.matrix_request.as_mut() {
            mr.lookup_forms.clear();
            mr.reading_constraints.clear();
            mr.pos_constraints = None;
            mr.metadata_entry_ids.clear();
            mr.source_evidence.clear();
            mr.dictionary_order.clear();
        }
    }
    slim
}

/// WASM 会话专用裁剪投影：保留 `matrix_request.pos_constraints`，以便浏览器缓存单元水合后
/// 直接复用 `target.lookup_forms` 与 `pos_constraints` 重建完整查词请求，无需整单元重分析。
pub fn project_wasm_lookup_group(group: &LookupTargetGroup) -> LookupTargetGroup {
    let mut slim = project_lookup_group(group);
    for (dst, src) in slim
        .outer_targets
        .iter_mut()
        .zip(group.outer_targets.iter())
        .chain(
            slim.inner_targets
                .iter_mut()
                .zip(group.inner_targets.iter()),
        )
    {
        if let (Some(dst_mr), Some(src_mr)) =
            (dst.matrix_request.as_mut(), src.matrix_request.as_ref())
        {
            dst_mr.pos_constraints = src_mr.pos_constraints.clone();
        }
    }
    slim
}

/// 裁剪 `UnifiedDocument` 中主阅读器未消费的 27 列中文 `fields`、`structure_graph`、
/// `dictionary_candidates`、`projection`、旧 `bunsetsu`/`clause`/`structure`、`preparation` 原文副本及外部全量节点，
/// 保留前端所需的 `cType`/`cForm`、`formation.word`、`morphology`、`phrase` 与 `external_sources` 摘要。
pub fn project_session_document(doc: &UnifiedDocument) -> UnifiedDocument {
    let mut slim = doc.clone();
    for token in &mut slim.source.tokens {
        token.raw_feature.clear();
        token.fields.retain(|f| f.index == 4 || f.index == 5);
        for f in &mut token.fields {
            f.label.clear();
        }
    }
    slim.preparation.source_text.clear();
    slim.preparation.origins.clear();
    slim.preparation.removed.clear();
    slim.structure_diagnostics.clear();
    slim.dictionary_candidates.candidates.clear();
    slim.projection.targets.clear();
    slim.bunsetsu.nodes.clear();
    slim.bunsetsu.conflict_groups.clear();
    slim.clause.sentences.clear();
    slim.clause.clauses.clear();
    slim.clause.conflicts.clear();
    slim.formation.conflicts.clear();
    slim.formation.nodes.retain(|n| n.word.is_some());
    for node in &mut slim.formation.nodes {
        node.evidence.clear();
    }
    slim.grammar.occurrences.clear();
    for chain in &mut slim.morphology.chains {
        chain.source_evidence.clear();
        chain.query_forms.clear();
        chain.evidence.clear();
    }
    slim.structure_graph.entities.clear();
    slim.structure_graph.relations.clear();
    slim.structure_graph.candidates.clear();
    slim.provider_token_alignments.clear();
    slim.structure.compounds.clear();
    slim.structure.bunsetsu.clear();
    slim.structure.sentences.clear();
    slim.structure.clauses.clear();
    slim.construction.diagnostics.clear();
    slim.disambiguation.sentences.clear();
    slim.disambiguation.decisions.clear();
    for ext in &mut slim.external_sources {
        ext.normalized_text.clear();
        ext.normalization_map.clear();
        ext.deleted_ranges.clear();
        ext.nodes.clear();
        ext.relations.clear();
    }
    slim
}
