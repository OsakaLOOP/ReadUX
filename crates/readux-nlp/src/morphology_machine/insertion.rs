//! 助词插入桥接、核心链合并与形态恢复预处理。

use crate::{
    adverb,
    external::SourceNode,
    linguistic_context::Context,
    model::{ProviderToken, QueryForm},
    morphology::*,
    morphology_config::{self as config, field, identity},
};
use super::executors::{connection_form_name, transition};
use super::state::*;

pub(super) fn insertion_token(token: &ProviderToken) -> bool {
    config::is_insertion(token)
}

/// 按已声明的连接器查找插入范围，补助词始终连接原用言链。
pub(super) fn bridge_support(
    previous: &MorphologyChain,
    index: usize,
    source: &[ProviderToken],
    context: &Context<'_>,
) -> bool {
    config::current().config.insertion_positions.iter().any(|position| {
        !position.connector.is_empty()
            && bridge_support_for_position(previous, index, position, source, context)
    })
}

pub(super) fn bridge_support_for_position(
    previous: &MorphologyChain,
    index: usize,
    position: &config::InsertionPosition,
    source: &[ProviderToken],
    context: &Context<'_>,
) -> bool {
    if previous.morpheme_range[1] > index
        || config::support_kind(&position.support_group, &source[index]).is_none()
    {
        return false;
    }
    let Some(connector) = previous.operators.iter().rev().find(|operator| {
        operator.kind == position.connector && operator.state_after == previous.final_state
    }) else {
        return false;
    };
    let start = connector.source_morpheme_range[1];
    let inserted = &source[start..index];
    if inserted.is_empty()
        || !source[start - 1..=index]
            .windows(2)
            .all(|pair| pair[0].char_range[1] == pair[1].char_range[0])
    {
        return false;
    }
    let mut member = start;
    while member < index {
        if insertion_token(&source[member]) {
            member += 1;
        } else if let Some(operator) = previous.operators.iter().find(|operator| {
            operator.executor == "insertion"
                && operator.source_morpheme_range[0] == member
                && operator.source_morpheme_range[1] > member
                && operator.source_morpheme_range[1] <= index
        }) {
            member = operator.source_morpheme_range[1];
        } else {
            return false;
        }
    }
    context.confirms_inserted_support(
        source[previous.core_morpheme_indices[0]].char_range,
        connector.char_range,
        &inserted
            .iter()
            .map(|token| token.char_range)
            .collect::<Vec<_>>(),
        source[index].char_range,
    ) || context.ginza.is_none()
}

/// 插入语执行器：按位置声明保留词性、活用状态、阶段和停机许可。
pub(super) struct InsertionExecutor;

