//! L7.2 语法文节从零构建（替代旧 bunsetsu.rs 静态投影）。
//! 消费 L7.0 统一对齐索引（含 bunsetu_spans、basic_phrases、bunsetu_position）与 L7.1 身份及构词结果，
//! 执行三项边界修正规则并显式分离主辞短语与附属成分。
use crate::{
    model::MorphemeToken,
    morphology::{MorphologyArtifact, MorphologyRole},
    phrase::{
        AnalysisStatus, BunsetsuAttachments, GrammaticalIdentity, NormalizedBunsetsu,
        TokenIdentity, UdPos, WordFormationUnit,
    },
    source_alignment::SourceAlignmentIndex,
};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone)]
struct DraftBunsetsu {
    morpheme_indices: Vec<usize>,
    adjustments: Vec<String>,
    /// 标点切分后被标记为无效回指 dep 的形态素索引。
    invalidated_dep_morphemes: HashSet<usize>,
    /// 含动词 compound 保留为谓语主辞时的显式主辞范围提示。
    forced_head_morphemes: Option<Vec<usize>>,
}

/// 从零构建规范化语法文节序列。
pub fn build_normalized_bunsetsu(
    text: &str,
    morphemes: &[MorphemeToken],
    morphology: &MorphologyArtifact,
    token_identities: &[TokenIdentity],
    word_formations: &[WordFormationUnit],
    alignment: &SourceAlignmentIndex,
) -> Vec<NormalizedBunsetsu> {
    if morphemes.is_empty() {
        return Vec::new();
    }

    // 1. 构造初始文节分组（优先使用 GiNZA 原始文节，无 GiNZA 时使用本地语法文节退化构造）。
    let mut drafts = if alignment.has_ginza && !alignment.bunsetsu.is_empty() {
        seed_from_ginza(morphemes, alignment)
    } else {
        seed_without_ginza(morphemes, morphology, token_identities, word_formations)
    };

    // 2. 执行确定性边界修正规则。
    drafts = apply_punctuation_split_rule(drafts, token_identities);
    drafts = apply_quote_boundary_rule(text, drafts, morphemes, token_identities);
    drafts = apply_post_comma_quote_particle_merge_rule(
        text,
        drafts,
        morphemes,
        token_identities,
        alignment,
    );
    drafts = apply_verb_compound_review_rule(
        drafts,
        morphemes,
        morphology,
        token_identities,
        alignment,
    );
    drafts = apply_compound_function_merge_rule(drafts, token_identities);
    drafts = apply_shield_merge_rule(drafts, word_formations);
    drafts = apply_auxiliary_chain_merge_rule(
        text,
        drafts,
        morphemes,
        morphology,
        token_identities,
        word_formations,
        alignment,
    );

    // 3. 过滤空分组，为每个文节分离主辞短语与附属成分。
    drafts.retain(|d| !d.morpheme_indices.is_empty());
    let mut morpheme_to_bunsetsu: HashMap<usize, usize> = HashMap::new();
    let mut pure_punct_or_sym = vec![false; drafts.len()];
    for (b_idx, draft) in drafts.iter().enumerate() {
        pure_punct_or_sym[b_idx] = draft.morpheme_indices.iter().all(|&m_idx| {
            matches!(
                token_identities[m_idx].identity.ud_pos,
                UdPos::Punct | UdPos::Sym
            )
        });
        for &m_idx in &draft.morpheme_indices {
            morpheme_to_bunsetsu.insert(m_idx, b_idx);
        }
    }

    let mut result = Vec::with_capacity(drafts.len());
    for (b_idx, draft) in drafts.iter().enumerate() {
        let first_m = *draft.morpheme_indices.first().unwrap();
        let last_m = *draft.morpheme_indices.last().unwrap();
        let char_range = [
            morphemes[first_m].char_range[0],
            morphemes[last_m].char_range[1],
        ];

        let mut ginza_token_ids = Vec::new();
        for &m_idx in &draft.morpheme_indices {
            if let Some(id) = &token_identities[m_idx].ginza_token_id {
                if !ginza_token_ids.contains(id) {
                    ginza_token_ids.push(id.clone());
                }
            }
        }

        let mut head_morpheme_indices = select_head_morphemes(
            draft,
            morphemes,
            token_identities,
            word_formations,
            alignment,
        );
        // 同一文节内的「星辰あり」以存在动词为主辞。
        if let Some(&last) = head_morpheme_indices.last() {
            if morphemes[last].surface == "あり" && token_identities[last].identity.ud_pos == UdPos::Verb {
                head_morpheme_indices = vec![last];
            }
        }
        let head_first = *head_morpheme_indices.first().unwrap_or(&first_m);
        let head_last = *head_morpheme_indices.last().unwrap_or(&first_m);
        let head_morpheme_range = [
            morphemes[head_first].char_range[0],
            morphemes[head_last].char_range[1],
        ];

        let head_identity = resolve_head_identity(
            &head_morpheme_indices,
            head_morpheme_range,
            token_identities,
            word_formations,
        );
        let head_chain_id = find_head_chain_id(&head_morpheme_indices, morphology);
        let attachments = classify_attachments(
            &draft.morpheme_indices,
            &head_morpheme_indices,
            token_identities,
        );
        let is_predicate = determine_is_predicate(
            &head_morpheme_indices,
            &head_identity,
            &attachments,
            morphemes,
            morphology,
            token_identities,
        );

        let (dep_target_bunsetsu_id, dep_label) = resolve_bunsetsu_dependency(
            b_idx,
            draft,
            &head_morpheme_indices,
            &morpheme_to_bunsetsu,
            &pure_punct_or_sym,
            token_identities,
            alignment,
        );

        let status = if head_identity.status == AnalysisStatus::Candidate {
            AnalysisStatus::Candidate
        } else {
            AnalysisStatus::Observed
        };

        result.push(NormalizedBunsetsu {
            id: format!("nb{b_idx}"),
            char_range,
            morpheme_indices: draft.morpheme_indices.clone(),
            ginza_token_ids,
            head_morpheme_range,
            head_morpheme_indices,
            head_chain_id,
            head_identity,
            attachments,
            is_predicate,
            dep_target_bunsetsu_id,
            dep_label,
            adjustments: draft.adjustments.clone(),
            status,
        });
    }

    // 闭引号后并入「といった」「という」等复合引述助词，或纯连体复合助词（における/による/に対する/に関する/を通じた/を通した/をめぐる/としての等）
    // 若原先无依存或越过/误指非体言（如动词 obl），回挂至同段右侧最近体言构成连体修饰
    let text_chars: Vec<char> = text.chars().collect();
    for i in 0..result.len().saturating_sub(1) {
        let case_surf: String = result[i]
            .attachments
            .case_morpheme_indices
            .iter()
            .map(|&m| morphemes[m].surface.as_str())
            .collect();
        let is_quote_toiu = result[i]
            .adjustments
            .iter()
            .any(|a| a == "merge_trailing_quote_compound_case")
            && crate::phrase::is_toiu_appositive_surface(&case_surf);
        let is_adnominal_cc = !result[i].is_predicate
            && result[i].dep_label.as_deref() != Some("ROOT")
            && (crate::phrase::is_adnominal_compound_case_surface(&case_surf)
                || crate::phrase::is_toiu_appositive_surface(&case_surf));
        if !is_quote_toiu && !is_adnominal_cc {
            continue;
        }
        if is_quote_toiu {
            let next_b = &result[i + 1];
            if !next_b.head_identity.ud_pos.is_nominal() {
                continue;
            }
            let gap_s = result[i].char_range[1].min(text_chars.len());
            let gap_e = next_b.char_range[0].min(text_chars.len());
            if gap_s <= gap_e && text_chars[gap_s..gap_e].iter().any(|&c| c == '\n') {
                continue;
            }
            let skips_next = result[i]
                .dep_target_bunsetsu_id
                .as_deref()
                .and_then(|id| id.strip_prefix("nb"))
                .and_then(|num| num.parse::<usize>().ok())
                .is_none_or(|target_idx| target_idx > i + 1);
            if skips_next {
                let next_id = next_b.id.clone();
                result[i].dep_target_bunsetsu_id = Some(next_id);
                result[i].dep_label = Some("nmod".into());
                result[i].adjustments.push("retarget_quote_appositive_toiu".into());
            }
            continue;
        }
        // 纯连体复合助词若已正确指向同句左侧右侧的体言则保留，仅在指向谓语/非体言或缺失目标时向紧邻体言纠偏
        let current_target_idx = result[i]
            .dep_target_bunsetsu_id
            .as_deref()
            .and_then(|id| id.strip_prefix("nb"))
            .and_then(|num| num.parse::<usize>().ok());
        let points_to_nominal = current_target_idx.is_some_and(|t_idx| {
            t_idx > i
                && result
                    .get(t_idx)
                    .is_some_and(|tb| tb.head_identity.ud_pos.is_nominal() && !tb.is_predicate)
        });
        if points_to_nominal {
            continue;
        }
        let next_b = &result[i + 1];
        let gap_s = result[i].char_range[1].min(text_chars.len());
        let gap_e = next_b.char_range[0].min(text_chars.len());
        if gap_s <= gap_e && text_chars[gap_s..gap_e].iter().any(|&c| c == '\n') {
            continue;
        }
        if next_b.head_identity.ud_pos.is_nominal() && !next_b.is_predicate {
            let next_id = next_b.id.clone();
            result[i].dep_target_bunsetsu_id = Some(next_id);
            result[i].dep_label = Some("nmod".into());
            result[i].adjustments.push("retarget_adnominal_compound_case".into());
        }
    }

    // 二阶段修正：
    // 1) 若「く」结尾イ形容词携带自身论元/状语从属文节（如「場所が」「学校に」），即使省略逗号也应判为连用中止谓语；
    // 2) 若连用中止「く」结尾イ形容词谓语因后接体言止名词而被 GiNZA 标为 acl（如「なく、」->「ぼっちまっしぐら。」），修正为 advcl；
    // 3) 若带顿号的判断连用中止（如「〜であり、」「〜で、」「〜でなく、」）被 GiNZA 误标为 acl，修正为 advcl。
    let mut has_clause_argument_dependent = vec![false; result.len()];
    let id_to_idx: HashMap<&str, usize> = result
        .iter()
        .enumerate()
        .map(|(idx, b)| (b.id.as_str(), idx))
        .collect();
    for b in &result {
        if matches!(
            b.dep_label.as_deref(),
            Some("nsubj" | "csubj" | "obj" | "iobj" | "obl" | "advcl" | "ccomp")
        ) {
            if let Some(target_idx) = b
                .dep_target_bunsetsu_id
                .as_deref()
                .and_then(|id| id_to_idx.get(id).copied())
            {
                has_clause_argument_dependent[target_idx] = true;
            }
        }
    }
    for (idx, b) in result.iter_mut().enumerate() {
        if is_bare_ku_i_adjective(
            &b.head_morpheme_indices,
            &b.head_identity,
            &b.attachments,
            morphemes,
        ) {
            if !b.is_predicate && has_clause_argument_dependent[idx] {
                b.is_predicate = true;
                b.adjustments.push("promote_ku_continuative_predicate".into());
            }
            if b.is_predicate && b.dep_label.as_deref() == Some("acl") {
                b.dep_label = Some("advcl".into());
                b.adjustments.push("reclassify_ku_acl_to_advcl".into());
            }
            continue;
        }
        let has_comma = b
            .attachments
            .punctuation_indices
            .iter()
            .any(|&m| token_identities[m].identity.has_subkind("comma"));
        if has_comma
            && b.is_predicate
            && b.dep_label.as_deref() == Some("acl")
            && b.attachments.connective_morpheme_indices.is_empty()
            && b.attachments.final_particle_indices.is_empty()
        {
            let non_punct: Vec<usize> = b
                .morpheme_indices
                .iter()
                .copied()
                .filter(|&m| !matches!(token_identities[m].identity.ud_pos, UdPos::Punct | UdPos::Sym))
                .collect();
            let is_copula_continuative = match non_punct.as_slice() {
                [.., prev_m, last_m]
                    if morphemes[*prev_m].surface == "で"
                        && morphemes[*last_m].surface == "あり" =>
                {
                    true
                }
                [.., last_m]
                    if morphemes[*last_m].surface == "で"
                        && token_identities[*last_m].identity.ud_pos == UdPos::Aux =>
                {
                    true
                }
                [.., last_m]
                    if morphemes[*last_m].surface.ends_with('く')
                        && morphemes[*last_m].lemma.as_deref() == Some("ない")
                        && token_identities[*last_m].identity.ud_pos == UdPos::Aux =>
                {
                    true
                }
                _ => false,
            };
            if is_copula_continuative {
                b.dep_label = Some("advcl".into());
                b.adjustments
                    .push("reclassify_continuative_acl_to_advcl".into());
            }
        }
    }

    result
}

