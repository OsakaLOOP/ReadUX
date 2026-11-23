//! L7.3 嵌套范围树、逻辑句重整与句法小句从零构建（替代旧 clause.rs 静态投影）。
//! 不直接沿用 GiNZA 原始 clauses/doc.sents，而是基于成对引号/括号/破折号范围树重整逻辑句，
//! 以具备谓语身份的语法文节为中心构建嵌套句法小句，并原生保留多段非连续区间。
use crate::{
    external::merge_ranges,
    model::MorphemeToken,
    phrase::{
        AnalysisStatus, ClauseKind, LogicalSentence, NormalizedBunsetsu, QuoteScope,
        QuoteScopeKind, SyntacticClause, TokenIdentity, UdPos,
    },
    source_alignment::SourceAlignmentIndex,
};
use std::collections::{BTreeSet, HashMap};

const QUOTE_SPEECH_PREDICATE_LEMMAS: &[&str] = &[
    "言う", "いう", "話す", "はなす", "語る", "述べる", "伝える", "答える", "尋ねる", "聞く",
    "叫ぶ", "呟く", "つぶやく", "囁く", "思う", "おもう", "考える", "かんがえる", "感じる",
    "気づく", "気付く", "知る", "信じる", "判断", "発表", "主張", "説明", "報告", "指摘", "確認",
    "認める", "限る", "見える", "聞こえる",
];

