//! L9 Pass 3：G4 非连续呼应与对称框架匹配器。

use super::{
    context::{evaluate_branch_rules, EvalContext, RawCandidate},
    inflection::evaluate_construction_inflection,
    schema::*,
};
use crate::phrase::UdPos;
use std::collections::{BTreeSet, HashSet};

pub(super) fn run_correlative_pass(
    ctx: &EvalContext,
    cat: &CompiledCatalog,
    prior_occurrences: &[ConstructionOccurrence],
    diagnostics: &mut Vec<ConstructionDiagnostic>,
) -> Vec<RawCandidate> {
    let mut results = Vec::new();
    for &rule_idx in &cat.correlative_rules {
        let rule = &cat.rules[rule_idx];
        let MatcherSpec::Correlative {
            mode,
            head_lemmas,
            head_particles,
            head_rule_ids,
            head_l4_operators,
            head_following_sequences,
            focus_particles,
            sibling_particles,
            tail_particles,
            tail_rule_ids,
            tail_l4_operators,
            tail_forms,
            tail_following_surfaces,
            require_same_lemma,
            max_clause_hops,
            supersedes_tail,
            supersedes_head,
            supersedes_both,
            supersedes_tail_rule_ids,
            head,
            tail,
            relation,
            supersedes,
            ..
        } = &rule.matcher
        else {
            continue;
        };

        match mode.as_str() {
            "advmod_to_tail" => {
                // 扫描副词头槽（如 必ずしも / 必ず / 決して / 一向）
                for m_idx in 0..ctx.morphemes.len() {
                    let cands = ctx.lemma_candidates(m_idx);
                    if !head_lemmas.iter().any(|hl| cands.iter().any(|c| c == hl)) {
                        continue;
                    }
                    // 扩展可选「しも」「に」（如 必ず + しも、一向 + に）
                    let mut head_end = m_idx;
                    if head_end + 1 < ctx.morphemes.len()
                        && matches!(ctx.morphemes[head_end + 1].surface.as_str(), "しも" | "に")
                    {
                        head_end += 1;
                    }
                    let head_range = [
                        ctx.morphemes[m_idx].char_range[0],
                        ctx.morphemes[head_end].char_range[1],
                    ];
                    let head_ms: Vec<usize> = (m_idx..=head_end).collect();

                    // 优先 1：匹配同引号域、max_clause_hops 内且位于右侧的 Pass 1/2 尾构式
                    let mut matched_tail = false;
                    if !tail_rule_ids.is_empty() {
                        let tail_occ = prior_occurrences.iter().find(|occ| {
                            tail_rule_ids.contains(&occ.rule_id)
                                && occ.skeleton_ranges[0][0] > head_range[1]
                                && occ
                                    .morpheme_indices
                                    .first()
                                    .and_then(|&tm| ctx.clause_hops(m_idx, tm))
                                    .is_some_and(|h| h <= *max_clause_hops)
                        });
                        if let Some(tocc) = tail_occ {
                            let tail_range = tocc.skeleton_ranges[0];
                            let mid_range = [head_range[1], tail_range[0]];
                            let mut supersedes = Vec::new();
                            if *supersedes_tail {
                                supersedes.push(tocc.id.clone());
                            }
                            let cand = build_correlative_candidate(
                                ctx,
                                rule,
                                head_range,
                                &head_ms,
                                tail_range,
                                &tocc.morpheme_indices,
                                Some(mid_range),
                                vec![tocc.id.clone()],
                                supersedes,
                                vec![
                                    format!("pass:{}", rule.pass.short_label()),
                                    format!("advmod_head:{}", ctx.slice(head_range)),
                                    format!("pass1_tail:{}", tocc.rule_id),
                                ],
                                diagnostics,
                            );
                            results.push(cand);
                            matched_tail = true;
                        }
                    }

                    // 优先 2：沿 UD advmod 目标及其 1 跳父谓语链定位带指定 L4 算子的谓语
                    if !matched_tail && !tail_l4_operators.is_empty() {
                        if let Some(pred_b_idx) =
                            find_advmod_target_predicate(ctx, m_idx, tail_l4_operators, *max_clause_hops)
                        {
                            let pb = &ctx.phrase.bunsetsu[pred_b_idx];
                            let tail_ms = clean_endpoint_morphemes(ctx, &pb.morpheme_indices);
                            if !tail_ms.is_empty() {
                                let tail_range = [
                                    ctx.morphemes[*tail_ms.first().unwrap()].char_range[0],
                                    ctx.morphemes[*tail_ms.last().unwrap()].char_range[1],
                                ];
                                let mid_range = [head_range[1], tail_range[0]];
                                let cand = build_correlative_candidate(
                                    ctx,
                                    rule,
                                    head_range,
                                    &head_ms,
                                    tail_range,
                                    &tail_ms,
                                    Some(mid_range),
                                    Vec::new(),
                                    Vec::new(),
                                    vec![
                                        format!("pass:{}", rule.pass.short_label()),
                                        format!("advmod_ud_target:{}", ctx.slice(tail_range)),
                                    ],
                                    diagnostics,
                                );
                                results.push(cand);
                            }
                        }
                    }
                }
            }
            "focus_particle_to_predicate" => {
                // 如 Nしか〜ない
                for m_idx in 0..ctx.morphemes.len() {
                    if !focus_particles
                        .iter()
                        .any(|fp| fp == &ctx.morphemes[m_idx].surface)
                    {
                        continue;
                    }
                    let Some(arg_b_idx) = ctx.morpheme_to_bunsetsu[m_idx] else {
                        continue;
                    };
                    let arg_b = &ctx.phrase.bunsetsu[arg_b_idx];
                    // 排除 L4 动词「しかない」（前接动词终结形且紧接「ない」）
                    if m_idx + 1 < ctx.morphemes.len()
                        && ctx.morphemes[m_idx + 1].surface == "ない"
                        && m_idx > 0
                        && ctx.ud_pos(m_idx - 1) == Some(UdPos::Verb)
                    {
                        continue;
                    }
                    let Some(pred_b_idx) = arg_b
                        .dep_target_bunsetsu_id
                        .as_deref()
                        .and_then(|id| ctx.bunsetsu_by_id.get(id).copied())
                        .filter(|&cand_bi| {
                            ctx.phrase.bunsetsu[cand_bi]
                                .head_morpheme_indices
                                .first()
                                .is_some_and(|&pm| {
                                    ctx.same_quote_scope(m_idx, pm)
                                        && ctx.same_logical_sentence(m_idx, pm)
                                        && !ctx.crosses_quotative_break(m_idx, pm)
                                })
                        })
                        .or_else(|| {
                            if ctx.alignment.has_ginza {
                                return None;
                            }
                            let hi = (arg_b_idx + 5).min(ctx.phrase.bunsetsu.len());
                            for cand_bi in (arg_b_idx + 1)..hi {
                                let cb = &ctx.phrase.bunsetsu[cand_bi];
                                let Some(&cm) = cb.morpheme_indices.first() else {
                                    continue;
                                };
                                if !ctx.same_quote_scope(m_idx, cm)
                                    || !ctx.same_logical_sentence(m_idx, cm)
                                {
                                    break;
                                }
                                if cb.is_predicate
                                    && tail_l4_operators
                                        .iter()
                                        .any(|op| ctx.bunsetsu_has_l4_operator(cand_bi, op))
                                {
                                    return Some(cand_bi);
                                }
                            }
                            None
                        })
                    else {
                        continue;
                    };
                    if !tail_l4_operators
                        .iter()
                        .any(|op| ctx.bunsetsu_has_l4_operator(pred_b_idx, op))
                    {
                        continue;
                    }
                    let pb = &ctx.phrase.bunsetsu[pred_b_idx];
                    let head_ms = clean_endpoint_morphemes(ctx, &arg_b.morpheme_indices);
                    let tail_ms = clean_endpoint_morphemes(ctx, &pb.morpheme_indices);
                    if head_ms.is_empty() || tail_ms.is_empty() {
                        continue;
                    }
                    let head_range = [
                        ctx.morphemes[*head_ms.first().unwrap()].char_range[0],
                        ctx.morphemes[*head_ms.last().unwrap()].char_range[1],
                    ];
                    let tail_range = [
                        ctx.morphemes[*tail_ms.first().unwrap()].char_range[0],
                        ctx.morphemes[*tail_ms.last().unwrap()].char_range[1],
                    ];
                    let cand = build_correlative_candidate(
                        ctx,
                        rule,
                        head_range,
                        &head_ms,
                        tail_range,
                        &tail_ms,
                        None,
                        Vec::new(),
                        Vec::new(),
                        vec![
                            format!("pass:{}", rule.pass.short_label()),
                            format!("focus_particle:{} -> pred:{}", ctx.slice(head_range), ctx.slice(tail_range)),
                        ],
                        diagnostics,
                    );
                    results.push(cand);
                }
            }
            "wh_to_concessive_tail" => {
                // 如 どんな(に)〜(よ)うと / いくら〜ても
                for m_idx in 0..ctx.morphemes.len() {
                    let cands = ctx.lemma_candidates(m_idx);
                    if !head_lemmas.iter().any(|hl| cands.iter().any(|c| c == hl)) {
                        continue;
                    }
                    let mut head_end = m_idx;
                    if head_end + 1 < ctx.morphemes.len()
                        && ctx.morphemes[head_end + 1].surface == "に"
                        && ctx.morphemes[m_idx].surface == "どんな"
                    {
                        head_end += 1;
                    }
                    let head_range = [
                        ctx.morphemes[m_idx].char_range[0],
                        ctx.morphemes[head_end].char_range[1],
                    ];
                    let head_ms: Vec<usize> = (m_idx..=head_end).collect();

                    // 在同一 QuoteScope 且 max_clause_hops 内向右侧寻找 volitional+と 或谓语+ても
                    for t_idx in (head_end + 2)..ctx.morphemes.len() {
                        if ctx.is_hard_punct(t_idx) {
                            break;
                        }
                        if !ctx.clause_hops(m_idx, t_idx).is_some_and(|h| h <= *max_clause_hops) {
                            continue;
                        }
                        let is_vol_to = tail_forms.iter().any(|f| f == "volitional_to")
                            && (ctx.has_l4_operator(t_idx, "volitional")
                                || ctx.unidic_cform(t_idx).starts_with("意志推量形"))
                            && t_idx + 1 < ctx.morphemes.len()
                            && ctx.morphemes[t_idx + 1].surface == "と";
                        let is_temo = tail_forms.iter().any(|f| f == "temo")
                            && matches!(ctx.morphemes[t_idx].surface.as_str(), "て" | "で")
                            && t_idx + 1 < ctx.morphemes.len()
                            && ctx.morphemes[t_idx + 1].surface == "も"
                            && ctx.morpheme_to_bunsetsu[t_idx]
                                .is_some_and(|bi| ctx.phrase.bunsetsu[bi].is_predicate);
                        if is_vol_to || is_temo {
                            let tail_range = [
                                ctx.morphemes[t_idx].char_range[0],
                                ctx.morphemes[t_idx + 1].char_range[1],
                            ];
                            let tail_ms = vec![t_idx, t_idx + 1];
                            let cand = build_correlative_candidate(
                                ctx,
                                rule,
                                head_range,
                                &head_ms,
                                tail_range,
                                &tail_ms,
                                None,
                                Vec::new(),
                                Vec::new(),
                                vec![
                                    format!("pass:{}", rule.pass.short_label()),
                                    format!("wh_correlative:{} ... {}", ctx.slice(head_range), ctx.slice(tail_range)),
                                ],
                                diagnostics,
                            );
                            results.push(cand);
                            break;
                        }
                    }
                }
            }
            "construction_to_sibling_particle" => {
                // 如 だけでなく〜も
                for h_occ in prior_occurrences {
                    if !head_rule_ids.contains(&h_occ.rule_id) {
                        continue;
                    }
                    let Some(&hm) = h_occ.morpheme_indices.last() else {
                        continue;
                    };
                    // 向后寻找兄弟小句中的「も」
                    for m_idx in (hm + 1)..ctx.morphemes.len() {
                        if ctx.is_hard_punct(m_idx) {
                            break;
                        }
                        if !sibling_particles
                            .iter()
                            .any(|sp| sp == &ctx.morphemes[m_idx].surface)
                        {
                            continue;
                        }
                        if ctx.pos_major(m_idx) != "助詞" {
                            continue;
                        }
                        if !ctx.clause_hops(hm, m_idx).is_some_and(|h| h <= *max_clause_hops) {
                            continue;
                        }
                        let tail_ms = if let Some(bi) = ctx.morpheme_to_bunsetsu[m_idx] {
                            ctx.phrase.bunsetsu[bi]
                                .morpheme_indices
                                .iter()
                                .copied()
                                .filter(|&m| !ctx.is_punct_or_comma(m))
                                .collect()
                        } else {
                            vec![m_idx]
                        };
                        let tail_range = [
                            ctx.morphemes[*tail_ms.first().unwrap()].char_range[0],
                            ctx.morphemes[*tail_ms.last().unwrap()].char_range[1],
                        ];
                        let mut supersedes = Vec::new();
                        if *supersedes_head {
                            supersedes.push(h_occ.id.clone());
                        }
                        let cand = build_correlative_candidate(
                            ctx,
                            rule,
                            h_occ.full_span_range,
                            &h_occ.morpheme_indices,
                            tail_range,
                            &tail_ms,
                            None,
                            vec![h_occ.id.clone()],
                            supersedes,
                            vec![
                                format!("pass:{}", rule.pass.short_label()),
                                format!("pass1_head:{} + sibling_particle:{}", h_occ.rule_id, ctx.slice(tail_range)),
                            ],
                            diagnostics,
                        );
                        results.push(cand);
                        break;
                    }
                }
            }
            "paired_constructions" => {
                // 如 にせよ〜にせよ，或异类构式对（当 tail_rule_ids 与 head_rule_ids 不同时）
                let same_pool = tail_rule_ids.is_empty() || tail_rule_ids == head_rule_ids;
                let head_occs: Vec<&ConstructionOccurrence> = prior_occurrences
                    .iter()
                    .filter(|o| head_rule_ids.contains(&o.rule_id))
                    .collect();
                let tail_occs: Vec<&ConstructionOccurrence> = if same_pool {
                    head_occs.clone()
                } else {
                    prior_occurrences
                        .iter()
                        .filter(|o| tail_rule_ids.contains(&o.rule_id))
                        .collect()
                };
                let mut used_head: HashSet<String> = HashSet::new();
                let mut used_tail: HashSet<String> = HashSet::new();
                for a in &head_occs {
                    if used_head.contains(&a.id) {
                        continue;
                    }
                    let Some(&am) = a.morpheme_indices.first() else {
                        continue;
                    };
                    for b in &tail_occs {
                        if a.id == b.id
                            || used_tail.contains(&b.id)
                            || b.skeleton_ranges[0][0] <= a.skeleton_ranges[0][0]
                        {
                            continue;
                        }
                        let Some(&bm) = b.morpheme_indices.first() else {
                            continue;
                        };
                        if ctx.clause_hops(am, bm).is_some_and(|h| h <= *max_clause_hops) {
                            let mut supersedes = Vec::new();
                            if *supersedes_both {
                                supersedes.push(a.id.clone());
                                supersedes.push(b.id.clone());
                            } else {
                                if *supersedes_head {
                                    supersedes.push(a.id.clone());
                                }
                                if *supersedes_tail {
                                    supersedes.push(b.id.clone());
                                }
                            }
                            let cand = build_correlative_candidate(
                                ctx,
                                rule,
                                a.full_span_range,
                                &a.morpheme_indices,
                                b.full_span_range,
                                &b.morpheme_indices,
                                None,
                                vec![a.id.clone(), b.id.clone()],
                                supersedes,
                                vec![
                                    format!("pass:{}", rule.pass.short_label()),
                                    format!("paired:{}+{}", a.rule_id, b.rule_id),
                                ],
                                diagnostics,
                            );
                            results.push(cand);
                            used_head.insert(a.id.clone());
                            used_tail.insert(b.id.clone());
                            if same_pool {
                                used_head.insert(b.id.clone());
                            }
                            break;
                        }
                    }
                }
            }
            "particle_to_construction" => {
                // 如 AからBにかけて
                for t_occ in prior_occurrences {
                    if !tail_rule_ids.contains(&t_occ.rule_id) {
                        continue;
                    }
                    let Some(&tm) = t_occ.morpheme_indices.first() else {
                        continue;
                    };
                    // 向左查找最近的「から」文节
                    let mut best_head: Option<(usize, usize)> = None;
                    for m_idx in (0..tm).rev() {
                        if ctx.is_hard_punct(m_idx) {
                            break;
                        }
                        if head_particles
                            .iter()
                            .any(|hp| hp == &ctx.morphemes[m_idx].surface)
                            && ctx.pos_major(m_idx) == "助詞"
                            && ctx.clause_hops(m_idx, tm).is_some_and(|h| h <= *max_clause_hops)
                        {
                            best_head = Some((m_idx, ctx.morpheme_to_bunsetsu[m_idx].unwrap_or(0)));
                            break;
                        }
                    }
                    if let Some((hm, bi)) = best_head {
                        let head_ms: Vec<usize> = ctx.phrase.bunsetsu[bi]
                            .morpheme_indices
                            .iter()
                            .copied()
                            .filter(|&m| !ctx.is_punct_or_comma(m))
                            .collect();
                        let head_range = if !head_ms.is_empty() {
                            [
                                ctx.morphemes[*head_ms.first().unwrap()].char_range[0],
                                ctx.morphemes[*head_ms.last().unwrap()].char_range[1],
                            ]
                        } else {
                            ctx.morphemes[hm].char_range
                        };
                        let mut supersedes = Vec::new();
                        if *supersedes_tail {
                            supersedes.push(t_occ.id.clone());
                        }
                        let cand = build_correlative_candidate(
                            ctx,
                            rule,
                            head_range,
                            &head_ms,
                            t_occ.full_span_range,
                            &t_occ.morpheme_indices,
                            None,
                            vec![t_occ.id.clone()],
                            supersedes,
                            vec![
                                format!("pass:{}", rule.pass.short_label()),
                                format!("range:{} -> {}", ctx.slice(head_range), t_occ.rule_id),
                            ],
                            diagnostics,
                        );
                        results.push(cand);
                    }
                }
            }
            "particle_pair_in_clause" => {
                // 如 秋から冬へと
                for m_idx in 0..ctx.morphemes.len() {
                    if !head_particles
                        .iter()
                        .any(|hp| hp == &ctx.morphemes[m_idx].surface)
                        || ctx.pos_major(m_idx) != "助詞"
                    {
                        continue;
                    }
                    let Some(hb) = ctx.morpheme_to_bunsetsu[m_idx] else {
                        continue;
                    };
                    for t_idx in (m_idx + 1)..ctx.morphemes.len() {
                        if ctx.is_punct_or_comma(t_idx) {
                            break;
                        }
                        let matched_tail_pt = tail_particles.iter().any(|tp| {
                            if tp == "へと" {
                                ctx.morphemes[t_idx].surface == "へ"
                                    && t_idx + 1 < ctx.morphemes.len()
                                    && ctx.morphemes[t_idx + 1].surface == "と"
                            } else {
                                ctx.morphemes[t_idx].surface == *tp
                            }
                        });
                        if matched_tail_pt
                            && ctx.clause_hops(m_idx, t_idx).is_some_and(|h| h <= *max_clause_hops)
                        {
                            let tb = ctx.morpheme_to_bunsetsu[t_idx].unwrap_or(hb);
                            let head_ms: Vec<usize> = ctx.phrase.bunsetsu[hb]
                                .morpheme_indices
                                .iter()
                                .copied()
                                .filter(|&m| !ctx.is_punct_or_comma(m))
                                .collect();
                            let tail_ms: Vec<usize> = ctx.phrase.bunsetsu[tb]
                                .morpheme_indices
                                .iter()
                                .copied()
                                .filter(|&m| !ctx.is_punct_or_comma(m))
                                .collect();
                            if head_ms.is_empty() || tail_ms.is_empty() {
                                continue;
                            }
                            let head_range = [
                                ctx.morphemes[*head_ms.first().unwrap()].char_range[0],
                                ctx.morphemes[*head_ms.last().unwrap()].char_range[1],
                            ];
                            let tail_range = [
                                ctx.morphemes[*tail_ms.first().unwrap()].char_range[0],
                                ctx.morphemes[*tail_ms.last().unwrap()].char_range[1],
                            ];
                            let cand = build_correlative_candidate(
                                ctx,
                                rule,
                                head_range,
                                &head_ms,
                                tail_range,
                                &tail_ms,
                                None,
                                Vec::new(),
                                Vec::new(),
                                vec![
                                    format!("pass:{}", rule.pass.short_label()),
                                    format!("particle_pair:{} -> {}", ctx.slice(head_range), ctx.slice(tail_range)),
                                ],
                                diagnostics,
                            );
                            results.push(cand);
                            break;
                        }
                    }
                }
            }
            "reduplicative_same_lemma" => {
                // 同词元重复框架：如 読めば読むほど、行くには行ったが、高いことは高いが、努力すればするほど
                let bunsetsu_has_suru_aux = |b: &crate::phrase::NormalizedBunsetsu| {
                    b.attachments.auxiliary_morpheme_indices.iter().any(|&m| {
                        matches!(
                            ctx.morphemes[m].lemma.as_deref(),
                            Some("為る" | "する")
                        )
                    }) || b.morpheme_indices.iter().any(|&m| {
                        matches!(
                            ctx.morphemes[m].lemma.as_deref(),
                            Some("為る" | "する")
                        )
                    })
                };
                for (hb_idx, hb) in ctx.phrase.bunsetsu.iter().enumerate() {
                    if !hb.is_predicate && head_following_sequences.is_empty() {
                        continue;
                    }
                    let Some(&hm) = hb.head_morpheme_indices.first() else {
                        continue;
                    };
                    let mut split_koto_bunsetsu: Option<usize> = None;
                    let head_ok = (!head_l4_operators.is_empty()
                        && head_l4_operators
                            .iter()
                            .any(|op| ctx.bunsetsu_has_l4_operator(hb_idx, op)))
                        || (!head_following_sequences.is_empty()
                            && bunsetsu_ends_with_sequence(ctx, hb_idx, head_following_sequences))
                        || (!head_following_sequences.is_empty()
                            && hb_idx + 1 < ctx.phrase.bunsetsu.len()
                            && hb.dep_target_bunsetsu_id.as_deref().is_none_or(|id| {
                                id == ctx.phrase.bunsetsu[hb_idx + 1].id
                            })
                            && {
                                let nb = &ctx.phrase.bunsetsu[hb_idx + 1];
                                let nb_ms = clean_endpoint_morphemes(ctx, &nb.morpheme_indices);
                                let matches_seq = head_following_sequences.iter().any(|seq| {
                                    nb_ms.len() == seq.len()
                                        && nb_ms
                                            .iter()
                                            .zip(seq.iter())
                                            .all(|(&m, s)| &ctx.morphemes[m].surface == s)
                                });
                                if matches_seq {
                                    split_koto_bunsetsu = Some(hb_idx + 1);
                                }
                                matches_seq
                            });
                    if !head_ok {
                        continue;
                    }
                    let head_lemma = ctx.primary_lemma(hm);
                    let head_has_suru = bunsetsu_has_suru_aux(hb);

                    for tb_idx in (hb_idx + 1)..ctx.phrase.bunsetsu.len() {
                        if Some(tb_idx) == split_koto_bunsetsu {
                            continue;
                        }
                        let tb = &ctx.phrase.bunsetsu[tb_idx];
                        if !tb.is_predicate {
                            continue;
                        }
                        let Some(&tm) = tb.head_morpheme_indices.first() else {
                            continue;
                        };
                        if !ctx.clause_hops(hm, tm).is_some_and(|h| h <= *max_clause_hops) {
                            continue;
                        }
                        let tail_lemma = ctx.primary_lemma(tm);
                        let tail_has_suru = bunsetsu_has_suru_aux(tb);
                        let lemma_ok = tail_lemma == head_lemma
                            || (head_has_suru && matches!(tail_lemma.as_str(), "する" | "為る"))
                            || (tail_has_suru && matches!(head_lemma.as_str(), "する" | "為る"));
                        if *require_same_lemma && !lemma_ok {
                            continue;
                        }
                        let tail_ok = (!tail_following_surfaces.is_empty()
                            && tb.morpheme_indices.iter().any(|&m| {
                                tail_following_surfaces
                                    .iter()
                                    .any(|s| s == &ctx.morphemes[m].surface)
                            }))
                            || (!tail_l4_operators.is_empty()
                                && tail_l4_operators
                                    .iter()
                                    .any(|op| ctx.bunsetsu_has_l4_operator(tb_idx, op)));
                        if !tail_ok {
                            continue;
                        }

                        let mut head_ms: Vec<usize> = hb
                            .morpheme_indices
                            .iter()
                            .copied()
                            .filter(|&m| !ctx.is_punct_or_comma(m))
                            .collect();
                        if let Some(kb_idx) = split_koto_bunsetsu {
                            head_ms.extend(
                                ctx.phrase.bunsetsu[kb_idx]
                                    .morpheme_indices
                                    .iter()
                                    .copied()
                                    .filter(|&m| !ctx.is_punct_or_comma(m)),
                            );
                        }
                        let tail_ms: Vec<usize> = tb
                            .morpheme_indices
                            .iter()
                            .copied()
                            .filter(|&m| !ctx.is_punct_or_comma(m))
                            .collect();
                        if head_ms.is_empty() || tail_ms.is_empty() {
                            continue;
                        }
                        let head_range = [
                            ctx.morphemes[*head_ms.first().unwrap()].char_range[0],
                            ctx.morphemes[*head_ms.last().unwrap()].char_range[1],
                        ];
                        let tail_range = [
                            ctx.morphemes[*tail_ms.first().unwrap()].char_range[0],
                            ctx.morphemes[*tail_ms.last().unwrap()].char_range[1],
                        ];

                        let mut supersedes = Vec::new();
                        if !supersedes_tail_rule_ids.is_empty() {
                            for p_occ in prior_occurrences {
                                if supersedes_tail_rule_ids.contains(&p_occ.rule_id)
                                    && p_occ.skeleton_ranges[0][0] >= tail_range[0]
                                    && p_occ.skeleton_ranges[0][1] <= tail_range[1]
                                {
                                    supersedes.push(p_occ.id.clone());
                                }
                            }
                        }

                        let cand = build_correlative_candidate(
                            ctx,
                            rule,
                            head_range,
                            &head_ms,
                            tail_range,
                            &tail_ms,
                            None,
                            supersedes.clone(),
                            supersedes,
                            vec![
                                format!("pass:{}", rule.pass.short_label()),
                                format!("same_lemma:{} ({} + {})", head_lemma, ctx.slice(head_range), ctx.slice(tail_range)),
                            ],
                            diagnostics,
                        );
                        results.push(cand);
                        break;
                    }
                }
            }
            "bi_anchor" => {
                if let (Some(h_spec), Some(t_spec)) = (head, tail) {
                    let rel = relation.clone().unwrap_or_default();
                    let sup = supersedes.as_deref().unwrap_or("none");
                    let cands = run_bi_anchor_rule(
                        ctx,
                        rule,
                        prior_occurrences,
                        h_spec,
                        t_spec,
                        &rel,
                        sup,
                        supersedes_tail_rule_ids,
                        diagnostics,
                    );
                    results.extend(cands);
                }
            }
            _ => {}
        }
    }
    results
}