fn seed_from_ginza(
    morphemes: &[MorphemeToken],
    alignment: &SourceAlignmentIndex,
) -> Vec<DraftBunsetsu> {
    let mut drafts: Vec<DraftBunsetsu> = Vec::new();
    let mut assigned = vec![false; morphemes.len()];

    for span in &alignment.bunsetsu {
        let mut members: Vec<usize> = span
            .morpheme_indices
            .iter()
            .copied()
            .filter(|&i| i < morphemes.len() && !assigned[i])
            .collect();
        members.sort_unstable();
        members.dedup();
        if !members.is_empty() {
            for &i in &members {
                assigned[i] = true;
            }
            drafts.push(DraftBunsetsu {
                morpheme_indices: members,
                adjustments: Vec::new(),
                invalidated_dep_morphemes: HashSet::new(),
                forced_head_morphemes: None,
            });
        }
    }

    // 将未被原始文节覆盖的残留形态素按位置插入独立文节，保证全量覆盖不丢失。
    let mut cursor = 0;
    while cursor < morphemes.len() {
        if !assigned[cursor] {
            let start = cursor;
            while cursor < morphemes.len() && !assigned[cursor] {
                assigned[cursor] = true;
                cursor += 1;
            }
            drafts.push(DraftBunsetsu {
                morpheme_indices: (start..cursor).collect(),
                adjustments: vec!["uncovered_morpheme_fallback".into()],
                invalidated_dep_morphemes: HashSet::new(),
                forced_head_morphemes: None,
            });
        } else {
            cursor += 1;
        }
    }

    drafts.sort_by_key(|d| d.morpheme_indices[0]);
    drafts
}

fn seed_without_ginza(
    morphemes: &[MorphemeToken],
    morphology: &MorphologyArtifact,
    token_identities: &[TokenIdentity],
    word_formations: &[WordFormationUnit],
) -> Vec<DraftBunsetsu> {
    // 预计算每个形态素是否与前一个形态素同属某个构词单元、fixed 群组或 L4 活用链。
    let mut bound_to_prev = vec![false; morphemes.len()];
    for wf in word_formations {
        for pair in wf.morpheme_indices.windows(2) {
            if pair[1] == pair[0] + 1 {
                bound_to_prev[pair[1]] = true;
            }
        }
    }
    for ti in token_identities {
        if let Some(fg) = &ti.identity.fixed_group {
            for pair in fg.member_morpheme_indices.windows(2) {
                if pair[1] == pair[0] + 1 {
                    bound_to_prev[pair[1]] = true;
                }
            }
        }
    }
    for chain in &morphology.chains {
        for pair in chain.morpheme_indices.windows(2) {
            if pair[1] == pair[0] + 1 {
                bound_to_prev[pair[1]] = true;
            }
        }
    }

    let mut drafts: Vec<DraftBunsetsu> = Vec::new();
    for i in 0..morphemes.len() {
        let ident = &token_identities[i].identity;
        let is_attachment = matches!(
            ident.ud_pos,
            UdPos::Adp | UdPos::Sconj | UdPos::Aux | UdPos::Part | UdPos::Punct | UdPos::Sym
        ) || ident.has_subkind("auxiliary_verb")
            || ident.has_subkind("fixed_member");

        let start_new = if let Some(prev) = drafts.last() {
            let prev_last = *prev.morpheme_indices.last().unwrap();
            let prev_is_punct = matches!(
                token_identities[prev_last].identity.ud_pos,
                UdPos::Punct | UdPos::Sym
            );
            let prev_is_open_quote = matches!(
                token_identities[prev_last].identity.subkind.as_deref(),
                Some("quote_open" | "paren_open")
            );
            let cur_is_open_quote = matches!(
                ident.subkind.as_deref(),
                Some("quote_open" | "paren_open")
            );
            // 无 GiNZA 退化构造时，中间无助词/标点分隔的连续体言（如「方向転換」「一転機」）与接头/接尾辞归入同一文节主辞区。
            let contiguous_nominal_chain = morphemes[prev_last].char_range[1] == morphemes[i].char_range[0]
                && token_identities[prev_last].identity.ud_pos.is_nominal()
                && ident.ud_pos.is_nominal()
                && !matches!(morphemes[prev_last].pos[0].as_deref(), Some("代名詞"))
                && !matches!(morphemes[i].pos[0].as_deref(), Some("代名詞"));
            if bound_to_prev[i] || contiguous_nominal_chain {
                false
            } else if prev_is_open_quote || cur_is_open_quote {
                true
            } else if prev_is_punct && !is_attachment {
                true
            } else {
                !is_attachment
            }
        } else {
            true
        };

        if start_new {
            drafts.push(DraftBunsetsu {
                morpheme_indices: vec![i],
                adjustments: vec!["local_bunsetsu_fallback".into()],
                invalidated_dep_morphemes: HashSet::new(),
                forced_head_morphemes: None,
            });
        } else {
            drafts.last_mut().unwrap().morpheme_indices.push(i);
        }
    }
    drafts
}

/// 规则 1：若文节内存在句中/句末标点（period/comma）且右侧包含非标点词元，则在标点后切分文节。
fn apply_punctuation_split_rule(
    drafts: Vec<DraftBunsetsu>,
    token_identities: &[TokenIdentity],
) -> Vec<DraftBunsetsu> {
    let mut output = Vec::with_capacity(drafts.len());
    for draft in drafts {
        let mut current = Vec::new();
        let mut did_split = false;
        let members = &draft.morpheme_indices;
        for (pos, &m_idx) in members.iter().enumerate() {
            current.push(m_idx);
            let ident = &token_identities[m_idx].identity;
            let is_split_punct = ident.ud_pos == UdPos::Punct
                && matches!(ident.subkind.as_deref(), Some("period" | "comma"));
            let has_non_punct_after = members[pos + 1..]
                .iter()
                .any(|&after| !matches!(token_identities[after].identity.ud_pos, UdPos::Punct | UdPos::Sym));
            if is_split_punct && has_non_punct_after {
                let mut adj = draft.adjustments.clone();
                adj.push("split_after_punctuation".into());
                output.push(DraftBunsetsu {
                    morpheme_indices: std::mem::take(&mut current),
                    adjustments: adj,
                    invalidated_dep_morphemes: HashSet::new(),
                    forced_head_morphemes: None,
                });
                did_split = true;
            }
        }
        if !current.is_empty() {
            let mut adj = draft.adjustments;
            let mut invalidated = draft.invalidated_dep_morphemes;
            if did_split {
                adj.push("split_after_punctuation_rhs".into());
                // 右侧被切出词元若在 GiNZA 中以 dep 回指左侧，标记该边无效（修正「ふけっていようと、また」）。
                for &m_idx in &current {
                    invalidated.insert(m_idx);
                }
            }
            output.push(DraftBunsetsu {
                morpheme_indices: current,
                adjustments: adj,
                invalidated_dep_morphemes: invalidated,
                forced_head_morphemes: draft.forced_head_morphemes,
            });
        }
    }
    output
}