/// 构建嵌套范围树、逻辑句与句法小句。
pub fn build_clauses_and_scopes(
    text: &str,
    morphemes: &[MorphemeToken],
    token_identities: &[TokenIdentity],
    bunsetsu_list: &[NormalizedBunsetsu],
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
    let mut dash_open: Option<(usize, usize)> = None;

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
                if let Some((open_start, open_end)) = dash_open {
                    if start > open_end {
                        raw_spans.push((
                            QuoteScopeKind::DashInsertion,
                            [open_start, idx],
                            [open_end, start],
                        ));
                    }
                    dash_open = None;
                } else {
                    dash_open = Some((start, idx));
                }
            }
            continue;
        }

        // 遇到换行时重置未闭合的破折号插入段，避免跨段误配对
        if ch == '\n' {
            dash_open = None;
        }

        match ch {
            '「' => stack.push((QuoteScopeKind::Quote, '」', idx)),
            '『' => stack.push((QuoteScopeKind::BookQuote, '』', idx)),
            '（' => stack.push((QuoteScopeKind::Parenthesis, '）', idx)),
            '(' => stack.push((QuoteScopeKind::Parenthesis, ')', idx)),
            '」' | '』' | '）' | ')' => {
                if let Some(pos) = stack.iter().rposition(|&(_, expected, _)| expected == ch) {
                    let (kind, _, open_idx) = stack.remove(pos);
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

    // 划分文节序列为逻辑句分组。
    let mut groups: Vec<(Vec<usize>, Vec<String>)> = Vec::new();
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
            groups.push((std::mem::take(&mut current), std::mem::take(&mut current_diags)));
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
                groups.push((std::mem::take(&mut current), std::mem::take(&mut current_diags)));
            }
        }

        current.push(b_idx);

        // 检查当前文节是否以“外层句末标点”结尾（不在任何 QuoteScope 内部）
        let ends_outer_sentence = bunsetsu.morpheme_indices.iter().any(|&m_idx| {
            let ident = &token_identities[m_idx].identity;
            ident.ud_pos == UdPos::Punct
                && ident.has_subkind("period")
                && !is_inside_any_scope(scopes, morphemes[m_idx].char_range[0])
        });
        if ends_outer_sentence {
            groups.push((std::mem::take(&mut current), std::mem::take(&mut current_diags)));
        }
    }
    if !current.is_empty() {
        groups.push((current, current_diags));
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
        if diagnostics.iter().any(|d| d == "split_adjacent_dialogue_quotes") {
            reconstructed = true;
        }

        // 选择逻辑句主根文节：优先外层（不在任何 QuoteScope 内部）的 ROOT 谓语，否则最右侧外层谓语，
        // 若整个逻辑句本身就是一个独立对话引号（如「もう帰るよ」），则选择引号内最右侧谓语。
        let outer_predicates: Vec<usize> = b_indices
            .iter()
            .copied()
            .filter(|&i| {
                bunsetsu_list[i].is_predicate
                    && innermost_scope_for_range(scopes, bunsetsu_list[i].head_morpheme_range).is_none()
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

fn build_syntactic_clauses(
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
                &sent_b_set,
                &predicate_indices,
                &pred_set,
                bunsetsu_list,
                &id_to_idx,
                scopes,
            );
            if let Some(p_idx) = owner_pred {
                pred_members.entry(p_idx).or_default().push(b_idx);
            }
        }

        // 先建立本句的 pred_idx -> clause_id 映射，便于填写 parent_clause_id。
        let base_clause_index = clauses.len();
        let pred_to_clause_id: HashMap<usize, String> = predicate_indices
            .iter()
            .enumerate()
            .map(|(offset, &p_idx)| (p_idx, format!("sc{}", base_clause_index + offset)))
            .collect();

        let root_b_idx = sentence
            .root_bunsetsu_id
            .as_deref()
            .and_then(|id| id_to_idx.get(id).copied());

        for &p_idx in &predicate_indices {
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
            let quote_scope = innermost_scope_for_range(scopes, pred_b.head_morpheme_range);

            let connective_surface = extract_connective_surface(pred_b, morphemes, token_identities);
            let parent_pred_idx = find_parent_predicate(
                p_idx,
                &sent_b_set,
                &pred_set,
                root_b_idx,
                bunsetsu_list,
                &id_to_idx,
                scopes,
            );
            let kind = classify_clause_kind(
                p_idx,
                root_b_idx,
                pred_b,
                parent_pred_idx,
                quote_scope,
                morphemes,
                token_identities,
                bunsetsu_list,
                &id_to_idx,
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

/// 沿依存链寻找非谓语文节所属的最近合法小句谓语（遵守引号范围约束与逻辑句边界）。
fn resolve_owning_predicate(
    start_b_idx: usize,
    sent_b_set: &BTreeSet<usize>,
    predicate_indices: &[usize],
    pred_set: &BTreeSet<usize>,
    bunsetsu_list: &[NormalizedBunsetsu],
    id_to_idx: &HashMap<&str, usize>,
    scopes: &[QuoteScope],
) -> Option<usize> {
    let start_scope = innermost_scope_for_range(scopes, bunsetsu_list[start_b_idx].head_morpheme_range)
        .map(|s| s.id.as_str());

    let mut cursor = start_b_idx;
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
            innermost_scope_for_range(scopes, bunsetsu_list[target_idx].head_morpheme_range)
                .map(|s| s.id.as_str());
        // 引号范围约束：外层成分不得归入更深层引号内部小句。
        if !is_compatible_scope_target(start_scope, target_scope, scopes) {
            break;
        }
        if pred_set.contains(&target_idx) {
            return Some(target_idx);
        }
        cursor = target_idx;
    }

    // 悬空或违反范围约束时：向右检索同范围层级内最近的合法谓语；
    // 若右侧无谓语，仅回退至同层级左侧非连体（非 acl）谓语，避免体言止句主体被左侧连体小句吸收。
    predicate_indices
        .iter()
        .copied()
        .find(|&p_idx| {
            p_idx > start_b_idx
                && innermost_scope_for_range(scopes, bunsetsu_list[p_idx].head_morpheme_range)
                    .map(|s| s.id.as_str())
                    == start_scope
        })
        .or_else(|| {
            predicate_indices
                .iter()
                .rev()
                .copied()
                .find(|&p_idx| {
                    bunsetsu_list[p_idx].dep_label.as_deref() != Some("acl")
                        && innermost_scope_for_range(scopes, bunsetsu_list[p_idx].head_morpheme_range)
                            .map(|s| s.id.as_str())
                            == start_scope
                })
        })
        .or_else(|| predicate_indices.last().copied())
}

/// 寻找从句谓语的上级谓语（供构建小句父子层级）。
fn find_parent_predicate(
    pred_b_idx: usize,
    sent_b_set: &BTreeSet<usize>,
    pred_set: &BTreeSet<usize>,
    root_b_idx: Option<usize>,
    bunsetsu_list: &[NormalizedBunsetsu],
    id_to_idx: &HashMap<&str, usize>,
    scopes: &[QuoteScope],
) -> Option<usize> {
    if root_b_idx == Some(pred_b_idx) {
        return None;
    }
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
        if target_idx != pred_b_idx && pred_set.contains(&target_idx) {
            return Some(target_idx);
        }
        cursor = target_idx;
    }

    // 引号内部谓语若无明确出边，默认指向本逻辑句主根谓语
    if innermost_scope_for_range(scopes, bunsetsu_list[pred_b_idx].head_morpheme_range).is_some() {
        if let Some(root) = root_b_idx {
            if root != pred_b_idx {
                return Some(root);
            }
        }
    }
    None
}

fn is_compatible_scope_target(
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
    pred_b: &NormalizedBunsetsu,
    parent_pred_idx: Option<usize>,
    quote_scope: Option<&QuoteScope>,
    morphemes: &[MorphemeToken],
    token_identities: &[TokenIdentity],
    bunsetsu_list: &[NormalizedBunsetsu],
    id_to_idx: &HashMap<&str, usize>,
) -> ClauseKind {
    // 1. 逻辑句主根谓语（非嵌套引号内）为主句
    if root_b_idx == Some(pred_b_idx) && quote_scope.is_none() {
        return ClauseKind::Main;
    }

    let dep_label = pred_b.dep_label.as_deref().unwrap_or("");
    let has_nominalizer = pred_b.attachments.connective_morpheme_indices.iter().any(|&m| {
        token_identities[m].identity.has_subkind("nominalizer")
    });
    let has_quote_marker = pred_b
        .attachments
        .case_morpheme_indices
        .iter()
        .chain(&pred_b.attachments.connective_morpheme_indices)
        .any(|&m| morphemes[m].surface == "と");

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

    // 3. 引用/补语小句
    let parent_is_speech = parent_pred_idx.is_some_and(|p_idx| {
        bunsetsu_list[p_idx].head_morpheme_indices.iter().any(|&m| {
            let lemma = morphemes[m].lemma.as_deref().unwrap_or(&morphemes[m].surface);
            QUOTE_SPEECH_PREDICATE_LEMMAS.contains(&lemma)
        })
    });
    if dep_label == "ccomp"
        || (has_quote_marker && parent_is_speech)
        || (quote_scope.is_some_and(|s| matches!(s.kind, QuoteScopeKind::Quote | QuoteScopeKind::BookQuote))
            && root_b_idx != Some(pred_b_idx))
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

    if quote_scope.is_some() {
        ClauseKind::ComplementQuote
    } else {
        ClauseKind::Main
    }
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
