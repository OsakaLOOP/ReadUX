//! 词典查询候选准备：按边界过滤、形态学链、注音、构词推导与固定功能组收集候选区间。

use super::{
    annotated_reading, contains, form, has_lexical_ancestor, overlaps, pos, pos_from_identity,
    projected_core_indices, same_phrase_bunsetsu, surface, token_forms, unique_forms, Candidate,
    GrammarTarget, LookupTargetTiming, PreparedTargetCandidates,
};
use crate::dictionary::model::PosTag;
use readux_nlp::{
    model::{MorphemeToken, PreL9DocumentView},
    morphology::MorphologyRole,
};
use std::collections::{BTreeMap, HashSet};

fn build_prefix_mask(len: usize, ranges: impl Iterator<Item = [usize; 2]>) -> Vec<u32> {
    let mut prefix = vec![0u32; len + 1];
    for [start, end] in ranges {
        let s = start.min(len);
        let e = end.min(len);
        for slot in &mut prefix[s..e] {
            *slot = 1;
        }
    }
    let mut running = 0u32;
    for slot in &mut prefix {
        let cur = *slot;
        *slot = running;
        running += cur;
    }
    prefix
}

#[inline]
fn range_is_clear(
    anchor_range: [usize; 2],
    max_len: usize,
    prefix: &[u32],
    range: [usize; 2],
) -> bool {
    contains(anchor_range, range)
        && range[0] <= range[1]
        && range[1] <= max_len
        && prefix[range[1]] == prefix[range[0]]
}

fn new_candidate(range: [usize; 2], members: Vec<usize>, pos: Option<PosTag>, minimal: bool) -> Candidate {
    Candidate {
        range,
        forms: Vec::new(),
        members,
        cores: Vec::new(),
        formations: Vec::new(),
        pos,
        minimal,
        structural_unit: false,
        hints: Vec::new(),
        has_lexical: false,
        has_any_hint: false,
        reason: String::new(),
    }
}