impl InsertionExecutor {
    pub(super) fn position(
        previous: &MorphologyChain,
        next: &ProviderToken,
        context: &Context<'_>,
        source: &[ProviderToken],
    ) -> Option<config::InsertionPosition> {
        if previous.morpheme_range[1] != next.index
            || previous.char_range[1] != next.char_range[0]
            || !insertion_token(next)
        {
            return None;
        }
        let morph = config::current();
        morph.config.insertion_positions.iter().find(|position| {
            // 名词、代词后的提示助词「は」「も」默认归属句法层（ADP TopicFocus），
            // 仅当其后紧邻同链合法助动词或准体助词续接时才留在活用链内部。
            if position.id == "nominal_suffix" && matches!(identity(next), "は" | "も") {
                let has_chain_continuation = source
                    .get(next.index + 1)
                    .filter(|after| next.char_range[1] == after.char_range[0])
                    .is_some_and(|after| {
                        field(after, 0) == "助動詞"
                            || (field(after, 0) == "助詞" && field(after, 1) == "準体助詞")
                            || (adverb::is_suru(after) && field(after, 1) == "非自立可能")
                    });
                if !has_chain_continuation {
                    return false;
                }
            }
            if position.id == "copula_de_focus" {
                let copula_de_kind = vec!["copula_de".to_string()];
                if !follows_operator(previous, &copula_de_kind) {
                    return false;
                }
                let mut end = next.index + 1;
                while source
                    .get(end)
                    .filter(|tok| source[end - 1].char_range[1] == tok.char_range[0])
                    .is_some_and(insertion_token)
                {
                    end += 1;
                }
                let has_copula_de_continuation = source
                    .get(end)
                    .filter(|after| source[end - 1].char_range[1] == after.char_range[0])
                    .is_some_and(|after| {
                        matches!(
                            identity(after),
                            "ない"
                                | "無い"
                                | "ある"
                                | "有る"
                                | "いる"
                                | "居る"
                                | "おる"
                                | "いい"
                                | "よい"
                                | "良い"
                                | "なる"
                                | "成る"
                                | "たまる"
                                | "堪る"
                        ) && matches!(field(after, 0), "形容詞" | "助動詞" | "動詞")
                    });
                if !has_copula_de_continuation {
                    return false;
                }
            }
            (position.categories.is_empty()
                || position.categories.contains(&previous.final_state.category))
                && (position.forms.is_empty()
                    || position.forms.contains(&previous.final_state.form))
                && (position.bases.is_empty()
                    || position.bases.iter().any(|base| base == identity(next)))
                && if position.connector.is_empty() {
                    true
                } else {
                    let mut end = next.index + 1;
                    while source.get(end).is_some_and(insertion_token) {
                        end += 1;
                    }
                    source.get(end).is_some()
                        && bridge_support_for_position(previous, end, position, source, context)
                }
        })
        .cloned()
    }

    pub(super) fn apply(
        previous: &MorphologyChain,
        atom: &mut MorphologyChain,
        kind: &str,
        token: &ProviderToken,
        diagnostics: &mut Vec<String>,
        index: usize,
    ) {
        let morph = config::current();
        let metadata = morph.rule_metadata(kind).expect("插入语规则缺少元数据");
        assert_eq!(metadata.executor, "insertion");
        assert!(metadata.preserve_state);
        if !accepts_input(&previous.final_state, metadata)
            || kind == "insertion" && !insertion_token(token)
            || kind == "exemplification"
                && !atom
                    .evidence
                    .iter()
                    .any(|evidence| evidence == "phenomenon:insertion")
        {
            atom.status = "candidate".into();
            diagnostics.push(format!(
                "insertion_input_state:{}:{kind}:{index}",
                previous.chain_id
            ));
        }
        atom.final_state = previous.final_state.clone();
        atom.terminal = previous.terminal;
        atom.evidence.extend([
            "phenomenon:insertion".into(),
            format!("insertion_owner:{}", previous.chain_id),
            format!(
                "insertion_state_preserved:{}:{}",
                previous.final_state.category,
                connection_form_name(&previous.final_state.form)
            ),
        ]);
    }
}


pub(super) fn merge(chain: &mut MorphologyChain, atom: MorphologyChain, core: bool) {
    if atom.status == "candidate" {
        chain.status = "candidate".into();
    }
    if core {
        let prefix = chain.surface_form.clone();
        let prefix_reading = chain
            .query_forms
            .iter()
            .find(|f| f.kind == "observed")
            .and_then(|f| f.reading.clone());
        let observed_reading = prefix_reading
            .as_ref()
            .zip(
                atom.query_forms
                    .iter()
                    .find(|f| f.kind == "observed")
                    .and_then(|f| f.reading.as_ref()),
            )
            .map(|(a, b)| format!("{a}{b}"));
        chain.dictionary_form = format!("{}{}", prefix, atom.dictionary_form);
        chain.lookup_form = chain.dictionary_form.clone();
        chain.display_form = chain.dictionary_form.clone();
        chain.lemma_form = format!("{}{}", prefix, atom.lemma_form);
        chain
            .core_morpheme_indices
            .extend(&atom.core_morpheme_indices);
        chain.query_forms = atom
            .query_forms
            .iter()
            .filter(|f| f.kind != "observed")
            .map(|f| QueryForm {
                kind: f.kind.clone(),
                form: format!("{prefix}{}", f.form),
                reading: prefix_reading
                    .as_ref()
                    .zip(f.reading.as_ref())
                    .map(|(a, b)| format!("{a}{b}")),
                reading_field: Some("composed".into()),
            })
            .collect();
        chain.query_forms.insert(
            0,
            QueryForm {
                kind: "observed".into(),
                form: format!("{prefix}{}", atom.surface_form),
                reading_field: observed_reading.as_ref().map(|_| "composed_kana".into()),
                reading: observed_reading,
            },
        );
        if !chain
            .query_forms
            .iter()
            .any(|f| f.form == chain.dictionary_form)
        {
            chain.query_forms.push(QueryForm {
                kind: "base".into(),
                form: chain.dictionary_form.clone(),
                reading: None,
                reading_field: None,
            });
        }
    }
    chain.surface_form.push_str(&atom.surface_form);
    chain.morpheme_range[1] = atom.morpheme_range[1];
    chain.char_range[1] = atom.char_range[1];
    chain.source_ranges.extend(atom.source_ranges);
    chain.morpheme_indices.extend(atom.morpheme_indices);
    chain.operators.extend(
        atom.operators
            .into_iter()
            .filter(|o| o.kind != "conjugation"),
    );
    chain.connection_forms.extend(atom.connection_forms);
    chain.evidence.extend(atom.evidence);
    chain.final_state = atom.final_state;
}

