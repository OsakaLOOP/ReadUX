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
    _text: &str,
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

    // 2. 执行三项确定性边界修正规则。
    drafts = apply_punctuation_split_rule(drafts, token_identities);
    drafts = apply_verb_compound_review_rule(
        drafts,
        morphemes,
        morphology,
        token_identities,
        alignment,
    );
    drafts = apply_compound_function_merge_rule(drafts, token_identities);

    // 3. 过滤空分组，为每个文节分离主辞短语与附属成分。
    drafts.retain(|d| !d.morpheme_indices.is_empty());
    let mut morpheme_to_bunsetsu: HashMap<usize, usize> = HashMap::new();
    for (b_idx, draft) in drafts.iter().enumerate() {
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

        let head_morpheme_indices = select_head_morphemes(
            draft,
            morphemes,
            token_identities,
            word_formations,
            alignment,
        );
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
    let last = *members.last().unwrap();
    let bunsetsu_range = [morphemes[first].char_range[0], morphemes[last].char_range[1]];

    // 1. 若文节全为独立话语接续词（如「だから」「しかしながら」「それでも」），整个 fixed 群组即主辞区。
    if token_identities[first].identity.ud_pos == UdPos::Cconj {
        if let Some(fg) = &token_identities[first].identity.fixed_group {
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
        return vec![first];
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

fn determine_is_predicate(
    head_indices: &[usize],
    head_identity: &GrammaticalIdentity,
    attachments: &BunsetsuAttachments,
    morphemes: &[MorphemeToken],
    _morphology: &MorphologyArtifact,
    token_identities: &[TokenIdentity],
) -> bool {
    // 1. 主辞为动词（Main/Sahen）
    if head_identity.ud_pos == UdPos::Verb && !head_identity.has_subkind("auxiliary_verb") {
        return true;
    }

    // 检查附属成分是否包含真正的判断系词（だ/です/である）或时态助动词，而非仅连体「な」或连用「に」
    let has_copula_or_tense_aux = attachments.auxiliary_morpheme_indices.iter().any(|&m_idx| {
        let ident = &token_identities[m_idx].identity;
        ident.has_subkind("copula")
            || ident.has_subkind("tense_modal")
            || ident.has_subkind("compound_ending_head")
            || matches!(
                morphemes[m_idx].lemma.as_deref(),
                Some("だ" | "です" | "である" | "ない" | "た")
            )
    });
    let only_na_attributive_or_ni_adverbial = !has_copula_or_tense_aux
        && !attachments.auxiliary_morpheme_indices.is_empty()
        && attachments.auxiliary_morpheme_indices.iter().all(|&m_idx| {
            token_identities[m_idx].identity.has_subkind("na_inflection")
                && matches!(morphemes[m_idx].surface.as_str(), "な" | "に")
        });

    // 2. 主辞为形容词（排除连体词与单纯连体「な」/连用「に」修饰）
    if head_identity.ud_pos == UdPos::Adj && !head_identity.has_subkind("adnominal") {
        if only_na_attributive_or_ni_adverbial && attachments.connective_morpheme_indices.is_empty() {
            return false;
        }
        // イ形容词连用形「く」直接修饰动词时（如「厳しくなる」）由 L7.4 归为连用修饰，不作为独立小句中心，
        // 除非带有接续助词（如「高くて」）或助动词（如「高くなかった」）。
        if head_identity.has_subkind("i_adjective")
            && attachments.auxiliary_morpheme_indices.is_empty()
            && attachments.connective_morpheme_indices.is_empty()
            && head_indices.last().is_some_and(|&i| morphemes[i].surface.ends_with('く'))
        {
            return false;
        }
        return true;
    }

    // 3. 体言主辞带判断系词（例如「日課だ」「友人である」「対戦中なので」「必要にほかならない」）
    if head_identity.ud_pos.is_nominal() && has_copula_or_tense_aux {
        return true;
    }

    false
}

fn resolve_bunsetsu_dependency(
    current_b_idx: usize,
    draft: &DraftBunsetsu,
    head_indices: &[usize],
    morpheme_to_bunsetsu: &HashMap<usize, usize>,
    alignment: &SourceAlignmentIndex,
) -> (Option<String>, Option<String>) {
    // 优先检查主辞词元（从右向左，因为日语主辞靠右）的出边是否指向其他文节。
    for &m_idx in head_indices
        .iter()
        .rev()
        .chain(draft.morpheme_indices.iter().rev())
    {
        if draft.invalidated_dep_morphemes.contains(&m_idx) {
            continue;
        }
        let Some(g_tok) = alignment.primary_token_for_morpheme(m_idx) else {
            continue;
        };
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
                        if target_b_idx != current_b_idx {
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
    (None, None)
}