pub fn prepare_candidates(
    document: &PreL9DocumentView<'_>,
    anchor_range: [usize; 2],
) -> Result<PreparedTargetCandidates, String> {
    let timing = LookupTargetTiming::default();
    let chars = document.text.chars().collect::<Vec<_>>();
    if anchor_range[0] >= anchor_range[1] || anchor_range[1] > chars.len() {
        return Err("查词范围超出正文".into());
    }
    let tokens = &document.morphemes;
    let lexical_chains = document
        .morphology
        .chains
        .iter()
        .filter(|chain| chain.role == MorphologyRole::Lexical)
        .collect::<Vec<_>>();
    let root_cores = lexical_chains
        .iter()
        .flat_map(|chain| projected_core_indices(chain, tokens))
        .collect::<HashSet<_>>();
    let interactive_function_members: HashSet<usize> = document
        .phrase
        .token_identities
        .iter()
        .filter(|ti| {
            ti.identity.ud_pos == readux_nlp::phrase::UdPos::Cconj
                || ti.identity.fixed_group.as_ref().is_some_and(|fg| {
                    matches!(
                        fg.group_kind.as_str(),
                        "discourse_conjunction"
                            | "coordinating_conjunction"
                            | "compound_case"
                            | "compound_connective"
                    )
                })
        })
        .map(|ti| ti.morpheme_index)
        .collect();
    let mut functional_members = document
        .morphology
        .chains
        .iter()
        .flat_map(|chain| {
            let owned_by_lexical = has_lexical_ancestor(chain, &document.morphology.chains);
            chain.morpheme_indices.iter().copied().filter(move |index| {
                if chain.role == MorphologyRole::Functional {
                    owned_by_lexical
                } else {
                    !chain.core_morpheme_indices.contains(index)
                }
            })
        })
        .filter(|index| !root_cores.contains(index) && !interactive_function_members.contains(index))
        .collect::<HashSet<_>>();
    for chain in &lexical_chains {
        let projected = projected_core_indices(chain, tokens)
            .into_iter()
            .collect::<HashSet<_>>();
        for index in &chain.core_morpheme_indices {
            if !projected.contains(index) {
                functional_members.insert(*index);
            }
        }
        for operator in &chain.operators {
            if operator.kind == "te_connection" {
                for index in &chain.morpheme_indices {
                    if tokens
                        .get(*index)
                        .is_some_and(|token| overlaps(token.char_range, operator.char_range))
                    {
                        functional_members.insert(*index);
                    }
                }
            }
        }
    }
    let te_ranges = document
        .morphology
        .chains
        .iter()
        .filter_map(|chain| {
            let parent = chain.parent_chain_id.as_ref().and_then(|id| {
                document
                    .morphology
                    .chains
                    .iter()
                    .find(|item| &item.chain_id == id)
            })?;
            let morph = readux_nlp::morphology_config::current();
            let (operator, connector_kind) = chain.operators.iter().find_map(|operator| {
                morph
                    .definition(&operator.kind)
                    .and_then(|entry| entry.connector.as_ref())
                    .map(|kind| (operator, kind.clone()))
            })?;
            let connector = parent
                .operators
                .iter()
                .find(|item| item.kind == connector_kind)?;
            let absorb_connector = parent.core_morpheme_indices.len() <= 1
                && has_lexical_ancestor(parent, &document.morphology.chains);
            Some((
                [connector.char_range[0], operator.char_range[1]],
                chain.chain_id.clone(),
                absorb_connector,
            ))
        })
        .collect::<Vec<_>>();

    let (excluded, mut grammar) = collect_excluded_and_grammar(
        document,
        anchor_range,
        tokens,
        &functional_members,
        &te_ranges,
    );

    // 用前缀和数组将 valid / display_valid 从 O(N*E) 降至 O(1)。
    let excluded_prefix = build_prefix_mask(chars.len(), excluded.iter().copied());
    let display_invalid_prefix = build_prefix_mask(
        chars.len(),
        tokens
            .iter()
            .filter(|token| {
                matches!(token.pos[0].as_deref(), Some("記号" | "補助記号" | "空白"))
                    || token.surface.chars().any(char::is_whitespace)
            })
            .map(|token| token.char_range),
    );

    let mut candidates: BTreeMap<[usize; 2], Candidate> = BTreeMap::new();
    collect_base_and_chain_candidates(
        document,
        &chars,
        anchor_range,
        tokens,
        &functional_members,
        &interactive_function_members,
        &lexical_chains,
        &excluded_prefix,
        &display_invalid_prefix,
        &mut candidates,
    );
    collect_sequence_and_adverb_candidates(
        document,
        &chars,
        anchor_range,
        tokens,
        &excluded_prefix,
        &mut candidates,
    );
    collect_ruby_candidates(document, &chars, tokens, &excluded_prefix, &mut candidates);
    collect_formation_and_fixed_candidates(
        document,
        &chars,
        anchor_range,
        tokens,
        &excluded_prefix,
        &mut candidates,
        &mut grammar,
    );
    collect_compound_candidates(document, &chars, anchor_range, tokens, &mut candidates);

    let words = candidates
        .values()
        .flat_map(|candidate| candidate.forms.iter().map(|query| query.form.clone()))
        .collect::<HashSet<_>>();

    Ok(PreparedTargetCandidates {
        chars,
        anchor_range,
        excluded,
        excluded_prefix,
        grammar,
        candidates,
        words,
        timing,
    })
}

