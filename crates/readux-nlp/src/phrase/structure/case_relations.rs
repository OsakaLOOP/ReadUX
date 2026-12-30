//! 小句及逻辑句内基础格依存关系构建与谓语目标解析。

use super::modification::is_adnominal_case_combination;
use crate::{
    model::MorphemeToken,
    morphology::MorphologyArtifact,
    phrase::{
        clause::{effective_quote_scope, is_compatible_scope_target},
        is_adnominal_compound_case_surface, AnalysisStatus, BasicArgumentRole,
        BasicCaseMarkerKind, BasicCaseRelation, LogicalSentence, ModificationMethod,
        ModificationRelation, NormalizedBunsetsu, PhraseKind, PhraseUnit, QuoteScope,
        QuoteScopeKind, SyntacticClause, TokenIdentity, UdPos, is_quote_speech_predicate_lemma,
    },
};
use std::collections::{HashMap, HashSet};

#[allow(clippy::too_many_arguments)]
pub(super) fn build_basic_case_relations(
    morphemes: &[MorphemeToken],
    morphology: &MorphologyArtifact,
    token_identities: &[TokenIdentity],
    quote_scopes: &[QuoteScope],
    logical_sentences: &[LogicalSentence],
    bunsetsu_list: &[NormalizedBunsetsu],
    id_to_b_idx: &HashMap<&str, usize>,
    bunsetsu_to_sentence: &HashMap<usize, usize>,
    bunsetsu_to_clause: &HashMap<usize, &SyntacticClause>,
    phrases: &[PhraseUnit],
    head_to_phrase_ids: &HashMap<usize, Vec<String>>,
    coord_member_to_phrase: &HashMap<usize, usize>,
    modifications: &[ModificationRelation],
) -> Vec<BasicCaseRelation> {
    let mut relations = Vec::new();
    let mut l4_insertion_morphemes: HashSet<usize> = HashSet::new();
    let mut l4_adverb_to_morphemes: HashSet<usize> = HashSet::new();
    for chain in &morphology.chains {
        for op in &chain.operators {
            if op.kind == "insertion" || op.executor == "insertion" {
                let [s, e] = op.source_morpheme_range;
                for m in s..e {
                    l4_insertion_morphemes.insert(m);
                }
            } else if op.kind == "adverb_to" {
                let [s, e] = op.source_morpheme_range;
                for m in s..e {
                    l4_adverb_to_morphemes.insert(m);
                }
            }
        }
    }
    let clausal_mod_pairs: HashSet<(&str, &str)> = modifications
        .iter()
        .filter(|m| m.method == ModificationMethod::ClausalAdverbial)
        .map(|m| (m.modifier_id.as_str(), m.head_id.as_str()))
        .collect();

    // 预统计每个谓语文节是否已有显式「が」主语、「を」宾语与「は」主题，供区分 Subject / DirectObject / Topic 及裸体言推断。
    let mut predicates_with_ga_subject: HashSet<usize> = HashSet::new();
    let mut predicates_with_wo_object: HashSet<usize> = HashSet::new();
    let mut predicates_with_topic_wa: HashSet<usize> = HashSet::new();
    for b in bunsetsu_list {
        let Some(&target_idx) = b
            .dep_target_bunsetsu_id
            .as_deref()
            .and_then(|id| id_to_b_idx.get(id))
        else {
            continue;
        };
        if b.dep_label.as_deref() == Some("nsubj")
            && b.attachments
                .case_morpheme_indices
                .iter()
                .any(|&m| morphemes[m].surface == "が")
        {
            predicates_with_ga_subject.insert(target_idx);
        }
        if (b.dep_label.as_deref() == Some("obj")
            || b.attachments
                .case_morpheme_indices
                .iter()
                .any(|&m| morphemes[m].surface == "を"))
            && !b.attachments.case_morpheme_indices.iter().any(|&m| {
                token_identities[m].identity.has_subkind("compound_case_head")
            })
        {
            predicates_with_wo_object.insert(target_idx);
        }
        if b.attachments
            .case_morpheme_indices
            .iter()
            .any(|&m| token_identities[m].identity.has_subkind("topic_focus"))
        {
            predicates_with_topic_wa.insert(target_idx);
        }
    }

    for (b_idx, arg_b) in bunsetsu_list.iter().enumerate() {
        // 已被吸收为体言并列左侧成员的文节不单独作为重复论元，改由并列右主辞整体承载格关系
        if coord_member_to_phrase.contains_key(&b_idx) {
            continue;
        }
        // 跳过纯连体修饰项（「の」/「という」/「って」/「における・による・に対する・に関する・との・への」等连体复合助词与并列助词，归 ModificationRelation 或 Coordination 处理）
        let case_surf: String = arg_b
            .attachments
            .case_morpheme_indices
            .iter()
            .map(|&m| morphemes[m].surface.as_str())
            .collect();
        let target_is_nominal = arg_b
            .dep_target_bunsetsu_id
            .as_deref()
            .and_then(|id| id_to_b_idx.get(id))
            .is_some_and(|&idx| bunsetsu_list[idx].head_identity.ud_pos.is_nominal());
        let is_adnominal_case_skip = !arg_b.attachments.case_morpheme_indices.is_empty()
            && ((arg_b.dep_label.as_deref() == Some("nmod")
                && (is_adnominal_case_combination(arg_b, &case_surf, token_identities)
                    || arg_b.attachments.case_morpheme_indices.iter().all(|&m| {
                        matches!(
                            morphemes[m].surface.as_str(),
                            "の" | "と" | "いっ" | "いう" | "言う" | "言っ" | "云う" | "云っ" | "謂う" | "謂っ" | "た"
                        ) || token_identities[m].identity.has_subkind("parallel")
                            || token_identities[m].identity.has_subkind("appositive_tte")
                    })))
                || (target_is_nominal
                    && matches!(
                        arg_b.dep_label.as_deref(),
                        Some("nmod" | "amod" | "obl" | "acl")
                    )
                    && (is_adnominal_case_combination(arg_b, &case_surf, token_identities)
                        || case_surf == "の"
                        || crate::phrase::is_toiu_appositive_surface(&case_surf)
                        || arg_b
                            .attachments
                            .case_morpheme_indices
                            .iter()
                            .all(|&m| token_identities[m].identity.has_subkind("appositive_tte")))));
        let is_root_adnominal_compound_case = arg_b.dep_label.as_deref() == Some("ROOT")
            && is_adnominal_compound_case_surface(&case_surf);
        if is_adnominal_case_skip || is_root_adnominal_compound_case {
            continue;
        }

        let has_case_markers = !arg_b.attachments.case_morpheme_indices.is_empty();
        let is_zero_marked_adverbial = !has_case_markers
            && arg_b.head_identity.has_subkind("adverbial")
            && arg_b.dep_label.as_deref() == Some("obl");
        let is_zero_marked_bare_nominal = !has_case_markers
            && !is_zero_marked_adverbial
            && arg_b.head_identity.ud_pos.is_nominal()
            && !arg_b.is_predicate
            && arg_b.attachments.connective_morpheme_indices.is_empty()
            && arg_b.attachments.auxiliary_morpheme_indices.is_empty()
            && arg_b.attachments.final_particle_indices.is_empty()
            && (matches!(
                arg_b.dep_label.as_deref(),
                Some("nsubj" | "csubj" | "obj" | "dislocated" | "obl")
            ) || (arg_b.dep_label.as_deref() == Some("dep")
                && arg_b.dep_target_bunsetsu_id.is_some()));
        if !has_case_markers && !is_zero_marked_adverbial && !is_zero_marked_bare_nominal {
            continue;
        }

        let mut marker_indices = arg_b.attachments.case_morpheme_indices.clone();
        if has_case_markers {
            marker_indices.retain(|&m| {
                crate::phrase::shield::shielded_at(morphemes, m)
                    != Some(crate::lexicon::ShieldRole::LexicalizedParticle)
            });
            if marker_indices.is_empty() {
                continue;
            }
        }
        if let [m] = marker_indices.as_slice() {
            let i = *m;
            let prev = i.checked_sub(1).map(|j| &morphemes[j]);
            let next = morphemes.get(i + 1);
            // 程度副词「実に」与带定语的实义名词「木の実に」分开。
            if morphemes[i].surface == "に"
                && prev.is_some_and(|t| t.surface == "実")
                && (i == 1 || matches!(morphemes[i - 2].pos[0].as_deref(), Some("補助記号" | "助詞"))
                    && morphemes[i - 2].surface != "の")
                && next.is_some_and(|t| !matches!(t.surface.as_str(), "なる" | "成る"))
            {
                continue;
            }
            // 「たくはない」「恐くはない」中，否定紧接连用形和提示助词。
            if morphemes[i].surface == "は"
                && prev.is_some_and(|t| t.surface.ends_with('く')
                    && matches!(t.pos[0].as_deref(), Some("形容詞" | "助動詞")))
                && next.is_some_and(|t| matches!(t.surface.as_str(), "ない" | "なかっ" | "なく" | "無い"))
            {
                continue;
            }
        }
        // 已被 L4 insertion 吸收为活用链内部插入语（如「も」「まで」）不另作独立格关系；
        // 单「は」插入放行至 L9 `r1.case.ha` Stage 1 suppressions 区分链内否定（如「若くはない」）与跨文节让步/悬空连体。
        let is_single_ha =
            marker_indices.len() == 1 && morphemes[marker_indices[0]].surface == "は";
        if has_case_markers
            && !is_single_ha
            && marker_indices
                .iter()
                .all(|m| l4_insertion_morphemes.contains(m))
        {
            continue;
        }
        // 接续助词「て／で」后接焦点「は／も／こそ」（如「投げ出されては」「失敗しても」「読んでこそ」）属条件/让步/强调接续，不作独立格助词
        if has_case_markers
            && marker_indices.len() == 1
            && matches!(morphemes[marker_indices[0]].surface.as_str(), "は" | "も" | "こそ")
            && arg_b.attachments.connective_morpheme_indices.iter().any(|&cm| {
                cm + 1 == marker_indices[0]
                    && matches!(morphemes[cm].surface.as_str(), "て" | "で")
            })
        {
            continue;
        }
        // 准体助词「の／ん」后接格/焦点助词（如「挑撥するのは」）：仅当论元核心为用言/谓语从句时并入「〜のは」叠加层；
        // 体言省略替代「の＋は」（如「あの男のは」「君のは」）保留「は」作独立格关系。
        if has_case_markers && (arg_b.head_identity.ud_pos.is_inflectable_predicate() || arg_b.is_predicate) {
            let first_m = marker_indices[0];
            if first_m > 0
                && !marker_indices.contains(&(first_m - 1))
                && token_identities[first_m - 1].identity.has_subkind("nominalizer")
                && matches!(morphemes[first_m - 1].surface.as_str(), "の" | "ん")
            {
                let has_clausal_mod = arg_b
                    .dep_target_bunsetsu_id
                    .as_deref()
                    .is_some_and(|tid| clausal_mod_pairs.contains(&(arg_b.id.as_str(), tid)));
                if has_clausal_mod {
                    continue;
                }
                marker_indices.insert(0, first_m - 1);
            }
        }
        let marker_surface: String = marker_indices
            .iter()
            .map(|&m| morphemes[m].surface.as_str())
            .collect();

        let marker_kind = if is_zero_marked_adverbial || is_zero_marked_bare_nominal {
            BasicCaseMarkerKind::ZeroMarked
        } else if marker_indices.iter().any(|&m| {
            token_identities[m].identity.has_subkind("compound_case_head")
                || token_identities[m]
                    .identity
                    .fixed_group
                    .as_ref()
                    .is_some_and(|fg| fg.group_kind == "compound_case")
        }) {
            BasicCaseMarkerKind::CompoundCase
        } else if marker_indices
            .iter()
            .any(|&m| token_identities[m].identity.has_subkind("topic_focus"))
        {
            BasicCaseMarkerKind::TopicFocus
        } else {
            BasicCaseMarkerKind::SimpleCase
        };

        // 确定最外层闭合论元词组（优先 CoordinationPhrase > NominalizedPhrase > NominalPhrase > CompoundNominal）
        let best_phrase = head_to_phrase_ids.get(&b_idx).and_then(|ids| {
            ids.iter()
                .filter_map(|id| phrases.iter().find(|p| &p.id == id))
                .filter(|p| {
                    matches!(
                        p.kind,
                        PhraseKind::CoordinationPhrase
                            | PhraseKind::NominalizedPhrase
                            | PhraseKind::NominalPhrase
                            | PhraseKind::CompoundNominal
                    )
                })
                .max_by_key(|p| p.char_range[1] - p.char_range[0])
        });
        let argument_phrase_id = best_phrase.map(|p| p.id.clone());
        let argument_char_range = best_phrase
            .map(|p| p.char_range)
            .unwrap_or(arg_b.head_morpheme_range);

        // 确定目标谓语并执行引号范围约束校验
        let mut evidence = Vec::new();
        let (predicate_idx, repaired_by_scope) = resolve_case_target_predicate(
            b_idx,
            arg_b,
            morphemes,
            token_identities,
            bunsetsu_list,
            id_to_b_idx,
            bunsetsu_to_sentence,
            logical_sentences,
            quote_scopes,
        );
        let mut predicate_idx = predicate_idx;
        let mut adnominal_ga = false;
        // 文语代词可由多个词素组成，按完整文节判断所属关系。
        if let Some([modifier, head]) = bunsetsu_list.get(b_idx + 1..b_idx + 3) {
            if marker_surface == "が"
                && arg_b.morpheme_indices.first().is_some_and(|&m| {
                    morphemes[m].pos[0].as_deref() == Some("代名詞")
                })
                && modifier.dep_label.as_deref() == Some("nmod")
                && modifier.dep_target_bunsetsu_id.as_ref() == Some(&head.id)
                && modifier.morpheme_indices.last().is_some_and(|&m| morphemes[m].surface == "の")
                && head.morpheme_indices.windows(3).any(|ms| {
                    morphemes[ms[0]].surface == "中"
                        && morphemes[ms[1]].surface == "に"
                        && morphemes[ms[2]].surface == "も"
                })
            {
                predicate_idx = Some(b_idx + 2);
                adnominal_ga = true;
                evidence.push("adnominal_ga".into());
            }
        }
        // 放宽连体格助词「が」的识别（如「我が国」「君が代」「梅が香」）：
        // 当 `dep_label == nmod` 且指向同句右侧非谓语体言时标记为 `adnominal_ga`（Oblique），
        // 排除「〜のほうが」「〜ものが」「〜ことが」等常见形式体言主语，防止误伤一般主语。
        if !adnominal_ga
            && marker_surface == "が"
            && arg_b.dep_label.as_deref() == Some("nmod")
            && !arg_b.is_predicate
            && arg_b.head_identity.ud_pos.is_nominal()
        {
            if let Some(&target_idx) = arg_b
                .dep_target_bunsetsu_id
                .as_deref()
                .and_then(|id| id_to_b_idx.get(id))
            {
                let target_b = &bunsetsu_list[target_idx];
                let same_sent =
                    bunsetsu_to_sentence.get(&target_idx) == bunsetsu_to_sentence.get(&b_idx);
                let is_formal_subject_head = arg_b.head_morpheme_indices.last().is_some_and(|&m| {
                    let head_form = morphemes[m]
                        .lemma
                        .as_deref()
                        .unwrap_or(morphemes[m].surface.as_str());
                    matches!(
                        head_form,
                        "方" | "ほう"
                            | "もの"
                            | "物"
                            | "こと"
                            | "事"
                            | "わけ"
                            | "訳"
                            | "はず"
                            | "筈"
                            | "ところ"
                            | "所"
                            | "ため"
                            | "為"
                    )
                });
                if target_idx > b_idx
                    && same_sent
                    && !target_b.is_predicate
                    && target_b.head_identity.ud_pos.is_nominal()
                    && !is_formal_subject_head
                {
                    predicate_idx = Some(target_idx);
                    adnominal_ga = true;
                    evidence.push("adnominal_ga".into());
                }
            }
        }
        // 引文内的宾语指向从句谓语，如「人が英語を知らないと思って…」。
        if let Some([obj, quoted, thought]) = bunsetsu_list.get(b_idx + 1..b_idx + 4) {
            if marker_surface == "が"
                && predicate_idx.is_some_and(|idx| idx >= b_idx + 3)
                && obj.dep_target_bunsetsu_id.as_ref() == Some(&quoted.id)
                && obj.morpheme_indices.last().is_some_and(|&m| morphemes[m].surface == "を")
                && quoted.is_predicate
                && quoted.morpheme_indices.last().is_some_and(|&m| morphemes[m].surface == "と")
                && thought.head_morpheme_indices.iter().any(|&m| {
                    matches!(morphemes[m].lemma.as_deref(), Some("思う" | "考える"))
                })
            {
                predicate_idx = Some(b_idx + 2);
                evidence.push("quoted_predicate_with_object".into());
            }
        }
        // 比喻从句中的主语优先依存于「がごとく」前的用言。
        if marker_surface == "が" && predicate_idx.is_some_and(|idx| idx > b_idx + 1) {
            let next = &bunsetsu_list[b_idx + 1];
            if next.head_identity.ud_pos.is_inflectable_predicate()
                && next.morpheme_indices.iter().any(|&m| {
                    morphemes[m].surface == "が"
                        && morphemes.get(m + 1).is_some_and(|t| t.lemma.as_deref() == Some("ごとし"))
                })
            {
                predicate_idx = Some(b_idx + 1);
                evidence.push("simile_clause_subject".into());
            }
        }
        if is_zero_marked_bare_nominal && predicate_idx.is_none() {
            continue;
        }
        // 谓语文节内部 L4 插入助词（如「なさそうでもないな」中的「も」后接同文节「ない」），
        // 且无外部目标谓语时，归属 L4 活用链与 L9 连续活用分组，不生成空目标格关系。
        if predicate_idx.is_none()
            && arg_b.is_predicate
            && has_case_markers
            && arg_b
                .attachments
                .auxiliary_morpheme_indices
                .iter()
                .copied()
                .max()
                .is_some_and(|max_aux| marker_indices.iter().all(|&m| m < max_aux))
        {
            continue;
        }
        // 跳过副词性/情态修饰/词汇化/训读送假名「〜と」（结合目标谓语与「を」宾语状态，兼容有/无 GiNZA 模式）
        let adverb_target_idx = predicate_idx.or_else(|| {
            arg_b
                .dep_target_bunsetsu_id
                .as_deref()
                .and_then(|id| id_to_b_idx.get(id).copied())
        });
        let target_has_wo_object = adverb_target_idx.is_some_and(|idx| {
            predicates_with_wo_object.contains(&idx)
                || (b_idx > 0
                    && bunsetsu_to_sentence.get(&b_idx) == bunsetsu_to_sentence.get(&idx)
                    && (0..b_idx)
                        .rev()
                        .take_while(|&prev_i| {
                            bunsetsu_to_sentence.get(&prev_i) == bunsetsu_to_sentence.get(&b_idx)
                                && !bunsetsu_list[prev_i].is_predicate
                        })
                        .any(|prev_i| {
                            bunsetsu_list[prev_i]
                                .attachments
                                .case_morpheme_indices
                                .iter()
                                .any(|&m| {
                                    morphemes[m].surface == "を"
                                        && !token_identities[m]
                                            .identity
                                            .has_subkind("compound_case_head")
                                })
                        }))
        });
        if super::is_adverbial_to_bunsetsu(
            arg_b,
            morphemes,
            Some(&l4_adverb_to_morphemes),
            target_has_wo_object,
        ) {
            continue;
        }
        if repaired_by_scope
            || arg_b
                .adjustments
                .iter()
                .any(|a| a == "repaired_by:quote_scope_dep")
        {
            evidence.push("repaired_by:quote_scope_check".into());
        } else if arg_b
            .adjustments
            .iter()
            .any(|a| a == "reattach_topic_out_of_acl")
        {
            evidence.push("repaired_by:topic_out_of_acl".into());
        } else if arg_b.dep_target_bunsetsu_id.is_some() {
            evidence.push("ginza_dep".into());
        }

        let target_is_speech = predicate_idx.is_some_and(|p_idx| {
            bunsetsu_list[p_idx].head_morpheme_indices.iter().any(|&m| {
                let lemma = morphemes[m].lemma.as_deref().unwrap_or(&morphemes[m].surface);
                is_quote_speech_predicate_lemma(lemma)
            })
        });
        let target_is_only_hanasu = predicate_idx.is_some_and(|p_idx| {
            bunsetsu_list[p_idx].head_morpheme_indices.iter().all(|&m| {
                (morphemes[m].lemma.as_deref().unwrap_or(&morphemes[m].surface)) == "話す"
            })
        });

        let ends_with_quotative_tte = marker_indices.last().is_some_and(|&m| {
            morphemes[m].surface == "って"
                && token_identities[m].identity.ud_pos == UdPos::Adp
                && !token_identities[m].identity.has_subkind("appositive_tte")
                && !token_identities[m].identity.has_subkind("topic_focus")
        });
        let is_quote_to_stack = matches!(marker_surface.as_str(), "と" | "とは" | "って")
            || ends_with_quotative_tte
            || (marker_indices.first().is_some_and(|&m| {
                morphemes[m].surface == "と"
                    && morphemes[m].pos[1].as_deref() == Some("格助詞")
            }) && marker_indices[1..]
                .iter()
                .all(|&m| morphemes[m].pos[0].as_deref() == Some("助詞")));

        // 若「と/とは/って」或其叠焦序列（如「としか」）位于或紧贴闭合引号，提取所属 QuoteScope，供 QuoteComplement 判定与完整引文范围使用
        let matching_quote_scope = is_quote_to_stack
            .then(|| {
                quote_scopes
                    .iter()
                    .filter(|qs| {
                        matches!(qs.kind, QuoteScopeKind::Quote | QuoteScopeKind::BookQuote)
                    })
                    .filter(|qs| {
                        (qs.char_range[0] <= arg_b.head_morpheme_range[0]
                            && arg_b.head_morpheme_range[1] <= qs.char_range[1]
                            && arg_b.char_range[1] >= qs.char_range[1])
                            || (arg_b.head_morpheme_range[0] >= qs.char_range[1]
                                && arg_b.char_range[0] <= qs.char_range[1])
                    })
                    .max_by_key(|qs| qs.char_range[1] - qs.char_range[0])
            })
            .flatten();

        let speech_trigger = target_is_speech
            && (!target_is_only_hanasu
                || !arg_b.head_identity.ud_pos.is_nominal()
                || matches!(marker_surface.as_str(), "とは" | "って")
                || ends_with_quotative_tte
                || (is_quote_to_stack && marker_indices.len() >= 2));

        let arg_is_interjection = arg_b.head_identity.ud_pos == UdPos::Intj
            || arg_b
                .head_morpheme_indices
                .iter()
                .any(|&m| morphemes[m].pos[0].as_deref() == Some("感動詞"));
        let dep_label = arg_b.dep_label.as_deref().unwrap_or("");
        let mut status = AnalysisStatus::Observed;
        let role = if adnominal_ga {
            BasicArgumentRole::Oblique
        } else if marker_kind == BasicCaseMarkerKind::CompoundCase
            && !(ends_with_quotative_tte
                && (speech_trigger
                    || dep_label == "ccomp"
                    || arg_b.is_predicate
                    || matching_quote_scope.is_some()))
        {
            // 复合助词角色覆写（例如「経験を通じて」即使原始边为 obj 也覆写为 CompoundOblique）
            if dep_label == "obj" {
                evidence.push("override_compound_case_obj".into());
            }
            BasicArgumentRole::CompoundOblique
        } else if is_quote_to_stack
            && (speech_trigger
                || dep_label == "ccomp"
                || arg_b.is_predicate
                || arg_is_interjection
                || matching_quote_scope.is_some())
        {
            // 引用「と」/「って」及其焦点叠加序列（如「としか」「とは」）归并
            evidence.push("normalized_quote_complement".into());
            BasicArgumentRole::QuoteComplement
        } else if is_zero_marked_bare_nominal {
            let ent = arg_b.head_identity.entity_label.as_deref().unwrap_or("");
            let is_temporal_ent = ent == "Date"
                || ent == "Time"
                || ent == "Era"
                || ent == "Age"
                || ent.starts_with("Period_")
                || ent.starts_with("Timex_");
            let is_quantifier = arg_b.head_identity.ud_pos == UdPos::Num
                || ent.starts_with("N_")
                || ent.starts_with("Numex")
                || matches!(ent, "Frequency" | "Ordinal_Number" | "Rank" | "Percent" | "Money");
            let is_location_ent = matches!(
                ent,
                "Location" | "Location_Other" | "City" | "Province" | "Country"
                    | "Domestic_Region" | "GPE_Other" | "Facility" | "Facility_Part"
                    | "Station" | "GOE_Other"
            );
            let is_animate = arg_b.head_identity.ud_pos == UdPos::Pron
                || matches!(ent, "Person" | "God" | "Organization" | "Company" | "School" | "Animal");

            if matches!(dep_label, "nsubj" | "csubj") {
                evidence.push("zero_marked_nsubj".into());
                BasicArgumentRole::Subject
            } else if dep_label == "obj" {
                evidence.push("zero_marked_obj".into());
                BasicArgumentRole::DirectObject
            } else if dep_label == "dislocated" {
                evidence.push("zero_marked_dislocated".into());
                BasicArgumentRole::Topic
            } else if is_temporal_ent || is_quantifier {
                evidence.push(if is_quantifier {
                    "zero_marked_quantifier".into()
                } else {
                    "zero_marked_adverbial".into()
                });
                BasicArgumentRole::Oblique
            } else if is_location_ent {
                evidence.push("zero_marked_bare_nominal_oblique".into());
                status = AnalysisStatus::Candidate;
                BasicArgumentRole::Oblique
            } else if is_animate {
                status = AnalysisStatus::Candidate;
                if predicate_idx.is_some_and(|p| !predicates_with_ga_subject.contains(&p)) {
                    evidence.push("zero_marked_bare_nominal_subject".into());
                    BasicArgumentRole::Subject
                } else if predicate_idx.is_some_and(|p| !predicates_with_topic_wa.contains(&p)) {
                    evidence.push("zero_marked_bare_nominal_topic".into());
                    BasicArgumentRole::Topic
                } else {
                    evidence.push("zero_marked_bare_nominal_target".into());
                    BasicArgumentRole::IndirectTarget
                }
            } else {
                status = AnalysisStatus::Candidate;
                if predicate_idx.is_some_and(|p| {
                    predicates_with_ga_subject.contains(&p) && !predicates_with_wo_object.contains(&p)
                }) {
                    evidence.push("zero_marked_bare_nominal_obj".into());
                    BasicArgumentRole::DirectObject
                } else if predicate_idx.is_some_and(|p| {
                    !predicates_with_ga_subject.contains(&p) && predicates_with_wo_object.contains(&p)
                }) {
                    evidence.push("zero_marked_bare_nominal_subject".into());
                    BasicArgumentRole::Subject
                } else if predicate_idx.is_some_and(|p| !predicates_with_topic_wa.contains(&p)) {
                    evidence.push("zero_marked_bare_nominal_topic".into());
                    BasicArgumentRole::Topic
                } else {
                    evidence.push("zero_marked_bare_nominal_oblique".into());
                    BasicArgumentRole::Oblique
                }
            }
        } else if matches!(dep_label, "nsubj" | "csubj") {
            if marker_kind == BasicCaseMarkerKind::TopicFocus
                && predicate_idx.is_some_and(|p| predicates_with_ga_subject.contains(&p))
            {
                BasicArgumentRole::Topic
            } else {
                BasicArgumentRole::Subject
            }
        } else if dep_label == "obj" || marker_surface == "を" {
            BasicArgumentRole::DirectObject
        } else if marker_kind == BasicCaseMarkerKind::TopicFocus {
            BasicArgumentRole::Topic
        } else if matches!(marker_surface.as_str(), "に" | "へ") {
            BasicArgumentRole::IndirectTarget
        } else if marker_surface == "が" {
            BasicArgumentRole::Subject
        } else {
            BasicArgumentRole::Oblique
        };

        let (marker_kind, marker_surface, marker_indices) =
            if role == BasicArgumentRole::QuoteComplement
                && ends_with_quotative_tte
                && marker_indices.len() >= 2
            {
                let last_m = *marker_indices.last().unwrap();
                (
                    BasicCaseMarkerKind::SimpleCase,
                    morphemes[last_m].surface.clone(),
                    vec![last_m],
                )
            } else {
                (marker_kind, marker_surface, marker_indices)
            };

        let argument_char_range = if role == BasicArgumentRole::QuoteComplement {
            matching_quote_scope
                .map(|qs| qs.char_range)
                .unwrap_or(argument_char_range)
        } else {
            argument_char_range
        };

        let clause_id = predicate_idx
            .and_then(|p_idx| bunsetsu_to_clause.get(&p_idx))
            .or_else(|| bunsetsu_to_clause.get(&b_idx))
            .map(|c| c.id.clone());

        relations.push(BasicCaseRelation {
            id: format!("cr{}", relations.len()),
            argument_bunsetsu_id: arg_b.id.clone(),
            argument_phrase_id,
            argument_char_range,
            marker_kind,
            marker_surface,
            marker_morpheme_indices: marker_indices,
            role,
            predicate_bunsetsu_id: predicate_idx.map(|p| bunsetsu_list[p].id.clone()),
            clause_id,
            entity_label: arg_b.head_identity.entity_label.clone(),
            evidence,
            status,
        });
    }

    relations
}

