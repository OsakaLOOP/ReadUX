//! L7.3 嵌套范围树、逻辑句重整与句法小句从零构建（替代旧 clause.rs 静态投影）。
//! 不直接沿用 GiNZA 原始 clauses/doc.sents，而是基于成对引号/括号/破折号范围树重整逻辑句，
//! 以具备谓语身份的语法文节为中心构建嵌套句法小句，并原生保留多段非连续区间。
use crate::{
    external::merge_ranges,
    model::MorphemeToken,
    phrase::{
        AnalysisStatus, ClauseKind, LogicalSentence, NormalizedBunsetsu, QuoteScope,
        QuoteScopeKind, SyntacticClause, TokenIdentity, UdPos, QUOTE_SPEECH_PREDICATE_LEMMAS,
    },
    source_alignment::SourceAlignmentIndex,
};
use std::collections::{BTreeSet, HashMap, HashSet};

/// 构建嵌套范围树、逻辑句与句法小句，并修正跨越引号域的非法依存边。
pub fn build_clauses_and_scopes(
    text: &str,
    morphemes: &[MorphemeToken],
    token_identities: &[TokenIdentity],
    bunsetsu_list: &mut [NormalizedBunsetsu],
    alignment: &SourceAlignmentIndex,
) -> (Vec<QuoteScope>, Vec<LogicalSentence>, Vec<SyntacticClause>) {
    let quote_scopes = build_quote_scopes(text);
    let logical_sentences = build_logical_sentences(
        text,
        morphemes,
        token_identities,
        bunsetsu_list,
        &quote_scopes,
        alignment,
    );
    repair_quote_scope_dependencies(
        bunsetsu_list,
        &quote_scopes,
        &logical_sentences,
        morphemes,
        token_identities,
    );
    let clauses = build_syntactic_clauses(
        morphemes,
        token_identities,
        bunsetsu_list,
        &quote_scopes,
        &logical_sentences,
    );
    (quote_scopes, logical_sentences, clauses)
}

/// 扫描成对引号（「」、『』）、括号（（）、()）与成对破折号插入段（――…――、──…──），构建嵌套范围树。
pub fn build_quote_scopes(text: &str) -> Vec<QuoteScope> {
    let chars: Vec<char> = text.chars().collect();
    let mut raw_spans: Vec<(QuoteScopeKind, [usize; 2], [usize; 2])> = Vec::new();
    let mut stack: Vec<(QuoteScopeKind, char, usize)> = Vec::new();
    // 按引号/括号栈深度隔离破折号状态，禁止跨闭合引号/括号或跨句号配对
    let mut dash_open_per_depth: Vec<Option<(usize, usize)>> = vec![None];

    let mut idx = 0;
    while idx < chars.len() {
        let ch = chars[idx];
        // 成对破折号检测（长度 >= 2 的连续 ―/─/—）
        if matches!(ch, '―' | '─' | '—') {
            let start = idx;
            while idx < chars.len() && matches!(chars[idx], '―' | '─' | '—') {
                idx += 1;
            }
            let len = idx - start;
            if len >= 2 {
                let slot = dash_open_per_depth.last_mut().unwrap();
                if let Some((open_start, open_end)) = *slot {
                    if start > open_end {
                        raw_spans.push((
                            QuoteScopeKind::DashInsertion,
                            [open_start, idx],
                            [open_end, start],
                        ));
                    }
                    *slot = None;
                } else {
                    *slot = Some((start, idx));
                }
            }
            continue;
        }

        // 遇到换行时重置所有层级的未闭合破折号，避免跨段误配对
        if ch == '\n' {
            for slot in &mut dash_open_per_depth {
                *slot = None;
            }
        } else if ch == '。' {
            // 同一作用域层内遇到句号，作废当前层未闭合的单侧破折号
            if let Some(slot) = dash_open_per_depth.last_mut() {
                *slot = None;
            }
        }

        match ch {
            '「' => {
                stack.push((QuoteScopeKind::Quote, '」', idx));
                dash_open_per_depth.push(None);
            }
            '『' => {
                stack.push((QuoteScopeKind::BookQuote, '』', idx));
                dash_open_per_depth.push(None);
            }
            '（' => {
                stack.push((QuoteScopeKind::Parenthesis, '）', idx));
                dash_open_per_depth.push(None);
            }
            '(' => {
                stack.push((QuoteScopeKind::Parenthesis, ')', idx));
                dash_open_per_depth.push(None);
            }
            '」' | '』' | '）' | ')' => {
                if let Some(pos) = stack.iter().rposition(|&(_, expected, _)| expected == ch) {
                    let (kind, _, open_idx) = stack.remove(pos);
                    dash_open_per_depth.truncate(pos + 1);
                    if idx > open_idx + 1 {
                        raw_spans.push((kind, [open_idx, idx + 1], [open_idx + 1, idx]));
                    }
                }
            }
            _ => {}
        }
        idx += 1;
    }

    raw_spans.sort_by_key(|(_, outer, _)| (outer[0], std::cmp::Reverse(outer[1])));

    let mut scopes: Vec<QuoteScope> = Vec::with_capacity(raw_spans.len());
    for (scope_idx, (kind, char_range, inner_range)) in raw_spans.into_iter().enumerate() {
        let parent_idx = scopes
            .iter()
            .enumerate()
            .rev()
            .find(|(_, parent)| {
                parent.char_range[0] <= char_range[0] && char_range[1] <= parent.char_range[1]
            })
            .map(|(i, _)| i);
        let depth = parent_idx.map_or(1, |p| scopes[p].depth + 1);
        scopes.push(QuoteScope {
            id: format!("qs{scope_idx}"),
            kind,
            char_range,
            inner_range,
            parent_scope_id: parent_idx.map(|p| scopes[p].id.clone()),
            depth,
        });
    }
    scopes
}

/// 返回包含指定字符范围的最内层 QuoteScope。
pub fn innermost_scope_for_range<'a>(
    scopes: &'a [QuoteScope],
    range: [usize; 2],
) -> Option<&'a QuoteScope> {
    scopes
        .iter()
        .filter(|scope| scope.char_range[0] <= range[0] && range[1] <= scope.char_range[1])
        .max_by_key(|scope| (scope.depth, std::cmp::Reverse(scope.char_range[1] - scope.char_range[0])))
}

/// 返回包含指定字符偏移的最内层 QuoteScope（用于判断标点是否处于嵌套域内部）。
fn is_inside_any_scope(scopes: &[QuoteScope], char_offset: usize) -> bool {
    scopes
        .iter()
        .any(|scope| scope.inner_range[0] <= char_offset && char_offset < scope.inner_range[1])
}