fn collect_excluded_and_grammar(
    document: &PreL9DocumentView<'_>,
    anchor_range: [usize; 2],
    tokens: &[MorphemeToken],
    functional_members: &HashSet<usize>,
    te_ranges: &[([usize; 2], String, bool)],
) -> (Vec<[usize; 2]>, Vec<GrammarTarget>) {
    let mut excluded = Vec::new();
    let mut grammar = Vec::new();
    for (index, token) in tokens.iter().enumerate() {
        if !overlaps(anchor_range, token.char_range) {
            continue;
        }
        if let Some((range, _, true)) = te_ranges
            .iter()
            .find(|(range, _, absorb)| *absorb && overlaps(*range, token.char_range))
        {
            excluded.push(token.char_range);
            if !contains(anchor_range, *range) {
                continue;
            }
            continue;
        }
        let functional = functional_members.contains(&index);
        if functional
            || matches!(token.pos[0].as_deref(), Some("記号" | "補助記号" | "空白"))
            || token.surface.chars().any(char::is_whitespace)
        {
            excluded.push(token.char_range);
            if functional {
                let chain = document
                    .morphology
                    .chains
                    .iter()
                    .find(|chain| chain.morpheme_indices.contains(&index));
                let explained = chain.is_some_and(|chain| {
                    chain.operators.iter().any(|operator| {
                        !readux_nlp::morphology_config::is_inflection(&operator.kind)
                            && contains(operator.char_range, token.char_range)
                    })
                });
                if !explained {
                    grammar.push(GrammarTarget {
                        char_range: token.char_range,
                        context_range: chain.map_or(token.char_range, |chain| chain.char_range),
                        normalized_form: token
                            .lemma
                            .clone()
                            .unwrap_or_else(|| token.surface.clone()),
                        concept_id: None,
                        chain_id: chain.map(|chain| chain.chain_id.clone()),
                        display_form: token.surface.clone(),
                    });
                }
            }
        }
    }
    for chain in &document.morphology.chains {
        for operator in &chain.operators {
            let construction_range = te_ranges
                .iter()
                .find(|(_, chain_id, absorb)| *absorb && chain_id == &chain.chain_id)
                .map(|(range, _, _)| *range);
            let target_range = construction_range.unwrap_or(operator.char_range);
            let sahen_body = chain.lookup_form.ends_with("する")
                && chain
                    .core_morpheme_indices
                    .first()
                    .and_then(|index| tokens.get(*index))
                    .is_some_and(|token| token.pos[0].as_deref() == Some("名詞"));
            if !overlaps(anchor_range, target_range)
                || matches!(
                    operator.kind.as_str(),
                    "initial_alternation" | "final_alternation"
                )
                || (operator.kind == "conjugation" && !sahen_body)
            {
                continue;
            }
            grammar.push(GrammarTarget {
                char_range: target_range,
                context_range: chain.char_range,
                normalized_form: operator
                    .normalized_form
                    .clone()
                    .unwrap_or_else(|| operator.kind.clone()),
                concept_id: Some(operator.concept_id.clone()),
                chain_id: Some(chain.chain_id.clone()),
                display_form: operator.label.clone(),
            });
        }
        if chain.role == MorphologyRole::Lexical && chain.lookup_form.ends_with("する") {
            for index in &chain.core_morpheme_indices {
                let Some(token) = tokens.get(*index) else {
                    continue;
                };
                if token.lemma.as_deref() != Some("為る") {
                    continue;
                }
                grammar.push(GrammarTarget {
                    char_range: token.char_range,
                    context_range: chain.char_range,
                    normalized_form: "する".into(),
                    concept_id: Some("morphology.chain".into()),
                    chain_id: Some(chain.chain_id.clone()),
                    display_form: token.surface.clone(),
                });
            }
        }
    }
    (excluded, grammar)
}