/// 规则 1b：修正开闭引号在文节间的跨界附着：
/// - 将粘在文节开头的闭引号（」/』/）/））归还同段紧邻前一个文节末尾；
/// - 将仅包含开引号（「/『/（/(）的孤立文节并入同段后随文节开头。
fn apply_quote_boundary_rule(
    text: &str,
    mut drafts: Vec<DraftBunsetsu>,
    morphemes: &[MorphemeToken],
    token_identities: &[TokenIdentity],
) -> Vec<DraftBunsetsu> {
    let chars: Vec<char> = text.chars().collect();
    let is_close_quote = |m_idx: usize| -> bool {
        matches!(morphemes[m_idx].surface.as_str(), "」" | "』" | "）" | ")")
            && token_identities[m_idx].identity.ud_pos == UdPos::Punct
    };
    let is_open_quote = |m_idx: usize| -> bool {
        matches!(morphemes[m_idx].surface.as_str(), "「" | "『" | "（" | "(")
            && token_identities[m_idx].identity.ud_pos == UdPos::Punct
    };
    let has_newline_between = |left_m: usize, right_m: usize| -> bool {
        let s = morphemes[left_m].char_range[1];
        let e = morphemes[right_m].char_range[0];
        s < e && e <= chars.len() && chars[s..e].iter().any(|&c| c == '\n')
    };

    for idx in 1..drafts.len() {
        while let Some(&first_m) = drafts[idx].morpheme_indices.first() {
            if !is_close_quote(first_m) {
                break;
            }
            let has_non_punct_rest = drafts[idx].morpheme_indices[1..].iter().any(|&m| {
                !matches!(token_identities[m].identity.ud_pos, UdPos::Punct | UdPos::Sym)
            });
            if !has_non_punct_rest {
                break;
            }
            let Some(&prev_last) = drafts[idx - 1].morpheme_indices.last() else {
                break;
            };
            if has_newline_between(prev_last, first_m) {
                break;
            }
            let moved = drafts[idx].morpheme_indices.remove(0);
            drafts[idx - 1].morpheme_indices.push(moved);
            drafts[idx - 1]
                .adjustments
                .push("reattach_closing_quote".into());
        }
    }

    let mut idx = 0;
    while idx + 1 < drafts.len() {
        let all_open_quotes = !drafts[idx].morpheme_indices.is_empty()
            && drafts[idx]
                .morpheme_indices
                .iter()
                .all(|&m| is_open_quote(m));
        if all_open_quotes {
            let last_open = *drafts[idx].morpheme_indices.last().unwrap();
            if let Some(&next_first) = drafts[idx + 1].morpheme_indices.first() {
                if !has_newline_between(last_open, next_first) {
                    let prefix = std::mem::take(&mut drafts[idx].morpheme_indices);
                    let mut combined = prefix;
                    combined.extend(std::mem::take(&mut drafts[idx + 1].morpheme_indices));
                    drafts[idx + 1].morpheme_indices = combined;
                    drafts[idx + 1]
                        .adjustments
                        .push("merge_leading_open_quote".into());
                    drafts.remove(idx);
                    continue;
                }
            }
        }
        idx += 1;
    }

    // 规则 1b-3：将紧跟闭引号文节后的孤立助词/复合引述成分（如「「あのさ！」+ と、」「『悲劇！』+ の」「『…？』+ といった」）并入闭引号文节
    let is_trailing_quote_attachment = |draft: &DraftBunsetsu| -> Option<&'static str> {
        if draft.morpheme_indices.is_empty() {
            return None;
        }
        let mut has_attachable = false;
        let mut has_compound_case = false;
        for &m_idx in &draft.morpheme_indices {
            let ident = &token_identities[m_idx].identity;
            if matches!(ident.ud_pos, UdPos::Punct | UdPos::Sym) {
                continue;
            }
            if ident
                .fixed_group
                .as_ref()
                .is_some_and(|fg| fg.group_kind == "compound_case")
            {
                has_attachable = true;
                has_compound_case = true;
                continue;
            }
            if matches!(ident.ud_pos, UdPos::Adp)
                || (ident.ud_pos == UdPos::Sconj && morphemes[m_idx].surface == "って")
            {
                has_attachable = true;
                continue;
            }
            return None;
        }
        if !has_attachable {
            return None;
        }
        Some(if has_compound_case {
            "merge_trailing_quote_compound_case"
        } else {
            "merge_trailing_quote_particle"
        })
    };

    let mut idx = 1;
    while idx < drafts.len() {
        let prev_last = drafts[idx - 1].morpheme_indices.last().copied();
        let cur_first = drafts[idx].morpheme_indices.first().copied();
        if let (Some(p_last), Some(c_first)) = (prev_last, cur_first) {
            if is_close_quote(p_last) && !has_newline_between(p_last, c_first) {
                if let Some(adj_label) = is_trailing_quote_attachment(&drafts[idx]) {
                    let trailing = std::mem::take(&mut drafts[idx].morpheme_indices);
                    drafts[idx - 1].morpheme_indices.extend(trailing);
                    drafts[idx - 1].adjustments.push(adj_label.into());
                    drafts.remove(idx);
                    continue;
                }
            }
        }
        idx += 1;
    }

    drafts.retain(|d| !d.morpheme_indices.is_empty());
    drafts
}

/// 规则 1c：将顿号或省略号等停顿标点后仅包含口语/常规引述助词（如「逃げなきゃ、って」「がんばらないと……って、」「食べてからでないと……って、」）的片段并回前项文节，
/// 避免标点切分把「って」「と」孤立为无依存或断连文节并丢失前项的引述标记。
fn apply_post_comma_quote_particle_merge_rule(
    text: &str,
    mut drafts: Vec<DraftBunsetsu>,
    morphemes: &[MorphemeToken],
    token_identities: &[TokenIdentity],
    alignment: &SourceAlignmentIndex,
) -> Vec<DraftBunsetsu> {
    let chars: Vec<char> = text.chars().collect();
    let has_newline_between = |left_m: usize, right_m: usize| -> bool {
        let s = morphemes[left_m].char_range[1];
        let e = morphemes[right_m].char_range[0];
        s < e && e <= chars.len() && chars[s..e].iter().any(|&c| c == '\n')
    };
    let is_ellipsis_or_pause = |m_idx: usize| -> bool {
        let s = morphemes[m_idx].surface.as_str();
        if matches!(s, "…" | "……" | "・" | "〜" | "～" | "ー" | "..." | "......")
            || (s.len() >= 2 && s.chars().all(|c| c == '.'))
        {
            return true;
        }
        // 兼容分词器将规范化省略号 `...` 拆分为多个紧邻单点 `.` 词元的情形，同时避免误匹配单个英文句点。
        s == "."
            && ((m_idx > 0
                && morphemes[m_idx - 1].surface == "."
                && morphemes[m_idx - 1].char_range[1] == morphemes[m_idx].char_range[0])
                || (m_idx + 1 < morphemes.len()
                    && morphemes[m_idx + 1].surface == "."
                    && morphemes[m_idx].char_range[1] == morphemes[m_idx + 1].char_range[0]))
    };

    let mut idx = 1;
    while idx < drafts.len() {
        let prev_last = drafts[idx - 1].morpheme_indices.last().copied();
        let cur_first = drafts[idx].morpheme_indices.first().copied();
        let (Some(p_last), Some(c_first)) = (prev_last, cur_first) else {
            idx += 1;
            continue;
        };

        let prev_ends_with_comma = token_identities[p_last].identity.has_subkind("comma");
        let prev_ends_with_ellipsis = is_ellipsis_or_pause(p_last);
        let prev_ends_with_sentence_end = token_identities[p_last].identity.has_subkind("period")
            || matches!(
                morphemes[p_last].surface.as_str(),
                "。" | "！" | "？" | "!" | "?" | "「" | "『" | "（" | "("
            );
        let prev_has_content = drafts[idx - 1].morpheme_indices.iter().any(|&m| {
            !matches!(token_identities[m].identity.ud_pos, UdPos::Punct | UdPos::Sym)
        });
        if !prev_has_content || has_newline_between(p_last, c_first) {
            idx += 1;
            continue;
        }

        let non_punct: Vec<usize> = drafts[idx]
            .morpheme_indices
            .iter()
            .copied()
            .filter(|&m| !matches!(token_identities[m].identity.ud_pos, UdPos::Punct | UdPos::Sym))
            .collect();
        if non_punct.is_empty() {
            idx += 1;
            continue;
        }

        let first_m = non_punct[0];
        let first_surf = morphemes[first_m].surface.as_str();
        let first_pos = token_identities[first_m].identity.ud_pos;
        let leading_only_ellipsis = drafts[idx]
            .morpheme_indices
            .iter()
            .take_while(|&&m| m != first_m)
            .all(|&m| is_ellipsis_or_pause(m));
        if !leading_only_ellipsis {
            idx += 1;
            continue;
        }

        let starts_with_tte = first_surf == "って" && matches!(first_pos, UdPos::Adp | UdPos::Sconj);
        let starts_with_quote_particle =
            starts_with_tte || (first_surf == "と" && first_pos == UdPos::Adp);
        let rest_all_adp = non_punct[1..]
            .iter()
            .all(|&m| token_identities[m].identity.ud_pos == UdPos::Adp);
        if !starts_with_quote_particle || !rest_all_adp {
            idx += 1;
            continue;
        }

        let cur_starts_with_ellipsis = is_ellipsis_or_pause(c_first);
        let contiguous_after_prev = morphemes[p_last].char_range[1] == morphemes[c_first].char_range[0];
        let pause_bridge = prev_ends_with_comma
            || prev_ends_with_ellipsis
            || (cur_starts_with_ellipsis && !prev_ends_with_sentence_end)
            || (starts_with_tte && contiguous_after_prev && !prev_ends_with_sentence_end);
        if !pause_bridge {
            idx += 1;
            continue;
        }

        let split_from_prev = drafts[idx]
            .adjustments
            .iter()
            .any(|a| a == "split_after_punctuation_rhs");
        let ginza_points_to_prev = alignment.tokens_for_morpheme(first_m).into_iter().any(|tok| {
            tok.outgoing_dep
                .as_ref()
                .and_then(|edge| edge.head_index)
                .and_then(|h_idx| alignment.tokens.get(h_idx))
                .is_some_and(|head_tok| {
                    head_tok
                        .morpheme_indices
                        .iter()
                        .any(|m| drafts[idx - 1].morpheme_indices.contains(m))
                })
        });
        let ellipsis_tte_bridge = starts_with_tte
            && (prev_ends_with_ellipsis || (cur_starts_with_ellipsis && !prev_ends_with_sentence_end));
        if !split_from_prev && !ginza_points_to_prev && !ellipsis_tte_bridge {
            idx += 1;
            continue;
        }

        let trailing = std::mem::take(&mut drafts[idx].morpheme_indices);
        drafts[idx - 1].morpheme_indices.extend(trailing);
        drafts[idx - 1]
            .adjustments
            .push("merge_post_comma_quote_particle".into());
        drafts.remove(idx);
    }

    drafts
}