pub(super) fn merge_verb_core(
    chain: &mut MorphologyChain,
    atom: MorphologyChain,
    current: &ProviderToken,
    node: &SourceNode,
) {
    let lemma = node.features["lemma"].as_str().unwrap();
    let (conjugation_type, conjugation_form) = node.features["morph"]["Inflection"]
        .as_str()
        .unwrap()
        .split_once(';')
        .unwrap();
    let reading = node.features["morph"]["Reading"]
        .as_str()
        .map(str::to_owned);
    let mut supplemented = current.clone();
    supplemented.fields[0].value = Some("動詞".into());
    supplemented.fields[4].value = Some(conjugation_type.into());
    supplemented.fields[5].value = Some(conjugation_form.into());
    let mut verb_state = state(&supplemented);
    // GiNZA 已确认这是词汇动词核心；即使其 cType 使用文言范式，
    // 词汇核心仍属于动词循环类，文言类别留给文言助动词接续。
    verb_state.category = "動詞".into();
    verb_state.entity_class = "动词循环类".into();
    let mut conjugation = operator(chain, &atom, "conjugation".into(), current);
    conjugation.input_state = lemma.into();
    conjugation.output_state = conjugation_form.into();
    conjugation.label = format!("{conjugation_type}/{conjugation_form}");
    conjugation.description = format!("GiNZA 活用字段：{}", conjugation.label);
    conjugation.evidence = vec![format!("ginza:{}:Inflection", node.id)];
    conjugation.source_morpheme_range = [chain.anchor_morpheme, atom.morpheme_range[1]];
    conjugation.char_range = [chain.char_range[0], atom.char_range[1]];
    conjugation.state_before = MorphologyState {
        category: "動詞".into(),
        form: ConnectionForm::Terminal,
        conjugation_type: conjugation_type.into(),
        conjugation_form: "基本形".into(),
        entity_class: "动词循环类".into(),
    };
    conjugation.state_after = verb_state.clone();
    chain.source_evidence.extend(atom.source_evidence.clone());
    chain
        .source_evidence
        .push(crate::linguistic_context::SourceEvidence {
            provider: "ginza".into(),
            node_id: Some(node.id.clone()),
            relation_id: None,
            reason: "verb_core".into(),
        });
    merge(chain, atom, true);
    chain.dictionary_form = lemma.into();
    chain.lemma_form = lemma.into();
    chain.lookup_form = lemma.into();
    chain.display_form = lemma.into();
    chain.final_state = verb_state;
    chain.query_forms = vec![QueryForm {
        kind: "observed".into(),
        form: chain.surface_form.clone(),
        reading: reading.clone(),
        reading_field: reading.as_ref().map(|_| "ginza:morph.Reading".into()),
    }];
    if lemma != chain.surface_form {
        chain.query_forms.push(QueryForm {
            kind: "base".into(),
            form: lemma.into(),
            reading: None,
            reading_field: None,
        });
    }
    chain.operators.push(conjugation);
    chain.evidence.push(format!("ginza:{}:verb_core", node.id));
}