#[allow(clippy::too_many_arguments)]
fn collect_base_and_chain_candidates(
    document: &PreL9DocumentView<'_>,
    chars: &[char],
    anchor_range: [usize; 2],
    tokens: &[MorphemeToken],
    functional_members: &HashSet<usize>,
    interactive_function_members: &HashSet<usize>,
    lexical_chains: &[&readux_nlp::morphology::MorphologyChain],
    excluded_prefix: &[u32],
    display_invalid_prefix: &[u32],
    candidates: &mut BTreeMap<[usize; 2], Candidate>,
) {
    let valid = |range: [usize; 2]| range_is_clear(anchor_range, chars.len(), excluded_prefix, range);
    let display_valid =
        |range: [usize; 2]| range_is_clear(anchor_range, chars.len(), display_invalid_prefix, range);

    for (index, token) in tokens
        .iter()
        .enumerate()
        .filter(|(_, token)| valid(token.char_range))
    {
        let mut candidate = new_candidate(token.char_range, vec![index], Some(pos(token)), true);
        candidate.forms = token_forms(token);
        candidates.insert(token.char_range, candidate);
    }
    for (index, token) in tokens.iter().enumerate().filter(|(index, token)| {
        functional_members.contains(index)
            && token.surface == "なら"
            && token.lemma.as_deref() == Some("だ")
            && contains(anchor_range, token.char_range)
    }) {
        let mut candidate = new_candidate(token.char_range, vec![index], Some(pos(token)), true);
        candidate.forms = token_forms(token);
        candidates.insert(token.char_range, candidate);
    }
    // 无词汇父链的孤立功能链（如引号后独立「だった」、口语省略助动词及其后接续链）保留为可交互外层候选，避免沦为死区。
    for chain in document.morphology.chains.iter().filter(|chain| {
        chain.role == MorphologyRole::Functional
            && !has_lexical_ancestor(chain, &document.morphology.chains)
            && !chain
                .morpheme_indices
                .iter()
                .any(|idx| interactive_function_members.contains(idx))
    }) {
        if !valid(chain.char_range) || chain.morpheme_indices.is_empty() {
            continue;
        }
        let first = &tokens[chain.morpheme_indices[0]];
        let mut forms = token_forms(first);
        if chain.morpheme_indices.len() > 1 {
            let observed = surface(chars, chain.char_range);
            forms.insert(0, form(observed, None, "orphan_functional"));
            forms = unique_forms(forms);
        }
        let candidate = candidates
            .entry(chain.char_range)
            .or_insert_with(|| {
                let mut c = new_candidate(
                    chain.char_range,
                    chain.morpheme_indices.clone(),
                    Some(pos(first)),
                    true,
                );
                c.forms = forms;
                c.cores = vec![chain.chain_id.clone()];
                c.reason = "orphan_functional_chain".into();
                c
            });
        if !candidate.cores.contains(&chain.chain_id) {
            candidate.cores.push(chain.chain_id.clone());
        }
    }
    for chain in lexical_chains {
        let projected_members = projected_core_indices(chain, tokens);
        let members = &projected_members;
        let Some(first) = members.first().and_then(|index| tokens.get(*index)) else {
            continue;
        };
        let Some(last) = members.last().and_then(|index| tokens.get(*index)) else {
            continue;
        };
        let sahen_body = chain.lookup_form.ends_with("する")
            && first.pos[0].as_deref() == Some("名詞")
            && !chain
                .operators
                .iter()
                .any(|operator| operator.kind == "causative");
        let core_range = [first.char_range[0], last.char_range[1]];
        let chain_surface = surface(chars, chain.char_range);
        let sahen_inflection = matches!(
            chain_surface.chars().last(),
            Some('る' | 'し' | 'た' | 'て')
        );
        let range = if sahen_body && sahen_inflection {
            chain.char_range
        } else {
            core_range
        };
        if !(if sahen_body {
            display_valid(range)
        } else {
            valid(range)
        }) || members
            .windows(2)
            .any(|pair| tokens[pair[0]].char_range[1] != tokens[pair[1]].char_range[0])
        {
            continue;
        }
        let canonical = chain
            .query_forms
            .iter()
            .find(|query| query.form == chain.lookup_form)
            .cloned()
            .unwrap_or_else(|| form(chain.lookup_form.clone(), None, "canonical"));
        let mut forms = if sahen_body {
            vec![canonical]
        } else if members.len() == 1 && chain.core_morpheme_indices.len() == 1 {
            token_forms(first)
        } else {
            vec![canonical]
        };
        if !sahen_body && (members.len() > 1 || chain.core_morpheme_indices.len() > 1) {
            forms.extend(
                chain
                    .query_forms
                    .iter()
                    .filter(|query| {
                        query.kind != "observed"
                            && !query.form.contains("為る")
                            && query.form != surface(chars, range)
                    })
                    .cloned(),
            );
        }
        if sahen_body {
            forms.extend(token_forms(first));
        }
        let query_members = if sahen_body {
            tokens
                .iter()
                .enumerate()
                .filter(|(_, token)| overlaps(range, token.char_range))
                .map(|(index, _)| index)
                .collect()
        } else {
            members.clone()
        };
        let candidate = candidates.entry(range).or_insert_with(|| {
            new_candidate(
                range,
                query_members,
                (!sahen_body).then(|| pos(first)),
                chain.status == "resolved" && chain.lookup_form != surface(chars, range),
            )
        });
        candidate.forms = unique_forms(forms);
        candidate.cores.push(chain.chain_id.clone());
        if !sahen_body
            && (chain.lookup_form.ends_with("する") || first.pos[0].as_deref() == Some("動詞"))
        {
            candidate.pos.as_mut().unwrap().major = "動詞".into();
        }
    }
}