/// 规则 2：审查含动词的 compound 边合并。
/// 若主辞落入形式名词（如「投げ出すわけにはいかないが、」），沿 L4 谓语边界拆分为两个文节；
/// 若属 L4 活用链或已登记句末表达（如「上げることができた」），保留动词为主辞。
fn apply_verb_compound_review_rule(
    drafts: Vec<DraftBunsetsu>,
    morphemes: &[MorphemeToken],
    morphology: &MorphologyArtifact,
    token_identities: &[TokenIdentity],
    alignment: &SourceAlignmentIndex,
) -> Vec<DraftBunsetsu> {
    let mut output = Vec::with_capacity(drafts.len());
    for draft in drafts {
        let mut split_at: Option<usize> = None;
        let mut retain_verb_head: Option<Vec<usize>> = None;

        for (local_idx, &m_idx) in draft.morpheme_indices.iter().enumerate() {
            let Some(g_tok) = alignment.primary_token_for_morpheme(m_idx) else {
                continue;
            };
            let Some(edge) = &g_tok.outgoing_dep else {
                continue;
            };
            if edge.label != "compound" {
                continue;
            }
            let Some(head_t_idx) = edge.head_index else {
                continue;
            };
            let Some(head_tok) = alignment.tokens.get(head_t_idx) else {
                continue;
            };
            let Some(&head_m_idx) = head_tok.morpheme_indices.first() else {
                continue;
            };
            if !draft.morpheme_indices.contains(&head_m_idx) {
                continue;
            }
            let dep_is_verb = token_identities[m_idx].identity.ud_pos == UdPos::Verb
                || morphemes[m_idx].pos[0].as_deref() == Some("動詞");
            if !dep_is_verb {
                continue;
            }
            let head_ident = &token_identities[head_m_idx].identity;
            let head_is_formal_noun =
                head_ident.ud_pos == UdPos::Noun && head_ident.has_subkind("formal");

            // 检查是否处于同一 L4 活用链中（包含父子补助链）
            let same_l4_chain = morphology.chains.iter().any(|chain| {
                chain.morpheme_indices.contains(&m_idx)
                    && chain.morpheme_indices.contains(&head_m_idx)
            });

            if head_is_formal_noun && !same_l4_chain {
                // 查找该动词所在 L4 链的结束位置作为拆分边界
                let verb_end_m = morphology
                    .chains
                    .iter()
                    .find(|c| c.morpheme_indices.contains(&m_idx))
                    .and_then(|c| c.morpheme_indices.last().copied())
                    .unwrap_or(m_idx);
                if let Some(pos) = draft
                    .morpheme_indices
                    .iter()
                    .position(|&x| x == verb_end_m)
                {
                    if pos + 1 < draft.morpheme_indices.len() && verb_end_m < head_m_idx {
                        // 区分「上げることができた」（こと+が+できる 属于句末可能表达）与「投げ出すわけにはいかない」
                        let head_surface = morphemes[head_m_idx].surface.as_str();
                        let is_koto_ga_dekiru = head_surface == "こと"
                            && draft.morpheme_indices[pos + 1..]
                                .iter()
                                .any(|&x| morphemes[x].lemma.as_deref() == Some("出来る") || morphemes[x].surface.starts_with("でき"));
                        if is_koto_ga_dekiru {
                            retain_verb_head =
                                Some(draft.morpheme_indices[..=pos].to_vec());
                        } else {
                            split_at = Some(pos + 1);
                        }
                        break;
                    }
                }
            } else if same_l4_chain && local_idx == 0 {
                retain_verb_head = Some(vec![m_idx]);
            }
        }

        if let Some(split_pos) = split_at {
            let left_members = draft.morpheme_indices[..split_pos].to_vec();
            let right_members = draft.morpheme_indices[split_pos..].to_vec();
            let mut left_adj = draft.adjustments.clone();
            left_adj.push("split_verb_compound_formal_noun".into());
            let mut right_adj = draft.adjustments;
            right_adj.push("split_verb_compound_formal_noun_rhs".into());
            output.push(DraftBunsetsu {
                morpheme_indices: left_members,
                adjustments: left_adj,
                invalidated_dep_morphemes: HashSet::new(),
                forced_head_morphemes: None,
            });
            output.push(DraftBunsetsu {
                morpheme_indices: right_members,
                adjustments: right_adj,
                invalidated_dep_morphemes: HashSet::new(),
                forced_head_morphemes: None,
            });
        } else {
            let mut updated = draft;
            if let Some(head_indices) = retain_verb_head {
                updated
                    .adjustments
                    .push("verb_compound_retained_as_predicate_head".into());
                updated.forced_head_morphemes = Some(head_indices);
            }
            output.push(updated);
        }
    }
    output
}

/// 规则 3：跨文节复合助词/复合接续合并规则（例如「移り変わるに | つれて、」）。
fn apply_compound_function_merge_rule(
    drafts: Vec<DraftBunsetsu>,
    token_identities: &[TokenIdentity],
) -> Vec<DraftBunsetsu> {
    let mut output: Vec<DraftBunsetsu> = Vec::with_capacity(drafts.len());
    for draft in drafts {
        let should_merge = if let Some(prev) = output.last() {
            let prev_last = *prev.morpheme_indices.last().unwrap();
            let cur_first = *draft.morpheme_indices.first().unwrap();
            match (
                &token_identities[prev_last].identity.fixed_group,
                &token_identities[cur_first].identity.fixed_group,
            ) {
                (Some(a), Some(b)) => a.head_morpheme_index == b.head_morpheme_index,
                _ => false,
            }
        } else {
            false
        };
        if should_merge {
            let prev = output.last_mut().unwrap();
            prev.morpheme_indices.extend(draft.morpheme_indices);
            prev.adjustments
                .push("merge_split_compound_function".into());
        } else {
            output.push(draft);
        }
    }
    output
}

/// 规则 3b：将 GiNZA 拆分出的 L6.5 Shield 构词合并单元（如「一＋と | 月と」->「一と月と」）并回紧邻后项。
fn apply_shield_merge_rule(
    mut drafts: Vec<DraftBunsetsu>,
    word_formations: &[WordFormationUnit],
) -> Vec<DraftBunsetsu> {
    let shield_units: Vec<&WordFormationUnit> = word_formations
        .iter()
        .filter(|wf| wf.evidence.iter().any(|e| e == "shield_merge" || e == "unidic_kunyomi_ichito"))
        .collect();
    if shield_units.is_empty() || drafts.len() < 2 {
        return drafts;
    }
    let mut idx = 1;
    while idx < drafts.len() {
        let prev_ms = &drafts[idx - 1].morpheme_indices;
        let next_ms = &drafts[idx].morpheme_indices;
        let can_merge = !prev_ms.is_empty()
            && !next_ms.is_empty()
            && shield_units.iter().any(|wf| {
                let split_at = prev_ms.len();
                wf.morpheme_indices.len() > split_at
                    && wf.morpheme_indices[..split_at] == prev_ms[..]
                    && next_ms.starts_with(&wf.morpheme_indices[split_at..])
            });
        if can_merge {
            let prefix = std::mem::take(&mut drafts[idx - 1].morpheme_indices);
            let mut combined = prefix;
            combined.extend(std::mem::take(&mut drafts[idx].morpheme_indices));
            drafts[idx].morpheme_indices = combined;
            drafts[idx].adjustments.push("merge_shield_word_formation".into());
            drafts.remove(idx - 1);
            continue;
        }
        idx += 1;
    }
    drafts
}

/// 规则 4：将 GiNZA 误拆为相邻文节的 L4 补助用言子链（如「進んで | ゆく。」、「話しかけて | きて」）
/// 并回父链所在文节，锁定主谓语为主辞并从最右侧补助用言继承外部句法依存（如 ROOT）。
fn apply_auxiliary_chain_merge_rule(
    text: &str,
    drafts: Vec<DraftBunsetsu>,
    morphemes: &[MorphemeToken],
    morphology: &MorphologyArtifact,
    token_identities: &[TokenIdentity],
    word_formations: &[WordFormationUnit],
    alignment: &SourceAlignmentIndex,
) -> Vec<DraftBunsetsu> {
    if morphology.chains.is_empty() || drafts.len() < 2 {
        return drafts;
    }
    let chars: Vec<char> = text.chars().collect();
    let chain_by_id: HashMap<&str, &crate::morphology::MorphologyChain> = morphology
        .chains
        .iter()
        .map(|c| (c.chain_id.as_str(), c))
        .collect();

    let is_aux_verb_support = |chain: &crate::morphology::MorphologyChain| -> bool {
        chain.parent_chain_id.is_some()
            && chain.operators.iter().any(|op| {
                op.concept_id.starts_with("grammar.auxiliary.")
                    && !matches!(
                        op.concept_id.as_str(),
                        "grammar.auxiliary.da" | "grammar.auxiliary.desu"
                    )
            })
    };

    let mut output: Vec<DraftBunsetsu> = Vec::with_capacity(drafts.len());
    for draft in drafts {
        let should_merge = if let Some(prev) = output.last() {
            let prev_last = *prev.morpheme_indices.last().unwrap();
            let cur_first = *draft.morpheme_indices.first().unwrap();
            let prev_ends_with_punct = matches!(
                token_identities[prev_last].identity.ud_pos,
                UdPos::Punct | UdPos::Sym
            );
            let gap_s = morphemes[prev_last].char_range[1].min(chars.len());
            let gap_e = morphemes[cur_first].char_range[0].min(chars.len());
            let crosses_newline =
                gap_s <= gap_e && chars[gap_s..gap_e].iter().any(|&c| c == '\n');

            !prev_ends_with_punct
                && !crosses_newline
                && morphology.chains.iter().any(|child| {
                    if !is_aux_verb_support(child)
                        || !child.core_morpheme_indices.contains(&cur_first)
                    {
                        return false;
                    }
                    let Some(parent) = child
                        .parent_chain_id
                        .as_deref()
                        .and_then(|pid| chain_by_id.get(pid).copied())
                    else {
                        return false;
                    };
                    parent.morpheme_indices.contains(&prev_last)
                        && parent
                            .core_morpheme_indices
                            .iter()
                            .any(|m| prev.morpheme_indices.contains(m))
                })
        } else {
            false
        };

        if should_merge {
            let prev = output.last_mut().unwrap();
            if prev.forced_head_morphemes.is_none() {
                let head = select_head_morphemes(
                    prev,
                    morphemes,
                    token_identities,
                    word_formations,
                    alignment,
                );
                prev.forced_head_morphemes = Some(head);
            }
            prev.morpheme_indices.extend(draft.morpheme_indices);
            prev.invalidated_dep_morphemes
                .extend(draft.invalidated_dep_morphemes);
            prev.adjustments.push("merge_split_auxiliary_chain".into());
        } else {
            output.push(draft);
        }
    }
    output
}