fn build_logical_sentences(
    text: &str,
    morphemes: &[MorphemeToken],
    token_identities: &[TokenIdentity],
    bunsetsu_list: &[NormalizedBunsetsu],
    scopes: &[QuoteScope],
    alignment: &SourceAlignmentIndex,
) -> Vec<LogicalSentence> {
    if bunsetsu_list.is_empty() {
        return Vec::new();
    }
    let chars: Vec<char> = text.chars().collect();

    // 预计算相邻顶层引号对边界（」「，中间仅允许空白），用于强制切分连续对话。
    let mut adjacent_dialogue_breaks: BTreeSet<usize> = BTreeSet::new();
    let top_quotes: Vec<&QuoteScope> = scopes
        .iter()
        .filter(|s| s.depth == 1 && matches!(s.kind, QuoteScopeKind::Quote | QuoteScopeKind::BookQuote))
        .collect();
    for pair in top_quotes.windows(2) {
        let left_end = pair[0].char_range[1];
        let right_start = pair[1].char_range[0];
        if left_end <= right_start
            && chars[left_end..right_start]
                .iter()
                .all(|c| c.is_whitespace())
        {
            adjacent_dialogue_breaks.insert(right_start);
        }
    }

    // 划分文节序列为初步逻辑句分组。
    let mut raw_groups: Vec<(Vec<usize>, Vec<String>)> = Vec::new();
    let mut current: Vec<usize> = Vec::new();
    let mut current_diags: Vec<String> = Vec::new();

    for (b_idx, bunsetsu) in bunsetsu_list.iter().enumerate() {
        // 检查当前文节起点是否命中相邻对话切分边界
        if !current.is_empty()
            && adjacent_dialogue_breaks
                .iter()
                .any(|&brk| {
                    let prev_end = bunsetsu_list[*current.last().unwrap()].char_range[1];
                    prev_end <= brk && brk <= bunsetsu.char_range[0]
                })
        {
            current_diags.push("split_adjacent_dialogue_quotes".into());
            raw_groups.push((std::mem::take(&mut current), std::mem::take(&mut current_diags)));
        }

        // 检查前一文节与当前文节之间是否存在外层换行符
        if !current.is_empty() {
            let prev_end = bunsetsu_list[*current.last().unwrap()].char_range[1];
            if prev_end < bunsetsu.char_range[0]
                && chars[prev_end..bunsetsu.char_range[0]]
                    .iter()
                    .enumerate()
                    .any(|(off, &c)| c == '\n' && !is_inside_any_scope(scopes, prev_end + off))
            {
                raw_groups.push((std::mem::take(&mut current), std::mem::take(&mut current_diags)));
            }
        }

        current.push(b_idx);

        // 检查当前文节是否以“外层句末标点”或“独立闭合对话引号（如「……！」后紧接叙述句）”结尾
        let ends_outer_sentence = bunsetsu.morpheme_indices.iter().any(|&m_idx| {
            let ident = &token_identities[m_idx].identity;
            ident.ud_pos == UdPos::Punct
                && ident.has_subkind("period")
                && !is_inside_any_scope(scopes, morphemes[m_idx].char_range[0])
        });
        let ends_closed_dialogue_quote = top_quotes.iter().any(|s| {
            if bunsetsu.char_range[1] != s.char_range[1] {
                return false;
            }
            let ends_with_period = bunsetsu.morpheme_indices.iter().any(|&m_idx| {
                let ident = &token_identities[m_idx].identity;
                ident.ud_pos == UdPos::Punct
                    && ident.has_subkind("period")
                    && morphemes[m_idx].char_range[1] <= s.inner_range[1]
            });
            if ends_with_period {
                return true;
            }
            // 若顶层引号内部已含终结标点且引号后未接引用/格助词或顿号，则视为独立话语结尾
            let has_inner_period = chars[s.inner_range[0]..s.inner_range[1]]
                .iter()
                .any(|&c| matches!(c, '。' | '！' | '？' | '!' | '?'));
            if !has_inner_period {
                return false;
            }
            let next_non_ws = chars[s.char_range[1]..]
                .iter()
                .copied()
                .find(|c| !c.is_whitespace());
            next_non_ws.is_some_and(|ch| {
                !matches!(
                    ch,
                    'と' | 'っ' | 'な' | 'に' | 'を' | 'は' | 'が' | 'も' | 'の' | 'や' | 'か' | '、'
                )
            })
        });
        if ends_outer_sentence || ends_closed_dialogue_quote {
            raw_groups.push((std::mem::take(&mut current), std::mem::take(&mut current_diags)));
        }
    }
    if !current.is_empty() {
        raw_groups.push((current, current_diags));
    }

    // 对独立对话引号（「...。...！...？」且引号外无外层实词成分）按引号内终结标点拆分为独立话语逻辑句。
    let is_pure_punct_or_sym = |b_idx: usize| -> bool {
        bunsetsu_list[b_idx].morpheme_indices.iter().all(|&m_idx| {
            matches!(
                token_identities[m_idx].identity.ud_pos,
                UdPos::Punct | UdPos::Sym
            )
        })
    };
    let is_pure_whitespace_sym = |b_idx: usize| -> bool {
        bunsetsu_list[b_idx].head_identity.ud_pos == UdPos::Sym
            && bunsetsu_list[b_idx].morpheme_indices.iter().all(|&m_idx| {
                token_identities[m_idx].identity.ud_pos == UdPos::Sym
                    && morphemes[m_idx].surface.chars().all(char::is_whitespace)
            })
    };
    let mut groups: Vec<(Vec<usize>, Vec<String>)> = Vec::with_capacity(raw_groups.len());
    for (g_indices, g_diags) in raw_groups {
        let non_punct: Vec<usize> = g_indices
            .iter()
            .copied()
            .filter(|&i| !is_pure_punct_or_sym(i))
            .collect();
        let standalone_scope = non_punct.first().and_then(|&first_i| {
            let s = top_quotes.iter().copied().find(|q| {
                q.char_range[0] <= bunsetsu_list[first_i].char_range[0]
                    && bunsetsu_list[first_i].char_range[1] <= q.char_range[1]
            })?;
            let all_inside = non_punct.iter().all(|&i| {
                s.char_range[0] <= bunsetsu_list[i].char_range[0]
                    && bunsetsu_list[i].char_range[1] <= s.char_range[1]
            });
            all_inside.then_some(s)
        });
        let Some(scope) = standalone_scope else {
            groups.push((g_indices, g_diags));
            continue;
        };

        let mut sub_parts: Vec<Vec<usize>> = Vec::new();
        let mut cur_sub: Vec<usize> = Vec::new();
        for (pos, &b_idx) in g_indices.iter().enumerate() {
            if cur_sub.is_empty() && !sub_parts.is_empty() && is_pure_whitespace_sym(b_idx) {
                continue;
            }
            cur_sub.push(b_idx);
            let ends_quote_utterance = bunsetsu_list[b_idx].morpheme_indices.iter().any(|&m_idx| {
                let ident = &token_identities[m_idx].identity;
                if ident.ud_pos != UdPos::Punct || !ident.has_subkind("period") {
                    return false;
                }
                let m_off = morphemes[m_idx].char_range[0];
                innermost_scope_for_range(scopes, [m_off, m_off + 1])
                    .is_some_and(|inner| inner.id == scope.id)
            });
            let has_more_content = g_indices[pos + 1..]
                .iter()
                .any(|&next_i| !is_pure_punct_or_sym(next_i));
            if ends_quote_utterance && has_more_content {
                sub_parts.push(std::mem::take(&mut cur_sub));
            }
        }
        if !cur_sub.is_empty() {
            sub_parts.push(cur_sub);
        }

        if sub_parts.len() <= 1 {
            groups.push((g_indices, g_diags));
        } else {
            for (part_idx, part) in sub_parts.into_iter().enumerate() {
                let mut diags = if part_idx == 0 {
                    g_diags.clone()
                } else {
                    Vec::new()
                };
                diags.push("split_dialogue_utterance".into());
                groups.push((part, diags));
            }
        }
    }

    // 组织 LogicalSentence，并检测是否对 GiNZA 碎片句进行了重整。
    let mut sentences = Vec::with_capacity(groups.len());
    for (s_idx, (b_indices, mut diagnostics)) in groups.into_iter().enumerate() {
        let first_b = &bunsetsu_list[*b_indices.first().unwrap()];
        let last_b = &bunsetsu_list[*b_indices.last().unwrap()];
        let char_range = [first_b.char_range[0], last_b.char_range[1]];
        let text_ranges = merge_ranges(
            b_indices
                .iter()
                .map(|&i| bunsetsu_list[i].char_range)
                .collect(),
        );
        let bunsetsu_ids: Vec<String> = b_indices
            .iter()
            .map(|&i| bunsetsu_list[i].id.clone())
            .collect();

        // 判断 GiNZA 原始句子是否在该逻辑句内被切碎（如引号内句号、括号内句号、破折号）
        let overlapping_ginza_sents = alignment
            .sentences
            .iter()
            .filter(|sent| {
                sent.text_ranges
                    .iter()
                    .any(|&[a, b]| a < char_range[1] && char_range[0] < b)
            })
            .count();
        let mut reconstructed = false;
        if overlapping_ginza_sents > 1 {
            reconstructed = true;
            diagnostics.push("merged_fragmented_outer_sentence".into());
        }
        if diagnostics
            .iter()
            .any(|d| matches!(d.as_str(), "split_adjacent_dialogue_quotes" | "split_dialogue_utterance"))
        {
            reconstructed = true;
        }

        // 选择逻辑句主根文节：优先外层（不在任何 QuoteScope 内部）的 ROOT 谓语，否则最右侧外层谓语，
        // 若整个逻辑句本身就是一个独立对话引号（如「もう帰るよ」），则选择引号内最右侧谓语。
        let outer_predicates: Vec<usize> = b_indices
            .iter()
            .copied()
            .filter(|&i| {
                bunsetsu_list[i].is_predicate
                    && effective_quote_scope(&bunsetsu_list[i], scopes, morphemes, token_identities)
                        .is_none()
            })
            .collect();
        let root_idx = outer_predicates
            .iter()
            .rev()
            .copied()
            .find(|&i| bunsetsu_list[i].dep_label.as_deref() == Some("ROOT"))
            .or_else(|| outer_predicates.last().copied())
            .or_else(|| {
                b_indices
                    .iter()
                    .rev()
                    .copied()
                    .find(|&i| bunsetsu_list[i].is_predicate && bunsetsu_list[i].dep_label.as_deref() == Some("ROOT"))
            })
            .or_else(|| {
                b_indices
                    .iter()
                    .rev()
                    .copied()
                    .find(|&i| bunsetsu_list[i].is_predicate)
            });

        sentences.push(LogicalSentence {
            id: format!("ls{s_idx}"),
            char_range,
            text_ranges,
            bunsetsu_ids,
            root_bunsetsu_id: root_idx.map(|i| bunsetsu_list[i].id.clone()),
            reconstructed,
            diagnostics,
        });
    }

    sentences
}