pub(super) fn suffix_sequence(
    previous: &MorphologyChain,
    index: usize,
    source: &[ProviderToken],
    context: &Context<'_>,
) -> Option<config::Sequence> {
    let morph = config::current();
    // 从连接器扫描整个插入区间，确认后再让固定词尾让位。
    if let Transition::Attach(kinds) = transition(previous, &source[index], context, source) {
        let mut end = index + 1;
        while source.get(end).is_some_and(insertion_token) {
            end += 1;
        }
        if end > index + 1
            && end < source.len()
            && source[index..=end]
                .windows(2)
                .all(|pair| pair[0].char_range[1] == pair[1].char_range[0])
            && morph.config.insertion_positions.iter().any(|position| {
                !position.connector.is_empty()
                    && kinds.contains(&position.connector)
                    && morph.support_kind(&position.support_group, &source[end]).is_some()
                    && (context.ginza.is_none()
                        || context.confirms_inserted_support(
                            source[previous.core_morpheme_indices[0]].char_range,
                            source[index].char_range,
                            &source[index + 1..end]
                                .iter()
                                .map(|token| token.char_range)
                                .collect::<Vec<_>>(),
                            source[end].char_range,
                        ))
            })
        {
            return None;
        }
    }
    morph.config.sequences.iter().find(|rule| {
        let end = index + rule.tokens.len();
        end <= source.len()
            && previous.morpheme_range[1] == index
            && previous.char_range[1] == source[index].char_range[0]
            && rule.forms.contains(&previous.final_state.form)
            && (rule.categories.is_empty()
                || accepts_category(&previous.final_state, &rule.categories))
            && (rule.operators.is_empty() || follows_operator(previous, &rule.operators))
            && rule
                .tokens
                .iter()
                .zip(&source[index..end])
                .all(|(pattern, token)| pattern.matches(token))
            && source[index..end]
                .windows(2)
                .all(|pair| pair[0].char_range[1] == pair[1].char_range[0])
            && !rule
                .exclude_following
                .as_ref()
                .is_some_and(|pattern| source.get(end).is_some_and(|token| pattern.matches(token)))
            && (!rule.terminal_only
                || source.get(end).is_none_or(|token| {
                    field(token, 0) == "補助記号" && matches!(field(token, 1), "句点" | "括弧閉")
                }))
    })
    .cloned()
}

/// 后项先完成自身活用，再按完整否定证据确认义务或禁止构式。
pub(super) fn link_predicates(chains: &mut [MorphologyChain], source: &[ProviderToken]) {
    let morph = config::current();
    for index in 1..chains.len() {
        let (before, after) = chains.split_at_mut(index);
        let left = &mut before[index - 1];
        let right = &mut after[0];
        if right.parent_chain_id.is_some()
            || left.char_range[1] != right.char_range[0]
            || left.morpheme_range[1] != right.morpheme_range[0]
        {
            continue;
        }
        for rule in &morph.config.predicate_links {
            let Some(prefix) = left
                .operators
                .iter()
                .find(|op| op.kind == rule.prefix && op.char_range[1] == left.char_range[1])
                .cloned()
            else {
                continue;
            };
            if !rule.next.matches(&source[right.anchor_morpheme]) {
                continue;
            }
            let body_end = if !rule.required_operators.is_empty() {
                let Some(op) = right
                    .operators
                    .iter()
                    .find(|op| rule.required_operators.contains(&op.kind))
                else {
                    continue;
                };
                op.source_morpheme_range[1]
            } else {
                right.anchor_morpheme + 1
            };
            let mut construction = operator(
                left,
                right,
                rule.kind.clone(),
                &source[prefix.source_morpheme_range[0]],
            );
            construction.source_morpheme_range = [prefix.source_morpheme_range[0], body_end];
            construction.char_range = [prefix.char_range[0], source[body_end - 1].char_range[1]];
            construction.state_before = prefix.state_before;
            construction.state_after = state(&source[body_end - 1]);
            construction.evidence.extend(prefix.evidence);
            construction
                .evidence
                .push("connection:predicate_construction".into());
            construction.output_state = format!("{}{}", left.surface_form, right.surface_form);
            left.operators
                .retain(|op| op.operator_id != prefix.operator_id);
            right.operators.retain(|op| {
                op.source_morpheme_range[1] > body_end
                    || morph.rule_metadata(&op.kind).is_some_and(|entry| entry.output_form.is_some())
                    || !morph.is_inflection(&op.kind)
                        && !rule.required_operators.contains(&op.kind)
            });
            right.operators.insert(0, construction);
            right.role = MorphologyRole::Functional;
            right.parent_chain_id = Some(left.chain_id.clone());
            break;
        }
    }
}


