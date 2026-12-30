//! L9 Pass 2：跨文节格框架惯用搭配匹配器（G7）。

use super::{
    context::{evaluate_branch_rules, EvalContext, RawCandidate},
    inflection::evaluate_construction_inflection,
    schema::*,
};
use std::collections::{BTreeSet, HashSet};

pub(super) fn run_collocation_pass(
    ctx: &EvalContext,
    cat: &CompiledCatalog,
    pass1_g1_bunsetsu: &HashSet<usize>,
    pass1_skeleton_morphemes: &HashSet<usize>,
    diagnostics: &mut Vec<ConstructionDiagnostic>,
) -> Vec<RawCandidate> {
    let mut results = Vec::new();
    for &rule_idx in &cat.collocation_rules {
        let rule = &cat.rules[rule_idx];
        let MatcherSpec::Collocation {
            arg_lemmas,
            allowed_particles,
            pred_lemmas,
            predicate_polarity,
            dep_class,
            refined_role,
            clause_relation_kind,
        } = &rule.matcher
        else {
            continue;
        };

        for (arg_b_idx, arg_b) in ctx.phrase.bunsetsu.iter().enumerate() {
            if pass1_g1_bunsetsu.contains(&arg_b_idx) {
                continue;
            }
            let arg_match_m = arg_b.morpheme_indices.iter().copied().find(|&m| {
                let cands = ctx.lemma_candidates(m);
                arg_lemmas.iter().any(|al| cands.iter().any(|c| c == al))
            });
            let Some(arg_m) = arg_match_m else {
                continue;
            };

            // 检查格助词或允许的焦点助词替换（如 耳だけは）
            if !allowed_particles.is_empty() {
                let attach_surface: String = arg_b
                    .morpheme_indices
                    .iter()
                    .copied()
                    .filter(|&m| m > arg_m && !ctx.is_punct_or_comma(m))
                    .map(|m| ctx.morphemes[m].surface.as_str())
                    .collect();
                let ok_pt = allowed_particles
                    .iter()
                    .any(|p| attach_surface == *p || attach_surface.starts_with(p));
                if !ok_pt {
                    continue;
                }
            }

            // 沿 L7 文节依存或 GiNZA UD 边定位目标谓语文节；无 GiNZA 时检查同文节内部或向右 4 文节窗口
            let target_b_idx = arg_b
                .dep_target_bunsetsu_id
                .as_deref()
                .and_then(|id| ctx.bunsetsu_by_id.get(id).copied())
                .or_else(|| {
                    if ctx.alignment.has_ginza {
                        return None;
                    }
                    // 同文节内部（如「比べ物にならない」在纯 UniDic 模式下合为同一文节）
                    if arg_b.morpheme_indices.iter().any(|&m| {
                        m > arg_m && {
                            let cands = ctx.lemma_candidates(m);
                            pred_lemmas.iter().any(|pl| cands.iter().any(|c| c == pl))
                        }
                    }) {
                        return Some(arg_b_idx);
                    }
                    let hi = (arg_b_idx + 5).min(ctx.phrase.bunsetsu.len());
                    for cand_bi in (arg_b_idx + 1)..hi {
                        let cb = &ctx.phrase.bunsetsu[cand_bi];
                        let Some(&cm) = cb.morpheme_indices.first() else {
                            continue;
                        };
                        if !ctx.same_quote_scope(arg_m, cm) || !ctx.same_logical_sentence(arg_m, cm) {
                            break;
                        }
                        let matched_pred = cb.morpheme_indices.iter().any(|&m| {
                            let cands = ctx.lemma_candidates(m);
                            pred_lemmas.iter().any(|pl| cands.iter().any(|c| c == pl))
                        });
                        if matched_pred {
                            return Some(cand_bi);
                        }
                    }
                    None
                });
            let Some(pred_b_idx) = target_b_idx else {
                continue;
            };
            let pred_b = &ctx.phrase.bunsetsu[pred_b_idx];
            let pred_match_m = pred_b.morpheme_indices.iter().copied().find(|&m| {
                (pred_b_idx != arg_b_idx || m > arg_m) && {
                    let cands = ctx.lemma_candidates(m);
                    pred_lemmas.iter().any(|pl| cands.iter().any(|c| c == pl))
                }
            });
            let Some(pred_m) = pred_match_m else {
                continue;
            };

            if !ctx.same_quote_scope(arg_m, pred_m) {
                continue;
            }

            // 极性检查
            let is_neg = ctx.bunsetsu_has_l4_operator(pred_b_idx, "negative");
            match predicate_polarity.as_deref() {
                Some("negative") if !is_neg => continue,
                Some("positive") if is_neg => continue,
                _ => {}
            }

            let dep_ev = ctx
                .check_dep_class(
                    &arg_b.morpheme_indices,
                    &pred_b.morpheme_indices,
                    dep_class.as_deref().unwrap_or("argument_to_predicate"),
                )
                .unwrap_or_else(|| {
                    format!(
                        "l7_dep:{} -> {}",
                        ctx.slice(arg_b.char_range),
                        ctx.slice(pred_b.char_range)
                    )
                });

            let arg_ms: Vec<usize> = arg_b
                .morpheme_indices
                .iter()
                .copied()
                .filter(|&m| m >= arg_m && (pred_b_idx != arg_b_idx || m < pred_m) && !ctx.is_punct_or_comma(m))
                .collect();
            let arg_range = [
                ctx.morphemes[*arg_ms.first().unwrap()].char_range[0],
                ctx.morphemes[*arg_ms.last().unwrap()].char_range[1],
            ];
            let mut pred_ms: Vec<usize> = pred_b
                .morpheme_indices
                .iter()
                .copied()
                .filter(|&m| {
                    m >= pred_m
                        && !ctx.is_punct_or_comma(m)
                        && !pass1_skeleton_morphemes.contains(&m)
                })
                .collect();
            // 剔除谓语文节末尾的副助词/接续助词（如「比べ物にならないほど」中的「ほど」，留给 G2 独立提取）
            while pred_ms.len() > 1
                && pred_ms.last().is_some_and(|&m| {
                    ctx.pos_major(m) == "助詞"
                        || matches!(ctx.morphemes[m].surface.as_str(), "ほど" | "程" | "よう" | "様")
                })
            {
                pred_ms.pop();
            }
            let Some(mut pred_end_m) = pred_ms.last().copied() else {
                continue;
            };
            let mut pred_range = [ctx.morphemes[pred_m].char_range[0], ctx.morphemes[pred_end_m].char_range[1]];

            let mut evaluated_inflection = None;
            let tail_inflection = if let Some(inf_spec) = &rule.inflection {
                let Some(mut eval) = evaluate_construction_inflection(
                    ctx,
                    inf_spec,
                    pred_m,
                    ctx.morphemes[pred_m].char_range[0],
                    &rule.entry_id,
                    true,
                ) else {
                    continue;
                };
                let crosses_pass1 = eval
                    .tail_morpheme_indices
                    .iter()
                    .any(|m| pass1_skeleton_morphemes.contains(m));
                if crosses_pass1 {
                    let allowed_tail: Vec<usize> = eval
                        .tail_morpheme_indices
                        .iter()
                        .copied()
                        .take_while(|m| !pass1_skeleton_morphemes.contains(m))
                        .collect();
                    if allowed_tail.is_empty() {
                        pred_ms = vec![pred_m];
                        pred_range = ctx.morphemes[pred_m].char_range;
                        eval.tail_summary = None;
                        eval.tail_morpheme_indices.clear();
                        eval.tail_char_end = None;
                    } else {
                        pred_end_m = pred_m.max(*allowed_tail.last().unwrap());
                        pred_ms = (pred_m..=pred_end_m).collect();
                        pred_range = [
                            ctx.morphemes[pred_m].char_range[0],
                            ctx.morphemes[pred_end_m].char_range[1],
                        ];
                    }
                } else if let Some(&last_tm) = eval.tail_morpheme_indices.last() {
                    pred_end_m = pred_m.max(last_tm);
                    pred_ms = (pred_m..=pred_end_m).collect();
                    pred_range = [
                        ctx.morphemes[pred_m].char_range[0],
                        ctx.morphemes[pred_end_m].char_range[1],
                    ];
                } else {
                    pred_ms = vec![pred_m];
                    pred_range = ctx.morphemes[pred_m].char_range;
                }
                let ti = eval.tail_summary.clone();
                evaluated_inflection = Some(eval);
                ti
            } else if pred_end_m > pred_m {
                ctx.extract_tail_inflection(pred_m, pred_m)
                    .map(|mut ti| {
                        ti.steps.retain(|s| s.char_range[1] <= pred_range[1]);
                        ti.morpheme_indices.retain(|&m| m <= pred_end_m);
                        ti.summary_label = ti
                            .steps
                            .iter()
                            .map(|s| format!("{}({})", s.label, s.surface))
                            .collect::<Vec<_>>()
                            .join(" → ");
                        ti
                    })
                    .filter(|ti| !ti.steps.is_empty())
            } else {
                None
            };
            let arg_surf = ctx.slice(arg_range);
            let pred_surf = ctx.slice(pred_range);
            let actual_surface = if arg_range[1] == pred_range[0] {
                format!("{arg_surf}{pred_surf}")
            } else {
                format!("{arg_surf} … {pred_surf}")
            };
            if let Some(eval) = evaluated_inflection.as_mut() {
                eval.profile.inflected_surface = actual_surface.clone();
            }

            let constituents = vec![
                ConstituentElement {
                    slot_name: "arg".into(),
                    role: "core".into(),
                    label: "固定论元".into(),
                    surface: arg_surf.clone(),
                    lemma: ctx.primary_lemma(arg_m),
                    char_range: arg_range,
                    morpheme_indices: arg_ms.clone(),
                    variant_id: None,
                },
                ConstituentElement {
                    slot_name: "pred".into(),
                    role: "core".into(),
                    label: "搭配谓语".into(),
                    surface: pred_surf.clone(),
                    lemma: ctx.primary_lemma(pred_m),
                    char_range: pred_range,
                    morpheme_indices: pred_ms.clone(),
                    variant_id: None,
                },
            ];
            let slots = vec![
                BoundSlot {
                    name: "arg".into(),
                    role: "skeleton".into(),
                    surface: arg_surf,
                    char_range: arg_range,
                    morpheme_indices: arg_ms.clone(),
                    grammatical_form: Some("固定论元".into()),
                },
                BoundSlot {
                    name: "pred".into(),
                    role: "skeleton".into(),
                    surface: pred_surf,
                    char_range: pred_range,
                    morpheme_indices: pred_ms.clone(),
                    grammatical_form: ctx.describe_morpheme_grammar_form(pred_m),
                },
            ];

            let inflection_profile = evaluated_inflection.map(|e| e.profile);
            let branch_eval = evaluate_branch_rules(
                &rule.branch_rules,
                &[],
                inflection_profile.as_ref().map(|p| p.form_key.as_str()),
                None,
                is_neg,
                ctx.bunsetsu_has_past(pred_b_idx),
                false,
                false,
                false,
                false,
            );

            let skeleton_ranges = if arg_range[1] == pred_range[0] {
                vec![[arg_range[0], pred_range[1]]]
            } else {
                vec![arg_range, pred_range]
            };
            let full_span_range = [arg_range[0], pred_range[1]];
            let mut all_ms: BTreeSet<usize> = arg_ms.into_iter().chain(pred_ms).collect();
            if let Some(ti) = &tail_inflection {
                all_ms.extend(ti.morpheme_indices.iter().copied());
            }

            let evidence = vec![format!("pass:{}", rule.pass.short_label()), dep_ev];
            diagnostics.push(ConstructionDiagnostic {
                rule_id: rule.id.clone(),
                pass: rule.pass,
                outcome: "matched".into(),
                char_range: full_span_range,
                surface: actual_surface.clone(),
                reason: evidence.join(" | "),
            });

            results.push(RawCandidate {
                priority: rule.priority,
                sense_resolution: branch_eval.matched_sense_resolution,
                occurrence: ConstructionOccurrence {
                    id: format!("const:{}:{}:{}", rule.id, arg_range[0], pred_range[1]),
                    rule_id: rule.id.clone(),
                    entry_id: rule.entry_id.clone(),
                    pass: rule.pass,
                    category: rule.category,
                    status: branch_eval.status,
                    actual_surface,
                    skeleton_ranges,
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
                    related_occurrence_ids: Vec::new(),
                    supersedes_occurrence_ids: Vec::new(),
                    superseded_by_occurrence_id: None,
                    shadowed_l4_operator_ids: Vec::new(),
                    clause_folding_hint: None,
                    refined_role: Some(
                        refined_role
                            .clone()
                            .unwrap_or_else(|| "惯用搭配".into()),
                    ),
                    clause_relation_kind: *clause_relation_kind,
                    evidence,
                },
            });
        }
    }
    results
}