pub(crate) fn build_syntactic_clauses(
    morphemes: &[MorphemeToken],
    token_identities: &[TokenIdentity],
    bunsetsu_list: &[NormalizedBunsetsu],
    scopes: &[QuoteScope],
    logical_sentences: &[LogicalSentence],
) -> Vec<SyntacticClause> {
    let id_to_idx: HashMap<&str, usize> = bunsetsu_list
        .iter()
        .enumerate()
        .map(|(idx, b)| (b.id.as_str(), idx))
        .collect();

    let mut clauses: Vec<SyntacticClause> = Vec::new();

    for sentence in logical_sentences {
        let sent_b_indices: Vec<usize> = sentence
            .bunsetsu_ids
            .iter()
            .filter_map(|id| id_to_idx.get(id.as_str()).copied())
            .collect();
        if sent_b_indices.is_empty() {
            continue;
        }
        let sent_b_set: BTreeSet<usize> = sent_b_indices.iter().copied().collect();

        // 仅以具备谓语身份的语法文节作为小句中心，过滤无谓语逗号体言短语。
        let predicate_indices: Vec<usize> = sent_b_indices
            .iter()
            .copied()
            .filter(|&b_idx| bunsetsu_list[b_idx].is_predicate)
            .collect();
        if predicate_indices.is_empty() {
            continue;
        }
        let pred_set: BTreeSet<usize> = predicate_indices.iter().copied().collect();

        // 预统计本句内哪些引号域自带非连体（非 acl）谓语及任意谓语：
        // 仅含连体修饰从句的名词性书名号/标题（如『…疲れた女子高生の悲劇！』）允许外部名词链延续出引号。
        let mut scope_has_predicate: HashSet<&str> = HashSet::new();
        let mut scope_has_non_acl_predicate: HashSet<&str> = HashSet::new();
        for &p_idx in &predicate_indices {
            if let Some(scope) =
                effective_quote_scope(&bunsetsu_list[p_idx], scopes, morphemes, token_identities)
            {
                scope_has_predicate.insert(scope.id.as_str());
                if bunsetsu_list[p_idx].dep_label.as_deref() != Some("acl") {
                    scope_has_non_acl_predicate.insert(scope.id.as_str());
                }
            }
        }

        // 为逻辑句中的每个文节确定其归属的小句中心谓语。
        let mut pred_members: HashMap<usize, Vec<usize>> = predicate_indices
            .iter()
            .map(|&p| (p, vec![p]))
            .collect();

        for &b_idx in &sent_b_indices {
            if pred_set.contains(&b_idx) {
                continue;
            }
            let owner_pred = resolve_owning_predicate(
                b_idx,
                &sent_b_indices,
                &sent_b_set,
                &predicate_indices,
                &pred_set,
                &scope_has_predicate,
                &scope_has_non_acl_predicate,
                morphemes,
                token_identities,
                bunsetsu_list,
                &id_to_idx,
                scopes,
            );
            if let Some(p_idx) = owner_pred {
                pred_members.entry(p_idx).or_default().push(b_idx);
            }
        }

        // 名词化论元/主题从句（如「スカートがめくれるのも構わず」中的「めくれるのも」）
        // 不单独切为状语从句，而是并入上级宿主谓语小句（由 L7.4 NominalizedPhrase 承载其名词化区间）。
        let root_b_idx = sentence
            .root_bunsetsu_id
            .as_deref()
            .and_then(|id| id_to_idx.get(id).copied());
        let root_scope_id = root_b_idx.and_then(|r| {
            effective_quote_scope(&bunsetsu_list[r], scopes, morphemes, token_identities)
                .map(|s| s.id.as_str())
        });

        let mut parent_of: HashMap<usize, Option<usize>> = HashMap::new();
        for &p_idx in &predicate_indices {
            parent_of.insert(
                p_idx,
                find_parent_predicate(
                    p_idx,
                    &sent_b_set,
                    &pred_set,
                    root_b_idx,
                    morphemes,
                    token_identities,
                    bunsetsu_list,
                    &id_to_idx,
                    scopes,
                ),
            );
        }

        let mut absorbed_into_parent: HashMap<usize, usize> = HashMap::new();
        for &p_idx in &predicate_indices {
            let pred_b = &bunsetsu_list[p_idx];
            let quote_scope =
                effective_quote_scope(pred_b, scopes, morphemes, token_identities);
            let is_standalone_quote =
                quote_scope.is_some() && root_scope_id == quote_scope.map(|s| s.id.as_str());
            let Some(parent_p) = parent_of[&p_idx] else {
                continue;
            };
            let parent_scope_id =
                effective_quote_scope(&bunsetsu_list[parent_p], scopes, morphemes, token_identities)
                    .map(|s| s.id.as_str());
            if is_nominalized_argument_clause_candidate(pred_b, morphemes, token_identities)
                && (quote_scope.is_none()
                    || is_standalone_quote
                    || parent_scope_id == quote_scope.map(|s| s.id.as_str()))
            {
                absorbed_into_parent.insert(p_idx, parent_p);
            }
        }
        let resolve_host_pred = |mut p: usize| -> usize {
            let mut seen = BTreeSet::new();
            while let Some(&next_p) = absorbed_into_parent.get(&p) {
                if !seen.insert(p) {
                    break;
                }
                p = next_p;
            }
            p
        };
        for &child_p in absorbed_into_parent.keys() {
            let host_p = resolve_host_pred(child_p);
            if host_p != child_p {
                if let Some(moved) = pred_members.remove(&child_p) {
                    pred_members.entry(host_p).or_default().extend(moved);
                }
            }
        }

        let active_predicate_indices: Vec<usize> = predicate_indices
            .iter()
            .copied()
            .filter(|p_idx| !absorbed_into_parent.contains_key(p_idx))
            .collect();

        // 先建立本句的 pred_idx -> clause_id 映射，便于填写 parent_clause_id。
        let base_clause_index = clauses.len();
        let pred_to_clause_id: HashMap<usize, String> = active_predicate_indices
            .iter()
            .enumerate()
            .map(|(offset, &p_idx)| (p_idx, format!("sc{}", base_clause_index + offset)))
            .collect();

        for &p_idx in &active_predicate_indices {
            let pred_b = &bunsetsu_list[p_idx];
            let mut members = pred_members.remove(&p_idx).unwrap_or_else(|| vec![p_idx]);
            members.sort_unstable();
            members.dedup();

            // 原生合并连续相邻区间，保留因嵌套从句产生的多段非连续区间（如 s04 主句）。
            let member_ranges: Vec<[usize; 2]> = members
                .iter()
                .map(|&i| bunsetsu_list[i].char_range)
                .collect();
            let text_ranges = merge_ranges(member_ranges);
            let quote_scope =
                effective_quote_scope(pred_b, scopes, morphemes, token_identities);

            let connective_surface = extract_connective_surface(pred_b, morphemes, token_identities);
            let parent_pred_idx = parent_of[&p_idx].map(resolve_host_pred);
            let kind = classify_clause_kind(
                p_idx,
                root_b_idx,
                root_scope_id,
                pred_b,
                parent_pred_idx,
                quote_scope,
                morphemes,
                token_identities,
                bunsetsu_list,
                &id_to_idx,
                scopes,
            );

            clauses.push(SyntacticClause {
                id: pred_to_clause_id[&p_idx].clone(),
                kind,
                logical_sentence_id: Some(sentence.id.clone()),
                quote_scope_id: quote_scope.map(|s| s.id.clone()),
                parent_clause_id: parent_pred_idx
                    .and_then(|parent_p| pred_to_clause_id.get(&parent_p).cloned()),
                head_bunsetsu_id: pred_b.id.clone(),
                member_bunsetsu_ids: members
                    .iter()
                    .map(|&i| bunsetsu_list[i].id.clone())
                    .collect(),
                text_ranges,
                connective_surface,
                status: AnalysisStatus::Observed,
            });
        }
    }

    clauses
}

/// 判定文节的有效引号归属：若主辞位于引号末尾且尾部在引号外附带了外层系词/谓语（如 `がんばる』だった。`），
/// 向上回溯外层父作用域，避免外层判断句主句误归为内部引号小句。
pub(crate) fn effective_quote_scope<'a>(
    b: &NormalizedBunsetsu,
    scopes: &'a [QuoteScope],
    morphemes: &[MorphemeToken],
    token_identities: &[TokenIdentity],
) -> Option<&'a QuoteScope> {
    let mut cur = innermost_scope_for_range(scopes, b.head_morpheme_range);
    while let Some(scope) = cur {
        if matches!(scope.kind, QuoteScopeKind::Quote | QuoteScopeKind::BookQuote)
            && b.char_range[1] > scope.char_range[1]
        {
            let has_outer_pred_suffix = b.morpheme_indices.iter().any(|&m_idx| {
                if morphemes[m_idx].char_range[0] < scope.char_range[1] {
                    return false;
                }
                let ident = &token_identities[m_idx].identity;
                if ident
                    .fixed_group
                    .as_ref()
                    .is_some_and(|fg| fg.group_kind == "compound_case")
                {
                    return false;
                }
                matches!(
                    ident.ud_pos,
                    UdPos::Aux | UdPos::Verb | UdPos::Adj
                ) || (ident.ud_pos == UdPos::Sconj && morphemes[m_idx].surface != "って")
            });
            if has_outer_pred_suffix {
                cur = scope
                    .parent_scope_id
                    .as_deref()
                    .and_then(|pid| scopes.iter().find(|s| s.id == pid));
                continue;
            }
        }
        return Some(scope);
    }
    None
}