fn select_head_morphemes(
    draft: &DraftBunsetsu,
    morphemes: &[MorphemeToken],
    token_identities: &[TokenIdentity],
    word_formations: &[WordFormationUnit],
    alignment: &SourceAlignmentIndex,
) -> Vec<usize> {
    if let Some(forced) = &draft.forced_head_morphemes {
        if !forced.is_empty() {
            return forced.clone();
        }
    }

    let members = &draft.morpheme_indices;
    let first = members[0];
    let first_content = members
        .iter()
        .copied()
        .find(|&m| !matches!(token_identities[m].identity.ud_pos, UdPos::Punct | UdPos::Sym))
        .unwrap_or(first);
    let last = *members.last().unwrap();
    let bunsetsu_range = [morphemes[first].char_range[0], morphemes[last].char_range[1]];

    // 1. 若文节全为独立话语接续词（如「だから」「しかしながら」「それでも」），整个 fixed 群组即主辞区。
    if token_identities[first_content].identity.ud_pos == UdPos::Cconj {
        if let Some(fg) = &token_identities[first_content].identity.fixed_group {
            let group_in_bunsetsu: Vec<usize> = fg
                .member_morpheme_indices
                .iter()
                .copied()
                .filter(|m| members.contains(m))
                .collect();
            if !group_in_bunsetsu.is_empty() {
                return group_in_bunsetsu;
            }
        }
        return vec![first_content];
    }

    // 1.5 若文节包含 L6.5 Shield 构词合并单元（如训读「一＋と＋体言/连用形/副词」），优先锁定完整词组为主辞。
    if let Some(wf) = word_formations
        .iter()
        .filter(|wf| {
            wf.evidence
                .iter()
                .any(|e| e == "shield_merge" || e == "unidic_kunyomi_ichito")
                && wf.char_range[0] >= bunsetsu_range[0]
                && wf.char_range[1] <= bunsetsu_range[1]
                && wf.morpheme_indices.iter().all(|m| members.contains(m))
        })
        .max_by_key(|wf| wf.char_range[1] - wf.char_range[0])
    {
        return wf.morpheme_indices.clone();
    }

    // 2. 优先对齐自 GiNZA BasicPhrase（bunsetu_phrase_span）且完全落入当前文节内。
    for bp in &alignment.basic_phrases {
        if bp.morpheme_indices.is_empty() {
            continue;
        }
        let bp_first = *bp.morpheme_indices.first().unwrap();
        let bp_last = *bp.morpheme_indices.last().unwrap();
        let bp_range = [
            morphemes[bp_first].char_range[0],
            morphemes[bp_last].char_range[1],
        ];
        if bp_range[0] >= bunsetsu_range[0]
            && bp_range[1] <= bunsetsu_range[1]
            && bp
                .morpheme_indices
                .iter()
                .all(|&m| members.contains(&m) && !matches!(token_identities[m].identity.ud_pos, UdPos::Punct | UdPos::Sym))
        {
            return bp.morpheme_indices.clone();
        }
    }

    // 3. 若文节内存在覆盖起点的 WordFormationUnit（如「お手紙」「対戦中」「基本的」「自動翻訳システム」），采用该构词范围为主辞区。
    if let Some(wf) = word_formations
        .iter()
        .filter(|wf| {
            wf.char_range[0] >= bunsetsu_range[0]
                && wf.char_range[1] <= bunsetsu_range[1]
                && wf.morpheme_indices.iter().all(|m| members.contains(m))
        })
        .max_by_key(|wf| wf.char_range[1] - wf.char_range[0])
    {
        return wf.morpheme_indices.clone();
    }

    // 4. 按 GiNZA bunsetu_position（CONT -> SEM_HEAD/ROOT）界定主辞短语。
    let mut head_by_bpos = Vec::new();
    let mut seen_sem_head = false;
    for &m_idx in members {
        let ident = &token_identities[m_idx].identity;
        if matches!(ident.ud_pos, UdPos::Punct | UdPos::Sym) {
            continue;
        }
        match token_identities[m_idx].bunsetu_position.as_deref() {
            Some("CONT") if !seen_sem_head => head_by_bpos.push(m_idx),
            Some("SEM_HEAD" | "ROOT") => {
                head_by_bpos.push(m_idx);
                seen_sem_head = true;
            }
            _ => {
                if seen_sem_head {
                    break;
                }
            }
        }
    }
    if !head_by_bpos.is_empty() {
        return head_by_bpos;
    }

    // 5. 通用规则回退：取文节开头连续自立语成分（排除附属助词、助动词与标点）。
    let mut content_head = Vec::new();
    for &m_idx in members {
        let ident = &token_identities[m_idx].identity;
        if matches!(
            ident.ud_pos,
            UdPos::Adp | UdPos::Sconj | UdPos::Aux | UdPos::Part | UdPos::Punct | UdPos::Sym
        ) || ident.has_subkind("fixed_member")
            || ident.has_subkind("auxiliary_verb")
        {
            if !content_head.is_empty() {
                break;
            }
            continue;
        }
        content_head.push(m_idx);
    }
    if !content_head.is_empty() {
        return content_head;
    }

    // 纯标点或纯功能文节：取首个非标点词元，否则首个词元。
    members
        .iter()
        .copied()
        .find(|&m| !matches!(token_identities[m].identity.ud_pos, UdPos::Punct | UdPos::Sym))
        .map(|m| vec![m])
        .unwrap_or_else(|| vec![first])
}

fn resolve_head_identity(
    head_indices: &[usize],
    head_range: [usize; 2],
    token_identities: &[TokenIdentity],
    word_formations: &[WordFormationUnit],
) -> GrammaticalIdentity {
    if let Some(wf) = word_formations
        .iter()
        .find(|wf| wf.char_range == head_range)
    {
        return wf.overall_identity.clone();
    }
    let last_head = *head_indices.last().unwrap_or(&0);
    let mut ident = token_identities[last_head].identity.clone();
    // 若主辞区包含多个词元且首词为 CCONJ（如「だから」），采用首词身份。
    if let Some(&first_head) = head_indices.first() {
        if token_identities[first_head].identity.ud_pos == UdPos::Cconj {
            ident = token_identities[first_head].identity.clone();
        }
    }
    ident
}

fn find_head_chain_id(
    head_indices: &[usize],
    morphology: &MorphologyArtifact,
) -> Option<String> {
    morphology
        .chains
        .iter()
        .find(|chain| {
            chain.role == MorphologyRole::Lexical
                && chain
                    .core_morpheme_indices
                    .iter()
                    .any(|idx| head_indices.contains(idx))
        })
        .map(|chain| chain.chain_id.clone())
}

fn classify_attachments(
    all_members: &[usize],
    head_members: &[usize],
    token_identities: &[TokenIdentity],
) -> BunsetsuAttachments {
    let head_set: HashSet<usize> = head_members.iter().copied().collect();
    let mut attachments = BunsetsuAttachments::default();

    for &m_idx in all_members {
        let ident = &token_identities[m_idx].identity;
        if ident.ud_pos == UdPos::Cconj {
            attachments.discourse_conjunction_indices.push(m_idx);
            continue;
        }
        if head_set.contains(&m_idx) {
            continue;
        }
        if let Some(fg) = &ident.fixed_group {
            match fg.group_kind.as_str() {
                "compound_case" => {
                    attachments.case_morpheme_indices.push(m_idx);
                    continue;
                }
                "compound_connective" => {
                    attachments.connective_morpheme_indices.push(m_idx);
                    continue;
                }
                "compound_ending" => {
                    attachments.auxiliary_morpheme_indices.push(m_idx);
                    continue;
                }
                "discourse_conjunction" | "coordinating_conjunction" => {
                    attachments.discourse_conjunction_indices.push(m_idx);
                    continue;
                }
                _ => {}
            }
        }
        match ident.ud_pos {
            UdPos::Adp => attachments.case_morpheme_indices.push(m_idx),
            UdPos::Sconj => attachments.connective_morpheme_indices.push(m_idx),
            UdPos::Aux => attachments.auxiliary_morpheme_indices.push(m_idx),
            UdPos::Verb if ident.has_subkind("auxiliary_verb") => {
                attachments.auxiliary_morpheme_indices.push(m_idx);
            }
            UdPos::Part if ident.has_subkind("final") => {
                attachments.final_particle_indices.push(m_idx);
            }
            UdPos::Punct | UdPos::Sym => attachments.punctuation_indices.push(m_idx),
            _ => {
                // 其余位于主辞右侧的辅助功能词（如句末复合表达尾部）归入助动词附属
                if m_idx > *head_members.last().unwrap_or(&0) {
                    attachments.auxiliary_morpheme_indices.push(m_idx);
                }
            }
        }
    }
    attachments
}

