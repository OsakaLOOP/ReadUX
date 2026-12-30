//! L9 Pass 1 & Pass 2：局部紧邻骨架匹配器。

use super::{
    context::{evaluate_branch_rules, EvalContext, RawCandidate},
    expr::{AtomPredicate, CompiledExpr},
    inflection::evaluate_construction_inflection,
    schema::*,
};
use crate::{morphology::ConnectionForm, phrase::UdPos};
use std::collections::{BTreeSet, HashSet};

pub(super) fn run_local_pass(
    ctx: &EvalContext,
    cat: &CompiledCatalog,
    target_pass: ExtractionPass,
    claimed_morphemes: &HashSet<usize>,
    diagnostics: &mut Vec<ConstructionDiagnostic>,
) -> Vec<RawCandidate> {
    let mut results = Vec::new();
    let mut tried: HashSet<(usize, usize)> = HashSet::new(); // (rule_idx, start_m)

    // O(N) 扫描词元，按编译期锚点索引唤醒候选规则
    for m_idx in 0..ctx.morphemes.len() {
        let mut wake_rules: Vec<usize> = Vec::new();
        if let Some(ti) = ctx.phrase.token_identities.get(m_idx) {
            if let Some(fg) = &ti.identity.fixed_group {
                if let Some(list) = cat.by_fixed_surface.get(&fg.surface) {
                    wake_rules.extend(list.iter().copied());
                }
            }
        }
        if let Some(list) = cat.by_surface.get(&ctx.morphemes[m_idx].surface) {
            wake_rules.extend(list.iter().copied());
        }
        for lemma in ctx.lemma_candidates(m_idx) {
            if let Some(list) = cat.by_lemma.get(&lemma) {
                wake_rules.extend(list.iter().copied());
            }
        }
        for (_, kind, _) in &ctx.morpheme_l4_ops[m_idx] {
            if let Some(list) = cat.by_l4_op.get(kind) {
                wake_rules.extend(list.iter().copied());
            }
        }
        if wake_rules.is_empty() {
            continue;
        }
        wake_rules.sort_unstable();
        wake_rules.dedup();

        for rule_idx in wake_rules {
            let rule = &cat.rules[rule_idx];
            if rule.pass != target_pass {
                continue;
            }
            // 按规则骨架最大长度动态计算锚点左侧前溯窗口（兼容引述桥 + 形式名词复合骨架）
            let lookback = cat.max_anchor_lookback.get(rule_idx).copied().unwrap_or(3);
            let start_lo = m_idx.saturating_sub(lookback);
            let start_hi = (m_idx + 1).min(ctx.morphemes.len().saturating_sub(1));
            for start_m in start_lo..=start_hi {
                if !tried.insert((rule_idx, start_m)) {
                    continue;
                }
                if let Some(cand) =
                    try_match_local_rule(ctx, rule, start_m, claimed_morphemes, diagnostics)
                {
                    results.push(cand);
                }
            }
        }
    }
    results
}

fn token_spec_matches(ctx: &EvalContext, m_idx: usize, spec: &TokenMatcherSpec) -> bool {
    let m = &ctx.morphemes[m_idx];
    if !spec.not_surfaces.is_empty() && spec.not_surfaces.iter().any(|s| s == &m.surface) {
        return false;
    }
    if !spec.surfaces.is_empty() && !spec.surfaces.iter().any(|s| s == &m.surface) {
        return false;
    }
    if !spec.lemmas.is_empty() {
        let cands = ctx.lemma_candidates(m_idx);
        if !spec.lemmas.iter().any(|l| cands.iter().any(|c| c == l)) {
            return false;
        }
    }
    if !spec.pos_major.is_empty() {
        let pm = ctx.pos_major(m_idx);
        if !spec.pos_major.iter().any(|p| p == pm) {
            return false;
        }
    }
    if !spec.ud_pos.is_empty() {
        let up = ctx.ud_pos(m_idx);
        if !spec
            .ud_pos
            .iter()
            .any(|p| UdPos::from_str_tag(p).is_some() && UdPos::from_str_tag(p) == up)
        {
            return false;
        }
    }
    true
}

fn match_skeleton_slots(
    ctx: &EvalContext,
    slots: &[SkeletonSlotSpec],
    start_m: usize,
) -> Option<(Vec<ConstituentElement>, Vec<String>, usize)> {
    let mut cursor = start_m;
    let mut constituents = Vec::new();
    let mut variant_ids = Vec::new();

    for (slot_idx, slot) in slots.iter().enumerate() {
        let max_gap = if slot_idx == 0 { 0 } else { slot.allow_gap_tokens };
        let mut matched_here = None;

        'gap_loop: for gap in 0..=max_gap {
            let probe = cursor + gap;
            if probe >= ctx.morphemes.len() {
                break;
            }
            // 不允许跨越硬标点、省略号或口语引述「って」边界
            if gap > 0
                && (cursor..probe).any(|k| {
                    ctx.is_hard_punct(k)
                        || ctx.is_quotative_break(k)
                        || ctx.morphemes[k].surface == "…"
                })
            {
                break;
            }
            for alt in &slot.alternatives {
                if probe + alt.len() > ctx.morphemes.len() {
                    continue;
                }
                let mut ok = true;
                let mut vid: Option<String> = None;
                for (offset, tspec) in alt.iter().enumerate() {
                    if !token_spec_matches(ctx, probe + offset, tspec) {
                        ok = false;
                        break;
                    }
                    if let Some(v) = &tspec.variant_id {
                        vid = Some(v.clone());
                    }
                }
                if ok {
                    matched_here = Some((probe, probe + alt.len(), vid));
                    break 'gap_loop;
                }
            }
        }

        if let Some((s, e, vid)) = matched_here {
            let char_range = [
                ctx.morphemes[s].char_range[0],
                ctx.morphemes[e - 1].char_range[1],
            ];
            let m_indices: Vec<usize> = (s..e).collect();
            let lemma = m_indices
                .iter()
                .map(|&i| ctx.primary_lemma(i))
                .collect::<Vec<_>>()
                .join("");
            if let Some(v) = &vid {
                if !variant_ids.contains(v) {
                    variant_ids.push(v.clone());
                }
            }
            constituents.push(ConstituentElement {
                slot_name: slot.name.clone(),
                role: slot.role.clone(),
                label: slot.label.clone(),
                surface: ctx.slice(char_range),
                lemma,
                char_range,
                morpheme_indices: m_indices,
                variant_id: vid,
            });
            cursor = e;
        } else if !slot.optional {
            return None;
        }
    }

    if constituents.is_empty() {
        return None;
    }
    let end_m = *constituents.last()?.morpheme_indices.last()?;
    Some((constituents, variant_ids, end_m))
}