fn bunsetsu_ends_with_sequence(
    ctx: &EvalContext,
    b_idx: usize,
    sequences: &[Vec<String>],
) -> bool {
    let ms: Vec<usize> = ctx.phrase.bunsetsu[b_idx]
        .morpheme_indices
        .iter()
        .copied()
        .filter(|&m| !ctx.is_punct_or_comma(m))
        .collect();
    for seq in sequences {
        if ms.len() >= seq.len() {
            let tail = &ms[ms.len() - seq.len()..];
            if tail
                .iter()
                .zip(seq.iter())
                .all(|(&m, s)| &ctx.morphemes[m].surface == s)
            {
                return true;
            }
        }
    }
    false
}

fn clean_endpoint_morphemes(ctx: &EvalContext, raw: &[usize]) -> Vec<usize> {
    let mut ms: Vec<usize> = raw
        .iter()
        .copied()
        .filter(|&m| {
            !ctx.is_punct_or_comma(m)
                && !ctx.is_quotative_break(m)
                && ctx.morphemes[m].surface != "…"
        })
        .collect();
    while let Some(&last) = ms.last() {
        if ctx.is_punct_or_comma(last) || ctx.morphemes[last].surface == "…" {
            ms.pop();
        } else {
            break;
        }
    }
    ms
}

