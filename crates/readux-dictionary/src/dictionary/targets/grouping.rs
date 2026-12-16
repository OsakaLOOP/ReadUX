//! 查词目标元数据判定、外层/内层分组与组件角色拆分。

use super::{
    contains, lexical, metadata, overlaps, scope_matches, surface, Candidate,
    DictionaryMetadataHint, LookupTarget, LookupTargetGroup, LookupTargetTiming, MatrixRequest,
    PreparedTargetCandidates,
};
use crate::dictionary::{
    lookup_state,
    model::DictEntry,
    target_source::{is_kana_query, normalize_reading, DictionaryTargetSource},
};
use readux_nlp::{
    model::{MorphemeToken, PreL9DocumentView},
    morphology::MorphologyRole,
};
use std::collections::{HashMap, HashSet};

pub(super) fn finish_prepared_candidates(
    prepared: PreparedTargetCandidates,
    dictionary: &impl DictionaryTargetSource,
    document: &PreL9DocumentView<'_>,
    supplied_metadata: &[DictionaryMetadataHint],
    include_diagnostics: bool,
) -> Result<(LookupTargetGroup, LookupTargetTiming), String> {
    let PreparedTargetCandidates {
        chars,
        anchor_range,
        excluded,
        excluded_prefix,
        grammar,
        mut candidates,
        words,
        #[allow(unused_mut)]
        mut timing,
    } = prepared;
    let tokens = &document.morphemes;
    let valid = |range: [usize; 2]| {
        contains(anchor_range, range)
            && range[0] <= range[1]
            && range[1] <= chars.len()
            && excluded_prefix[range[1]] == excluded_prefix[range[0]]
    };

    #[cfg(not(target_arch = "wasm32"))]
    let database_started = std::time::Instant::now();

    if supplied_metadata.is_empty() && !include_diagnostics {
        let meta_by_word = dictionary.lookup_target_metadata_batch(&words);
        for candidate in candidates.values_mut() {
            for query in &candidate.forms {
                let Some(entries) = meta_by_word.get(&query.form) else {
                    continue;
                };
                if entries.is_empty() {
                    continue;
                }
                let target_form_key = lookup_state::normalize_form_identity(&query.form);
                let alias_reading_key = query
                    .reading
                    .as_deref()
                    .filter(|v| !v.is_empty() && *v != "*")
                    .or_else(|| {
                        is_kana_query(&query.form).then_some(query.form.as_str())
                    })
                    .map(lookup_state::normalize_reading_identity);
                let requested_reading_lookup = query
                    .reading
                    .as_deref()
                    .filter(|v| !v.is_empty() && *v != "*")
                    .map(normalize_reading);

                for meta in entries.iter() {
                    if meta.is_explicit_alias {
                        if let (Some(req), Some(actual)) = (
                            alias_reading_key.as_deref(),
                            meta.normalized_reading_identity.as_deref(),
                        ) {
                            if req != actual {
                                continue;
                            }
                        }
                    } else if !meta
                        .normalized_match_forms
                        .iter()
                        .any(|f| f == &target_form_key)
                    {
                        continue;
                    }
                    if let (Some(req), Some(actual)) = (
                        requested_reading_lookup.as_deref(),
                        meta.normalized_reading_lookup.as_deref(),
                    ) {
                        if req != actual {
                            continue;
                        }
                    }
                    candidate.has_any_hint = true;
                    if meta.lexical {
                        candidate.has_lexical = true;
                        break;
                    }
                }
                if candidate.has_lexical {
                    break;
                }
            }
            candidate.reason = if candidate
                .forms
                .first()
                .is_some_and(|query| query.kind == "author_ruby")
            {
                "author_ruby"
            } else if candidate.has_lexical {
                "dictionary_lexical_entry"
            } else if candidate.has_any_hint {
                "nonlexical_entry"
            } else {
                "no_entry"
            }
            .into();
        }
    } else {
        let exact = dictionary.contains_exact_batch(&words);
        let mut lookup_cache: HashMap<(String, Option<String>), Vec<DictEntry>> = HashMap::new();
        for candidate in candidates.values_mut() {
            let mut seen = HashSet::new();
            for query in &candidate.forms {
                if !exact.contains(&query.form) {
                    continue;
                }
                let key = (query.form.clone(), query.reading.clone());
                let entries = lookup_cache.entry(key).or_insert_with(|| {
                    dictionary
                        .lookup_exact_form_profiled_with_pos(
                            &query.form,
                            query.reading.as_deref(),
                            None,
                        )
                        .0
                });
                for entry in entries {
                    let hint = supplied_metadata
                        .iter()
                        .find(|hint| hint.entry_id == entry.occurrence_id)
                        .cloned()
                        .unwrap_or_else(|| metadata(entry));
                    if !lookup_state::entry_matches_form(entry, &query.form) {
                        continue;
                    }
                    if hint.compatibility == "incompatible" {
                        continue;
                    }
                    if !seen.insert(entry.occurrence_id.clone()) {
                        continue;
                    }
                    if scope_matches(&hint, &chars, candidate.range) {
                        if lexical(&hint) {
                            candidate.has_lexical = true;
                        }
                        candidate.has_any_hint = true;
                        candidate.hints.push(hint);
                    }
                }
            }
            candidate.hints.sort_by_key(|hint| {
                (
                    !lexical(hint),
                    hint.compatibility != "compatible",
                    hint.entry_kind != "proper_name",
                    !hint.usage_tags.is_empty(),
                )
            });
            candidate.reason = if candidate
                .forms
                .first()
                .is_some_and(|query| query.kind == "author_ruby")
            {
                "author_ruby"
            } else if candidate.has_lexical {
                "dictionary_lexical_entry"
            } else if candidate
                .hints
                .iter()
                .any(|hint| hint.compatibility == "incompatible")
            {
                "incompatible"
            } else if candidate.has_any_hint {
                "nonlexical_entry"
            } else {
                "no_entry"
            }
            .into();
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        timing.database_ms = database_started.elapsed().as_secs_f64() * 1000.0;
    }

    let candidates = candidates.into_values().collect::<Vec<_>>();
    // 按起始字符偏移分桶，将外层与内层目标选择从 O(L*C) 降至 O(C)。
    let mut by_start: Vec<Vec<usize>> = vec![Vec::new(); chars.len() + 1];
    for (idx, candidate) in candidates.iter().enumerate() {
        if candidate.range[0] <= chars.len() {
            by_start[candidate.range[0]].push(idx);
        }
    }
    let mut outer = Vec::new();
    let mut cursor = anchor_range[0];
    while cursor < anchor_range[1] {
        let bucket = &by_start[cursor];
        let best_lexical = bucket
            .iter()
            .map(|&i| &candidates[i])
            .filter(|candidate| candidate.has_lexical)
            .max_by_key(|candidate| {
                (
                    candidate.range[1],
                    !candidate.cores.is_empty(),
                    !candidate.formations.is_empty(),
                )
            });
        let best_structural = bucket
            .iter()
            .map(|&i| &candidates[i])
            .filter(|candidate| candidate.structural_unit)
            .max_by_key(|candidate| candidate.range[1]);
        let next = match (best_lexical, best_structural) {
            (Some(lex), Some(stru)) if stru.range[1] > lex.range[1] => Some(stru),
            (Some(lex), _) => Some(lex),
            (None, Some(stru)) => Some(stru),
            (None, None) => bucket
                .iter()
                .map(|&i| &candidates[i])
                .filter(|candidate| {
                    candidate.minimal
                        && candidate.reason == "author_ruby"
                        && !(candidate.range[0]..candidate.range[1]).any(|pos| {
                            by_start[pos].iter().any(|&j| {
                                let other = &candidates[j];
                                other.range != candidate.range
                                    && contains(candidate.range, other.range)
                                    && other.has_lexical
                            })
                        })
                })
                .max_by_key(|candidate| candidate.range[1])
                .or_else(|| {
                    bucket
                        .iter()
                        .map(|&i| &candidates[i])
                        .filter(|candidate| candidate.minimal)
                        .max_by_key(|candidate| (!candidate.cores.is_empty(), candidate.range[1]))
                }),
        };
        if let Some(candidate) = next {
            outer.push(target(
                candidate,
                &chars,
                tokens,
                None,
                if candidate.has_lexical {
                    "accepted"
                } else {
                    "fallback"
                },
                include_diagnostics,
            ));
            cursor = candidate.range[1];
        } else {
            cursor += 1;
        }
    }

    let sahen_chain_ids: HashSet<&str> = document
        .morphology
        .chains
        .iter()
        .filter(|chain| {
            chain.role == MorphologyRole::Lexical
                && chain.lookup_form.ends_with("する")
                && chain
                    .core_morpheme_indices
                    .first()
                    .and_then(|index| tokens.get(*index))
                    .is_some_and(|token| token.pos[0].as_deref() == Some("名詞"))
                && !chain
                    .operators
                    .iter()
                    .any(|operator| operator.kind == "causative")
        })
        .map(|chain| chain.chain_id.as_str())
        .collect();

    let mut inner = Vec::new();
    for parent in &outer {
        if parent
            .lexical_core_ids
            .iter()
            .any(|id| sahen_chain_ids.contains(id.as_str()))
        {
            continue;
        }
        for pos in parent.char_range[0]..parent.char_range[1] {
            for &idx in &by_start[pos] {
                let candidate = &candidates[idx];
                if candidate.range == parent.char_range
                    || !contains(parent.char_range, candidate.range)
                {
                    continue;
                }
                if candidate.members.len() > 1
                    && !candidate.has_lexical
                    && !candidate.formations.iter().any(|id| id == "l7_sub_token")
                {
                    continue;
                }
                let component = !candidate.minimal && !candidate.has_lexical;
                inner.push(target(
                    candidate,
                    &chars,
                    tokens,
                    Some(&parent.id),
                    if component { "component" } else { "queryable" },
                    include_diagnostics,
                ));
            }
        }
        if include_diagnostics {
            for hint in &parent.metadata_hints {
                for component in &hint.component_roles {
                    let range = [
                        parent.char_range[0] + component.relative_range[0],
                        parent.char_range[0] + component.relative_range[1],
                    ];
                    if range[0] >= range[1]
                        || !contains(parent.char_range, range)
                        || !valid(range)
                        || surface(&chars, range) != component.surface
                    {
                        continue;
                    }
                    if inner.iter().any(|target| {
                        target.parent_outer_id.as_ref() == Some(&parent.id)
                            && target.char_range == range
                    }) {
                        continue;
                    }
                    let candidate = Candidate {
                        range,
                        forms: component.lookup_forms.clone(),
                        members: tokens
                            .iter()
                            .enumerate()
                            .filter(|(_, token)| overlaps(range, token.char_range))
                            .map(|(index, _)| index)
                            .collect(),
                        cores: Vec::new(),
                        formations: Vec::new(),
                        pos: None,
                        minimal: false,
                        structural_unit: false,
                        hints: vec![hint.clone()],
                        has_lexical: lexical(hint),
                        has_any_hint: true,
                        reason: "dictionary_component".into(),
                    };
                    inner.push(target(
                        &candidate,
                        &chars,
                        tokens,
                        Some(&parent.id),
                        if component.role == "independent" {
                            "queryable"
                        } else {
                            "component"
                        },
                        include_diagnostics,
                    ));
                }
            }
        }
    }

    let pending = if include_diagnostics {
        candidates
            .iter()
            .filter(|candidate| {
                (!candidate.formations.is_empty() || !candidate.cores.is_empty())
                    && !candidate.has_lexical
            })
            .map(|candidate| {
                target(
                    candidate,
                    &chars,
                    tokens,
                    None,
                    if candidate.reason == "no_entry" {
                        "pending"
                    } else {
                        "rejected"
                    },
                    include_diagnostics,
                )
            })
            .collect()
    } else {
        Vec::new()
    };

    let default_target_id = outer
        .iter()
        .max_by_key(|target| {
            (
                target.decision == "accepted",
                target.char_range[1] - target.char_range[0],
                std::cmp::Reverse(target.char_range[0]),
            )
        })
        .map(|target| target.id.clone());

    let mut rev_hasher = readux_nlp::external::FastHasher128::new();
    rev_hasher.update_str(&document.id);
    rev_hasher.update_usize(document.morphology.chains.len());
    rev_hasher.update_usize(document.formation.nodes.len());
    rev_hasher.update_str(&document.phrase.schema);
    rev_hasher.update_usize(document.phrase.word_formations.len());
    rev_hasher.update_usize(document.ruby_validations.len());

    Ok((
        LookupTargetGroup {
            schema: "readux.lookup-targets.v1".into(),
            source_revision: rev_hasher.finish_hex(),
            anchor_range,
            outer_targets: outer,
            inner_targets: inner,
            candidate_targets: pending,
            grammar_targets: grammar,
            excluded_ranges: excluded,
            coverage_status: "complete".into(),
            default_target_id,
        },
        timing,
    ))
}

fn target(
    candidate: &Candidate,
    chars: &[char],
    tokens: &[MorphemeToken],
    parent: Option<&String>,
    decision: &str,
    include_diagnostics: bool,
) -> LookupTarget {
    let id = format!(
        "lookup:{}:{}:{}",
        candidate.range[0],
        candidate.range[1],
        if parent.is_some() { "inner" } else { "outer" }
    );
    let observed = surface(chars, candidate.range);
    let mut readings = Vec::new();
    for query in &candidate.forms {
        if let Some(reading) = &query.reading {
            if !readings.contains(reading) {
                readings.push(reading.clone());
            }
        }
    }
    readings.sort();
    let sources = if include_diagnostics {
        candidate
            .cores
            .iter()
            .chain(&candidate.formations)
            .cloned()
            .chain(
                candidate
                    .members
                    .iter()
                    .map(|index| tokens[*index].id.clone()),
            )
            .collect()
    } else {
        Vec::new()
    };
    LookupTarget {
        id: id.clone(),
        parent_outer_id: parent.cloned(),
        char_range: candidate.range,
        surface: observed.clone(),
        morpheme_ids: candidate
            .members
            .iter()
            .map(|index| tokens[*index].id.clone())
            .collect(),
        lexical_core_ids: candidate.cores.clone(),
        source_formation_ids: candidate.formations.clone(),
        lookup_forms: candidate.forms.clone(),
        reading_evidence: readings.clone(),
        pos_evidence: candidate
            .pos
            .as_ref()
            .map(|pos| vec![pos.major.clone(), pos.sub1.clone()])
            .unwrap_or_default(),
        metadata_hints: if include_diagnostics {
            candidate.hints.clone()
        } else {
            Vec::new()
        },
        matrix_request: (!matches!(decision, "component" | "pending" | "rejected")).then(|| {
            MatrixRequest {
                target_id: id,
                observed_form: observed,
                lookup_forms: candidate.forms.clone(),
                reading_constraints: if include_diagnostics {
                    readings
                } else {
                    Vec::new()
                },
                pos_constraints: candidate.pos.clone(),
                metadata_entry_ids: if include_diagnostics {
                    candidate
                        .hints
                        .iter()
                        .filter(|hint| lexical(hint))
                        .map(|hint| hint.entry_id.clone())
                        .collect()
                } else {
                    Vec::new()
                },
                source_evidence: sources,
                dictionary_order: Vec::new(),
            }
        }),
        decision: decision.into(),
        reason: candidate.reason.clone(),
    }
}