fn collect_sequence_and_adverb_candidates(
    document: &PreL9DocumentView<'_>,
    chars: &[char],
    anchor_range: [usize; 2],
    tokens: &[MorphemeToken],
    excluded_prefix: &[u32],
    candidates: &mut BTreeMap<[usize; 2], Candidate>,
) {
    let valid = |range: [usize; 2]| range_is_clear(anchor_range, chars.len(), excluded_prefix, range);
    let mut atoms = candidates
        .values()
        .filter(|candidate| {
            candidate.members.len() == 1
                && !matches!(
                    candidate.pos.as_ref().map(|pos| pos.major.as_str()),
                    Some("助詞" | "助動詞" | "接続詞")
                )
        })
        .cloned()
        .collect::<Vec<_>>();
    atoms.sort_by_key(|candidate| candidate.range);
    // 仅在副词/拟态语紧邻「と」或命中 L7 AdverbialPhrase 时生成「〜と」整体候选，阻断「と」向右跨界误拼接（如「とご」）。
    for (index, token) in tokens.iter().enumerate().filter(|(_, token)| {
        token.surface == "と"
            && token.pos[0].as_deref() == Some("助詞")
            && contains(anchor_range, token.char_range)
    }) {
        if index == 0 {
            continue;
        }
        let prev = &tokens[index - 1];
        if prev.char_range[1] != token.char_range[0] || !valid(prev.char_range) {
            continue;
        }
        let prev_is_adverb = prev.pos[0].as_deref() == Some("副詞")
            || document.phrase.phrases.iter().any(|p| {
                p.kind == readux_nlp::phrase::PhraseKind::AdverbialPhrase
                    && p.char_range == [prev.char_range[0], token.char_range[1]]
            });
        if !prev_is_adverb {
            continue;
        }
        let range = [prev.char_range[0], token.char_range[1]];
        let observed = surface(chars, range);
        let reading = prev
            .reading
            .as_ref()
            .zip(token.reading.as_ref())
            .map(|(a, b)| format!("{a}{b}"));
        candidates.entry(range).or_insert_with(|| {
            let mut c = new_candidate(
                range,
                vec![index - 1, index],
                Some(PosTag {
                    major: "副詞".into(),
                    sub1: String::new(),
                    sub2: String::new(),
                    sub3: String::new(),
                }),
                false,
            );
            c.forms = unique_forms([
                form(observed.clone(), reading, "sequence"),
                form(observed, None, "sequence_exact"),
            ]);
            c
        });
    }
    for start in 0..atoms.len() {
        for end in start + 1..atoms.len() {
            if atoms[end - 1].range[1] != atoms[end].range[0] {
                break;
            }
            let range = [atoms[start].range[0], atoms[end].range[1]];
            if !same_phrase_bunsetsu(document, atoms[start].range, atoms[end].range) {
                break;
            }
            let mut forms = Vec::new();
            if !tokens[atoms[end].members[0]]
                .query_forms
                .iter()
                .any(|query| {
                    query.kind == "base" && query.form != tokens[atoms[end].members[0]].surface
                })
            {
                forms.push(form(
                    surface(chars, range),
                    atoms[start..=end]
                        .iter()
                        .map(|atom| tokens[atom.members[0]].reading.clone())
                        .collect::<Option<Vec<_>>>()
                        .map(|parts| parts.join("")),
                    "sequence",
                ));
                forms.push(form(surface(chars, range), None, "sequence_exact"));
            }
            let observed = surface(chars, range);
            if let Some(canonical) = match observed.as_str() {
                "ひとつ" => Some("一つ"),
                "ふたつ" => Some("二つ"),
                _ => None,
            } {
                forms.insert(0, form(canonical.into(), None, "canonical"));
            }
            let prefix = surface(chars, [range[0], atoms[end].range[0]]);
            let prefix_reading = atoms[start..end]
                .iter()
                .map(|atom| tokens[atom.members[0]].reading.clone())
                .collect::<Option<Vec<_>>>()
                .map(|parts| parts.join(""));
            forms.extend(atoms[end].forms.iter().map(|query| {
                form(
                    format!("{prefix}{}", query.form),
                    prefix_reading
                        .as_ref()
                        .zip(query.reading.as_ref())
                        .map(|(prefix, reading)| format!("{prefix}{reading}")),
                    "sequence_base",
                )
            }));
            // 接头辞起始序列继承右侧主干词性，避免用首语素「接頭辞」覆写整体词性。
            let derived_pos = if atoms[start]
                .pos
                .as_ref()
                .is_some_and(|p| p.major == "接頭辞")
            {
                atoms[end].pos.clone()
            } else {
                atoms[start].pos.clone()
            };
            candidates.entry(range).or_insert_with(|| {
                let mut c = new_candidate(
                    range,
                    atoms[start..=end]
                        .iter()
                        .flat_map(|atom| atom.members.clone())
                        .collect(),
                    derived_pos,
                    false,
                );
                c.forms = unique_forms(forms);
                c
            });
        }
    }
}