pub(super) fn recover_desire_stem_tokens(
    source: &mut std::borrow::Cow<'_, [ProviderToken]>,
    atoms: &mut [MorphologyChain],
) {
    let len = source.len();
    for i in 1..len.saturating_sub(1) {
        let contiguous = source[i - 1].char_range[1] == source[i].char_range[0]
            && source[i].char_range[1] == source[i + 1].char_range[0];
        if !contiguous {
            continue;
        }
        let is_ta = source[i].surface == "た"
            && field(&source[i], 0) == "助動詞"
            && field(&source[i], 4) == "助動詞-タ";
        let prev_cform = field(&source[i - 1], 5);
        let prev_continuative = field(&source[i - 1], 0) == "動詞"
            && prev_cform.starts_with("連用形")
            && !prev_cform.ends_with("便");
        if !is_ta || !prev_continuative {
            continue;
        }
        let next = &source[i + 1];
        let after = source.get(i + 2).filter(|t| next.char_range[1] == t.char_range[0]);
        let next_ge = field(next, 0) == "接尾辞"
            && field(next, 1) == "形状詞的"
            && field(next, 10) == "げ";
        let next_sugiru = field(next, 0) == "動詞"
            && matches!(field(next, 10), "すぎる" | "過ぎる");
        let next_sou = matches!(field(next, 0), "助動詞" | "形状詞" | "名詞")
            && matches!(field(next, 10), "そう" | "そうだ")
            && (field(next, 0) != "名詞" || field(next, 1) == "助動詞語幹")
            && ((field(&source[i - 1], 4).starts_with("五段-")
                && field(&source[i - 1], 4) != "五段-サ行"
                && prev_cform == "連用形-一般")
                || after.is_some_and(|t| {
                    (t.surface == "な" && field(t, 4) == "助動詞-ダ")
                        || (t.surface == "に" && matches!(field(t, 0), "助動詞" | "助詞"))
                }));
        let next_sa = next.surface == "さ"
            && ((field(next, 0) == "接尾辞" && field(next, 1) == "名詞的")
                || (field(next, 0) == "助詞" && field(next, 1) == "終助詞"))
            && after.is_some_and(|t| {
                field(t, 0) != "補助記号"
                    && !(field(t, 0) == "助詞" && field(t, 1) == "終助詞")
            });
        if !(next_ge || next_sugiru || next_sou || next_sa) {
            continue;
        }
        let owned = source.to_mut();
        set_field(&mut owned[i], 4, "助動詞-タイ");
        set_field(&mut owned[i], 5, "語幹-一般");
        set_field(&mut owned[i], 7, "たい");
        set_field(&mut owned[i], 10, "たい");
        let recovered_state = state(&owned[i]);
        if let Some(atom) = atoms.iter_mut().find(|atom| atom.anchor_morpheme == i) {
            atom.base_lexeme = "たい".into();
            atom.dictionary_form = "たい".into();
            atom.lemma_form = "たい".into();
            atom.lookup_form = "たい".into();
            atom.display_form = "たい".into();
            atom.final_state = recovered_state.clone();
            atom.evidence.push("unidic_recovery:desire_stem".into());
            if let Some(conj) = atom.operators.iter_mut().find(|op| op.kind == "conjugation") {
                conj.state_after = recovered_state;
                conj.label = "助動詞-タイ/語幹-一般".into();
            }
        }
        if next_sa && field(&owned[i + 1], 0) == "助詞" {
            set_field(&mut owned[i + 1], 0, "接尾辞");
            set_field(&mut owned[i + 1], 1, "名詞的");
            let sa_state = state(&owned[i + 1]);
            if let Some(atom) = atoms.iter_mut().find(|atom| atom.anchor_morpheme == i + 1) {
                atom.role = MorphologyRole::Lexical;
                atom.final_state = sa_state;
                atom.evidence.push("unidic_recovery:nominalization_sa".into());
            }
        }
    }
}