fn try_match_local_rule(
    ctx: &EvalContext,
    rule: &ConstructionRuleSpec,
    start_m: usize,
    claimed_morphemes: &HashSet<usize>,
    diagnostics: &mut Vec<ConstructionDiagnostic>,
) -> Option<RawCandidate> {
    let MatcherSpec::LocalSkeleton {
        skeleton,
        antecedent,
        consequent,
        tail_inflection_slot,
        compiled_exclusions,
        shadow_l4_inside,
        clause_folding,
        refined_role,
        clause_relation_kind,
        ..
    } = &rule.matcher
    else {
        return None;
    };

    let (constituents, variant_ids, end_m) = match_skeleton_slots(ctx, skeleton, start_m)?;
    let actual_start_m = *constituents.first()?.morpheme_indices.first()?;
    let skel_morphemes: Vec<usize> = constituents
        .iter()
        .flat_map(|c| c.morpheme_indices.iter().copied())
        .collect();
    if skel_morphemes.iter().any(|m| claimed_morphemes.contains(m)) {
        return None;
    }

    let skel_char_range = [
        ctx.morphemes[actual_start_m].char_range[0],
        ctx.morphemes[end_m].char_range[1],
    ];
    let skel_surface = ctx.slice(skel_char_range);
    let mut evidence = Vec::new();
    evidence.push(format!("pass:{}", rule.pass.short_label()));

    // 检查是否命中 fixed_group 快速路径
    if let Some(ti) = ctx.phrase.token_identities.get(actual_start_m) {
        if let Some(fg) = &ti.identity.fixed_group {
            evidence.push(format!("fixed_group:{}", fg.surface));
        }
    }

    // 预查宿主主句特征（用于排他条件与多义分支判定）；非言说/感知槽位禁止越过口语引述「って」绑定外层主句
    let allow_cross_quote_host = consequent.as_ref().is_some_and(|c| {
        c.accept
            .iter()
            .any(|a| a == "predicate_speech" || a == "predicate_perception")
    });
    let host_head_b = ctx.host_head_bunsetsu_for_morpheme(end_m).filter(|&hb| {
        allow_cross_quote_host
            || ctx.phrase.bunsetsu[hb]
                .head_morpheme_indices
                .first()
                .is_none_or(|&hm| !ctx.crosses_quotative_break(end_m, hm))
    });
    let host_is_negative = host_head_b.is_some_and(|bi| ctx.bunsetsu_has_l4_operator(bi, "negative"));
    let host_is_past = host_head_b.is_some_and(|bi| ctx.bunsetsu_has_past(bi));

    // ---------- 负向排除检查（前置：通过 CompiledExpr AST 统一求值） ----------
    let excl_input = LocalExclusionEvalInput {
        actual_start_m,
        end_m,
        skel_morphemes: &skel_morphemes,
        host_is_negative,
        host_is_past,
    };
    for ex in compiled_exclusions.iter().filter(|e| !e.is_antecedent) {
        let outcome = eval_local_exclusion_expr(ctx, &excl_input, &ex.expr);
        if !outcome.passed {
            if let Some(reason) = outcome.reason {
                diagnostics.push(ConstructionDiagnostic {
                    rule_id: rule.id.clone(),
                    pass: rule.pass,
                    outcome: "excluded".into(),
                    char_range: skel_char_range,
                    surface: skel_surface,
                    reason,
                });
            }
            return None;
        }
        if let Some(ev) = outcome.evidence {
            evidence.push(ev.to_owned());
        }
    }

    // 若规则声明了构式词性与活用约束，复用 L4 活用判断并扩展尾部
    let mut evaluated_inflection = None;
    let mut effective_end_m = end_m;
    if let Some(inf_spec) = &rule.inflection {
        let anchor_slot_name = inf_spec
            .anchor_slot
            .as_deref()
            .or(tail_inflection_slot.as_deref());
        let anchor_m = anchor_slot_name
            .and_then(|slot_name| {
                constituents
                    .iter()
                    .find(|c| c.slot_name == slot_name)
                    .and_then(|c| c.morpheme_indices.last().copied())
            })
            .unwrap_or(end_m);
        let eval = evaluate_construction_inflection(
            ctx,
            inf_spec,
            anchor_m,
            skel_char_range[0],
            &skel_surface,
            true,
        )?;
        if let Some(&last_tm) = eval.tail_morpheme_indices.last() {
            effective_end_m = effective_end_m.max(last_tm);
        }
        evaluated_inflection = Some(eval);
    }

    // ---------- 绑定前接引数槽（antecedent） ----------
    let mut slots: Vec<BoundSlot> = Vec::new();
    let mut matched_antecedent_kind: Option<String> = None;
    let mut antecedent_head_m: Option<usize> = None;
    let mut antecedent_is_negative = false;
    let mut antecedent_is_past = false;
    let mut antecedent_is_te_iru = false;
    let mut antecedent_is_non_volitional = false;
    let mut full_start = skel_char_range[0];
    let mut full_end = evaluated_inflection
        .as_ref()
        .and_then(|e| e.tail_char_end)
        .unwrap_or(skel_char_range[1])
        .max(skel_char_range[1]);

    if let Some(ant_spec) = antecedent {
        let quote_ant = if actual_start_m > 0
            && matches!(ctx.morphemes[actual_start_m - 1].surface.as_str(), "」" | "』")
            && ant_spec.accept.iter().any(|a| a == "quoted_span")
        {
            ctx.quote_scope_ending_at(ctx.morphemes[actual_start_m - 1].char_range[1])
        } else {
            None
        };

        if let Some(qs) = quote_ant {
            let ant_range = qs.char_range;
            let ant_indices: Vec<usize> = (0..ctx.morphemes.len())
                .filter(|&i| {
                    ctx.morphemes[i].char_range[0] >= ant_range[0]
                        && ctx.morphemes[i].char_range[1] <= ant_range[1]
                })
                .collect();
            evidence.push(format!("adjacent_quote_scope:{}", qs.id));
            evidence.push("antecedent_kind:quoted_span".into());
            full_start = full_start.min(ant_range[0]);
            matched_antecedent_kind = Some("quoted_span".into());
            antecedent_head_m = ant_indices.last().copied();
            slots.push(BoundSlot {
                name: "antecedent".into(),
                role: "argument".into(),
                surface: ctx.slice(ant_range),
                char_range: ant_range,
                morpheme_indices: ant_indices,
                grammatical_form: Some("引号引语".into()),
            });
        } else if actual_start_m == 0 {
            if !ant_spec.optional {
                return None;
            }
        } else {
            // 识别并回退跳过前接连体桥（の / な / である / だ）
            let mut head_m = actual_start_m - 1;
            let mut linking_bridge: Option<&'static str> = None;
            let allow_no = ant_spec.linking_bridges.is_empty()
                || ant_spec.linking_bridges.iter().any(|b| b == "no");
            let allow_na = ant_spec.linking_bridges.iter().any(|b| b == "na")
                || ant_spec
                    .accept
                    .iter()
                    .any(|a| a == "adj_na_attributive" || a == "clause" || a == "predicate_any");
            let allow_dearu = ant_spec.linking_bridges.iter().any(|b| b == "dearu")
                || ant_spec
                    .accept
                    .iter()
                    .any(|a| a == "copula_dearu" || a == "clause" || a == "predicate_any");
            let allow_da = ant_spec.linking_bridges.iter().any(|b| b == "da");

            if allow_dearu
                && head_m >= 2
                && ctx.morphemes[head_m].surface == "ある"
                && ctx.morphemes[head_m - 1].surface == "で"
            {
                linking_bridge = Some("dearu");
                head_m -= 2;
            } else if allow_no
                && ctx.morphemes[head_m].surface == "の"
                && ctx.pos_major(head_m) == "助詞"
                && head_m > 0
                && ant_spec
                    .accept
                    .iter()
                    .any(|a| a == "nominal" || a == "nominal_no" || a == "sahen_nominal_no")
            {
                linking_bridge = Some("no");
                head_m -= 1;
            } else if allow_na
                && ctx.morphemes[head_m].surface == "な"
                && matches!(ctx.pos_major(head_m), "助動詞" | "助詞")
                && head_m > 0
                && matches!(ctx.pos_major(head_m - 1), "形状詞" | "名詞" | "代名詞")
            {
                linking_bridge = Some("na");
                head_m -= 1;
            } else if allow_da
                && ctx.morphemes[head_m].surface == "だ"
                && ctx.pos_major(head_m) == "助動詞"
                && head_m > 0
            {
                linking_bridge = Some("da");
                head_m -= 1;
            }

            if ctx.is_punct_or_comma(head_m) || !ctx.same_quote_scope(head_m, actual_start_m) {
                if !ant_spec.optional {
                    return None;
                }
            } else {
                // 检查排除前接词性/词元（如 5人以上 -> NUM）：通过 CompiledExpr AST 求值
                for ex in compiled_exclusions.iter().filter(|e| e.is_antecedent) {
                    let outcome = eval_antecedent_exclusion_expr(ctx, head_m, &ex.raw, &ex.expr);
                    if !outcome.passed {
                        if let Some(reason) = outcome.reason {
                            diagnostics.push(ConstructionDiagnostic {
                                rule_id: rule.id.clone(),
                                pass: rule.pass,
                                outcome: "excluded".into(),
                                char_range: skel_char_range,
                                surface: skel_surface,
                                reason,
                            });
                        }
                        return None;
                    }
                }

                // 检查前接语法类型资格（学校语法条件）
                let kind_hit = classify_antecedent_kind(ctx, head_m, linking_bridge, &ant_spec.accept);
                let dep_class = ant_spec.dep_class.as_deref().unwrap_or("any_connected");
                let ant_check_ms: Vec<usize> = if let Some(bi) = ctx.morpheme_to_bunsetsu[head_m] {
                    ctx.phrase.bunsetsu[bi]
                        .morpheme_indices
                        .iter()
                        .copied()
                        .filter(|&m| m < actual_start_m)
                        .collect()
                } else {
                    vec![head_m]
                };
                let dep_hit = kind_hit
                    .as_ref()
                    .and_then(|_| ctx.check_dep_class(&ant_check_ms, &skel_morphemes, dep_class));

                if let (Some(matched_kind), Some(dep_ev)) = (kind_hit, dep_hit) {
                    evidence.push(dep_ev);
                    evidence.push(format!("antecedent_kind:{matched_kind}"));

                    let expand = ant_spec.expand.as_deref().unwrap_or("phrase");
                    let (ant_surface, ant_range, ant_indices, ant_form) =
                        ctx.expand_antecedent_slot(head_m, actual_start_m, expand);
                    if let Some(bi) = ctx.morpheme_to_bunsetsu[head_m] {
                        antecedent_is_negative = ctx.bunsetsu_has_l4_operator(bi, "negative");
                        antecedent_is_past = ctx.bunsetsu_has_past(bi);
                        antecedent_is_te_iru = ctx.bunsetsu_has_te_iru(bi);
                    }
                    let ant_lemma = ctx.primary_lemma(head_m);
                    antecedent_is_non_volitional = matches!(
                        ant_lemma.as_str(),
                        "沈む" | "降る" | "終わる" | "始まる" | "消える" | "落ちる" | "枯れる" | "崩れる" | "明ける" | "暮れる" | "死ぬ" | "倒れる" | "咲く" | "生まれる" | "変わる"
                    );

                    full_start = full_start.min(ant_range[0]);
                    matched_antecedent_kind = Some(matched_kind);
                    antecedent_head_m = Some(head_m);
                    slots.push(BoundSlot {
                        name: "antecedent".into(),
                        role: "argument".into(),
                        surface: ant_surface,
                        char_range: ant_range,
                        morpheme_indices: ant_indices,
                        grammatical_form: ant_form,
                    });
                } else if !ant_spec.optional {
                    diagnostics.push(ConstructionDiagnostic {
                        rule_id: rule.id.clone(),
                        pass: rule.pass,
                        outcome: "excluded".into(),
                        char_range: skel_char_range,
                        surface: skel_surface,
                        reason: format!(
                            "前接「{}」不满足接续或依存条件（允许：{:?} / {dep_class}）",
                            ctx.morphemes[head_m].surface, ant_spec.accept
                        ),
                    });
                    return None;
                }
            }
        }
    }

    // ---------- 绑定后项槽（consequent：支持 G5 体言修饰与 G2 宿主主句绑定） ----------
    if let Some(cons_spec) = consequent {
        let wants_host_clause = cons_spec.accept.iter().any(|a| a == "host_clause");
        let wants_speech = cons_spec.accept.iter().any(|a| a == "predicate_speech");
        let wants_perception = cons_spec.accept.iter().any(|a| a == "predicate_perception");
        if wants_host_clause || wants_speech || wants_perception {
            let mut matched_pred_ms: Vec<usize> = Vec::new();
            if let Some(hb_idx) = host_head_b {
                let hb = &ctx.phrase.bunsetsu[hb_idx];
                matched_pred_ms = hb
                    .morpheme_indices
                    .iter()
                    .copied()
                    .filter(|&m| m > effective_end_m && !ctx.is_punct_or_comma(m))
                    .collect();
            }
            // 在缺乏独立主句文节或仅需局部接续检验时，兼容探测骨架后紧邻谓语词素
            if matched_pred_ms.is_empty() && (wants_speech || wants_perception) {
                for probe in (effective_end_m + 1)..=(effective_end_m + 3).min(ctx.morphemes.len().saturating_sub(1)) {
                    if ctx.is_punct_or_comma(probe) {
                        continue;
                    }
                    if matches!(ctx.pos_major(probe), "動詞" | "形容詞")
                        || ctx.ud_pos(probe).is_some_and(|p| matches!(p, UdPos::Verb | UdPos::Adj))
                    {
                        matched_pred_ms.push(probe);
                        break;
                    }
                }
            }
            let pred_ok = if wants_speech || wants_perception {
                let matches_pred_class = |m: usize| {
                    let lem = ctx.primary_lemma(m);
                    let surf = ctx.morphemes[m].surface.as_str();
                    let in_speech = matches!(
                        lem.as_str(),
                        "言う" | "いう" | "伝える" | "頼む" | "願う" | "命じる" | "指示" | "忠告" | "注意" | "勧める" | "促す" | "祈る" | "話す" | "書く" | "求める"
                    ) || matches!(surf, "言っ" | "言い" | "伝え" | "頼ん" | "頼み");
                    let in_perception = matches!(
                        lem.as_str(),
                        "見える" | "みえる" | "感じる" | "かんじる" | "思える" | "おもえる" | "聞こえる" | "きこえる" | "映る" | "響く"
                    );
                    (wants_speech && in_speech) || (wants_perception && in_perception)
                };
                let direct_probe_hit = ((effective_end_m + 1)..=(effective_end_m + 3).min(ctx.morphemes.len().saturating_sub(1)))
                    .take_while(|&m| !ctx.is_punct_or_comma(m))
                    .any(matches_pred_class);
                direct_probe_hit || matched_pred_ms.iter().copied().any(matches_pred_class)
            } else {
                true
            };
            if !matched_pred_ms.is_empty() && pred_ok {
                let cons_range = [
                    ctx.morphemes[*matched_pred_ms.first().unwrap()].char_range[0],
                    ctx.morphemes[*matched_pred_ms.last().unwrap()].char_range[1],
                ];
                slots.push(BoundSlot {
                    name: "consequent".into(),
                    role: if wants_speech {
                        "predicate_speech".into()
                    } else if wants_perception {
                        "predicate_perception".into()
                    } else {
                        "host_clause".into()
                    },
                    surface: ctx.slice(cons_range),
                    char_range: cons_range,
                    morpheme_indices: matched_pred_ms,
                    grammatical_form: Some("主句谓语".into()),
                });
            } else if !cons_spec.optional {
                return None;
            }
        } else {
            let next_m = effective_end_m + 1;
            if next_m >= ctx.morphemes.len() || ctx.is_punct_or_comma(next_m) {
                if !cons_spec.optional {
                    return None;
                }
            } else {
                // 允许中间跳过 1 个定语修饰词（如「開発という新しい試み」中「新しい」修饰「試み」）
                let mut target_m = next_m;
                if ctx.ud_pos(target_m).is_some_and(|p| matches!(p, UdPos::Adj | UdPos::Det))
                    && target_m + 1 < ctx.morphemes.len()
                    && ctx.ud_pos(target_m + 1).is_some_and(|p| p.is_nominal())
                {
                    target_m += 1;
                }
                let same_bunsetsu_head = ctx.morpheme_to_bunsetsu[target_m].is_some()
                    && ctx.morpheme_to_bunsetsu[target_m] == ctx.morpheme_to_bunsetsu[actual_start_m];
                let is_nom = ctx.ud_pos(target_m).is_some_and(|p| p.is_nominal())
                    || (!same_bunsetsu_head
                        && ctx.morpheme_to_bunsetsu[target_m].is_some_and(|bi| {
                            ctx.phrase.bunsetsu[bi].head_identity.ud_pos.is_nominal()
                                || ctx.bunsetsu_has_l4_operator(bi, "nominalization")
                        }));
                if !is_nom {
                    if !cons_spec.optional {
                        return None;
                    }
                } else {
                    let cons_range = if let Some(bi) = ctx.morpheme_to_bunsetsu[target_m] {
                        let b = &ctx.phrase.bunsetsu[bi];
                        let ms: Vec<usize> = b
                            .morpheme_indices
                            .iter()
                            .copied()
                            .filter(|&m| m >= next_m && !ctx.is_punct_or_comma(m) && ctx.pos_major(m) != "助詞")
                            .collect();
                        if !ms.is_empty() {
                            [
                                ctx.morphemes[*ms.first().unwrap()].char_range[0],
                                ctx.morphemes[*ms.last().unwrap()].char_range[1],
                            ]
                        } else {
                            ctx.morphemes[target_m].char_range
                        }
                    } else {
                        ctx.morphemes[target_m].char_range
                    };
                    let cons_indices: Vec<usize> = (0..ctx.morphemes.len())
                        .filter(|&i| {
                            ctx.morphemes[i].char_range[0] >= cons_range[0]
                                && ctx.morphemes[i].char_range[1] <= cons_range[1]
                        })
                        .collect();
                    let dep_class = cons_spec.dep_class.as_deref().unwrap_or("nominal_modifier");
                    if let Some(ev) = ctx.check_dep_class(&skel_morphemes, &cons_indices, dep_class) {
                        evidence.push(ev);
                    }
                    full_end = full_end.max(cons_range[1]);
                    slots.push(BoundSlot {
                        name: "consequent".into(),
                        role: "consequent".into(),
                        surface: ctx.slice(cons_range),
                        char_range: cons_range,
                        morpheme_indices: cons_indices,
                        grammatical_form: Some("被修饰体言".into()),
                    });
                }
            }
        }
    }

    // 骨架主槽
    slots.push(BoundSlot {
        name: "skeleton".into(),
        role: "skeleton".into(),
        surface: skel_surface.clone(),
        char_range: skel_char_range,
        morpheme_indices: skel_morphemes.clone(),
        grammatical_form: Some(rule.category.zh_label().into()),
    });
    // 同时导出具名骨架子槽（如框式敬语的 verb_stem / core_act）供模板替换
    for c in &constituents {
        if matches!(c.role.as_str(), "core" | "prefix") && c.slot_name != "skeleton" {
            slots.push(BoundSlot {
                name: c.slot_name.clone(),
                role: "skeleton_part".into(),
                surface: c.surface.clone(),
                char_range: c.char_range,
                morpheme_indices: c.morpheme_indices.clone(),
                grammatical_form: Some(c.label.clone()),
            });
        }
    }

    // ---------- 提取尾部 1 层 L4 外延活用（优先复用构式活用档案） ----------
    let (inflection_profile, tail_inflection) = if let Some(eval) = evaluated_inflection {
        if let Some(ti) = &eval.tail_summary {
            full_end = full_end.max(ti.char_range[1]);
            evidence.push(format!("tail_l4:{}", ti.summary_label));
        }
        evidence.push(format!("inflection:{}:{}", eval.profile.pos, eval.profile.form_key));
        (Some(eval.profile), eval.tail_summary)
    } else {
        let ti = tail_inflection_slot.as_ref().and_then(|slot_name| {
            let tail_m = constituents
                .iter()
                .find(|c| &c.slot_name == slot_name)
                .and_then(|c| c.morpheme_indices.last().copied())
                .unwrap_or(end_m);
            ctx.extract_tail_inflection(tail_m, end_m)
        });
        if let Some(t) = &ti {
            full_end = full_end.max(t.char_range[1]);
            evidence.push(format!("tail_l4:{}", t.summary_label));
        }
        (None, ti)
    };

    // ---------- 阴影屏蔽 L4 伪活用与 L7 从句折叠提示 ----------
    let shadowed_l4_operator_ids = if *shadow_l4_inside {
        ctx.collect_shadowed_l4(&skel_morphemes)
    } else {
        Vec::new()
    };

    let clause_folding_hint = if *clause_folding {
        let outer_c = ctx.morpheme_to_clause[effective_end_m].map(|i| ctx.phrase.clauses[i].id.clone());
        let inner_c = antecedent_head_m
            .and_then(|m| ctx.morpheme_to_clause[m])
            .map(|i| ctx.phrase.clauses[i].id.clone());
        if outer_c != inner_c && inner_c.is_some() {
            Some(ClauseFoldingHint {
                outer_clause_id: outer_c,
                inner_clause_id: inner_c,
                folded_range: [full_start, full_end],
                label: refined_role.clone().unwrap_or_else(|| "复合谓语".into()),
            })
        } else {
            None
        }
    } else {
        None
    };

    // ---------- 判定接续分支与多义分支（静态词条交由前端按 entry_id 合成） ----------
    let actual_surface = if let Some(ti) = &tail_inflection {
        ctx.slice([skel_char_range[0], ti.char_range[1]])
    } else {
        skel_surface.clone()
    };

    let branch_eval = evaluate_branch_rules(
        &rule.branch_rules,
        &variant_ids,
        inflection_profile.as_ref().map(|p| p.form_key.as_str()),
        matched_antecedent_kind.as_deref(),
        antecedent_is_negative,
        antecedent_is_past,
        antecedent_is_te_iru,
        antecedent_is_non_volitional,
        host_is_past,
        host_is_negative,
    );

    let occ_id = format!("const:{}:{}:{}", rule.id, skel_char_range[0], skel_char_range[1]);
    let mut all_ms: BTreeSet<usize> = skel_morphemes.iter().copied().collect();
    if let Some(ti) = &tail_inflection {
        all_ms.extend(ti.morpheme_indices.iter().copied());
    }
    diagnostics.push(ConstructionDiagnostic {
        rule_id: rule.id.clone(),
        pass: rule.pass,
        outcome: "matched".into(),
        char_range: skel_char_range,
        surface: actual_surface.clone(),
        reason: evidence.join(" | "),
    });

    Some(RawCandidate {
        priority: rule.priority,
        sense_resolution: branch_eval.matched_sense_resolution,
        occurrence: ConstructionOccurrence {
            id: occ_id,
            rule_id: rule.id.clone(),
            entry_id: rule.entry_id.clone(),
            pass: rule.pass,
            category: rule.category,
            status: branch_eval.status,
            actual_surface,
            skeleton_ranges: vec![skel_char_range],
            full_span_range: [full_start, full_end],
            morpheme_indices: all_ms.into_iter().collect(),
            constituents,
            slots,
            variant_ids,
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
            shadowed_l4_operator_ids,
            clause_folding_hint,
            refined_role: refined_role.clone(),
            clause_relation_kind: *clause_relation_kind,
            evidence,
        },
    })
}