/// 修正跨越 QuoteScope 的明显非法依存边：
/// 1) 无谓语引号/书名号内若前部成员越过同域末尾锚点直接指向更远谓语（如 `『リア充　` -> `睨みつけた。`），改挂至末尾锚点；
/// 2) 引号外文节若直接指向更深层引号内部（如 `もらったし、` -> `いいわね。`），改挂至同域右侧最近谓语。
fn repair_quote_scope_dependencies(
    bunsetsu_list: &mut [NormalizedBunsetsu],
    scopes: &[QuoteScope],
    logical_sentences: &[LogicalSentence],
    morphemes: &[MorphemeToken],
    token_identities: &[TokenIdentity],
) {
    let id_to_idx: HashMap<String, usize> = bunsetsu_list
        .iter()
        .enumerate()
        .map(|(i, b)| (b.id.clone(), i))
        .collect();

    let mut bunsetsu_to_sentence: HashMap<usize, usize> = HashMap::new();
    for (s_idx, sentence) in logical_sentences.iter().enumerate() {
        for id in &sentence.bunsetsu_ids {
            if let Some(&b_idx) = id_to_idx.get(id) {
                bunsetsu_to_sentence.insert(b_idx, s_idx);
            }
        }
    }

    // 0) 清理跨逻辑句的残留依存边（如「れなちゃん？」误指向下段「うっ......。」或独立话语拆分后的跨界边）
    for b_idx in 0..bunsetsu_list.len() {
        let Some(tgt_id) = bunsetsu_list[b_idx].dep_target_bunsetsu_id.as_deref() else {
            continue;
        };
        let Some(&tgt_idx) = id_to_idx.get(tgt_id) else {
            continue;
        };
        if bunsetsu_to_sentence.get(&b_idx) != bunsetsu_to_sentence.get(&tgt_idx) {
            bunsetsu_list[b_idx].dep_target_bunsetsu_id = None;
            if bunsetsu_list[b_idx].dep_label.as_deref() != Some("ROOT") {
                bunsetsu_list[b_idx].dep_label = None;
            }
            bunsetsu_list[b_idx]
                .adjustments
                .push("cleared_cross_sentence_dep".into());
        }
    }

    for sentence in logical_sentences {
        let sent_b_indices: Vec<usize> = sentence
            .bunsetsu_ids
            .iter()
            .filter_map(|id| id_to_idx.get(id).copied())
            .collect();
        if sent_b_indices.is_empty() {
            continue;
        }
        let sent_b_set: BTreeSet<usize> = sent_b_indices.iter().copied().collect();

        let scope_has_pred: HashSet<String> = sent_b_indices
            .iter()
            .filter(|&&i| bunsetsu_list[i].is_predicate)
            .filter_map(|&i| {
                effective_quote_scope(&bunsetsu_list[i], scopes, morphemes, token_identities)
                    .map(|s| s.id.clone())
            })
            .collect();

        // 1) 修复无谓语引号/书名号内部前驱越过末尾锚点外跳（如 U2 『リア充 -> nb20）
        for scope in scopes {
            if !matches!(scope.kind, QuoteScopeKind::Quote | QuoteScopeKind::BookQuote) {
                continue;
            }
            if scope_has_pred.contains(&scope.id) {
                continue;
            }
            let members: Vec<usize> = sent_b_indices
                .iter()
                .copied()
                .filter(|&i| {
                    effective_quote_scope(&bunsetsu_list[i], scopes, morphemes, token_identities)
                        .is_some_and(|s| s.id == scope.id)
                })
                .collect();
            if members.len() < 2 {
                continue;
            }
            let anchor = members
                .iter()
                .rev()
                .copied()
                .find_map(|i| {
                    let tgt_id = bunsetsu_list[i].dep_target_bunsetsu_id.as_deref()?;
                    let tgt_idx = *id_to_idx.get(tgt_id)?;
                    if !sent_b_set.contains(&tgt_idx) {
                        return None;
                    }
                    let tgt_scope = effective_quote_scope(
                        &bunsetsu_list[tgt_idx],
                        scopes,
                        morphemes,
                        token_identities,
                    );
                    if tgt_scope.is_some_and(|s| s.id == scope.id) {
                        return None;
                    }
                    Some((i, tgt_idx))
                });
            let Some((anchor_idx, anchor_outer_idx)) = anchor else {
                continue;
            };
            let anchor_id = bunsetsu_list[anchor_idx].id.clone();
            for &m_idx in &members {
                if m_idx >= anchor_idx {
                    continue;
                }
                let jumps_past = bunsetsu_list[m_idx]
                    .dep_target_bunsetsu_id
                    .as_deref()
                    .and_then(|id| id_to_idx.get(id).copied())
                    .is_some_and(|tgt_idx| sent_b_set.contains(&tgt_idx) && tgt_idx > anchor_outer_idx);
                if jumps_past {
                    bunsetsu_list[m_idx].dep_target_bunsetsu_id = Some(anchor_id.clone());
                    bunsetsu_list[m_idx]
                        .adjustments
                        .push("repaired_by:quote_scope_dep".into());
                }
            }
        }

        // 2) 修复外层文节误指更深层引号内部（如 U2 もらったし、 -> いいわね。）
        for &b_idx in &sent_b_indices {
            let Some(tgt_id) = bunsetsu_list[b_idx].dep_target_bunsetsu_id.as_deref() else {
                continue;
            };
            let Some(&tgt_idx) = id_to_idx.get(tgt_id) else {
                continue;
            };
            if !sent_b_set.contains(&tgt_idx) {
                continue;
            }
            let src_scope = effective_quote_scope(&bunsetsu_list[b_idx], scopes, morphemes, token_identities)
                .map(|s| s.id.as_str());
            let tgt_scope = effective_quote_scope(&bunsetsu_list[tgt_idx], scopes, morphemes, token_identities)
                .map(|s| s.id.as_str());
            if is_compatible_scope_target(src_scope, tgt_scope, scopes) {
                continue;
            }
            let replacement = sent_b_indices.iter().copied().find(|&cand_idx| {
                cand_idx > b_idx
                    && bunsetsu_list[cand_idx].is_predicate
                    && effective_quote_scope(
                        &bunsetsu_list[cand_idx],
                        scopes,
                        morphemes,
                        token_identities,
                    )
                    .map(|s| s.id.as_str())
                        == src_scope
            });
            if let Some(new_tgt_idx) = replacement {
                let new_id = bunsetsu_list[new_tgt_idx].id.clone();
                bunsetsu_list[b_idx].dep_target_bunsetsu_id = Some(new_id);
                bunsetsu_list[b_idx]
                    .adjustments
                    .push("repaired_by:quote_scope_dep".into());
            }
        }

        // 3) 补救被省略号或停顿打断的接续谓语（如「あって......」「言うんだけどー...」「なんだけど......」）：
        //    若带实质接续助词（排除仅带准体助词「の／ん」或接续后已接终助词/推量助动词的句末片段）的谓语
        //    在句中右侧存在同作用域宿主谓语且原 dep 为 dep/空，恢复为 advcl 指向宿主谓语。
        for &b_idx in &sent_b_indices {
            let b_ref = &bunsetsu_list[b_idx];
            let last_real_conn = b_ref
                .attachments
                .connective_morpheme_indices
                .iter()
                .copied()
                .filter(|&m| !token_identities[m].identity.has_subkind("nominalizer"))
                .max();
            let has_trailing_sentence_ending = last_real_conn.is_some_and(|conn_m| {
                b_ref
                    .attachments
                    .final_particle_indices
                    .iter()
                    .any(|&m| m > conn_m)
                    || b_ref.attachments.auxiliary_morpheme_indices.iter().any(|&m| {
                        m > conn_m
                            && matches!(
                                morphemes[m].surface.as_str(),
                                "だろ" | "だろう" | "でしょう" | "だ" | "です"
                            )
                    })
            });
            if !b_ref.is_predicate
                || last_real_conn.is_none()
                || has_trailing_sentence_ending
                || has_case_marked_nominalizer(b_ref, morphemes, token_identities)
                || b_ref.dep_label.as_deref() == Some("ROOT")
                || Some(b_ref.id.as_str()) == sentence.root_bunsetsu_id.as_deref()
            {
                continue;
            }
            let cur_dep = bunsetsu_list[b_idx].dep_label.as_deref();
            if !matches!(cur_dep, None | Some("dep")) {
                continue;
            }
            let src_scope = effective_quote_scope(
                &bunsetsu_list[b_idx],
                scopes,
                morphemes,
                token_identities,
            )
            .map(|s| s.id.as_str());
            let valid_cur_tgt = bunsetsu_list[b_idx]
                .dep_target_bunsetsu_id
                .as_deref()
                .and_then(|id| id_to_idx.get(id).copied())
                .filter(|&tgt_idx| {
                    sent_b_set.contains(&tgt_idx)
                        && tgt_idx > b_idx
                        && bunsetsu_list[tgt_idx].is_predicate
                        && is_compatible_scope_target(
                            src_scope,
                            effective_quote_scope(
                                &bunsetsu_list[tgt_idx],
                                scopes,
                                morphemes,
                                token_identities,
                            )
                            .map(|s| s.id.as_str()),
                            scopes,
                        )
                });
            let resolved_tgt = valid_cur_tgt.or_else(|| {
                sent_b_indices.iter().copied().find(|&cand_idx| {
                    cand_idx > b_idx
                        && bunsetsu_list[cand_idx].is_predicate
                        && is_compatible_scope_target(
                            src_scope,
                            effective_quote_scope(
                                &bunsetsu_list[cand_idx],
                                scopes,
                                morphemes,
                                token_identities,
                            )
                            .map(|s| s.id.as_str()),
                            scopes,
                        )
                })
            });
            if let Some(tgt_idx) = resolved_tgt {
                let tgt_id = bunsetsu_list[tgt_idx].id.clone();
                bunsetsu_list[b_idx].dep_target_bunsetsu_id = Some(tgt_id);
                bunsetsu_list[b_idx].dep_label = Some("advcl".into());
                bunsetsu_list[b_idx]
                    .adjustments
                    .push("repaired_broken_connective_predicate".into());
            }
        }

        // 4) 支持悬垂句（句末以省略号/接续助词收尾而未标 ROOT 的逻辑句核心谓语）：
        //    当句根谓语因省略号等失去 ROOT 标记或退化为 dep 时，恢复其 ROOT 句根身份。
        if let Some(root_id) = sentence.root_bunsetsu_id.as_deref() {
            if let Some(&root_idx) = id_to_idx.get(root_id) {
                if bunsetsu_list[root_idx].is_predicate
                    && matches!(bunsetsu_list[root_idx].dep_label.as_deref(), None | Some("dep"))
                {
                    bunsetsu_list[root_idx].dep_target_bunsetsu_id = None;
                    bunsetsu_list[root_idx].dep_label = Some("ROOT".into());
                    bunsetsu_list[root_idx]
                        .adjustments
                        .push("promote_trailing_predicate_root".into());
                }
            }
        }

        // 5) 外层话题/主语「は」剥离：带顿号或复合助词＋「は」（如「〜については、」「〜は、」）
        //    若被 GiNZA 就近挂入 acl 连体谓语，且同逻辑句同引号域右侧存在非 acl 宿主谓语，将其重挂至该宿主谓语；
        //    无顿号的一般对比「は」（如「私は知らない人」）与无外层宿主谓语时保持原状。
        for &b_idx in &sent_b_indices {
            let b = &bunsetsu_list[b_idx];
            if b.is_predicate
                || !matches!(
                    b.dep_label.as_deref(),
                    Some("nsubj" | "obl" | "dislocated" | "csubj")
                )
            {
                continue;
            }
            let has_topic_wa = b.attachments.case_morpheme_indices.iter().any(|&m| {
                morphemes[m].surface == "は"
                    && token_identities[m].identity.has_subkind("topic_focus")
            });
            if !has_topic_wa {
                continue;
            }
            let has_comma = b
                .attachments
                .punctuation_indices
                .iter()
                .any(|&m| token_identities[m].identity.has_subkind("comma"));
            let has_compound_topic_wa = b.attachments.case_morpheme_indices.iter().any(|&m| {
                token_identities[m].identity.has_subkind("compound_case_head")
                    || token_identities[m]
                        .identity
                        .fixed_group
                        .as_ref()
                        .is_some_and(|fg| fg.group_kind == "compound_case")
            });
            if !has_comma && !has_compound_topic_wa {
                continue;
            }
            let Some(tgt_idx) = b
                .dep_target_bunsetsu_id
                .as_deref()
                .and_then(|id| id_to_idx.get(id).copied())
            else {
                continue;
            };
            if !sent_b_set.contains(&tgt_idx)
                || !bunsetsu_list[tgt_idx].is_predicate
                || bunsetsu_list[tgt_idx].dep_label.as_deref() != Some("acl")
            {
                continue;
            }
            let src_scope =
                effective_quote_scope(b, scopes, morphemes, token_identities).map(|s| s.id.as_str());
            let tgt_scope = effective_quote_scope(
                &bunsetsu_list[tgt_idx],
                scopes,
                morphemes,
                token_identities,
            )
            .map(|s| s.id.as_str());
            if tgt_scope != src_scope {
                continue;
            }

            // 沿 acl 谓语的依存链向上寻找同作用域的非 acl 宿主谓语；若中断则向右检索同作用域非 acl 谓语
            let mut host_idx: Option<usize> = None;
            let mut cursor = tgt_idx;
            let mut visited = BTreeSet::new();
            while visited.insert(cursor) {
                let Some(next_id) = bunsetsu_list[cursor].dep_target_bunsetsu_id.as_deref() else {
                    break;
                };
                let Some(&next_idx) = id_to_idx.get(next_id) else {
                    break;
                };
                if !sent_b_set.contains(&next_idx) {
                    break;
                }
                let next_scope = effective_quote_scope(
                    &bunsetsu_list[next_idx],
                    scopes,
                    morphemes,
                    token_identities,
                )
                .map(|s| s.id.as_str());
                if next_scope != src_scope {
                    break;
                }
                if next_idx > tgt_idx
                    && bunsetsu_list[next_idx].is_predicate
                    && bunsetsu_list[next_idx].dep_label.as_deref() != Some("acl")
                {
                    host_idx = Some(next_idx);
                    break;
                }
                cursor = next_idx;
            }
            if host_idx.is_none() {
                host_idx = sent_b_indices.iter().copied().find(|&cand_idx| {
                    cand_idx > tgt_idx
                        && bunsetsu_list[cand_idx].is_predicate
                        && bunsetsu_list[cand_idx].dep_label.as_deref() != Some("acl")
                        && effective_quote_scope(
                            &bunsetsu_list[cand_idx],
                            scopes,
                            morphemes,
                            token_identities,
                        )
                        .map(|s| s.id.as_str())
                            == src_scope
                });
            }
            if let Some(new_host_idx) = host_idx {
                let new_host_id = bunsetsu_list[new_host_idx].id.clone();
                bunsetsu_list[b_idx].dep_target_bunsetsu_id = Some(new_host_id);
                bunsetsu_list[b_idx]
                    .adjustments
                    .push("reattach_topic_out_of_acl".into());
            }
        }
    }
}