pub(super) fn recover_colloquial_particles(
    source: &mut std::borrow::Cow<'_, [ProviderToken]>,
    atoms: &mut [MorphologyChain],
) {
    let len = source.len();
    for i in 0..len {
        let is_colloquial_tte = source[i].surface == "って"
            && field(&source[i], 0) == "助動詞"
            && matches!(field(&source[i], 7), "つう" | "って");
        if !is_colloquial_tte {
            continue;
        }
        let owned = source.to_mut();
        set_field(&mut owned[i], 0, "助詞");
        set_field(&mut owned[i], 1, "副助詞");
        set_field(&mut owned[i], 4, "");
        set_field(&mut owned[i], 5, "");
        set_field(&mut owned[i], 7, "って");
        set_field(&mut owned[i], 10, "って");
        let recovered_state = state(&owned[i]);
        if let Some(atom) = atoms.iter_mut().find(|atom| atom.anchor_morpheme == i) {
            atom.base_lexeme = "って".into();
            atom.dictionary_form = "って".into();
            atom.lemma_form = "って".into();
            atom.lookup_form = "って".into();
            atom.display_form = "って".into();
            atom.status = "resolved".into();
            atom.final_state = recovered_state;
            atom.operators.retain(|op| op.kind != "conjugation");
            atom.evidence.push("unidic_recovery:colloquial_tte".into());
        }
    }
}

pub(super) fn is_clause_start_token(source: &[ProviderToken], index: usize) -> bool {
    if index == 0 {
        return true;
    }
    let prev = &source[index - 1];
    prev.char_range[1] < source[index].char_range[0]
        || matches!(field(prev, 0), "補助記号" | "記号" | "空白")
        || prev.surface.chars().all(char::is_whitespace)
}

pub(super) fn is_standalone_discourse_conjunction(
    previous: &MorphologyChain,
    index: usize,
    atom: &MorphologyChain,
    source: &[ProviderToken],
    context: &Context<'_>,
) -> bool {
    if previous.role != MorphologyRole::Functional || previous.parent_chain_id.is_some() {
        return false;
    }
    if context.is_discourse_conjunction(previous.char_range)
        && context.is_discourse_conjunction(atom.char_range)
    {
        return true;
    }
    let start = previous.morpheme_range[0];
    if !is_clause_start_token(source, start) || index == 0 {
        return false;
    }
    let two_token = index == start + 1
        && source[start].char_range[1] == source[index].char_range[0]
        && matches!(
            (source[start].surface.as_str(), source[index].surface.as_str()),
            ("だ", "から")
                | ("だ", "って")
                | ("だっ", "たら")
                | ("だ", "けど")
                | ("だ", "が")
                | ("て", "か")
                | ("って", "か")
        );
    if two_token {
        return true;
    }
    let three_token = (start + 2 < source.len())
        && source[start].char_range[1] == source[start + 1].char_range[0]
        && source[start + 1].char_range[1] == source[start + 2].char_range[0]
        && matches!(
            (
                source[start].surface.as_str(),
                source[start + 1].surface.as_str(),
                source[start + 2].surface.as_str()
            ),
            ("な", "の", "に") | ("な", "の", "で")
        )
        && (index == start + 1 || index == start + 2);
    three_token
}