fn classify_antecedent_kind(
    ctx: &EvalContext,
    head_m: usize,
    linking_bridge: Option<&str>,
    accept: &[String],
) -> Option<String> {
    let ud_pos = ctx.ud_pos(head_m);
    let b_idx = ctx.morpheme_to_bunsetsu[head_m];
    let cform = ctx.unidic_cform(head_m);
    let had_linking_no = linking_bridge == Some("no");
    let had_linking_na = linking_bridge == Some("na");
    let had_linking_dearu = linking_bridge == Some("dearu");

    let head_pos = ctx.pos_major(head_m);
    let head_is_particle = head_pos == "助詞";
    let head_is_letter_symbol =
        head_pos == "記号" && ctx.morphemes[head_m].pos[1].as_deref() == Some("文字");
    let head_in_bunsetsu_head = b_idx.is_some_and(|bi| {
        ctx.phrase.bunsetsu[bi]
            .head_morpheme_indices
            .contains(&head_m)
    });
    let is_nominal_head = !head_is_particle
        && !matches!(head_pos, "助動詞" | "動詞" | "形容詞")
        && (ud_pos.is_some_and(|p| p.is_nominal())
            || head_is_letter_symbol
            || (head_in_bunsetsu_head
                && b_idx.is_some_and(|bi| ctx.phrase.bunsetsu[bi].head_identity.ud_pos.is_nominal()))
            || ctx
                .alignment
                .primary_token_for_morpheme(head_m)
                .and_then(|gt| gt.pos.as_deref())
                .is_some_and(|p| matches!(p, "NOUN" | "PROPN" | "PRON"))
            || matches!(head_pos, "名詞" | "代名詞"));
    let is_sahen_noun = ctx.morphemes[head_m].pos[2].as_deref() == Some("サ変可能")
        || ctx.morphemes[head_m].pos[1].as_deref() == Some("サ変可能");
    let is_adj_i = head_pos == "形容詞"
        || (!head_is_particle && ud_pos == Some(UdPos::Adj) && head_pos != "形状詞");
    let is_pred_head = !head_is_particle
        && (ud_pos.is_some_and(|p| p.is_inflectable_predicate())
            || matches!(head_pos, "動詞" | "形容詞" | "助動詞" | "形状詞")
            || (head_in_bunsetsu_head
                && b_idx.is_some_and(|bi| ctx.phrase.bunsetsu[bi].is_predicate)));
    let is_interrogative_clause = head_is_particle
        && matches!(ctx.morphemes[head_m].surface.as_str(), "か" | "かしら")
        && head_m > 0
        && !ctx.is_punct_or_comma(head_m - 1);
    let is_te_iru = b_idx.is_some_and(|bi| ctx.bunsetsu_has_te_iru(bi));
    let is_te = matches!(ctx.morphemes[head_m].surface.as_str(), "て" | "で")
        && matches!(ctx.pos_major(head_m), "助詞" | "助動詞")
        || ctx.has_l4_operator(head_m, "te_connection")
        || ctx.has_l4_operator(head_m, "te_form")
        || ctx.has_l4_operator(head_m, "de_form");
    let is_tara = ctx.has_l4_operator(head_m, "tara_condition")
        || matches!(ctx.morphemes[head_m].surface.as_str(), "たら" | "だら");
    let is_ba = ctx.has_l4_operator(head_m, "ba_connection")
        || (ctx.morphemes[head_m].surface == "ば" && ctx.pos_major(head_m) == "助詞");
    let is_past = b_idx.is_some_and(|bi| ctx.bunsetsu_has_past(bi))
        || (matches!(ctx.morphemes[head_m].surface.as_str(), "た" | "だ")
            && ctx.pos_major(head_m) == "助動詞");
    let is_negative = b_idx.is_some_and(|bi| ctx.bunsetsu_has_l4_operator(bi, "negative"));
    let is_polite = b_idx.is_some_and(|bi| ctx.bunsetsu_has_polite(bi));
    let is_volitional = ctx.has_l4_operator(head_m, "volitional")
        || cform.starts_with("意志推量形")
        || b_idx.is_some_and(|bi| ctx.bunsetsu_has_l4_operator(bi, "volitional"));
    let is_irrealis = cform.starts_with("未然形")
        || ctx.morpheme_to_chains[head_m].iter().any(|&ci| {
            ctx.morphology.chains[ci].final_state.form == ConnectionForm::Irrealis
        });
    let is_continuative = cform.starts_with("連用形")
        || ctx.morpheme_to_chains[head_m].iter().any(|&ci| {
            ctx.morphology.chains[ci].final_state.form == ConnectionForm::Continuative
        });
    let is_verb_dict = (ctx.pos_major(head_m) == "動詞" || ud_pos == Some(UdPos::Verb))
        && !is_past
        && !is_negative
        && !is_te
        && !is_te_iru
        && !is_volitional
        && !is_irrealis
        && (cform.starts_with("終止形") || cform.starts_with("連体形") || cform.is_empty());

    for acc in accept {
        match acc.as_str() {
            "verb_volitional" if is_volitional => return Some("verb_volitional".into()),
            "verb_irrealis" if is_irrealis => return Some("verb_irrealis".into()),
            "verb_continuative" if is_continuative && is_pred_head => {
                return Some("verb_continuative".into());
            }
            "verb_te_iru" if is_te_iru && !is_past => return Some("verb_te_iru".into()),
            "verb_te" if is_te => return Some("verb_te".into()),
            "verb_tara" if is_tara => return Some("verb_tara".into()),
            "verb_conditional_ba" if is_ba => return Some("verb_conditional_ba".into()),
            "verb_past" if is_past && is_pred_head => return Some("verb_past".into()),
            "verb_negative" if is_negative && is_pred_head => return Some("verb_negative".into()),
            "verb_dict" if is_verb_dict => return Some("verb_dict".into()),
            "adj_i" if is_adj_i && !had_linking_no => return Some("adj_i".into()),
            "adj_na_attributive" if had_linking_na => return Some("adj_na_attributive".into()),
            "copula_dearu" if had_linking_dearu => return Some("copula_dearu".into()),
            "sahen_nominal_no" if had_linking_no && is_sahen_noun => {
                return Some("sahen_nominal_no".into());
            }
            "nominal_no" if had_linking_no && is_nominal_head => return Some("nominal_no".into()),
            "clause_past" if is_pred_head && is_past && !had_linking_no => {
                return Some("clause_past".into());
            }
            "clause_negative" if is_pred_head && is_negative && !had_linking_no => {
                return Some("clause_negative".into());
            }
            "clause_plain" if (is_pred_head || had_linking_na || had_linking_dearu) && !had_linking_no && !is_polite => {
                return Some("clause_plain".into());
            }
            "clause" if (is_pred_head || had_linking_na || had_linking_dearu) && !had_linking_no => {
                return Some("clause".into());
            }
            "predicate_any" if is_pred_head || had_linking_na || had_linking_dearu || linking_bridge == Some("da") => {
                return Some("predicate_any".into());
            }
            "nominal" if is_nominal_head => return Some("nominal".into()),
            "interrogative_clause" if is_interrogative_clause => {
                return Some("interrogative_clause".into());
            }
            _ => {}
        }
    }
    None
}