/// 判断是否是不带助动词、接续助词与格助词且末语素以「く」结尾的イ形容词连用形。
fn is_bare_ku_i_adjective(
    head_indices: &[usize],
    head_identity: &GrammaticalIdentity,
    attachments: &BunsetsuAttachments,
    morphemes: &[MorphemeToken],
) -> bool {
    head_identity.has_subkind("i_adjective")
        && attachments.auxiliary_morpheme_indices.is_empty()
        && attachments.connective_morpheme_indices.is_empty()
        && attachments.case_morpheme_indices.is_empty()
        && head_indices
            .last()
            .is_some_and(|&i| morphemes[i].surface.ends_with('く'))
}

fn determine_is_predicate(
    head_indices: &[usize],
    head_identity: &GrammaticalIdentity,
    attachments: &BunsetsuAttachments,
    morphemes: &[MorphemeToken],
    _morphology: &MorphologyArtifact,
    token_identities: &[TokenIdentity],
) -> bool {
    let has_compound_case_head = attachments
        .case_morpheme_indices
        .iter()
        .any(|&m_idx| token_identities[m_idx].identity.has_subkind("compound_case_head"));
    let has_compound_connective_head = attachments
        .connective_morpheme_indices
        .iter()
        .any(|&m_idx| token_identities[m_idx].identity.has_subkind("compound_connective_head"));

    // 1. 主辞为动词（含独立成文节的补助型动词如「なる」「いる」，排除附属于复合助词/接续的 fixed_member 动词片段如「といった」「について」）
    if head_identity.ud_pos == UdPos::Verb
        && !((head_identity.has_subkind("fixed_member")
            || head_identity.has_subkind("auxiliary_verb"))
            && (has_compound_case_head || has_compound_connective_head))
    {
        return true;
    }

    // 形容动词/判断助动词连体「な」与连用「に」（UniDic lemma 同样为「だ」）本身仅作修饰标记，不单独成谓语
    let is_na_attributive_or_ni = |m_idx: usize| -> bool {
        token_identities[m_idx].identity.has_subkind("na_inflection")
            && matches!(morphemes[m_idx].surface.as_str(), "な" | "に")
    };
    let has_case_mo = attachments
        .case_morpheme_indices
        .iter()
        .any(|&c_idx| morphemes[c_idx].surface == "も");

    // 检查附属成分是否包含真正的判断系词（だ/です/である）或时态助动词，排除单纯连体「な」/连用「に」及让步「でも」
    let has_copula_or_tense_aux = attachments.auxiliary_morpheme_indices.iter().any(|&m_idx| {
        if is_na_attributive_or_ni(m_idx) {
            return false;
        }
        let ident = &token_identities[m_idx].identity;
        if ident.has_subkind("na_inflection") && morphemes[m_idx].surface == "で" && has_case_mo {
            return false;
        }
        ident.has_subkind("copula")
            || ident.has_subkind("tense_modal")
            || ident.has_subkind("compound_ending_head")
            || matches!(
                morphemes[m_idx].lemma.as_deref(),
                Some("だ" | "です" | "である" | "ない" | "た" | "ます")
            )
    });
    let only_na_attributive_or_ni_adverbial = !has_copula_or_tense_aux
        && !attachments.auxiliary_morpheme_indices.is_empty()
        && attachments
            .auxiliary_morpheme_indices
            .iter()
            .all(|&m_idx| is_na_attributive_or_ni(m_idx));

    // 2. 主辞为形容词（排除连体词、单纯连体「な」/连用「に」修饰及名词化接尾辞「さ・み」）
    if head_identity.ud_pos == UdPos::Adj && !head_identity.has_subkind("adnominal") {
        let has_nominal_suffix = attachments.auxiliary_morpheme_indices.iter().any(|&m_idx| {
            morphemes[m_idx].pos[0].as_deref() == Some("接尾辞")
                && morphemes[m_idx].pos[1].as_deref() == Some("名詞的")
        });
        if !has_copula_or_tense_aux && has_nominal_suffix {
            return false;
        }
        if only_na_attributive_or_ni_adverbial && attachments.connective_morpheme_indices.is_empty() {
            return false;
        }
        // イ形容词连用形「く」直接修饰动词时（如「厳しくなる」）由 L7.4 归为连用修饰，不作为独立小句中心，
        // 除非带有接续助词（如「高くて」）、助动词（如「高くなかった」）或读点/句末停顿构成连用中止（如「居場所がなく、」）。
        let has_clause_pause_punct = attachments.punctuation_indices.iter().any(|&m| {
            matches!(
                token_identities[m].identity.subkind.as_deref(),
                Some("comma" | "period")
            )
        });
        if !has_clause_pause_punct
            && is_bare_ku_i_adjective(head_indices, head_identity, attachments, morphemes)
        {
            return false;
        }
        if head_identity.has_subkind("na_adjective")
            && attachments.auxiliary_morpheme_indices.is_empty()
            && attachments.connective_morpheme_indices.is_empty()
            && attachments.final_particle_indices.is_empty()
            && !attachments.case_morpheme_indices.is_empty()
        {
            return false;
        }
        return true;
    }

    // 3. 体言主辞带判断系词，或「体言＋な＋接续助词」（如「呼び名なので」）
    let has_na_with_connective = !attachments.connective_morpheme_indices.is_empty()
        && attachments.auxiliary_morpheme_indices.iter().any(|&m_idx| {
            token_identities[m_idx].identity.has_subkind("na_inflection")
                && morphemes[m_idx].surface == "な"
        });
    if head_identity.ud_pos.is_nominal() && (has_copula_or_tense_aux || has_na_with_connective) {
        return true;
    }

    // 4. 主辞为副词/体言等但附属成分携带真实动词谓语结构（如「ハッとして」「〜でいるんですけど」「〜なっているとか」「〜しているなあ」）
    let has_attached_main_verb = attachments
        .auxiliary_morpheme_indices
        .iter()
        .chain(&attachments.connective_morpheme_indices)
        .any(|&m_idx| {
            let ident = &token_identities[m_idx].identity;
            ident.ud_pos == UdPos::Verb
                && !ident.has_subkind("auxiliary_verb")
                && !ident.has_subkind("fixed_member")
        });
    if has_attached_main_verb {
        return true;
    }

    if !has_compound_case_head {
        let has_fixed_verb = attachments
            .connective_morpheme_indices
            .iter()
            .chain(&attachments.auxiliary_morpheme_indices)
            .chain(&attachments.case_morpheme_indices)
            .any(|&m_idx| {
                morphemes[m_idx].pos.first().and_then(|s| s.as_deref()) == Some("動詞")
            });
        let has_verb_or_aux_head = head_identity.ud_pos == UdPos::Verb;
        if has_fixed_verb || has_verb_or_aux_head {
            let has_pred_ending = !attachments.final_particle_indices.is_empty()
                || attachments
                    .connective_morpheme_indices
                    .iter()
                    .chain(&attachments.auxiliary_morpheme_indices)
                    .any(|&m_idx| {
                        let ident = &token_identities[m_idx].identity;
                        !is_na_attributive_or_ni(m_idx)
                            && (ident.has_subkind("copula")
                                || ident.has_subkind("tense_modal")
                                || ident.has_subkind("compound_ending_head")
                                || matches!(
                                    morphemes[m_idx].lemma.as_deref(),
                                    Some("だ" | "です" | "である" | "ない" | "た" | "ます")
                                ))
                    })
                || attachments.connective_morpheme_indices.iter().any(|&m_idx| {
                    let surf = morphemes[m_idx].surface.as_str();
                    token_identities[m_idx].identity.has_subkind("connective")
                        && !matches!(surf, "て" | "で")
                });
            if has_pred_ending {
                return true;
            }
        }
    }

    false
}