/// 沿依存链寻找非谓语文节所属的最近合法小句谓语（遵守引号范围约束与逻辑句边界）。
#[allow(clippy::too_many_arguments)]
fn resolve_owning_predicate(
    start_b_idx: usize,
    sent_b_indices: &[usize],
    sent_b_set: &BTreeSet<usize>,
    predicate_indices: &[usize],
    pred_set: &BTreeSet<usize>,
    scope_has_predicate: &HashSet<&str>,
    scope_has_non_acl_predicate: &HashSet<&str>,
    morphemes: &[MorphemeToken],
    token_identities: &[TokenIdentity],
    bunsetsu_list: &[NormalizedBunsetsu],
    id_to_idx: &HashMap<&str, usize>,
    scopes: &[QuoteScope],
) -> Option<usize> {
    let start_scope_obj =
        effective_quote_scope(&bunsetsu_list[start_b_idx], scopes, morphemes, token_identities);
    let start_scope = start_scope_obj.map(|s| s.id.as_str());
    let start_scope_has_pred = start_scope.is_some_and(|id| scope_has_predicate.contains(id));
    let start_scope_has_non_acl_pred =
        start_scope.is_some_and(|id| scope_has_non_acl_predicate.contains(id));

    let follow_dep_owner = |origin_b_idx: usize, allow_cross_to_outer: bool| -> Option<usize> {
        let origin_scope =
            effective_quote_scope(&bunsetsu_list[origin_b_idx], scopes, morphemes, token_identities)
                .map(|s| s.id.as_str());
        let mut cursor = origin_b_idx;
        let mut visited = BTreeSet::new();
        while visited.insert(cursor) {
            let Some(target_id) = bunsetsu_list[cursor].dep_target_bunsetsu_id.as_deref() else {
                break;
            };
            let Some(&target_idx) = id_to_idx.get(target_id) else {
                break;
            };
            if !sent_b_set.contains(&target_idx) {
                break;
            }
            let target_scope =
                effective_quote_scope(&bunsetsu_list[target_idx], scopes, morphemes, token_identities)
                    .map(|s| s.id.as_str());
            if !allow_cross_to_outer && origin_scope.is_some() && target_scope != origin_scope {
                break;
            }
            // 引号范围约束：外层成分不得归入更深层引号内部小句。
            if !is_compatible_scope_target(origin_scope, target_scope, scopes) {
                break;
            }
            if pred_set.contains(&target_idx) {
                return Some(target_idx);
            }
            cursor = target_idx;
        }
        None
    };

    // 若所属引号内部包含句法谓语（非单纯连体 acl 修饰），禁止非谓语成员（如独立感叹「うん、」）跨出引号被外层偷取；
    // 若仅含无谓语或纯连体修饰的标题引号（如「『現代社会の闇、人間関係に疲れた女子高生の悲劇！』の見出しが」），允许沿名词依存链走向外层。
    if let Some(found) = follow_dep_owner(start_b_idx, !start_scope_has_non_acl_pred) {
        return Some(found);
    }

    // 无谓语的短语级/书名号引号（如『リア充　陽キャ　なり方』）内若有成员无出边（如「陽キャ」），
    // 优先复用同引号内末尾成员指向的外层宿主谓语，避免同一短语引号被撕裂为前后两个小句。
    if let (Some(scope_id), false) = (start_scope, start_scope_has_pred) {
        for &peer_idx in sent_b_indices.iter().rev() {
            let peer_scope =
                effective_quote_scope(&bunsetsu_list[peer_idx], scopes, morphemes, token_identities)
                    .map(|s| s.id.as_str());
            if peer_scope == Some(scope_id) {
                if let Some(found) = follow_dep_owner(peer_idx, true) {
                    return Some(found);
                }
            }
        }
    }

    // 悬空或违反范围约束时：优先向右检索同范围层级内最近的非连体（非 acl）宿主谓语，
    // 防止句首孤立/标题体言（如「第九条」）掉入紧邻右侧的连体修饰从句；
    // 若同层级无非 acl 右侧谓语，依次回退至同层级左侧非 acl 谓语、同层级右侧 acl 谓语及跨层右/末谓语。
    let fallback_scope = if start_scope_has_pred {
        start_scope
    } else {
        start_scope_obj.and_then(|s| s.parent_scope_id.as_deref())
    };
    predicate_indices
        .iter()
        .copied()
        .find(|&p_idx| {
            p_idx > start_b_idx
                && bunsetsu_list[p_idx].dep_label.as_deref() != Some("acl")
                && effective_quote_scope(&bunsetsu_list[p_idx], scopes, morphemes, token_identities)
                    .map(|s| s.id.as_str())
                    == fallback_scope
        })
        .or_else(|| {
            predicate_indices
                .iter()
                .rev()
                .copied()
                .find(|&p_idx| {
                    bunsetsu_list[p_idx].dep_label.as_deref() != Some("acl")
                        && effective_quote_scope(&bunsetsu_list[p_idx], scopes, morphemes, token_identities)
                            .map(|s| s.id.as_str())
                            == fallback_scope
                })
        })
        .or_else(|| {
            predicate_indices
                .iter()
                .copied()
                .find(|&p_idx| {
                    p_idx > start_b_idx
                        && effective_quote_scope(&bunsetsu_list[p_idx], scopes, morphemes, token_identities)
                            .map(|s| s.id.as_str())
                            == fallback_scope
                })
        })
        .or_else(|| {
            predicate_indices
                .iter()
                .copied()
                .find(|&p_idx| p_idx > start_b_idx && bunsetsu_list[p_idx].dep_label.as_deref() != Some("acl"))
        })
        .or_else(|| {
            predicate_indices
                .iter()
                .copied()
                .find(|&p_idx| p_idx > start_b_idx)
        })
        .or_else(|| predicate_indices.last().copied())
}

/// 寻找从句谓语的上级谓语（供构建小句父子层级）。
fn find_parent_predicate(
    pred_b_idx: usize,
    sent_b_set: &BTreeSet<usize>,
    pred_set: &BTreeSet<usize>,
    root_b_idx: Option<usize>,
    morphemes: &[MorphemeToken],
    token_identities: &[TokenIdentity],
    bunsetsu_list: &[NormalizedBunsetsu],
    id_to_idx: &HashMap<&str, usize>,
    scopes: &[QuoteScope],
) -> Option<usize> {
    if root_b_idx == Some(pred_b_idx) {
        return None;
    }
    let origin_scope =
        effective_quote_scope(&bunsetsu_list[pred_b_idx], scopes, morphemes, token_identities)
            .map(|s| s.id.as_str());
    let mut cursor = pred_b_idx;
    let mut visited = BTreeSet::new();
    while visited.insert(cursor) {
        let Some(target_id) = bunsetsu_list[cursor].dep_target_bunsetsu_id.as_deref() else {
            break;
        };
        let Some(&target_idx) = id_to_idx.get(target_id) else {
            break;
        };
        if !sent_b_set.contains(&target_idx) {
            break;
        }
        let target_scope =
            effective_quote_scope(&bunsetsu_list[target_idx], scopes, morphemes, token_identities)
                .map(|s| s.id.as_str());
        if !is_compatible_scope_target(origin_scope, target_scope, scopes) {
            break;
        }
        if target_idx != pred_b_idx && pred_set.contains(&target_idx) {
            return Some(target_idx);
        }
        cursor = target_idx;
    }

    // 引号内部谓语若无明确出边，默认指向本逻辑句主根谓语
    if effective_quote_scope(&bunsetsu_list[pred_b_idx], scopes, morphemes, token_identities).is_some() {
        if let Some(root) = root_b_idx {
            if root != pred_b_idx {
                return Some(root);
            }
        }
    }
    None
}