struct LocalExclusionEvalInput<'a> {
    actual_start_m: usize,
    end_m: usize,
    skel_morphemes: &'a [usize],
    host_is_negative: bool,
    host_is_past: bool,
}

struct LocalExclusionOutcome {
    passed: bool,
    reason: Option<String>,
    evidence: Option<&'static str>,
}

impl LocalExclusionOutcome {
    fn pass() -> Self {
        Self {
            passed: true,
            reason: None,
            evidence: None,
        }
    }

    fn reject(reason: Option<String>) -> Self {
        Self {
            passed: false,
            reason,
            evidence: None,
        }
    }
}

fn eval_local_exclusion_expr(
    ctx: &EvalContext,
    input: &LocalExclusionEvalInput<'_>,
    expr: &CompiledExpr,
) -> LocalExclusionOutcome {
    match expr {
        CompiledExpr::True => LocalExclusionOutcome::pass(),
        CompiledExpr::Not(inner) => {
            let sub = eval_local_exclusion_expr(ctx, input, inner);
            if sub.passed {
                LocalExclusionOutcome::reject(None)
            } else {
                LocalExclusionOutcome::pass()
            }
        }
        CompiledExpr::And(items) => {
            let mut ev = None;
            for item in items {
                let sub = eval_local_exclusion_expr(ctx, input, item);
                if !sub.passed {
                    return sub;
                }
                if sub.evidence.is_some() {
                    ev = sub.evidence;
                }
            }
            LocalExclusionOutcome {
                passed: true,
                reason: None,
                evidence: ev,
            }
        }
        CompiledExpr::Or(items) => {
            let mut last_reason = None;
            for item in items {
                let sub = eval_local_exclusion_expr(ctx, input, item);
                if sub.passed {
                    return sub;
                }
                if sub.reason.is_some() {
                    last_reason = sub.reason;
                }
            }
            LocalExclusionOutcome::reject(last_reason)
        }
        CompiledExpr::Atom(atom) => eval_local_exclusion_atom(ctx, input, atom),
    }
}