fn resolve_bunsetsu_dependency(
    current_b_idx: usize,
    draft: &DraftBunsetsu,
    head_indices: &[usize],
    morpheme_to_bunsetsu: &HashMap<usize, usize>,
    pure_punct_or_sym: &[bool],
    token_identities: &[TokenIdentity],
    alignment: &SourceAlignmentIndex,
) -> (Option<String>, Option<String>) {
    if pure_punct_or_sym.get(current_b_idx).copied().unwrap_or(false) {
        return (None, None);
    }
    // 优先检查主辞词元（从右向左，因为日语主辞靠右），再检查非标点附属词元（如并入的补助用言）的出边。
    for &m_idx in head_indices.iter().rev().chain(
        draft
            .morpheme_indices
            .iter()
            .rev()
            .filter(|&&m| !matches!(token_identities[m].identity.ud_pos, UdPos::Punct | UdPos::Sym)),
    ) {
        if draft.invalidated_dep_morphemes.contains(&m_idx) {
            continue;
        }
        // 同一 UniDic 形态素可能跨越多个 GiNZA 子词元（如「諸国民」->「諸国」+「民」），
        // 从右向左遍历全部对齐词元以优先拾取外向依存边。
        for g_tok in alignment.tokens_for_morpheme(m_idx).into_iter().rev() {
            let Some(edge) = &g_tok.outgoing_dep else {
                continue;
            };
            if edge.label == "ROOT" || edge.head_index.is_none() {
                return (None, Some("ROOT".into()));
            }
            if let Some(target_t_idx) = edge.head_index {
                if let Some(target_tok) = alignment.tokens.get(target_t_idx) {
                    for &target_m_idx in &target_tok.morpheme_indices {
                        if let Some(&target_b_idx) = morpheme_to_bunsetsu.get(&target_m_idx) {
                            if target_b_idx != current_b_idx
                                && !pure_punct_or_sym.get(target_b_idx).copied().unwrap_or(false)
                            {
                                // 标点切分后右侧词元回指左侧的 dep 边无效
                                if edge.label == "dep" && target_b_idx < current_b_idx {
                                    continue;
                                }
                                return (
                                    Some(format!("nb{target_b_idx}")),
                                    Some(edge.label.clone()),
                                );
                            }
                        }
                    }
                }
            }
        }
    }
    (None, None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::morphology::MorphologyArtifact;

    fn mock_morph(idx: usize, surface: &str, lemma: &str, pos0: &str, range: [usize; 2]) -> MorphemeToken {
        MorphemeToken {
            id: format!("m{idx}"),
            source_index: idx,
            surface: surface.into(),
            char_range: range,
            pos: [Some(pos0.into()), None, None, None],
            lemma: Some(lemma.into()),
            reading: None,
            query_forms: Vec::new(),
        }
    }

    fn mock_ti(idx: usize, range: [usize; 2], ud_pos: UdPos, subkind: Option<&str>) -> TokenIdentity {
        TokenIdentity {
            morpheme_index: idx,
            ginza_token_id: None,
            char_range: range,
            bunsetu_position: None,
            bunsetu_bi_label: None,
            norm_form: None,
            identity: GrammaticalIdentity::observed(ud_pos, subkind, Vec::new()),
        }
    }

    fn empty_morphology() -> MorphologyArtifact {
        MorphologyArtifact {
            schema: String::new(),
            chains: Vec::new(),
            occurrences: Vec::new(),
            diagnostics: Vec::new(),
        }
    }

    #[test]
    fn na_attributive_and_ni_adverbial_are_not_predicates_even_with_da_lemma() {
        let morphs = vec![
            mock_morph(0, "急", "急", "名詞", [0, 1]),
            mock_morph(1, "な", "だ", "助動詞", [1, 2]),
            mock_morph(2, "別", "別", "名詞", [2, 3]),
            mock_morph(3, "に", "だ", "助動詞", [3, 4]),
        ];
        let tis = vec![
            mock_ti(0, [0, 1], UdPos::Noun, Some("common")),
            mock_ti(1, [1, 2], UdPos::Aux, Some("na_inflection")),
            mock_ti(2, [2, 3], UdPos::Noun, Some("common")),
            mock_ti(3, [3, 4], UdPos::Aux, Some("na_inflection")),
        ];
        let empty_morph = empty_morphology();

        // 「急な」（名詞＋な）不应误判为谓语
        let att_na = BunsetsuAttachments {
            auxiliary_morpheme_indices: vec![1],
            ..Default::default()
        };
        assert!(!determine_is_predicate(
            &[0],
            &tis[0].identity,
            &att_na,
            &morphs,
            &empty_morph,
            &tis
        ));

        // 「別に」（名詞＋に）不应误判为谓语
        let att_ni = BunsetsuAttachments {
            auxiliary_morpheme_indices: vec![3],
            ..Default::default()
        };
        assert!(!determine_is_predicate(
            &[2],
            &tis[2].identity,
            &att_ni,
            &morphs,
            &empty_morph,
            &tis
        ));
    }

    #[test]
    fn fixed_verb_predicate_and_nominal_na_node_remain_predicates() {
        // 「独りでいるんですけど」：fixed 聚合把 いる/です 归入附属成分，仍应判为谓语
        let morphs = vec![
            mock_morph(0, "独り", "独り", "名詞", [0, 2]),
            mock_morph(1, "で", "で", "助詞", [2, 3]),
            mock_morph(2, "いる", "居る", "動詞", [3, 5]),
            mock_morph(3, "ん", "ん", "助詞", [5, 6]),
            mock_morph(4, "です", "です", "助動詞", [6, 8]),
            mock_morph(5, "けど", "けど", "助詞", [8, 10]),
        ];
        let tis = vec![
            mock_ti(0, [0, 2], UdPos::Noun, Some("adverbial")),
            mock_ti(1, [2, 3], UdPos::Sconj, Some("compound_connective_head")),
            mock_ti(2, [3, 5], UdPos::Verb, Some("fixed_member")),
            mock_ti(3, [5, 6], UdPos::Sconj, Some("compound_connective_head")),
            mock_ti(4, [6, 8], UdPos::Aux, Some("fixed_member")),
            mock_ti(5, [8, 10], UdPos::Sconj, Some("connective")),
        ];
        let empty_morph = empty_morphology();
        let att = BunsetsuAttachments {
            connective_morpheme_indices: vec![1, 2, 3, 4, 5],
            ..Default::default()
        };
        assert!(determine_is_predicate(
            &[0],
            &tis[0].identity,
            &att,
            &morphs,
            &empty_morph,
            &tis
        ));
    }

    #[test]
    fn quote_boundary_rule_reattaches_closing_quote_and_merges_open_quote() {
        let text = "『いい』といった";
        let morphs = vec![
            mock_morph(0, "『", "『", "補助記号", [0, 1]),
            mock_morph(1, "いい", "良い", "形容詞", [1, 3]),
            mock_morph(2, "』", "』", "補助記号", [3, 4]),
            mock_morph(3, "と", "と", "助詞", [4, 5]),
            mock_morph(4, "いっ", "言う", "動詞", [5, 7]),
            mock_morph(5, "た", "た", "助動詞", [7, 8]),
        ];
        let tis = vec![
            mock_ti(0, [0, 1], UdPos::Punct, Some("other")),
            mock_ti(1, [1, 3], UdPos::Adj, Some("i_adjective")),
            mock_ti(2, [3, 4], UdPos::Punct, Some("other")),
            mock_ti(3, [4, 5], UdPos::Adp, Some("case")),
            mock_ti(4, [5, 7], UdPos::Verb, Some("main")),
            mock_ti(5, [7, 8], UdPos::Aux, Some("tense_modal")),
        ];
        let drafts = vec![
            DraftBunsetsu {
                morpheme_indices: vec![0],
                adjustments: Vec::new(),
                invalidated_dep_morphemes: HashSet::new(),
                forced_head_morphemes: None,
            },
            DraftBunsetsu {
                morpheme_indices: vec![1],
                adjustments: Vec::new(),
                invalidated_dep_morphemes: HashSet::new(),
                forced_head_morphemes: None,
            },
            DraftBunsetsu {
                morpheme_indices: vec![2, 3, 4, 5],
                adjustments: Vec::new(),
                invalidated_dep_morphemes: HashSet::new(),
                forced_head_morphemes: None,
            },
        ];
        let normalized = apply_quote_boundary_rule(text, drafts, &morphs, &tis);
        assert_eq!(normalized.len(), 2);
        assert_eq!(normalized[0].morpheme_indices, vec![0, 1, 2]);
        assert_eq!(normalized[1].morpheme_indices, vec![3, 4, 5]);

        // 孤立「と、」「の」「といった（compound_case）」跟在闭引号后时应并入闭引号文节；
        // 形状词仅带「と」（「意外と」）不判为谓语
        let text2 = "「あのさ！」と、意外と";
        let morphs2 = vec![
            mock_morph(0, "「", "「", "補助記号", [0, 1]),
            mock_morph(1, "あのさ", "あのさ", "感動詞", [1, 4]),
            mock_morph(2, "！", "！", "補助記号", [4, 5]),
            mock_morph(3, "」", "」", "補助記号", [5, 6]),
            mock_morph(4, "と", "と", "助詞", [6, 7]),
            mock_morph(5, "、", "、", "補助記号", [7, 8]),
            mock_morph(6, "意外", "意外", "形状詞", [8, 10]),
            mock_morph(7, "と", "と", "助詞", [10, 11]),
        ];
        let tis2 = vec![
            mock_ti(0, [0, 1], UdPos::Punct, Some("quote_open")),
            mock_ti(1, [1, 4], UdPos::Intj, None),
            mock_ti(2, [4, 5], UdPos::Punct, Some("period")),
            mock_ti(3, [5, 6], UdPos::Punct, Some("quote_close")),
            mock_ti(4, [6, 7], UdPos::Adp, Some("case")),
            mock_ti(5, [7, 8], UdPos::Punct, Some("comma")),
            mock_ti(6, [8, 10], UdPos::Adj, Some("na_adjective")),
            mock_ti(7, [10, 11], UdPos::Adp, Some("case")),
        ];
        let drafts2 = vec![
            DraftBunsetsu {
                morpheme_indices: vec![0, 1, 2, 3],
                adjustments: Vec::new(),
                invalidated_dep_morphemes: HashSet::new(),
                forced_head_morphemes: None,
            },
            DraftBunsetsu {
                morpheme_indices: vec![4, 5],
                adjustments: Vec::new(),
                invalidated_dep_morphemes: HashSet::new(),
                forced_head_morphemes: None,
            },
            DraftBunsetsu {
                morpheme_indices: vec![6, 7],
                adjustments: Vec::new(),
                invalidated_dep_morphemes: HashSet::new(),
                forced_head_morphemes: None,
            },
        ];
        let merged = apply_quote_boundary_rule(text2, drafts2, &morphs2, &tis2);
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].morpheme_indices, vec![0, 1, 2, 3, 4, 5]);
        let empty_morph = empty_morphology();
        let igai_att = BunsetsuAttachments {
            case_morpheme_indices: vec![7],
            ..Default::default()
        };
        assert!(!determine_is_predicate(
            &[6],
            &tis2[6].identity,
            &igai_att,
            &morphs2,
            &empty_morph,
            &tis2
        ));
    }

    #[test]
    fn i_adjective_ku_continuative_distinguishes_adverbial_from_clause_pause() {
        let morphs = vec![
            mock_morph(0, "厳しく", "厳しい", "形容詞", [0, 3]),
            mock_morph(1, "なく", "無い", "形容詞", [3, 5]),
            mock_morph(2, "、", "、", "補助記号", [5, 6]),
        ];
        let tis = vec![
            mock_ti(0, [0, 3], UdPos::Adj, Some("i_adjective")),
            mock_ti(1, [3, 5], UdPos::Adj, Some("i_adjective")),
            mock_ti(2, [5, 6], UdPos::Punct, Some("comma")),
        ];
        let empty_morph = empty_morphology();

        // 无读点的连用修饰「厳しく（なる）」保持非谓语
        let bare_att = BunsetsuAttachments::default();
        assert!(!determine_is_predicate(
            &[0],
            &tis[0].identity,
            &bare_att,
            &morphs,
            &empty_morph,
            &tis
        ));

        // 带读点停顿的连用中止「なく、」应判为小句谓语
        let pause_att = BunsetsuAttachments {
            punctuation_indices: vec![2],
            ..Default::default()
        };
        assert!(determine_is_predicate(
            &[1],
            &tis[1].identity,
            &pause_att,
            &morphs,
            &empty_morph,
            &tis
        ));
    }

    #[test]
    fn standalone_auxiliary_verb_head_like_natteru_is_predicate() {
        let morphs = vec![
            mock_morph(0, "なっ", "成る", "動詞", [0, 2]),
            mock_morph(1, "てる", "てる", "助動詞", [2, 4]),
        ];
        let tis = vec![
            mock_ti(0, [0, 2], UdPos::Verb, Some("auxiliary_verb")),
            mock_ti(1, [2, 4], UdPos::Aux, Some("tense_modal")),
        ];
        let empty_morph = empty_morphology();
        let att = BunsetsuAttachments {
            auxiliary_morpheme_indices: vec![1],
            ..Default::default()
        };
        assert!(determine_is_predicate(
            &[0],
            &tis[0].identity,
            &att,
            &morphs,
            &empty_morph,
            &tis
        ));
    }

    #[test]
    fn post_comma_quote_particle_merges_back_while_comma_adverb_stays_split() {
        let text = "逃げなきゃ、って";
        let morphs = vec![
            mock_morph(0, "逃げ", "逃げる", "動詞", [0, 2]),
            mock_morph(1, "なきゃ", "ない", "助動詞", [2, 5]),
            mock_morph(2, "、", "、", "補助記号", [5, 6]),
            mock_morph(3, "って", "って", "助詞", [6, 8]),
        ];
        let tis = vec![
            mock_ti(0, [0, 2], UdPos::Verb, Some("main")),
            mock_ti(1, [2, 5], UdPos::Aux, Some("tense_modal")),
            mock_ti(2, [5, 6], UdPos::Punct, Some("comma")),
            mock_ti(3, [6, 8], UdPos::Adp, Some("case")),
        ];
        let drafts = vec![DraftBunsetsu {
            morpheme_indices: vec![0, 1, 2, 3],
            adjustments: Vec::new(),
            invalidated_dep_morphemes: HashSet::new(),
            forced_head_morphemes: None,
        }];
        let split = apply_punctuation_split_rule(drafts, &tis);
        assert_eq!(split.len(), 2);
        let merged = apply_post_comma_quote_particle_merge_rule(
            text,
            split,
            &morphs,
            &tis,
            &SourceAlignmentIndex::default(),
        );
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].morpheme_indices, vec![0, 1, 2, 3]);
        assert!(merged[0].invalidated_dep_morphemes.is_empty());

        // 顿号后为一般副词/接续词（如「、また」）时必须保持切分
        let text2 = "いようと、また";
        let morphs2 = vec![
            mock_morph(0, "いよう", "居る", "動詞", [0, 3]),
            mock_morph(1, "と", "と", "助詞", [3, 4]),
            mock_morph(2, "、", "、", "補助記号", [4, 5]),
            mock_morph(3, "また", "又", "接続詞", [5, 7]),
        ];
        let tis2 = vec![
            mock_ti(0, [0, 3], UdPos::Verb, Some("main")),
            mock_ti(1, [3, 4], UdPos::Sconj, Some("connective")),
            mock_ti(2, [4, 5], UdPos::Punct, Some("comma")),
            mock_ti(3, [5, 7], UdPos::Cconj, Some("discourse")),
        ];
        let split2 = apply_punctuation_split_rule(
            vec![DraftBunsetsu {
                morpheme_indices: vec![0, 1, 2, 3],
                adjustments: Vec::new(),
                invalidated_dep_morphemes: HashSet::new(),
                forced_head_morphemes: None,
            }],
            &tis2,
        );
        let kept_split = apply_post_comma_quote_particle_merge_rule(
            text2,
            split2,
            &morphs2,
            &tis2,
            &SourceAlignmentIndex::default(),
        );
        assert_eq!(kept_split.len(), 2);
    }

    #[test]
    fn ellipsis_separated_quotative_tte_merges_while_period_split_stays_separate() {
        // 省略号隔开「がんばらないと……」「って、」时应合并为同一文节
        let text = "がんばらないと……って、";
        let morphs = vec![
            mock_morph(0, "がんばら", "頑張る", "動詞", [0, 4]),
            mock_morph(1, "ない", "ない", "助動詞", [4, 6]),
            mock_morph(2, "と", "と", "助詞", [6, 7]),
            mock_morph(3, "…", "…", "補助記号", [7, 8]),
            mock_morph(4, "…", "…", "補助記号", [8, 9]),
            mock_morph(5, "って", "って", "助詞", [9, 11]),
            mock_morph(6, "、", "、", "補助記号", [11, 12]),
        ];
        let tis = vec![
            mock_ti(0, [0, 4], UdPos::Verb, Some("main")),
            mock_ti(1, [4, 6], UdPos::Aux, Some("tense_modal")),
            mock_ti(2, [6, 7], UdPos::Sconj, Some("connective")),
            mock_ti(3, [7, 8], UdPos::Punct, Some("general")),
            mock_ti(4, [8, 9], UdPos::Punct, Some("general")),
            mock_ti(5, [9, 11], UdPos::Adp, Some("case")),
            mock_ti(6, [11, 12], UdPos::Punct, Some("comma")),
        ];
        let drafts = vec![
            DraftBunsetsu {
                morpheme_indices: vec![0, 1, 2, 3, 4],
                adjustments: Vec::new(),
                invalidated_dep_morphemes: HashSet::new(),
                forced_head_morphemes: None,
            },
            DraftBunsetsu {
                morpheme_indices: vec![5, 6],
                adjustments: Vec::new(),
                invalidated_dep_morphemes: HashSet::new(),
                forced_head_morphemes: None,
            },
        ];
        let merged = apply_post_comma_quote_particle_merge_rule(
            text,
            drafts,
            &morphs,
            &tis,
            &SourceAlignmentIndex::default(),
        );
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].morpheme_indices, vec![0, 1, 2, 3, 4, 5, 6]);

        // 句号「。」之后的句首「って、」不得误并回前句
        let text2 = "嘘だ。って、";
        let morphs2 = vec![
            mock_morph(0, "嘘", "嘘", "名詞", [0, 1]),
            mock_morph(1, "だ", "だ", "助動詞", [1, 2]),
            mock_morph(2, "。", "。", "補助記号", [2, 3]),
            mock_morph(3, "って", "って", "助詞", [3, 5]),
            mock_morph(4, "、", "、", "補助記号", [5, 6]),
        ];
        let tis2 = vec![
            mock_ti(0, [0, 1], UdPos::Noun, Some("common")),
            mock_ti(1, [1, 2], UdPos::Aux, Some("copula")),
            mock_ti(2, [2, 3], UdPos::Punct, Some("period")),
            mock_ti(3, [3, 5], UdPos::Adp, Some("case")),
            mock_ti(4, [5, 6], UdPos::Punct, Some("comma")),
        ];
        let drafts2 = vec![
            DraftBunsetsu {
                morpheme_indices: vec![0, 1, 2],
                adjustments: Vec::new(),
                invalidated_dep_morphemes: HashSet::new(),
                forced_head_morphemes: None,
            },
            DraftBunsetsu {
                morpheme_indices: vec![3, 4],
                adjustments: Vec::new(),
                invalidated_dep_morphemes: HashSet::new(),
                forced_head_morphemes: None,
            },
        ];
        let kept = apply_post_comma_quote_particle_merge_rule(
            text2,
            drafts2,
            &morphs2,
            &tis2,
            &SourceAlignmentIndex::default(),
        );
        assert_eq!(kept.len(), 2);

        // 规范化后的 ASCII 省略号 `...` / `......`（单词元或拆分点号）后接「って、」同样应合并，
        // 单个英文句点 `.` 后接「って、」保持切分。
        let text3 = "がんばらないと......って、";
        let morphs3 = vec![
            mock_morph(0, "がんばら", "頑張る", "動詞", [0, 4]),
            mock_morph(1, "ない", "ない", "助動詞", [4, 6]),
            mock_morph(2, "と", "と", "助詞", [6, 7]),
            mock_morph(3, "...", "...", "補助記号", [7, 10]),
            mock_morph(4, "...", "...", "補助記号", [10, 13]),
            mock_morph(5, "って", "って", "助詞", [13, 15]),
            mock_morph(6, "、", "、", "補助記号", [15, 16]),
        ];
        let tis3 = vec![
            mock_ti(0, [0, 4], UdPos::Verb, Some("main")),
            mock_ti(1, [4, 6], UdPos::Aux, Some("tense_modal")),
            mock_ti(2, [6, 7], UdPos::Sconj, Some("connective")),
            mock_ti(3, [7, 10], UdPos::Punct, Some("general")),
            mock_ti(4, [10, 13], UdPos::Punct, Some("general")),
            mock_ti(5, [13, 15], UdPos::Adp, Some("case")),
            mock_ti(6, [15, 16], UdPos::Punct, Some("comma")),
        ];
        let drafts3 = vec![
            DraftBunsetsu {
                morpheme_indices: vec![0, 1, 2, 3, 4],
                adjustments: Vec::new(),
                invalidated_dep_morphemes: HashSet::new(),
                forced_head_morphemes: None,
            },
            DraftBunsetsu {
                morpheme_indices: vec![5, 6],
                adjustments: Vec::new(),
                invalidated_dep_morphemes: HashSet::new(),
                forced_head_morphemes: None,
            },
        ];
        let merged3 = apply_post_comma_quote_particle_merge_rule(
            text3,
            drafts3,
            &morphs3,
            &tis3,
            &SourceAlignmentIndex::default(),
        );
        assert_eq!(merged3.len(), 1);
        assert_eq!(merged3[0].morpheme_indices, vec![0, 1, 2, 3, 4, 5, 6]);
    }
}