fn collect_ruby_candidates(
    document: &PreL9DocumentView<'_>,
    chars: &[char],
    tokens: &[MorphemeToken],
    excluded_prefix: &[u32],
    candidates: &mut BTreeMap<[usize; 2], Candidate>,
) {
    let anchor_range = [0, chars.len()];
    let valid = |range: [usize; 2]| range_is_clear(anchor_range, chars.len(), excluded_prefix, range);
    for ruby in document.ruby_validations {
        let mut range = ruby.char_range;
        // 注音止于汉字时，保留同一名词 token 内的送假名，如本卦返《ほんけがえ》り。
        if let Some(last) = tokens.iter().find(|token| {
            token.char_range[0] < range[1]
                && range[1] < token.char_range[1]
                && matches!(token.pos[0].as_deref(), Some("名詞" | "接尾辞"))
                && chars[range[1]..token.char_range[1]]
                    .iter()
                    .all(|c| matches!(c, 'ぁ'..='ゖ' | 'ァ'..='ヺ' | 'ー'))
        }) {
            range[1] = last.char_range[1];
        }
        if !valid(range) {
            continue;
        }
        let members = tokens
            .iter()
            .enumerate()
            .filter(|(_, token)| overlaps(range, token.char_range))
            .map(|(index, _)| index)
            .collect::<Vec<_>>();
        if members.is_empty()
            || members.iter().any(|index| {
                matches!(
                    tokens[*index].pos[0].as_deref(),
                    Some("動詞" | "形容詞" | "助動詞" | "助詞")
                )
            })
        {
            continue;
        }
        let Some(reading) = annotated_reading(document, chars, range) else {
            continue;
        };
        let candidate = candidates
            .entry(range)
            .or_insert_with(|| new_candidate(range, members, None, true));
        candidate
            .forms
            .insert(0, form(surface(chars, range), Some(reading), "author_ruby"));
        candidate.minimal = true;
        let boundary_members = tokens
            .iter()
            .enumerate()
            .filter(|(_, token)| token.char_range[0] >= range[0] && token.char_range[0] < range[1])
            .map(|(index, _)| index)
            .collect::<Vec<_>>();
        for first_index in boundary_members.iter().copied().skip(1) {
            let boundary_range = [tokens[first_index].char_range[0], range[1]];
            let members = boundary_members
                .iter()
                .copied()
                .filter(|index| overlaps(boundary_range, tokens[*index].char_range))
                .collect::<Vec<_>>();
            if members.is_empty()
                || members.iter().any(|index| {
                    matches!(
                        tokens[*index].pos[0].as_deref(),
                        Some("動詞" | "形容詞" | "助動詞" | "助詞")
                    )
                })
            {
                continue;
            }
            let mut forms = vec![
                form(
                    surface(chars, boundary_range),
                    None,
                    "ruby_dictionary_boundary",
                ),
                form(
                    surface(chars, boundary_range),
                    Some(ruby.ruby_reading.clone()),
                    "author_ruby",
                ),
            ];
            if let Some(reading) = annotated_reading(document, chars, boundary_range) {
                forms.insert(
                    0,
                    form(
                        surface(chars, boundary_range),
                        Some(reading),
                        "author_ruby",
                    ),
                );
            }
            let candidate = candidates
                .entry(boundary_range)
                .or_insert_with(|| new_candidate(boundary_range, members, None, true));
            candidate.forms.extend(forms);
            candidate.forms = unique_forms(std::mem::take(&mut candidate.forms));
        }
    }
    if !document.ruby_validations.is_empty() {
        for candidate in candidates.values_mut() {
            let cand_surface = surface(chars, candidate.range);
            if candidate.forms.iter().any(|query| query.form == cand_surface) {
                if let Some(reading) = annotated_reading(document, chars, candidate.range) {
                    candidate
                        .forms
                        .insert(0, form(cand_surface, Some(reading), "author_ruby"));
                    candidate.forms = unique_forms(std::mem::take(&mut candidate.forms));
                }
            }
        }
    }
}