fn is_end_sentence_final(ctx: &EvalContext, end_m: usize) -> bool {
    let next_m = end_m + 1;
    if next_m >= ctx.morphemes.len() || ctx.is_hard_punct(next_m) {
        return true;
    }
    let is_fp = matches!(
        ctx.morphemes[next_m].surface.as_str(),
        "よ" | "ね" | "ねえ" | "ねぇ" | "さ" | "な" | "わ" | "ぞ" | "ぜ" | "か" | "かな"
    ) && ctx.pos_major(next_m) == "助詞";
    is_fp && (next_m + 1 >= ctx.morphemes.len() || ctx.is_hard_punct(next_m + 1))
}

fn eval_local_exclusion_atom(
    ctx: &EvalContext,
    input: &LocalExclusionEvalInput<'_>,
    atom: &AtomPredicate,
) -> LocalExclusionOutcome {
    let actual_start_m = input.actual_start_m;
    let end_m = input.end_m;
    match atom {
        AtomPredicate::SkelRequireRepeatedVerb => {
            // 两侧采用同一分词来源，避免「待ち」被另一个词典按名词解释。
            let repeated = actual_start_m.checked_sub(1).is_some_and(|left| {
                let first = &ctx.morphemes[left];
                let last = &ctx.morphemes[end_m];
                first.lemma.is_some() && first.lemma == last.lemma
            });
            if repeated {
                LocalExclusionOutcome::pass()
            } else {
                LocalExclusionOutcome::reject(Some("前后动词的词元不同".into()))
            }
        }
        AtomPredicate::SkelRequireClauseInitial => {
            let prev_in_same_bunsetsu = actual_start_m > 0
                && !ctx.is_punct_or_comma(actual_start_m - 1)
                && ctx.morpheme_to_bunsetsu[actual_start_m - 1].is_some()
                && ctx.morpheme_to_bunsetsu[actual_start_m - 1]
                    == ctx.morpheme_to_bunsetsu[actual_start_m];
            let is_init = actual_start_m == 0
                || (!prev_in_same_bunsetsu
                    && (ctx.is_punct_or_comma(actual_start_m - 1)
                        || ctx.ud_pos(actual_start_m - 1) == Some(UdPos::Cconj)));
            if !is_init {
                LocalExclusionOutcome::reject(Some(
                    "非句首或分句首位置（require_clause_initial 拦截）".into(),
                ))
            } else {
                LocalExclusionOutcome {
                    passed: true,
                    reason: None,
                    evidence: Some("position:clause_initial"),
                }
            }
        }
        AtomPredicate::SkelRequireNonClauseInitial => {
            let is_init = actual_start_m == 0
                || ctx.is_punct_or_comma(actual_start_m - 1)
                || ctx.ud_pos(actual_start_m - 1) == Some(UdPos::Cconj);
            if is_init {
                LocalExclusionOutcome::reject(None)
            } else {
                LocalExclusionOutcome::pass()
            }
        }
        AtomPredicate::SkelRequireSentenceFinal => {
            if is_end_sentence_final(ctx, end_m) {
                LocalExclusionOutcome::pass()
            } else {
                LocalExclusionOutcome::reject(None)
            }
        }
        AtomPredicate::SkelRequireNonSentenceFinal => {
            if is_end_sentence_final(ctx, end_m) {
                LocalExclusionOutcome::reject(None)
            } else {
                LocalExclusionOutcome::pass()
            }
        }
        AtomPredicate::SkelRequireHostClauseNegative => {
            if input.host_is_negative {
                LocalExclusionOutcome::pass()
            } else {
                LocalExclusionOutcome::reject(None)
            }
        }
        AtomPredicate::SkelRequireHostClausePast => {
            if input.host_is_past {
                LocalExclusionOutcome::pass()
            } else {
                LocalExclusionOutcome::reject(None)
            }
        }
        AtomPredicate::SkelExcludePrecededByCaseNi => {
            if actual_start_m > 0 && ctx.morphemes[actual_start_m - 1].surface == "に" {
                LocalExclusionOutcome::reject(Some(
                    "前接格助词「に」（应属 G1 复合格助词而非 G6 句首接续词）".into(),
                ))
            } else {
                LocalExclusionOutcome::pass()
            }
        }
        AtomPredicate::SkelExcludePrecededBySurfaces(list) => {
            if actual_start_m > 0 {
                let prev_s = ctx.morphemes[actual_start_m - 1].surface.as_str();
                if list.iter().any(|x| x == prev_s) {
                    return LocalExclusionOutcome::reject(None);
                }
            }
            LocalExclusionOutcome::pass()
        }
        AtomPredicate::SkelExcludeVerbWithObj => {
            if ctx.alignment.has_ginza {
                let skel_tokens: HashSet<usize> = input
                    .skel_morphemes
                    .iter()
                    .flat_map(|&m| ctx.alignment.morpheme_to_tokens[m].iter().copied())
                    .collect();
                for &st in &skel_tokens {
                    if ctx.alignment.tokens[st].pos.as_deref() == Some("VERB") {
                        let has_obj = ctx.alignment.tokens[st].incoming_deps.iter().any(|e| {
                            e.label == "obj" && !skel_tokens.contains(&e.dependent_index)
                        });
                        if has_obj {
                            return LocalExclusionOutcome::reject(Some(
                                "骨架内动词带有独立 obj 直接宾语，属字面动宾而非复合格助词".into(),
                            ));
                        }
                    }
                }
            }
            LocalExclusionOutcome::pass()
        }
        AtomPredicate::SkelExcludeTrailingSurfaces(list) => {
            let next_m = end_m + 1;
            if next_m < ctx.morphemes.len() {
                let next_s = ctx.morphemes[next_m].surface.as_str();
                if list.iter().any(|x| x == next_s) {
                    return LocalExclusionOutcome::reject(Some(format!(
                        "后接「{next_s}」，排除本接续形（归属其他谓语构式）"
                    )));
                }
            }
            LocalExclusionOutcome::pass()
        }
        AtomPredicate::SkelExcludeFollowedByParticle(list) => {
            let next_m = end_m + 1;
            if next_m < ctx.morphemes.len() && ctx.pos_major(next_m) == "助詞" {
                let next_s = ctx.morphemes[next_m].surface.as_str();
                if list.iter().any(|x| x == next_s) {
                    return LocalExclusionOutcome::reject(None);
                }
            }
            LocalExclusionOutcome::pass()
        }
        AtomPredicate::SkelExcludeFollowedBySpeechVerb => {
            let ends_with_topic_wa_ba =
                matches!(ctx.morphemes[end_m].surface.as_str(), "は" | "ば" | "も");
            if !ends_with_topic_wa_ba {
                for probe in (end_m + 1)..=(end_m + 2).min(ctx.morphemes.len().saturating_sub(1)) {
                    if ctx.is_punct_or_comma(probe) {
                        break;
                    }
                    let lem = ctx.primary_lemma(probe);
                    let is_demo_iu = matches!(lem.as_str(), "言う" | "いう")
                        && probe > end_m + 1
                        && matches!(
                            ctx.morphemes[probe - 1].surface.as_str(),
                            "そう" | "こう" | "ああ" | "どう"
                        );
                    if !is_demo_iu
                        && matches!(
                            lem.as_str(),
                            "言う"
                                | "いう"
                                | "思う"
                                | "聞く"
                                | "話す"
                                | "考える"
                                | "感じる"
                                | "伝える"
                                | "頼む"
                                | "命じる"
                                | "指示"
                                | "書く"
                                | "呼ぶ"
                                | "決める"
                        )
                    {
                        return LocalExclusionOutcome::reject(None);
                    }
                }
            }
            LocalExclusionOutcome::pass()
        }
        AtomPredicate::SkelExcludeFollowedByPerceptionVerb => {
            for probe in (end_m + 1)..=(end_m + 2).min(ctx.morphemes.len().saturating_sub(1)) {
                if ctx.is_punct_or_comma(probe) {
                    break;
                }
                let lem = ctx.primary_lemma(probe);
                if matches!(
                    lem.as_str(),
                    "見える"
                        | "みえる"
                        | "感じる"
                        | "かんじる"
                        | "思える"
                        | "おもえる"
                        | "聞こえる"
                        | "きこえる"
                        | "映る"
                        | "響く"
                ) {
                    return LocalExclusionOutcome::reject(None);
                }
            }
            LocalExclusionOutcome::pass()
        }
        AtomPredicate::SkelExcludeFollowedByNoun => {
            let next_m = end_m + 1;
            if next_m < ctx.morphemes.len()
                && ctx.ud_pos(next_m).is_some_and(|p| p.is_nominal())
            {
                return LocalExclusionOutcome::reject(Some(
                    "后紧接体言名词，属连体修饰而非逆接接续".into(),
                ));
            }
            LocalExclusionOutcome::pass()
        }
        AtomPredicate::SkelExcludeFollowedByCaseWoGa => {
            let next_m = end_m + 1;
            if next_m < ctx.morphemes.len()
                && matches!(ctx.morphemes[next_m].surface.as_str(), "を" | "が")
            {
                return LocalExclusionOutcome::reject(Some(
                    "后接格助词「を/が」，属实词名词而非从句接续".into(),
                ));
            }
            LocalExclusionOutcome::pass()
        }
        _ => LocalExclusionOutcome::pass(),
    }
}