fn find_advmod_target_predicate(
    ctx: &EvalContext,
    adv_m: usize,
    tail_l4_operators: &[String],
    max_clause_hops: usize,
) -> Option<usize> {
    // 优先沿 L7 文节依存目标向上查找最多 2 跳（不得越过引号或口语引述「って」边界）
    if let Some(ab) = ctx.morpheme_to_bunsetsu[adv_m] {
        let mut curr = ctx.phrase.bunsetsu[ab]
            .dep_target_bunsetsu_id
            .as_deref()
            .and_then(|id| ctx.bunsetsu_by_id.get(id).copied());
        for _ in 0..=2 {
            let Some(bi) = curr else { break };
            let target_m = ctx.phrase.bunsetsu[bi]
                .head_morpheme_indices
                .first()
                .copied();
            if target_m.is_some_and(|tm| {
                !ctx.same_quote_scope(adv_m, tm)
                    || !ctx.same_logical_sentence(adv_m, tm)
                    || ctx.crosses_quotative_break(adv_m, tm)
            }) {
                break;
            }
            if tail_l4_operators
                .iter()
                .any(|op| ctx.bunsetsu_has_l4_operator(bi, op))
            {
                return Some(bi);
            }
            curr = ctx.phrase.bunsetsu[bi]
                .dep_target_bunsetsu_id
                .as_deref()
                .and_then(|id| ctx.bunsetsu_by_id.get(id).copied());
        }
    }
    // 回退：在同引号域 max_clause_hops 内查找右侧首个满足条件的谓语文节
    for (bi, b) in ctx.phrase.bunsetsu.iter().enumerate() {
        if !b.is_predicate || b.char_range[0] < ctx.morphemes[adv_m].char_range[1] {
            continue;
        }
        let Some(&bm) = b.head_morpheme_indices.first() else {
            continue;
        };
        if ctx.clause_hops(adv_m, bm).is_some_and(|h| h <= max_clause_hops)
            && tail_l4_operators
                .iter()
                .any(|op| ctx.bunsetsu_has_l4_operator(bi, op))
        {
            return Some(bi);
        }
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn build_correlative_candidate(
    ctx: &EvalContext,
    rule: &ConstructionRuleSpec,
    head_range: [usize; 2],
    head_ms: &[usize],
    mut tail_range: [usize; 2],
    tail_ms: &[usize],
    mid_range: Option<[usize; 2]>,
    related_ids: Vec<String>,
    supersedes_ids: Vec<String>,
    mut evidence: Vec<String>,
    diagnostics: &mut Vec<ConstructionDiagnostic>,
) -> RawCandidate {
    let mut tail_ms_vec = tail_ms.to_vec();
    let mut evaluated_inflection = None;
    if let Some(inf_spec) = &rule.inflection {
        if let Some(&anchor_m) = tail_ms_vec.last() {
            if let Some(eval) = evaluate_construction_inflection(
                ctx,
                inf_spec,
                anchor_m,
                tail_range[0],
                &ctx.slice(tail_range),
                true,
            ) {
                if let Some(tail_end) = eval.tail_char_end {
                    tail_range[1] = tail_range[1].max(tail_end);
                }
                for &tm in &eval.tail_morpheme_indices {
                    if !tail_ms_vec.contains(&tm) {
                        tail_ms_vec.push(tm);
                    }
                }
                tail_ms_vec.sort_unstable();
                evidence.push(format!("inflection:{}:{}", eval.profile.pos, eval.profile.form_key));
                evaluated_inflection = Some(eval);
            }
        }
    }

    let head_surf = ctx.slice(head_range);
    let tail_surf = ctx.slice(tail_range);
    let mid_surf = mid_range
        .map(|r| ctx.slice(r).trim_matches('、').to_string())
        .unwrap_or_else(|| "…".into());
    let actual_surface = format!("{head_surf} … {tail_surf}");

    let constituents = vec![
        ConstituentElement {
            slot_name: "head".into(),
            role: "core".into(),
            label: "呼应前项".into(),
            surface: head_surf.clone(),
            lemma: head_ms.first().map(|&m| ctx.primary_lemma(m)).unwrap_or_default(),
            char_range: head_range,
            morpheme_indices: head_ms.to_vec(),
            variant_id: None,
        },
        ConstituentElement {
            slot_name: "tail".into(),
            role: "core".into(),
            label: "呼应后项".into(),
            surface: tail_surf.clone(),
            lemma: tail_ms_vec.first().map(|&m| ctx.primary_lemma(m)).unwrap_or_default(),
            char_range: tail_range,
            morpheme_indices: tail_ms_vec.clone(),
            variant_id: None,
        },
    ];
    let mut slots = vec![
        BoundSlot {
            name: "head".into(),
            role: "skeleton".into(),
            surface: head_surf,
            char_range: head_range,
            morpheme_indices: head_ms.to_vec(),
            grammatical_form: Some("呼应首槽".into()),
        },
        BoundSlot {
            name: "tail".into(),
            role: "skeleton".into(),
            surface: tail_surf,
            char_range: tail_range,
            morpheme_indices: tail_ms_vec.clone(),
            grammatical_form: Some("呼应尾槽".into()),
        },
    ];
    if let Some(mr) = mid_range {
        let mid_ms: Vec<usize> = (0..ctx.morphemes.len())
            .filter(|&i| {
                ctx.morphemes[i].char_range[0] >= mr[0] && ctx.morphemes[i].char_range[1] <= mr[1]
            })
            .collect();
        slots.push(BoundSlot {
            name: "mid".into(),
            role: "argument".into(),
            surface: mid_surf,
            char_range: mr,
            morpheme_indices: mid_ms,
            grammatical_form: Some("包裹命题".into()),
        });
    }

    let (tail_inflection, inflection_profile) = match evaluated_inflection {
        Some(eval) => (eval.tail_summary, Some(eval.profile)),
        None => (None, None),
    };

    let branch_eval = evaluate_branch_rules(
        &rule.branch_rules,
        &[],
        inflection_profile.as_ref().map(|p| p.form_key.as_str()),
        None,
        false,
        false,
        false,
        false,
        false,
        false,
    );

    let full_span_range = [
        head_range[0].min(tail_range[0]),
        head_range[1].max(tail_range[1]),
    ];
    let all_ms: BTreeSet<usize> = head_ms.iter().chain(tail_ms_vec.iter()).copied().collect();

    diagnostics.push(ConstructionDiagnostic {
        rule_id: rule.id.clone(),
        pass: rule.pass,
        outcome: "matched".into(),
        char_range: full_span_range,
        surface: actual_surface.clone(),
        reason: evidence.join(" | "),
    });

    let (corr_refined_role, corr_cr_kind) = match &rule.matcher {
        MatcherSpec::Correlative {
            refined_role,
            clause_relation_kind,
            ..
        } => (
            refined_role.clone().unwrap_or_else(|| "呼应框架".into()),
            *clause_relation_kind,
        ),
        _ => ("呼应框架".into(), None),
    };

    RawCandidate {
        priority: rule.priority,
        sense_resolution: branch_eval.matched_sense_resolution,
        occurrence: ConstructionOccurrence {
            id: format!("const:{}:{}:{}", rule.id, head_range[0], tail_range[1]),
            rule_id: rule.id.clone(),
            entry_id: rule.entry_id.clone(),
            pass: rule.pass,
            category: rule.category,
            status: branch_eval.status,
            actual_surface,
            skeleton_ranges: vec![head_range, tail_range],
            full_span_range,
            morpheme_indices: all_ms.into_iter().collect(),
            constituents,
            slots,
            variant_ids: Vec::new(),
            tail_inflection,
            inflection: inflection_profile,
            matched_connection_id: branch_eval.matched_connection_id,
            resolved_sense_id: branch_eval.resolved_sense_id,
            candidate_sense_ids: branch_eval.candidate_sense_ids,
            resolution_kind: Default::default(),
            confidence: None,
            sense_scores: Vec::new(),
            related_occurrence_ids: related_ids,
            supersedes_occurrence_ids: supersedes_ids,
            superseded_by_occurrence_id: None,
            shadowed_l4_operator_ids: Vec::new(),
            clause_folding_hint: None,
            refined_role: Some(corr_refined_role),
            clause_relation_kind: corr_cr_kind,
            evidence,
        },
    }
}

struct BiAnchorHit {
    char_range: [usize; 2],
    morpheme_indices: Vec<usize>,
    anchor_m: usize,
    core_lemma: Option<String>,
    occurrence_id: Option<String>,
}

fn check_endpoint_polarity_tense(
    ctx: &EvalContext,
    anchor_m: usize,
    spec: &BiAnchorEndpointSpec,
) -> bool {
    let b_idx = ctx.morpheme_to_bunsetsu[anchor_m];
    if let Some(pol) = spec.polarity.as_deref() {
        let is_neg = b_idx.is_some_and(|bi| ctx.bunsetsu_has_l4_operator(bi, "negative"));
        match pol {
            "negative" if !is_neg => return false,
            "positive" if is_neg => return false,
            _ => {}
        }
    }
    if let Some(tense) = spec.tense.as_deref() {
        let is_past = b_idx.is_some_and(|bi| ctx.bunsetsu_has_past(bi));
        match tense {
            "past" if !is_past => return false,
            "nonpast" if is_past => return false,
            _ => {}
        }
    }
    true
}

fn expand_endpoint_span(
    ctx: &EvalContext,
    raw_ms: Vec<usize>,
    expand_bunsetsu: bool,
) -> ([usize; 2], Vec<usize>, Option<String>) {
    let anchor_m = *raw_ms.first().unwrap_or(&0);
    let core_lemma = ctx.morpheme_to_bunsetsu[anchor_m]
        .and_then(|bi| ctx.phrase.bunsetsu[bi].head_morpheme_indices.first().copied())
        .map(|hm| ctx.primary_lemma(hm))
        .or_else(|| Some(ctx.primary_lemma(anchor_m)));
    if expand_bunsetsu {
        if let Some(bi) = ctx.morpheme_to_bunsetsu[anchor_m] {
            let ms = clean_endpoint_morphemes(ctx, &ctx.phrase.bunsetsu[bi].morpheme_indices);
            if !ms.is_empty() {
                let r = [
                    ctx.morphemes[*ms.first().unwrap()].char_range[0],
                    ctx.morphemes[*ms.last().unwrap()].char_range[1],
                ];
                return (r, ms, core_lemma);
            }
        }
    }
    let r = [
        ctx.morphemes[*raw_ms.first().unwrap()].char_range[0],
        ctx.morphemes[*raw_ms.last().unwrap()].char_range[1],
    ];
    (r, raw_ms, core_lemma)
}

fn collect_bi_anchor_hits(
    ctx: &EvalContext,
    prior_occurrences: &[ConstructionOccurrence],
    spec: &BiAnchorEndpointSpec,
) -> Vec<BiAnchorHit> {
    let mut hits = Vec::new();
    match spec.anchor_kind.as_str() {
        "construction" => {
            for occ in prior_occurrences {
                if !spec.rule_ids.is_empty() && !spec.rule_ids.contains(&occ.rule_id) {
                    continue;
                }
                let Some(&anchor_m) = occ.morpheme_indices.first() else {
                    continue;
                };
                if !check_endpoint_polarity_tense(ctx, anchor_m, spec) {
                    continue;
                }
                let char_range = occ.skeleton_ranges[0];
                let core_lemma = ctx.morpheme_to_bunsetsu[anchor_m]
                    .and_then(|bi| ctx.phrase.bunsetsu[bi].head_morpheme_indices.first().copied())
                    .map(|hm| ctx.primary_lemma(hm));
                hits.push(BiAnchorHit {
                    char_range,
                    morpheme_indices: occ.morpheme_indices.clone(),
                    anchor_m,
                    core_lemma,
                    occurrence_id: Some(occ.id.clone()),
                });
            }
        }
        "l4_operator" => {
            for (bi, b) in ctx.phrase.bunsetsu.iter().enumerate() {
                let matched_op = spec
                    .l4_operators
                    .iter()
                    .any(|op| ctx.bunsetsu_has_l4_operator(bi, op));
                if !matched_op {
                    continue;
                }
                let ms = clean_endpoint_morphemes(ctx, &b.morpheme_indices);
                if ms.is_empty() {
                    continue;
                }
                let anchor_m = *ms.first().unwrap();
                if !check_endpoint_polarity_tense(ctx, anchor_m, spec) {
                    continue;
                }
                let r = [
                    ctx.morphemes[*ms.first().unwrap()].char_range[0],
                    ctx.morphemes[*ms.last().unwrap()].char_range[1],
                ];
                let core_lemma = b
                    .head_morpheme_indices
                    .first()
                    .map(|&hm| ctx.primary_lemma(hm));
                hits.push(BiAnchorHit {
                    char_range: r,
                    morpheme_indices: ms,
                    anchor_m,
                    core_lemma,
                    occurrence_id: None,
                });
            }
        }
        "lemma" => {
            for m_idx in 0..ctx.morphemes.len() {
                if !spec.pos_major.is_empty()
                    && !spec.pos_major.iter().any(|p| p == ctx.pos_major(m_idx))
                {
                    continue;
                }
                let cands = ctx.lemma_candidates(m_idx);
                let ok_lem = !spec.lemmas.is_empty()
                    && spec.lemmas.iter().any(|l| cands.iter().any(|c| c == l));
                let ok_surf = !spec.surfaces.is_empty()
                    && spec.surfaces.iter().any(|s| s == &ctx.morphemes[m_idx].surface);
                if !ok_lem && !ok_surf {
                    continue;
                }
                if !check_endpoint_polarity_tense(ctx, m_idx, spec) {
                    continue;
                }
                let (r, ms, core_lemma) =
                    expand_endpoint_span(ctx, vec![m_idx], spec.expand_bunsetsu);
                hits.push(BiAnchorHit {
                    char_range: r,
                    morpheme_indices: ms,
                    anchor_m: m_idx,
                    core_lemma,
                    occurrence_id: None,
                });
            }
        }
        "particle" => {
            for m_idx in 0..ctx.morphemes.len() {
                if ctx.pos_major(m_idx) != "助詞" {
                    continue;
                }
                if !spec
                    .particles
                    .iter()
                    .any(|p| p == &ctx.morphemes[m_idx].surface)
                {
                    continue;
                }
                if !check_endpoint_polarity_tense(ctx, m_idx, spec) {
                    continue;
                }
                let (r, ms, core_lemma) =
                    expand_endpoint_span(ctx, vec![m_idx], spec.expand_bunsetsu);
                hits.push(BiAnchorHit {
                    char_range: r,
                    morpheme_indices: ms,
                    anchor_m: m_idx,
                    core_lemma,
                    occurrence_id: None,
                });
            }
        }
        "sequence" => {
            for m_idx in 0..ctx.morphemes.len() {
                for seq in &spec.sequences {
                    if seq.is_empty() || m_idx + seq.len() > ctx.morphemes.len() {
                        continue;
                    }
                    let matched = seq
                        .iter()
                        .enumerate()
                        .all(|(off, s)| &ctx.morphemes[m_idx + off].surface == s);
                    if !matched {
                        continue;
                    }
                    if !check_endpoint_polarity_tense(ctx, m_idx, spec) {
                        continue;
                    }
                    let raw_ms: Vec<usize> = (m_idx..m_idx + seq.len()).collect();
                    let (r, ms, core_lemma) =
                        expand_endpoint_span(ctx, raw_ms, spec.expand_bunsetsu);
                    hits.push(BiAnchorHit {
                        char_range: r,
                        morpheme_indices: ms,
                        anchor_m: m_idx,
                        core_lemma,
                        occurrence_id: None,
                    });
                    break;
                }
            }
        }
        "predicate_feature" => {
            for (bi, b) in ctx.phrase.bunsetsu.iter().enumerate() {
                if !b.is_predicate {
                    continue;
                }
                let ms = clean_endpoint_morphemes(ctx, &b.morpheme_indices);
                if ms.is_empty() {
                    continue;
                }
                let anchor_m = *ms.first().unwrap();
                if !check_endpoint_polarity_tense(ctx, anchor_m, spec) {
                    continue;
                }
                let op_ok = spec.l4_operators.is_empty()
                    || spec
                        .l4_operators
                        .iter()
                        .any(|op| ctx.bunsetsu_has_l4_operator(bi, op));
                if !op_ok {
                    continue;
                }
                let r = [
                    ctx.morphemes[*ms.first().unwrap()].char_range[0],
                    ctx.morphemes[*ms.last().unwrap()].char_range[1],
                ];
                let core_lemma = b
                    .head_morpheme_indices
                    .first()
                    .map(|&hm| ctx.primary_lemma(hm));
                hits.push(BiAnchorHit {
                    char_range: r,
                    morpheme_indices: ms,
                    anchor_m,
                    core_lemma,
                    occurrence_id: None,
                });
            }
        }
        _ => {}
    }
    hits
}

#[allow(clippy::too_many_arguments)]
fn run_bi_anchor_rule(
    ctx: &EvalContext,
    rule: &ConstructionRuleSpec,
    prior_occurrences: &[ConstructionOccurrence],
    head_spec: &BiAnchorEndpointSpec,
    tail_spec: &BiAnchorEndpointSpec,
    rel: &BiAnchorRelationSpec,
    supersedes_mode: &str,
    supersedes_tail_rule_ids: &[String],
    diagnostics: &mut Vec<ConstructionDiagnostic>,
) -> Vec<RawCandidate> {
    let head_hits = collect_bi_anchor_hits(ctx, prior_occurrences, head_spec);
    if head_hits.is_empty() {
        return Vec::new();
    }
    let tail_hits = collect_bi_anchor_hits(ctx, prior_occurrences, tail_spec);
    if tail_hits.is_empty() {
        return Vec::new();
    }

    let topology = rel.clause_topology.as_deref().unwrap_or("any_in_hops");
    let mut results = Vec::new();
    let mut used_head_ranges: HashSet<[usize; 2]> = HashSet::new();

    for h in &head_hits {
        if used_head_ranges.contains(&h.char_range) {
            continue;
        }
        for t in &tail_hits {
            if h.char_range == t.char_range {
                continue;
            }
            if rule.id == "g4.hodo_nai" {
                let inside_hodo_dewa_nai = prior_occurrences.iter().any(|p| {
                    p.rule_id == "g3.hodo_dewa_nai"
                        && p.superseded_by_occurrence_id.is_none()
                        && p.skeleton_ranges.iter().any(|sr| {
                            h.char_range[0] < sr[1]
                                && sr[0] < h.char_range[1]
                                && t.char_range[0] < sr[1]
                                && sr[0] < t.char_range[1]
                        })
                });
                if inside_hodo_dewa_nai {
                    continue;
                }
            }
            if rel.require_head_before_tail && t.char_range[0] < h.char_range[1] {
                continue;
            }
            if let Some(max_d) = rel.max_token_distance {
                if t.anchor_m.saturating_sub(h.anchor_m) > max_d {
                    continue;
                }
            }
            if !ctx.check_clause_topology(h.anchor_m, t.anchor_m, topology, rel.max_clause_hops) {
                continue;
            }
            if rel.require_same_lemma {
                match (&h.core_lemma, &t.core_lemma) {
                    (Some(hl), Some(tl)) if hl == tl && !hl.is_empty() => {}
                    _ => continue,
                }
            }

            let mut related = Vec::new();
            let mut supersedes = Vec::new();
            if let Some(hid) = &h.occurrence_id {
                related.push(hid.clone());
                if matches!(supersedes_mode, "head" | "both") {
                    supersedes.push(hid.clone());
                }
            }
            if let Some(tid) = &t.occurrence_id {
                if !related.contains(tid) {
                    related.push(tid.clone());
                }
                if matches!(supersedes_mode, "tail" | "both") && !supersedes.contains(tid) {
                    supersedes.push(tid.clone());
                }
            }
            if !supersedes_tail_rule_ids.is_empty() {
                for p_occ in prior_occurrences {
                    if supersedes_tail_rule_ids.contains(&p_occ.rule_id)
                        && p_occ.skeleton_ranges.iter().any(|sr| {
                            sr[0] < t.char_range[1] && t.char_range[0] < sr[1]
                        })
                    {
                        if !related.contains(&p_occ.id) {
                            related.push(p_occ.id.clone());
                        }
                        if matches!(supersedes_mode, "tail" | "both") && !supersedes.contains(&p_occ.id) {
                            supersedes.push(p_occ.id.clone());
                        }
                    }
                }
            }
            let mid_range = if t.char_range[0] > h.char_range[1] {
                Some([h.char_range[1], t.char_range[0]])
            } else {
                None
            };
            let cand = build_correlative_candidate(
                ctx,
                rule,
                h.char_range,
                &h.morpheme_indices,
                t.char_range,
                &t.morpheme_indices,
                mid_range,
                related,
                supersedes,
                vec![
                    format!("pass:{}", rule.pass.short_label()),
                    format!(
                        "bi_anchor({topology}):{} ... {}",
                        ctx.slice(h.char_range),
                        ctx.slice(t.char_range)
                    ),
                ],
                diagnostics,
            );
            results.push(cand);
            used_head_ranges.insert(h.char_range);
            break;
        }
    }
    results
}