pub(crate) fn is_compatible_scope_target(
    source_scope: Option<&str>,
    target_scope: Option<&str>,
    scopes: &[QuoteScope],
) -> bool {
    if source_scope == target_scope {
        return true;
    }
    // 允许从内层引号指向外层（例如引号内谓语以「と」依存于外层言说动词），
    // 禁止外层成分反向挂入更内层的 QuoteScope。
    match (source_scope, target_scope) {
        (None, Some(_)) => false,
        (Some(_), None) => true,
        (Some(src_id), Some(tgt_id)) => {
            let mut cur = scopes.iter().find(|s| s.id == src_id);
            while let Some(scope) = cur {
                if scope.parent_scope_id.as_deref() == Some(tgt_id) {
                    return true;
                }
                cur = scope
                    .parent_scope_id
                    .as_deref()
                    .and_then(|pid| scopes.iter().find(|s| s.id == pid));
            }
            false
        }
        (None, None) => true,
    }
}

#[allow(clippy::too_many_arguments)]
fn classify_clause_kind(
    pred_b_idx: usize,
    root_b_idx: Option<usize>,
    root_scope_id: Option<&str>,
    pred_b: &NormalizedBunsetsu,
    parent_pred_idx: Option<usize>,
    quote_scope: Option<&QuoteScope>,
    morphemes: &[MorphemeToken],
    token_identities: &[TokenIdentity],
    bunsetsu_list: &[NormalizedBunsetsu],
    id_to_idx: &HashMap<&str, usize>,
    scopes: &[QuoteScope],
) -> ClauseKind {
    // 若整个逻辑句本身就是一段独立引号对话（外层无谓语，主根位于同一 QuoteScope 内），
    // 则其主根及引号内部由句末标点结束的独立句子为主句（Main），不误标为引用补语。
    let is_standalone_quote =
        quote_scope.is_some() && root_scope_id == quote_scope.map(|s| s.id.as_str());

    if root_b_idx == Some(pred_b_idx) && (quote_scope.is_none() || is_standalone_quote) {
        return ClauseKind::Main;
    }

    let dep_label = pred_b.dep_label.as_deref().unwrap_or("");
    let ends_with_period = pred_b
        .attachments
        .punctuation_indices
        .iter()
        .any(|&m| token_identities[m].identity.has_subkind("period"));
    let has_nominalizer = pred_b.attachments.connective_morpheme_indices.iter().any(|&m| {
        token_identities[m].identity.has_subkind("nominalizer")
    });
    let has_quote_marker = pred_b
        .attachments
        .case_morpheme_indices
        .iter()
        .chain(&pred_b.attachments.connective_morpheme_indices)
        .any(|&m| matches!(morphemes[m].surface.as_str(), "と" | "って"));
    let has_quotative_tte = pred_b.attachments.case_morpheme_indices.iter().any(|&m| {
        morphemes[m].surface == "って"
            && token_identities[m].identity.ud_pos == UdPos::Adp
            && !token_identities[m].identity.has_subkind("appositive_tte")
            && !token_identities[m].identity.has_subkind("topic_focus")
    });

    // 独立引号内部被句末标点切分的独立前句（如「なるほど。…思っていた。…すまない…」），保留 Main
    if is_standalone_quote
        && ends_with_period
        && !has_quote_marker
        && !matches!(dep_label, "acl" | "advcl" | "ccomp" | "csubj")
    {
        return ClauseKind::Main;
    }

    // 2. 主语小句（csubj 或「谓语+の/こと」充当 nsubj）
    if dep_label == "csubj" {
        return ClauseKind::SubjectClause;
    }
    if dep_label == "acl" {
        if let Some(target_idx) = pred_b
            .dep_target_bunsetsu_id
            .as_deref()
            .and_then(|id| id_to_idx.get(id).copied())
        {
            let target_b = &bunsetsu_list[target_idx];
            if target_b.head_identity.has_subkind("formal")
                && matches!(target_b.dep_label.as_deref(), Some("nsubj" | "csubj"))
            {
                return ClauseKind::SubjectClause;
            }
        }
    }
    if has_nominalizer && matches!(dep_label, "nsubj" | "csubj") {
        return ClauseKind::SubjectClause;
    }

    // 3. 引用/补语小句：
    // - 显式 ccomp 或「と/って」+ 言说思考谓语；
    // - 或者外层存在宿主逻辑句的嵌套引号内，直接指向外层谓语（非引号内部连体/状语修饰从句）的顶层引号谓语。
    let parent_is_speech = parent_pred_idx.is_some_and(|p_idx| {
        bunsetsu_list[p_idx].head_morpheme_indices.iter().any(|&m| {
            let lemma = morphemes[m].lemma.as_deref().unwrap_or(&morphemes[m].surface);
            QUOTE_SPEECH_PREDICATE_LEMMAS.contains(&lemma)
        })
    });
    let parent_scope_id = parent_pred_idx.and_then(|p_idx| {
        innermost_scope_for_range(scopes, bunsetsu_list[p_idx].head_morpheme_range)
            .map(|s| s.id.as_str())
    });
    let is_embedded_quote_head = !is_standalone_quote
        && quote_scope.is_some_and(|s| matches!(s.kind, QuoteScopeKind::Quote | QuoteScopeKind::BookQuote))
        && parent_scope_id != quote_scope.map(|s| s.id.as_str())
        && dep_label != "acl";

    if dep_label == "ccomp"
        || (has_quote_marker && parent_is_speech)
        || (has_quotative_tte && dep_label != "acl" && pred_b.dep_target_bunsetsu_id.is_some())
        || is_embedded_quote_head
    {
        return ClauseKind::ComplementQuote;
    }

    // 4. 连体修饰小句（acl，且非口语倒装/呼语）
    if dep_label == "acl" && !has_colloquial_inversion_pause(pred_b, morphemes, token_identities) {
        return ClauseKind::Adnominal;
    }

    // 5. 状语/接续小句
    if dep_label == "advcl" || !pred_b.attachments.connective_morpheme_indices.is_empty() {
        return ClauseKind::Adverbial;
    }

    if !is_standalone_quote
        && quote_scope.is_some_and(|s| matches!(s.kind, QuoteScopeKind::Quote | QuoteScopeKind::BookQuote))
    {
        ClauseKind::ComplementQuote
    } else {
        ClauseKind::Main
    }
}

/// 判断文节是否带有纯准体助词「の／ん」并紧随主题或格助词（が／を／は／も），排除「のだ／ので／のに」等用法。
pub(crate) fn has_case_marked_nominalizer(
    b: &NormalizedBunsetsu,
    morphemes: &[MorphemeToken],
    token_identities: &[TokenIdentity],
) -> bool {
    let Some(nom_m) = b
        .attachments
        .connective_morpheme_indices
        .iter()
        .copied()
        .rfind(|&m| token_identities[m].identity.has_subkind("nominalizer"))
    else {
        return false;
    };
    let has_later_conn_or_aux = b
        .attachments
        .connective_morpheme_indices
        .iter()
        .chain(&b.attachments.auxiliary_morpheme_indices)
        .any(|&m| m > nom_m);
    if has_later_conn_or_aux {
        return false;
    }
    b.attachments
        .case_morpheme_indices
        .iter()
        .any(|&m| m > nom_m && matches!(morphemes[m].surface.as_str(), "が" | "を" | "は" | "も"))
}

/// 判断是否为非主语小句的名词化论元/主题从句（如「スカートがめくれるのも」「生えているのは」被误标为 advcl 时），
/// 应归并入上级宿主小句并由 NominalizedPhrase 承载，而非独立切出状语/接续从句。
fn is_nominalized_argument_clause_candidate(
    pred_b: &NormalizedBunsetsu,
    morphemes: &[MorphemeToken],
    token_identities: &[TokenIdentity],
) -> bool {
    let dep_label = pred_b.dep_label.as_deref().unwrap_or("");
    if matches!(dep_label, "" | "ROOT" | "acl" | "nsubj" | "csubj" | "ccomp") {
        return false;
    }
    has_case_marked_nominalizer(pred_b, morphemes, token_identities)
}

/// 检查谓语文节是否携带终助词且以顿号结尾（口语倒装/呼语阻断条件）。
fn has_colloquial_inversion_pause(
    pred_b: &NormalizedBunsetsu,
    morphemes: &[MorphemeToken],
    token_identities: &[TokenIdentity],
) -> bool {
    let ends_with_comma = pred_b.attachments.punctuation_indices.iter().any(|&m| {
        token_identities[m].identity.has_subkind("comma")
    });
    if !ends_with_comma {
        return false;
    }
    if !pred_b.attachments.final_particle_indices.is_empty() {
        return true;
    }
    // 独立请求て形（如「待って、ハナタレさんっ」）
    pred_b.attachments.connective_morpheme_indices.iter().any(|&m| {
        matches!(morphemes[m].surface.as_str(), "て" | "で")
    }) && pred_b.attachments.auxiliary_morpheme_indices.is_empty()
}