fn collect_formation_and_fixed_candidates(
    document: &PreL9DocumentView<'_>,
    chars: &[char],
    anchor_range: [usize; 2],
    tokens: &[MorphemeToken],
    excluded_prefix: &[u32],
    candidates: &mut BTreeMap<[usize; 2], Candidate>,
    grammar: &mut Vec<GrammarTarget>,
) {
    let valid = |range: [usize; 2]| range_is_clear(anchor_range, chars.len(), excluded_prefix, range);
    for node in &document.formation.nodes {
        if contains(anchor_range, node.char_range) {
            let derived_pos = node.word.as_ref().and_then(|w| {
                w.output_pos
                    .first()
                    .and_then(|p| p.as_ref())
                    .map(|p| PosTag {
                        major: p.clone(),
                        sub1: w
                            .output_pos
                            .get(1)
                            .and_then(|s| s.clone())
                            .unwrap_or_default(),
                        sub2: String::new(),
                        sub3: String::new(),
                    })
            });
            let candidate = candidates.entry(node.char_range).or_insert_with(|| {
                new_candidate(
                    node.char_range,
                    node.morpheme_indices.clone(),
                    derived_pos.clone(),
                    false,
                )
            });
            if let Some(pos_tag) = derived_pos {
                if !matches!(pos_tag.major.as_str(), "接頭辞" | "接尾辞") {
                    candidate.pos = Some(pos_tag);
                }
            }
            candidate.formations.push(node.id.clone());
            if let Some(word) = &node.word {
                candidate.forms.extend(word.query_forms.clone());
                candidate.forms = unique_forms(std::mem::take(&mut candidate.forms));
            }
        }
    }
    // 消费 L7.1 接辞构词与复合名词推导结果：保证无词典整词时仍保留整体范围与整体词类，并补充 B/A 级子词内部查词候选。
    for unit in &document.phrase.word_formations {
        if !valid(unit.char_range) {
            continue;
        }
        let unit_pos = pos_from_identity(&unit.overall_identity);
        let observed = surface(chars, unit.char_range);
        let reading = unit
            .morpheme_indices
            .iter()
            .map(|&i| tokens[i].reading.clone())
            .collect::<Option<Vec<_>>>()
            .map(|parts| parts.join(""));
        let candidate = candidates.entry(unit.char_range).or_insert_with(|| {
            new_candidate(
                unit.char_range,
                unit.morpheme_indices.clone(),
                Some(unit_pos.clone()),
                false,
            )
        });
        // 以 L7 推导整体词类覆盖连续序列首语素 POS（修复「お墨付き」「可能性」「基本的」「対戦中」）。
        candidate.pos = Some(unit_pos);
        candidate.structural_unit = true;
        if !candidate.formations.contains(&unit.id) {
            candidate.formations.push(unit.id.clone());
        }
        if let Some(canonical) = match observed.as_str() {
            "ひとつ" => Some("一つ"),
            "ふたつ" => Some("二つ"),
            _ => None,
        } {
            candidate.forms.insert(0, form(canonical.into(), None, "canonical"));
        }
        candidate.forms.push(form(observed.clone(), reading, "word_formation"));
        candidate.forms.push(form(observed, None, "word_formation_exact"));
        candidate.forms = unique_forms(std::mem::take(&mut candidate.forms));

        // 注入 Sudachi B/A 级子词作为内部可查候选（如「線状降水帯」中的「降水帯」）。
        for level in &unit.sub_token_levels {
            for &sub_range in level {
                if sub_range == unit.char_range
                    || sub_range[0] >= sub_range[1]
                    || !contains(unit.char_range, sub_range)
                    || !valid(sub_range)
                {
                    continue;
                }
                let sub_members: Vec<usize> = tokens
                    .iter()
                    .enumerate()
                    .filter(|(_, t)| overlaps(sub_range, t.char_range))
                    .map(|(i, _)| i)
                    .collect();
                if sub_members.is_empty() {
                    continue;
                }
                let sub_surface = surface(chars, sub_range);
                let sub_reading = sub_members
                    .iter()
                    .map(|&i| tokens[i].reading.clone())
                    .collect::<Option<Vec<_>>>()
                    .map(|parts| parts.join(""));
                let sub_candidate = candidates.entry(sub_range).or_insert_with(|| {
                    new_candidate(
                        sub_range,
                        sub_members,
                        Some(PosTag {
                            major: "名詞".into(),
                            sub1: String::new(),
                            sub2: String::new(),
                            sub3: String::new(),
                        }),
                        true,
                    )
                });
                sub_candidate.minimal = true;
                sub_candidate.forms.push(form(sub_surface.clone(), sub_reading, "sub_token"));
                sub_candidate.forms.push(form(sub_surface, None, "sub_token_exact"));
                sub_candidate.forms = unique_forms(std::mem::take(&mut sub_candidate.forms));
                if !sub_candidate.formations.iter().any(|id| id == "l7_sub_token") {
                    sub_candidate.formations.push("l7_sub_token".into());
                }
            }
        }
    }
    // 消费 L7.1 独立话语接续词（如「だから」「それでも」「しかしながら」）及复合功能表达（如「について」「を通じて」），
    // 为其建立整体外层候选与语法说明入口，消除不可点击断层。
    let mut seen_fixed_heads: HashSet<usize> = HashSet::new();
    for ti in &document.phrase.token_identities {
        if let Some(fg) = &ti.identity.fixed_group {
            if !seen_fixed_heads.insert(fg.head_morpheme_index) {
                continue;
            }
            if !matches!(
                fg.group_kind.as_str(),
                "discourse_conjunction"
                    | "coordinating_conjunction"
                    | "compound_case"
                    | "compound_connective"
            ) {
                continue;
            }
            let Some(&first_m) = fg.member_morpheme_indices.first() else {
                continue;
            };
            let Some(&last_m) = fg.member_morpheme_indices.last() else {
                continue;
            };
            let group_range = [tokens[first_m].char_range[0], tokens[last_m].char_range[1]];
            if !valid(group_range) {
                continue;
            }
            let head_ident = &document.phrase.token_identities[fg.head_morpheme_index].identity;
            let group_pos = pos_from_identity(head_ident);
            let reading = fg
                .member_morpheme_indices
                .iter()
                .map(|&i| tokens[i].reading.clone())
                .collect::<Option<Vec<_>>>()
                .map(|parts| parts.join(""));
            let candidate = candidates.entry(group_range).or_insert_with(|| {
                new_candidate(
                    group_range,
                    fg.member_morpheme_indices.clone(),
                    Some(group_pos.clone()),
                    true,
                )
            });
            candidate.pos = Some(group_pos);
            candidate.minimal = true;
            candidate.structural_unit = true;
            candidate.forms.push(form(fg.surface.clone(), reading, "fixed_group"));
            candidate.forms.push(form(fg.surface.clone(), None, "fixed_group_exact"));
            candidate.forms = unique_forms(std::mem::take(&mut candidate.forms));
            grammar.push(GrammarTarget {
                char_range: group_range,
                context_range: group_range,
                normalized_form: fg.surface.clone(),
                concept_id: Some(format!("grammar.{}.{}", fg.group_kind, fg.surface)),
                chain_id: None,
                display_form: fg.surface.clone(),
            });
        } else if ti.identity.ud_pos == readux_nlp::phrase::UdPos::Cconj && valid(ti.char_range) {
            let group_pos = pos_from_identity(&ti.identity);
            let token = &tokens[ti.morpheme_index];
            let candidate = candidates.entry(ti.char_range).or_insert_with(|| {
                let mut c = new_candidate(
                    ti.char_range,
                    vec![ti.morpheme_index],
                    Some(group_pos.clone()),
                    true,
                );
                c.forms = token_forms(token);
                c
            });
            candidate.pos = Some(group_pos);
            candidate.minimal = true;
            candidate.structural_unit = true;
        }
    }
}