#[allow(clippy::too_many_arguments)]
pub(super) fn resolve_case_target_predicate(
    arg_b_idx: usize,
    arg_b: &NormalizedBunsetsu,
    morphemes: &[MorphemeToken],
    token_identities: &[TokenIdentity],
    bunsetsu_list: &[NormalizedBunsetsu],
    id_to_b_idx: &HashMap<&str, usize>,
    bunsetsu_to_sentence: &HashMap<usize, usize>,
    logical_sentences: &[LogicalSentence],
    quote_scopes: &[QuoteScope],
) -> (Option<usize>, bool) {
    let arg_scope = effective_quote_scope(arg_b, quote_scopes, morphemes, token_identities);
    let sent_idx = bunsetsu_to_sentence.get(&arg_b_idx).copied();

    // 1. 尝试沿 GiNZA 依存目标定位合法谓语
    if let Some(target_id) = arg_b.dep_target_bunsetsu_id.as_deref() {
        if let Some(&target_idx) = id_to_b_idx.get(target_id) {
            let same_sentence = bunsetsu_to_sentence.get(&target_idx).copied() == sent_idx;
            let target_scope = effective_quote_scope(
                &bunsetsu_list[target_idx],
                quote_scopes,
                morphemes,
                token_identities,
            );
            // 禁止外层成分挂入更深层引号内谓语（修正 s05「女性は」挂入引号内「初めて」）
            let violates_quote_scope = !is_compatible_scope_target(
                arg_scope.map(|s| s.id.as_str()),
                target_scope.map(|s| s.id.as_str()),
                quote_scopes,
            );
            if same_sentence && !violates_quote_scope {
                if bunsetsu_list[target_idx].is_predicate {
                    return (Some(target_idx), false);
                }
                // 目标是体言时（例如受文节拆分或名词短语影响），继续向上一级寻找谓语
                if let Some(upper_id) = bunsetsu_list[target_idx].dep_target_bunsetsu_id.as_deref() {
                    if let Some(&upper_idx) = id_to_b_idx.get(upper_id) {
                        let upper_scope = effective_quote_scope(
                            &bunsetsu_list[upper_idx],
                            quote_scopes,
                            morphemes,
                            token_identities,
                        );
                        if bunsetsu_to_sentence.get(&upper_idx).copied() == sent_idx
                            && is_compatible_scope_target(
                                arg_scope.map(|s| s.id.as_str()),
                                upper_scope.map(|s| s.id.as_str()),
                                quote_scopes,
                            )
                            && bunsetsu_list[upper_idx].is_predicate
                        {
                            return (Some(upper_idx), false);
                        }
                    }
                }
            } else if violates_quote_scope || !same_sentence {
                // 触发引号/逻辑句范围约束修正：在同逻辑句内向右查找同范围层级最近的合法谓语
                if let Some(repaired) = find_next_predicate_in_scope(
                    arg_b_idx,
                    arg_scope.map(|s| s.id.as_str()),
                    sent_idx,
                    morphemes,
                    token_identities,
                    logical_sentences,
                    bunsetsu_list,
                    id_to_b_idx,
                    quote_scopes,
                ) {
                    return (Some(repaired), true);
                }
            }
        }
    }

    // 2. 悬空外层主语（如 p06/p08 逻辑句重整后）向右检索同层级合法谓语
    if let Some(repaired) = find_next_predicate_in_scope(
        arg_b_idx,
        arg_scope.map(|s| s.id.as_str()),
        sent_idx,
        morphemes,
        token_identities,
        logical_sentences,
        bunsetsu_list,
        id_to_b_idx,
        quote_scopes,
    ) {
        return (Some(repaired), arg_b.dep_target_bunsetsu_id.is_some());
    }

    (None, false)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn find_next_predicate_in_scope(
    from_b_idx: usize,
    expected_scope_id: Option<&str>,
    sent_idx: Option<usize>,
    morphemes: &[MorphemeToken],
    token_identities: &[TokenIdentity],
    logical_sentences: &[LogicalSentence],
    bunsetsu_list: &[NormalizedBunsetsu],
    id_to_b_idx: &HashMap<&str, usize>,
    quote_scopes: &[QuoteScope],
) -> Option<usize> {
    let sent = logical_sentences.get(sent_idx?)?;
    sent.bunsetsu_ids
        .iter()
        .filter_map(|id| id_to_b_idx.get(id.as_str()).copied())
        .find(|&candidate_idx| {
            candidate_idx > from_b_idx
                && bunsetsu_list[candidate_idx].is_predicate
                && effective_quote_scope(
                    &bunsetsu_list[candidate_idx],
                    quote_scopes,
                    morphemes,
                    token_identities,
                )
                .map(|s| s.id.as_str())
                    == expected_scope_id
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::phrase::{BunsetsuAttachments, GrammaticalIdentity};

    fn mk_morph(index: usize, surface: &str, lemma: &str, pos0: &str, range: [usize; 2]) -> MorphemeToken {
        MorphemeToken {
            id: format!("m{index}"),
            source_index: index,
            surface: surface.into(),
            char_range: range,
            pos: [Some(pos0.into()), None, None, None],
            lemma: Some(lemma.into()),
            reading: None,
            query_forms: Vec::new(),
        }
    }

    fn mk_ti(index: usize, range: [usize; 2], ud_pos: UdPos, subkind: Option<&str>) -> TokenIdentity {
        TokenIdentity {
            morpheme_index: index,
            ginza_token_id: None,
            char_range: range,
            bunsetu_position: None,
            bunsetu_bi_label: None,
            norm_form: None,
            identity: GrammaticalIdentity::observed(ud_pos, subkind, Vec::new()),
        }
    }

    #[test]
    fn relaxed_adnominal_ga_marks_nmod_nominal_as_oblique_and_protects_formal_subjects() {
        // 1) 「我が家」：代词/名词 + が（nmod -> 非谓语体言 家）应标为 adnominal_ga / Oblique。
        let morphs = vec![
            mk_morph(0, "我", "我", "代名詞", [0, 1]),
            mk_morph(1, "が", "が", "助詞", [1, 2]),
            mk_morph(2, "家", "家", "名詞", [2, 3]),
        ];
        let tis = vec![
            mk_ti(0, [0, 1], UdPos::Pron, None),
            mk_ti(1, [1, 2], UdPos::Adp, Some("case")),
            mk_ti(2, [2, 3], UdPos::Noun, Some("common")),
        ];
        let bunsetsu = vec![
            NormalizedBunsetsu {
                id: "nb0".into(),
                char_range: [0, 2],
                morpheme_indices: vec![0, 1],
                ginza_token_ids: Vec::new(),
                head_morpheme_range: [0, 1],
                head_morpheme_indices: vec![0],
                head_chain_id: None,
                head_identity: GrammaticalIdentity::observed(UdPos::Pron, None, Vec::new()),
                attachments: BunsetsuAttachments {
                    case_morpheme_indices: vec![1],
                    ..Default::default()
                },
                is_predicate: false,
                dep_target_bunsetsu_id: Some("nb1".into()),
                dep_label: Some("nmod".into()),
                adjustments: Vec::new(),
                status: AnalysisStatus::Observed,
            },
            NormalizedBunsetsu {
                id: "nb1".into(),
                char_range: [2, 3],
                morpheme_indices: vec![2],
                ginza_token_ids: Vec::new(),
                head_morpheme_range: [2, 3],
                head_morpheme_indices: vec![2],
                head_chain_id: None,
                head_identity: GrammaticalIdentity::observed(UdPos::Noun, Some("common"), Vec::new()),
                attachments: BunsetsuAttachments::default(),
                is_predicate: false,
                dep_target_bunsetsu_id: None,
                dep_label: Some("ROOT".into()),
                adjustments: Vec::new(),
                status: AnalysisStatus::Observed,
            },
        ];
        let ls = vec![LogicalSentence {
            id: "ls0".into(),
            char_range: [0, 3],
            text_ranges: vec![[0, 3]],
            bunsetsu_ids: vec!["nb0".into(), "nb1".into()],
            root_bunsetsu_id: Some("nb1".into()),
            reconstructed: false,
            diagnostics: Vec::new(),
        }];
        let id_to_b_idx: HashMap<&str, usize> = bunsetsu
            .iter()
            .enumerate()
            .map(|(i, b)| (b.id.as_str(), i))
            .collect();
        let b_to_sent: HashMap<usize, usize> = [(0, 0), (1, 0)].into_iter().collect();
        let empty_morph = MorphologyArtifact {
            schema: crate::morphology::SCHEMA.into(),
            chains: Vec::new(),
            occurrences: Vec::new(),
            diagnostics: Vec::new(),
        };
        let rels = build_basic_case_relations(
            &morphs,
            &empty_morph,
            &tis,
            &[],
            &ls,
            &bunsetsu,
            &id_to_b_idx,
            &b_to_sent,
            &HashMap::new(),
            &[],
            &HashMap::new(),
            &HashMap::new(),
            &[],
        );
        assert_eq!(rels.len(), 1);
        assert_eq!(rels[0].role, BasicArgumentRole::Oblique);
        assert!(rels[0].evidence.iter().any(|e| e == "adnominal_ga"));

        // 2) 「ほうが背」：形式体言「方」+ が 即使被标为 nmod 也不得误判为 Oblique。
        let morphs2 = vec![
            mk_morph(0, "ほう", "方", "名詞", [0, 2]),
            mk_morph(1, "が", "が", "助詞", [2, 3]),
            mk_morph(2, "背", "背", "名詞", [3, 4]),
        ];
        let tis2 = vec![
            mk_ti(0, [0, 2], UdPos::Noun, Some("common")),
            mk_ti(1, [2, 3], UdPos::Adp, Some("case")),
            mk_ti(2, [3, 4], UdPos::Noun, Some("common")),
        ];
        let mut bunsetsu2 = bunsetsu.clone();
        bunsetsu2[0].char_range = [0, 3];
        bunsetsu2[0].head_morpheme_range = [0, 2];
        bunsetsu2[0].head_identity = GrammaticalIdentity::observed(UdPos::Noun, Some("common"), Vec::new());
        bunsetsu2[1].char_range = [3, 4];
        bunsetsu2[1].head_morpheme_range = [3, 4];
        let rels2 = build_basic_case_relations(
            &morphs2,
            &empty_morph,
            &tis2,
            &[],
            &ls,
            &bunsetsu2,
            &id_to_b_idx,
            &b_to_sent,
            &HashMap::new(),
            &[],
            &HashMap::new(),
            &HashMap::new(),
            &[],
        );
        assert_eq!(rels2.len(), 1);
        assert_eq!(rels2[0].role, BasicArgumentRole::Subject);
        assert!(!rels2[0].evidence.iter().any(|e| e == "adnominal_ga"));
    }
}