fn extract_connective_surface(
    pred_b: &NormalizedBunsetsu,
    morphemes: &[MorphemeToken],
    token_identities: &[TokenIdentity],
) -> Option<String> {
    if !pred_b.attachments.connective_morpheme_indices.is_empty() {
        let text: String = pred_b
            .attachments
            .connective_morpheme_indices
            .iter()
            .map(|&m| morphemes[m].surface.as_str())
            .collect();
        if !text.is_empty() {
            return Some(text);
        }
    }
    // 引用标记「と」「とは」
    let quote_markers: Vec<&str> = pred_b
        .attachments
        .case_morpheme_indices
        .iter()
        .filter(|&&m| {
            matches!(morphemes[m].surface.as_str(), "と" | "は")
                || token_identities[m].identity.has_subkind("compound_case_head")
        })
        .map(|&m| morphemes[m].surface.as_str())
        .collect();
    if !quote_markers.is_empty() {
        return Some(quote_markers.concat());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::phrase::{BunsetsuAttachments, GrammaticalIdentity};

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

    fn mock_b(
        id: &str,
        range: [usize; 2],
        head_range: [usize; 2],
        head_indices: Vec<usize>,
        ud_pos: UdPos,
        is_predicate: bool,
        dep_target: Option<&str>,
        dep_label: Option<&str>,
        attachments: BunsetsuAttachments,
    ) -> NormalizedBunsetsu {
        NormalizedBunsetsu {
            id: id.into(),
            char_range: range,
            morpheme_indices: Vec::new(),
            ginza_token_ids: Vec::new(),
            head_morpheme_range: head_range,
            head_morpheme_indices: head_indices,
            head_chain_id: None,
            head_identity: GrammaticalIdentity::observed(ud_pos, None, Vec::new()),
            attachments,
            is_predicate,
            dep_target_bunsetsu_id: dep_target.map(ToOwned::to_owned),
            dep_label: dep_label.map(ToOwned::to_owned),
            adjustments: Vec::new(),
            status: AnalysisStatus::Observed,
        }
    }

    #[test]
    fn standalone_quote_keeps_main_and_adverbial_without_hijacking_to_complement_quote() {
        // 「用事があって食べてて！」：独立引号内「あって」为状语从句，句末「食べてて！」为主句
        let text = "「用事があって食べてて！」";
        let scopes = build_quote_scopes(text);
        assert_eq!(scopes.len(), 1);
        let morphs = vec![
            mock_morph(0, "用事", "用事", "名詞", [1, 3]),
            mock_morph(1, "あっ", "有る", "動詞", [4, 6]),
            mock_morph(2, "て", "て", "助詞", [6, 7]),
            mock_morph(3, "食べ", "食べる", "動詞", [7, 9]),
            mock_morph(4, "て", "て", "助詞", [9, 10]),
        ];
        let tis = vec![
            mock_ti(0, [1, 3], UdPos::Noun, Some("common")),
            mock_ti(1, [4, 6], UdPos::Verb, Some("main")),
            mock_ti(2, [6, 7], UdPos::Sconj, Some("connective")),
            mock_ti(3, [7, 9], UdPos::Verb, Some("main")),
            mock_ti(4, [9, 10], UdPos::Sconj, Some("connective")),
        ];
        let bunsetsu = vec![
            mock_b("nb0", [0, 4], [1, 3], vec![0], UdPos::Noun, false, Some("nb1"), Some("nsubj"), BunsetsuAttachments::default()),
            mock_b(
                "nb1",
                [4, 7],
                [4, 6],
                vec![1],
                UdPos::Verb,
                true,
                Some("nb2"),
                Some("advcl"),
                BunsetsuAttachments { connective_morpheme_indices: vec![2], ..Default::default() },
            ),
            mock_b(
                "nb2",
                [7, 13],
                [7, 9],
                vec![3],
                UdPos::Verb,
                true,
                None,
                Some("ROOT"),
                BunsetsuAttachments { connective_morpheme_indices: vec![4], ..Default::default() },
            ),
        ];
        let ls = vec![LogicalSentence {
            id: "ls0".into(),
            char_range: [0, 13],
            text_ranges: vec![[0, 13]],
            bunsetsu_ids: vec!["nb0".into(), "nb1".into(), "nb2".into()],
            root_bunsetsu_id: Some("nb2".into()),
            reconstructed: false,
            diagnostics: Vec::new(),
        }];
        let clauses = build_syntactic_clauses(&morphs, &tis, &bunsetsu, &scopes, &ls);
        assert_eq!(clauses.len(), 2);
        assert_eq!(clauses[0].kind, ClauseKind::Adverbial);
        assert_eq!(clauses[1].kind, ClauseKind::Main);
    }

    #[test]
    fn outer_clause_does_not_steal_members_from_predicate_quote_or_split_title_quote() {
        // 1) 带谓语引号内的「うん、」即使指向外层「安心」，也不应被外层偷走
        // 「『いい。うん、まともだ』と安心した。」
        let text = "『いい。うん、まともだ』と安心した。";
        let scopes = build_quote_scopes(text);
        let morphs = vec![
            mock_morph(0, "いい", "良い", "形容詞", [1, 3]),
            mock_morph(1, "うん", "うん", "感動詞", [4, 6]),
            mock_morph(2, "まとも", "まとも", "形状詞", [7, 10]),
            mock_morph(3, "と", "と", "助詞", [12, 13]),
            mock_morph(4, "安心", "安心", "名詞", [13, 15]),
        ];
        let tis = vec![
            mock_ti(0, [1, 3], UdPos::Adj, Some("i_adjective")),
            mock_ti(1, [4, 6], UdPos::Intj, None),
            mock_ti(2, [7, 10], UdPos::Adj, Some("na_adjective")),
            mock_ti(3, [12, 13], UdPos::Adp, Some("case")),
            mock_ti(4, [13, 15], UdPos::Verb, Some("sahen")),
        ];
        let bunsetsu = vec![
            mock_b("nb0", [0, 4], [1, 3], vec![0], UdPos::Adj, true, Some("nb3"), Some("ccomp"), BunsetsuAttachments::default()),
            mock_b("nb1", [4, 7], [4, 6], vec![1], UdPos::Intj, false, Some("nb3"), Some("dep"), BunsetsuAttachments::default()),
            mock_b(
                "nb2",
                [7, 13],
                [7, 10],
                vec![2],
                UdPos::Adj,
                true,
                Some("nb3"),
                Some("ccomp"),
                BunsetsuAttachments { case_morpheme_indices: vec![3], ..Default::default() },
            ),
            mock_b("nb3", [13, 18], [13, 15], vec![4], UdPos::Verb, true, None, Some("ROOT"), BunsetsuAttachments::default()),
        ];
        let ls = vec![LogicalSentence {
            id: "ls0".into(),
            char_range: [0, 18],
            text_ranges: vec![[0, 18]],
            bunsetsu_ids: vec!["nb0".into(), "nb1".into(), "nb2".into(), "nb3".into()],
            root_bunsetsu_id: Some("nb3".into()),
            reconstructed: true,
            diagnostics: Vec::new(),
        }];
        let clauses = build_syntactic_clauses(&morphs, &tis, &bunsetsu, &scopes, &ls);
        let main_clause = clauses.iter().find(|c| c.head_bunsetsu_id == "nb3").unwrap();
        assert_eq!(main_clause.member_bunsetsu_ids, vec!["nb3"]);

        // 2) 无谓语书名号内部孤立词「陽キャ」不应掉入句末谓语而撕裂书名号
        // 「『リア充 陽キャ』で検索し、睨んだ。」
        let text2 = "『リア充　陽キャ』で検索し、睨んだ。";
        let scopes2 = build_quote_scopes(text2);
        let morphs2 = vec![
            mock_morph(0, "リア充", "リア充", "名詞", [1, 4]),
            mock_morph(1, "陽キャ", "陽キャ", "名詞", [5, 8]),
            mock_morph(2, "検索", "検索", "名詞", [10, 12]),
            mock_morph(3, "睨ん", "睨む", "動詞", [14, 16]),
        ];
        let tis2 = vec![
            mock_ti(0, [1, 4], UdPos::Noun, Some("common")),
            mock_ti(1, [5, 8], UdPos::Noun, Some("common")),
            mock_ti(2, [10, 12], UdPos::Verb, Some("sahen")),
            mock_ti(3, [14, 16], UdPos::Verb, Some("main")),
        ];
        let bunsetsu2 = vec![
            mock_b("nb0", [0, 5], [1, 4], vec![0], UdPos::Noun, false, Some("nb1"), Some("compound"), BunsetsuAttachments::default()),
            mock_b("nb1", [5, 10], [5, 8], vec![1], UdPos::Noun, false, None, None, BunsetsuAttachments::default()),
            mock_b("nb2", [10, 14], [10, 12], vec![2], UdPos::Verb, true, Some("nb3"), Some("advcl"), BunsetsuAttachments::default()),
            mock_b("nb3", [14, 18], [14, 16], vec![3], UdPos::Verb, true, None, Some("ROOT"), BunsetsuAttachments::default()),
        ];
        let ls2 = vec![LogicalSentence {
            id: "ls0".into(),
            char_range: [0, 18],
            text_ranges: vec![[0, 18]],
            bunsetsu_ids: vec!["nb0".into(), "nb1".into(), "nb2".into(), "nb3".into()],
            root_bunsetsu_id: Some("nb3".into()),
            reconstructed: false,
            diagnostics: Vec::new(),
        }];
        let clauses2 = build_syntactic_clauses(&morphs2, &tis2, &bunsetsu2, &scopes2, &ls2);
        let search_clause = clauses2.iter().find(|c| c.head_bunsetsu_id == "nb2").unwrap();
        assert_eq!(search_clause.member_bunsetsu_ids, vec!["nb0", "nb1", "nb2"]);

        // 3) 修复无谓语书名号内前驱越界跳边（nb0 -> nb3 跨过 nb1 -> nb2）以及外层误指引号内（もらったし -> いいわね）
        let text3 = "『リア充　なり方』で検索し、睨んだ。";
        let scopes3 = build_quote_scopes(text3);
        let morphs3 = vec![
            mock_morph(0, "リア充", "リア充", "名詞", [1, 4]),
            mock_morph(1, "なり方", "なり方", "名詞", [5, 8]),
            mock_morph(2, "検索", "検索", "名詞", [10, 12]),
            mock_morph(3, "睨ん", "睨む", "動詞", [14, 16]),
        ];
        let tis3 = vec![
            mock_ti(0, [1, 4], UdPos::Noun, Some("common")),
            mock_ti(1, [5, 8], UdPos::Noun, Some("common")),
            mock_ti(2, [10, 12], UdPos::Verb, Some("sahen")),
            mock_ti(3, [14, 16], UdPos::Verb, Some("main")),
        ];
        let mut bunsetsu3 = vec![
            mock_b("nb0", [0, 5], [1, 4], vec![0], UdPos::Noun, false, Some("nb3"), Some("compound"), BunsetsuAttachments::default()),
            mock_b("nb1", [5, 10], [5, 8], vec![1], UdPos::Noun, false, Some("nb2"), Some("obl"), BunsetsuAttachments::default()),
            mock_b("nb2", [10, 14], [10, 12], vec![2], UdPos::Verb, true, Some("nb3"), Some("advcl"), BunsetsuAttachments::default()),
            mock_b("nb3", [14, 18], [14, 16], vec![3], UdPos::Verb, true, None, Some("ROOT"), BunsetsuAttachments::default()),
        ];
        let ls3 = vec![LogicalSentence {
            id: "ls0".into(),
            char_range: [0, 18],
            text_ranges: vec![[0, 18]],
            bunsetsu_ids: vec!["nb0".into(), "nb1".into(), "nb2".into(), "nb3".into()],
            root_bunsetsu_id: Some("nb3".into()),
            reconstructed: false,
            diagnostics: Vec::new(),
        }];
        repair_quote_scope_dependencies(&mut bunsetsu3, &scopes3, &ls3, &morphs3, &tis3);
        assert_eq!(bunsetsu3[0].dep_target_bunsetsu_id.as_deref(), Some("nb1"));
        let clauses3 = build_syntactic_clauses(&morphs3, &tis3, &bunsetsu3, &scopes3, &ls3);
        let search_clause3 = clauses3.iter().find(|c| c.head_bunsetsu_id == "nb2").unwrap();
        assert_eq!(search_clause3.member_bunsetsu_ids, vec!["nb0", "nb1", "nb2"]);
    }

    #[test]
    fn splits_standalone_dialogue_utterances_and_repairs_broken_and_trailing_predicates() {
        // 「ごめん！　あっ、て……食べてて！　ごめん！」 -> 独立对话按内部叹号切为 3 句；
        // 「あって……」的 dep 接续谓语恢复为 advcl -> 「食べてて！」；
        // 引号内「食べてて！」因省略或未标 ROOT 时补全为 ROOT，悬垂句「生き返る……」同样补全为 ROOT。
        let text = "「ごめん！　あって……食べてて！　ごめんね！」生き返る……。";
        let scopes = build_quote_scopes(text);
        let morphs = vec![
            mock_morph(0, "「", "「", "補助記号", [0, 1]),
            mock_morph(1, "ごめん", "御免", "名詞", [1, 4]),
            mock_morph(2, "！", "！", "補助記号", [4, 5]),
            mock_morph(3, "　", "　", "空白", [5, 6]),
            mock_morph(4, "あっ", "有る", "動詞", [6, 8]),
            mock_morph(5, "て", "て", "助詞", [8, 9]),
            mock_morph(6, "……", "……", "補助記号", [9, 11]),
            mock_morph(7, "食べ", "食べる", "動詞", [11, 13]),
            mock_morph(8, "てて", "てる", "助動詞", [13, 15]),
            mock_morph(9, "！", "！", "補助記号", [15, 16]),
            mock_morph(10, "　", "　", "空白", [16, 17]),
            mock_morph(11, "ごめん", "御免", "名詞", [17, 20]),
            mock_morph(12, "ね", "ね", "助詞", [20, 21]),
            mock_morph(13, "！", "！", "補助記号", [21, 22]),
            mock_morph(14, "」", "」", "補助記号", [22, 23]),
            mock_morph(15, "生き返る", "生き返る", "動詞", [23, 27]),
            mock_morph(16, "……", "……", "補助記号", [27, 29]),
            mock_morph(17, "。", "。", "補助記号", [29, 30]),
        ];
        let tis = vec![
            mock_ti(0, [0, 1], UdPos::Punct, Some("quote_open")),
            mock_ti(1, [1, 4], UdPos::Noun, Some("common")),
            mock_ti(2, [4, 5], UdPos::Punct, Some("period")),
            mock_ti(3, [5, 6], UdPos::Sym, Some("other")),
            mock_ti(4, [6, 8], UdPos::Verb, Some("main")),
            mock_ti(5, [8, 9], UdPos::Sconj, Some("connective")),
            mock_ti(6, [9, 11], UdPos::Punct, Some("other")),
            mock_ti(7, [11, 13], UdPos::Verb, Some("main")),
            mock_ti(8, [13, 15], UdPos::Aux, Some("tense_modal")),
            mock_ti(9, [15, 16], UdPos::Punct, Some("period")),
            mock_ti(10, [16, 17], UdPos::Sym, Some("other")),
            mock_ti(11, [17, 20], UdPos::Noun, Some("common")),
            mock_ti(12, [20, 21], UdPos::Part, Some("final")),
            mock_ti(13, [21, 22], UdPos::Punct, Some("period")),
            mock_ti(14, [22, 23], UdPos::Punct, Some("quote_close")),
            mock_ti(15, [23, 27], UdPos::Verb, Some("main")),
            mock_ti(16, [27, 29], UdPos::Punct, Some("other")),
            mock_ti(17, [29, 30], UdPos::Punct, Some("period")),
        ];
        let mut nb0 = mock_b("nb0", [0, 5], [1, 4], vec![1], UdPos::Noun, false, Some("nb3"), Some("dep"), BunsetsuAttachments::default());
        nb0.morpheme_indices = vec![0, 1, 2];
        let mut nb1 = mock_b("nb1", [5, 6], [5, 6], vec![3], UdPos::Sym, false, None, None, BunsetsuAttachments::default());
        nb1.morpheme_indices = vec![3];
        let mut nb2 = mock_b("nb2", [6, 11], [6, 8], vec![4], UdPos::Verb, true, Some("nb3"), Some("dep"), BunsetsuAttachments { connective_morpheme_indices: vec![5], ..Default::default() });
        nb2.morpheme_indices = vec![4, 5, 6];
        let mut nb3 = mock_b("nb3", [11, 16], [11, 13], vec![7], UdPos::Verb, true, Some("nb4"), Some("dep"), BunsetsuAttachments::default());
        nb3.morpheme_indices = vec![7, 8, 9];
        let mut nb4 = mock_b("nb4", [16, 17], [16, 17], vec![10], UdPos::Sym, false, None, None, BunsetsuAttachments::default());
        nb4.morpheme_indices = vec![10];
        let mut nb5 = mock_b("nb5", [17, 23], [17, 20], vec![11], UdPos::Noun, false, None, Some("ROOT"), BunsetsuAttachments { final_particle_indices: vec![12], ..Default::default() });
        nb5.morpheme_indices = vec![11, 12, 13, 14];
        let mut nb6 = mock_b("nb6", [23, 30], [23, 27], vec![15], UdPos::Verb, true, None, Some("dep"), BunsetsuAttachments::default());
        nb6.morpheme_indices = vec![15, 16, 17];
        let mut bunsetsu = vec![nb0, nb1, nb2, nb3, nb4, nb5, nb6];
        let align = SourceAlignmentIndex::default();
        let sentences = build_logical_sentences(text, &morphs, &tis, &bunsetsu, &scopes, &align);
        assert_eq!(sentences.len(), 4, "{sentences:?}");
        assert_eq!(sentences[0].char_range, [0, 5]);
        assert_eq!(sentences[1].char_range, [6, 16]);
        assert_eq!(sentences[2].char_range, [17, 23]);
        assert_eq!(sentences[3].char_range, [23, 30]);

        repair_quote_scope_dependencies(&mut bunsetsu, &scopes, &sentences, &morphs, &tis);
        // nb0 跨出切分后的句界指向 nb3，已被清理
        assert_eq!(bunsetsu[0].dep_target_bunsetsu_id, None);
        assert_eq!(bunsetsu[0].dep_label, None);
        // nb2 「あって……」从 dep 恢复为 advcl 指向 nb3 「食べてて！」
        assert_eq!(bunsetsu[2].dep_label.as_deref(), Some("advcl"));
        assert_eq!(bunsetsu[2].dep_target_bunsetsu_id.as_deref(), Some("nb3"));
        // nb3 与悬垂句 nb6 恢复为 ROOT
        assert_eq!(bunsetsu[3].dep_label.as_deref(), Some("ROOT"));
        assert_eq!(bunsetsu[6].dep_label.as_deref(), Some("ROOT"));

        let clauses = build_syntactic_clauses(&morphs, &tis, &bunsetsu, &scopes, &sentences);
        assert!(clauses.iter().any(|c| c.head_bunsetsu_id == "nb2" && c.kind == ClauseKind::Adverbial));
        assert!(clauses.iter().any(|c| c.head_bunsetsu_id == "nb3" && c.kind == ClauseKind::Main));
        assert!(clauses.iter().any(|c| c.head_bunsetsu_id == "nb6" && c.kind == ClauseKind::Main));
    }

    #[test]
    fn dash_scope_does_not_cross_closing_quote_or_outer_period() {
        let text = "「その次にね――出ずる」細君は笑った。「せんだって――私は坐っていた」";
        let scopes = build_quote_scopes(text);
        assert!(
            !scopes.iter().any(|s| s.kind == QuoteScopeKind::DashInsertion),
            "单侧破折号不应跨越闭合引号与外层句号配对: {scopes:?}"
        );
        // 同一句内成对破折号仍正常识别为 DashInsertion
        let paired = "彼は――驚くべきことに――成功した。";
        let paired_scopes = build_quote_scopes(paired);
        assert_eq!(
            paired_scopes
                .iter()
                .filter(|s| s.kind == QuoteScopeKind::DashInsertion)
                .count(),
            1
        );
    }
}