fn eval_antecedent_exclusion_expr(
    ctx: &EvalContext,
    head_m: usize,
    raw_label: &str,
    expr: &CompiledExpr,
) -> LocalExclusionOutcome {
    match expr {
        CompiledExpr::True => LocalExclusionOutcome::pass(),
        CompiledExpr::Not(inner) => {
            let sub = eval_antecedent_exclusion_expr(ctx, head_m, raw_label, inner);
            if sub.passed {
                LocalExclusionOutcome::reject(None)
            } else {
                LocalExclusionOutcome::pass()
            }
        }
        CompiledExpr::And(items) => {
            for item in items {
                let sub = eval_antecedent_exclusion_expr(ctx, head_m, raw_label, item);
                if !sub.passed {
                    return sub;
                }
            }
            LocalExclusionOutcome::pass()
        }
        CompiledExpr::Or(items) => {
            let mut last_reason = None;
            for item in items {
                let sub = eval_antecedent_exclusion_expr(ctx, head_m, raw_label, item);
                if sub.passed {
                    return sub;
                }
                if sub.reason.is_some() {
                    last_reason = sub.reason;
                }
            }
            LocalExclusionOutcome::reject(last_reason)
        }
        CompiledExpr::Atom(atom) => match atom {
            AtomPredicate::AntExcludePos(pos_list) => {
                let ant_b = ctx.morpheme_to_bunsetsu[head_m];
                let has_excluded = pos_list.iter().any(|tag| {
                    let target_pos = UdPos::from_str_tag(tag);
                    if target_pos.is_some() && ctx.ud_pos(head_m) == target_pos {
                        return true;
                    }
                    if tag == "NUM" {
                        if let Some(bi) = ant_b {
                            let b = &ctx.phrase.bunsetsu[bi];
                            let has_num = b
                                .morpheme_indices
                                .iter()
                                .any(|&m| m <= head_m && ctx.ud_pos(m) == Some(UdPos::Num));
                            let is_pred = b.is_predicate;
                            if has_num && !is_pred {
                                return true;
                            }
                        }
                    }
                    false
                });
                if has_excluded {
                    LocalExclusionOutcome::reject(Some(format!(
                        "前接成分命中排除词性（{raw_label}），如数量基准非接续构式"
                    )))
                } else {
                    LocalExclusionOutcome::pass()
                }
            }
            AtomPredicate::AntExcludeLemmas(lem_list) => {
                let cands = ctx.lemma_candidates(head_m);
                if lem_list.iter().any(|l| cands.iter().any(|c| c == l)) {
                    LocalExclusionOutcome::reject(None)
                } else {
                    LocalExclusionOutcome::pass()
                }
            }
            AtomPredicate::AntExcludeVolitional => {
                if ctx.has_l4_operator(head_m, "volitional")
                    || ctx.unidic_cform(head_m).starts_with("意志推量形")
                {
                    LocalExclusionOutcome::reject(None)
                } else {
                    LocalExclusionOutcome::pass()
                }
            }
            AtomPredicate::AntExcludeAdverbTo => {
                if ctx.has_l4_operator(head_m, "adverb_to")
                    || ctx.has_l4_operator(head_m, "adverb_to_suru")
                    || ctx.pos_major(head_m) == "副詞"
                    || ctx.pos_major(head_m) == "形状詞"
                {
                    LocalExclusionOutcome::reject(None)
                } else {
                    LocalExclusionOutcome::pass()
                }
            }
            _ => LocalExclusionOutcome::pass(),
        },
    }
}