fn collect_compound_candidates(
    document: &PreL9DocumentView<'_>,
    chars: &[char],
    anchor_range: [usize; 2],
    tokens: &[MorphemeToken],
    candidates: &mut BTreeMap<[usize; 2], Candidate>,
) {
    for chain in document
        .morphology
        .chains
        .iter()
        .filter(|chain| chain.role == MorphologyRole::Functional)
    {
        let morph = readux_nlp::morphology_config::current();
        let is_renyo = chain.operators.iter().any(|op| {
            morph
                .definition(&op.kind)
                .is_some_and(|entry| entry.compound_candidate)
        });
        if !is_renyo {
            continue;
        }
        let Some(parent_id) = &chain.parent_chain_id else {
            continue;
        };
        let root_lexical = {
            let mut cur = chain.parent_chain_id.as_ref();
            let mut root = None;
            while let Some(id) = cur {
                if let Some(c) = document
                    .morphology
                    .chains
                    .iter()
                    .find(|item| &item.chain_id == id)
                {
                    if c.role == MorphologyRole::Lexical {
                        root = Some(c);
                        break;
                    }
                    cur = c.parent_chain_id.as_ref();
                } else {
                    break;
                }
            }
            root
        };
        let Some(parent) = root_lexical.or_else(|| {
            document
                .morphology
                .chains
                .iter()
                .find(|c| &c.chain_id == parent_id)
        }) else {
            continue;
        };
        let compound_core_end = chain
            .core_morpheme_indices
            .last()
            .and_then(|&i| tokens.get(i))
            .map(|t| t.char_range[1])
            .unwrap_or(chain.char_range[1]);
        let compound_core_range = [parent.char_range[0], compound_core_end];
        let has_subsequent_inflection = chain.char_range[1] > compound_core_end;
        let compound_full_range = [parent.char_range[0], chain.char_range[1]];
        for (range, with_inflection) in [(compound_core_range, false), (compound_full_range, true)]
        {
            if !contains(anchor_range, range) {
                continue;
            }
            if with_inflection && !has_subsequent_inflection {
                continue;
            }
            let compound_canonical = format!("{}{}", parent.surface_form, chain.dictionary_form);
            let compound_surface = surface(chars, range);
            let forms = vec![
                form(compound_canonical.clone(), None, "compound_canonical"),
                form(compound_surface.clone(), None, "compound_surface"),
            ];
            let members: Vec<usize> = tokens
                .iter()
                .enumerate()
                .filter(|(_, t)| overlaps(range, t.char_range))
                .map(|(i, _)| i)
                .collect();
            let candidate = candidates.entry(range).or_insert_with(|| {
                let mut c = new_candidate(
                    range,
                    members.clone(),
                    Some(PosTag {
                        major: "動詞".into(),
                        sub1: String::new(),
                        sub2: String::new(),
                        sub3: String::new(),
                    }),
                    false,
                );
                c.cores = vec![parent.chain_id.clone(), chain.chain_id.clone()];
                c
            });
            candidate.forms.extend(forms);
            candidate.forms = unique_forms(std::mem::take(&mut candidate.forms));
            if !candidate.cores.contains(&parent.chain_id) {
                candidate.cores.push(parent.chain_id.clone());
            }
        }
    }
}
