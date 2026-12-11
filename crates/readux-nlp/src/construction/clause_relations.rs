//! L9 统一复句逻辑关系投影构建。

use super::{context::EvalContext, schema::*};
use crate::phrase::{AnalysisStatus, ClauseKind, UdPos};
use std::collections::HashSet;

/// 构建统一复句逻辑关系层（整合 L9 G2/G4 构式与 L4 基础接续助词的形式化多义细化）。
pub(super) fn build_clause_relations(
    ctx: &EvalContext,
    occurrences: &[ConstructionOccurrence],
) -> Vec<ClauseRelationRef> {
    let mut relations = Vec::new();
    let mut covered_sub_clauses: HashSet<String> = HashSet::new();

    // 1. 收集所有已命中且未被覆盖的带复句逻辑标签的 L9 构式（G2 / G4）
    for occ in occurrences {
        if occ.superseded_by_occurrence_id.is_some() {
            continue;
        }
        let Some(kind) = occ.clause_relation_kind else {
            continue;
        };
        let sub_clause_id = occ
            .morpheme_indices
            .first()
            .and_then(|&m| ctx.morpheme_to_clause[m])
            .map(|ci| ctx.phrase.clauses[ci].id.clone());
        let host_clause_id = occ
            .morpheme_indices
            .last()
            .and_then(|&m| ctx.host_clause_for_morpheme(m))
            .map(|ci| ctx.phrase.clauses[ci].id.clone());
        let host_head_m = host_clause_id
            .as_deref()
            .and_then(|cid| ctx.clause_by_id.get(cid).copied())
            .and_then(|ci| ctx.bunsetsu_by_id.get(&ctx.phrase.clauses[ci].head_bunsetsu_id).copied())
            .and_then(|bi| ctx.phrase.bunsetsu[bi].head_morpheme_indices.first().copied());
        let sub_ends_at_quotative = sub_clause_id
            .as_deref()
            .and_then(|cid| ctx.clause_by_id.get(cid).copied())
            .is_some_and(|ci| {
                ctx.phrase.clauses[ci].kind == ClauseKind::ComplementQuote
                    || ctx.bunsetsu_by_id.get(&ctx.phrase.clauses[ci].head_bunsetsu_id).is_some_and(|&bi| {
                        ctx.phrase.bunsetsu[bi]
                            .morpheme_indices
                            .iter()
                            .any(|&m| ctx.is_quotative_break(m))
                    })
            })
            || occ.morpheme_indices.last().is_some_and(|&m| {
                ctx.morpheme_to_bunsetsu[m].is_some_and(|bi| {
                    ctx.phrase.bunsetsu[bi]
                        .morpheme_indices
                        .iter()
                        .any(|&bm| bm >= m && ctx.is_quotative_break(bm))
                })
            });
        if let (Some(&occ_last_m), Some(hm)) = (occ.morpheme_indices.last(), host_head_m) {
            if ctx.crosses_quotative_break(occ_last_m, hm) {
                continue;
            }
        } else if host_clause_id.is_none() && sub_ends_at_quotative {
            continue;
        }
        let host_range = occ
            .slots
            .iter()
            .find(|s| s.role == "host_clause")
            .map(|s| s.char_range)
            .or_else(|| {
                host_clause_id
                    .as_deref()
                    .and_then(|cid| ctx.clause_by_id.get(cid).copied())
                    .and_then(|ci| ctx.bunsetsu_by_id.get(&ctx.phrase.clauses[ci].head_bunsetsu_id).copied())
                    .map(|bi| ctx.phrase.bunsetsu[bi].char_range)
            });
        let sub_range = occ
            .slots
            .iter()
            .find(|s| s.name == "antecedent")
            .map(|s| s.char_range)
            .or(Some(occ.full_span_range));
        if let Some(scid) = &sub_clause_id {
            covered_sub_clauses.insert(scid.clone());
        }
        let marker_range = occ.skeleton_ranges[0];
        relations.push(ClauseRelationRef {
            id: format!("crel:const:{}", occ.id),
            source: "construction".into(),
            kind,
            role_label: occ
                .refined_role
                .clone()
                .unwrap_or_else(|| kind.zh_label().into()),
            status: occ.status,
            candidate_kinds: Vec::new(),
            sub_clause_id,
            host_clause_id,
            marker_surface: occ.actual_surface.clone(),
            marker_range,
            sub_range,
            host_range,
            occurrence_id: Some(occ.id.clone()),
            evidence: vec![format!("construction:{}", occ.rule_id)],
        });
    }

    // 2. 对未被 L9 覆盖的 L7 状语小句执行 L4 基础接续助词的形式化复句语义细化
    for cl in &ctx.phrase.clauses {
        if cl.kind != ClauseKind::Adverbial || covered_sub_clauses.contains(&cl.id) {
            continue;
        }
        let Some(&head_bi) = ctx.bunsetsu_by_id.get(&cl.head_bunsetsu_id) else {
            continue;
        };
        let hb = &ctx.phrase.bunsetsu[head_bi];
        if hb.morpheme_indices.iter().any(|&m| ctx.is_quotative_break(m)) {
            continue;
        }
        let host_clause_id = cl.parent_clause_id.clone();
        let host_head_b = host_clause_id
            .as_deref()
            .and_then(|pid| ctx.clause_by_id.get(pid).copied())
            .and_then(|pci| ctx.bunsetsu_by_id.get(&ctx.phrase.clauses[pci].head_bunsetsu_id).copied());
        let host_past = host_head_b.is_some_and(|bi| ctx.bunsetsu_has_past(bi));
        let host_lemma = host_head_b
            .and_then(|bi| ctx.phrase.bunsetsu[bi].head_morpheme_indices.first().copied())
            .map(|m| ctx.primary_lemma(m))
            .unwrap_or_default();

        // 检测小句主辞末尾的 L4 接续算子或显式接续助词
        let mut detected: Option<(ClauseRelationKind, &'static str, AnalysisStatus, Vec<ClauseRelationKind>, String, [usize; 2])> = None;

        // 优先检测「ても／でも」让步条件
        let clean_ms: Vec<usize> = hb
            .morpheme_indices
            .iter()
            .copied()
            .filter(|&m| !ctx.is_punct_or_comma(m))
            .collect();
        if clean_ms.len() >= 2 {
            let last = clean_ms[clean_ms.len() - 1];
            let prev = clean_ms[clean_ms.len() - 2];
            if matches!(ctx.morphemes[prev].surface.as_str(), "て" | "で")
                && ctx.morphemes[last].surface == "も"
            {
                let mr = [ctx.morphemes[prev].char_range[0], ctx.morphemes[last].char_range[1]];
                detected = Some((
                    ClauseRelationKind::Concessive,
                    "让步条件",
                    AnalysisStatus::Observed,
                    Vec::new(),
                    ctx.slice(mr),
                    mr,
                ));
            } else if ctx.morphemes[last].surface == "し" && ctx.pos_major(last) == "助詞" {
                let mr = ctx.morphemes[last].char_range;
                detected = Some((
                    ClauseRelationKind::ContrastParallel,
                    "理由并列",
                    AnalysisStatus::Observed,
                    Vec::new(),
                    "し".into(),
                    mr,
                ));
            }
        }

        if detected.is_none() {
            let find_op = |kinds: &[&str]| -> Option<(String, [usize; 2])> {
                for &m in hb.morpheme_indices.iter().rev() {
                    for (op_id, k, _) in &ctx.morpheme_l4_ops[m] {
                        if kinds.iter().any(|tk| tk == k) {
                            let (r, s) = ctx
                                .find_operator_span(op_id)
                                .unwrap_or((ctx.morphemes[m].char_range, ctx.morphemes[m].surface.clone()));
                            return Some((s, r));
                        }
                    }
                }
                None
            };

            if let Some((s, r)) = find_op(&["to_condition", "tara_condition"]) {
                if host_past {
                    detected = Some((
                        ClauseRelationKind::Discovery,
                        "既定发现",
                        AnalysisStatus::Observed,
                        vec![ClauseRelationKind::Conditional],
                        s,
                        r,
                    ));
                } else {
                    detected = Some((
                        ClauseRelationKind::Conditional,
                        "条件接续",
                        AnalysisStatus::Observed,
                        Vec::new(),
                        s,
                        r,
                    ));
                }
            } else if let Some((s, r)) = find_op(&["nagara_connection"]) {
                let has_mo = clean_ms
                    .last()
                    .is_some_and(|&m| ctx.morphemes[m].surface == "も");
                let is_nom_or_adj = hb.head_identity.ud_pos.is_nominal()
                    || hb.head_identity.ud_pos == UdPos::Adj;
                if has_mo || is_nom_or_adj {
                    detected = Some((
                        ClauseRelationKind::Concessive,
                        "逆接让步",
                        AnalysisStatus::Observed,
                        Vec::new(),
                        s,
                        r,
                    ));
                } else {
                    detected = Some((
                        ClauseRelationKind::ProportionalConcomitant,
                        "同时伴随",
                        AnalysisStatus::Observed,
                        Vec::new(),
                        s,
                        r,
                    ));
                }
            } else if let Some((s, r)) = find_op(&["noni_connection"]) {
                let is_purpose_host = matches!(
                    host_lemma.as_str(),
                    "使う" | "用いる" | "役立つ" | "便利" | "必要" | "十分" | "かかる" | "要る" | "適する" | "向く" | "良い" | "いい"
                );
                if is_purpose_host {
                    detected = Some((
                        ClauseRelationKind::Purpose,
                        "用途基准",
                        AnalysisStatus::Observed,
                        vec![ClauseRelationKind::Concessive],
                        s,
                        r,
                    ));
                } else {
                    detected = Some((
                        ClauseRelationKind::Concessive,
                        "逆接落差",
                        AnalysisStatus::Observed,
                        Vec::new(),
                        s,
                        r,
                    ));
                }
            } else if let Some((s, r)) = find_op(&["kara_connection", "node_connection"]) {
                detected = Some((
                    ClauseRelationKind::Causal,
                    "原因理由",
                    AnalysisStatus::Observed,
                    Vec::new(),
                    s,
                    r,
                ));
            } else if let Some((s, r)) = find_op(&[
                "ba_connection",
                "nara_condition",
                "tewa_condition",
                "negative_ba",
                "negative_tewa",
                "negative_to",
            ]) {
                detected = Some((
                    ClauseRelationKind::Conditional,
                    "条件接续",
                    AnalysisStatus::Observed,
                    Vec::new(),
                    s,
                    r,
                ));
            } else if let Some((s, r)) =
                find_op(&["ga_connection", "kedo_connection", "keredomo_connection"])
            {
                detected = Some((
                    ClauseRelationKind::Concessive,
                    "逆接转折",
                    AnalysisStatus::Candidate,
                    vec![ClauseRelationKind::ContrastParallel],
                    s,
                    r,
                ));
            } else if let Some((s, r)) = find_op(&["negative_de", "negative_zuni"]) {
                detected = Some((
                    ClauseRelationKind::MannerState,
                    "否定付带",
                    AnalysisStatus::Observed,
                    Vec::new(),
                    s,
                    r,
                ));
            } else if let Some((s, r)) = find_op(&["tsutsu_connection"]) {
                let has_mo = clean_ms
                    .last()
                    .is_some_and(|&m| ctx.morphemes[m].surface == "も");
                let (k, lbl) = if has_mo {
                    (ClauseRelationKind::Concessive, "逆接让步")
                } else {
                    (ClauseRelationKind::ProportionalConcomitant, "伴随持续")
                };
                detected = Some((k, lbl, AnalysisStatus::Observed, Vec::new(), s, r));
            }
        }

        if let Some((kind, role_label, status, candidate_kinds, marker_surface, marker_range)) =
            detected
        {
            let sub_range = cl.text_ranges.first().copied();
            let host_range = host_head_b.map(|bi| ctx.phrase.bunsetsu[bi].char_range);
            relations.push(ClauseRelationRef {
                id: format!("crel:l4:{}:{}:{}", cl.id, marker_range[0], marker_range[1]),
                source: "l4_connective".into(),
                kind,
                role_label: role_label.into(),
                status,
                candidate_kinds,
                sub_clause_id: Some(cl.id.clone()),
                host_clause_id,
                marker_surface,
                marker_range,
                sub_range,
                host_range,
                occurrence_id: None,
                evidence: vec![format!("l4_clause_refinement:{role_label}")],
            });
        }
    }

    relations
}

