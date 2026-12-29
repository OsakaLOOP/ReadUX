//! 词法连接状态机。GiNZA 参与复合核心、功能所有权和来源冲突判定。

mod executors;
mod insertion;
mod paths;
mod probe;
mod state;
#[cfg(test)]
mod adverb_acceptance {
    include!("tests.rs");
}

pub use probe::{probe_construction_inflection, ProbedInflectionResult, ProbedInflectionStep};

use crate::{
    adverb::Capabilities,
    external::SourceArtifact,
    linguistic_context::Context,
    model::{MorphemeToken, ProviderToken, QueryForm},
    morphology::*,
    morphology_config::{self as config, field, identity, CONFIG},
};
use executors::{apply_rule_executor, auxiliary_support_depth, transition, AuxiliaryVerbExecutor};
use insertion::{
    bridge_support, is_standalone_discourse_conjunction, link_predicates, merge, merge_verb_core,
    recover_classical_ntosuru_tokens, recover_colloquial_particles, recover_desire_stem_tokens,
    recover_renyoukei_nominal_tokens, suffix_sequence,
};
use paths::identify_connection_paths;
pub(crate) use state::state;
use state::{may_stop, operator, semantic, terminal_mode, Transition};

pub(crate) fn compose(
    atoms: Vec<MorphologyChain>,
    source: &[ProviderToken],
    morphemes: &[MorphemeToken],
    external: &[SourceArtifact],
) -> MorphologyArtifact {
    compose_with_alignment(atoms, source, morphemes, external, None)
}

pub(crate) fn compose_with_alignment(
    mut atoms: Vec<MorphologyChain>,
    source: &[ProviderToken],
    morphemes: &[MorphemeToken],
    external: &[SourceArtifact],
    precomputed_alignment: Option<&crate::source_alignment::SourceAlignmentIndex>,
) -> MorphologyArtifact {
    let mut resolved_source = std::borrow::Cow::Borrowed(source);
    recover_desire_stem_tokens(&mut resolved_source, &mut atoms);
    recover_colloquial_particles(&mut resolved_source, &mut atoms);
    recover_classical_ntosuru_tokens(&mut resolved_source, &mut atoms);
    recover_renyoukei_nominal_tokens(&mut resolved_source, &mut atoms);
    let source = resolved_source.as_ref();
    let context = match precomputed_alignment {
        Some(alignment) => Context::with_alignment(external, alignment),
        None => Context::with_morphemes(external, morphemes),
    };
    let mut chains: Vec<MorphologyChain> = Vec::new();
    let mut diagnostics = Vec::new();
    let mut atoms: std::collections::VecDeque<_> = atoms.into();
    while let Some(mut atom) = atoms.pop_front() {
        let index = atom.anchor_morpheme;
        let current = &source[index];
        if let Some(previous) = chains.last_mut().filter(|previous|
            previous.morpheme_range[1] == index && previous.char_range[1] == atom.char_range[0]
                && previous.morpheme_indices.len() == 1) {
            if let Some(recovery) = CONFIG.input_recoveries.iter().find(|rule| {
                rule.previous.matches(&source[index - 1]) && rule.next.matches(current)
                    && index + 1 + rule.following.len() <= source.len()
                    && rule.following.iter().zip(&source[index + 1..])
                        .all(|(pattern, token)| pattern.matches(token))
                    && source[index - 1..index + 1 + rule.following.len()].windows(2)
                        .all(|pair| pair[0].char_range[1] == pair[1].char_range[0])
            }) {
                atom.final_state = MorphologyState {
                    category: "形容詞".into(), form: ConnectionForm::Irrealis,
                    conjugation_type: recovery.ctype.clone(), conjugation_form: "未然形-一般".into(),
                    entity_class: "イ形容词转换类".into(),
                };
                merge(previous, atom, true);
                previous.base_lexeme = recovery.lemma.clone();
                previous.dictionary_form = recovery.lemma.clone();
                previous.lemma_form = recovery.lemma.clone();
                previous.lookup_form = recovery.lemma.clone();
                previous.display_form = recovery.lemma.clone();
                previous.query_forms = vec![
                    QueryForm { kind: "base".into(), form: recovery.lemma.clone(), reading: Some(recovery.reading.clone()), reading_field: Some("configured_recovery".into()) },
                    QueryForm { kind: "observed".into(), form: previous.surface_form.clone(), reading: Some(recovery.surface_reading.clone()), reading_field: Some("configured_recovery".into()) },
                ];
                previous.evidence.push(format!("input_recovery:{}", recovery.id));
                continue;
            }
        }
        if let Some(previous) = chains.last_mut().filter(|previous|
            previous.morpheme_indices.len() == 1 && previous.char_range[1] == atom.char_range[0]
                && previous.morpheme_range[1] == index
                && field(&source[previous.anchor_morpheme], 0) == "副詞"
                && (matches!(field(current, 4), "助動詞-ダ" | "助動詞-デス" | "助動詞-ヤ")
                    || (field(current, 0) == "助詞"
                        && field(current, 1) == "格助詞"
                        && current.surface == "に"
                        && source.get(index + 1).is_some_and(|following| {
                            field(following, 0) == "動詞" && matches!(identity(following), "なる" | "成る")
                        })))) {
            previous.final_state.entity_class = "ナ形容词判断类".into();
            if previous.adverb_capabilities.is_none_or(|flags| !flags.has(Capabilities::NONE)) {
                previous.adverb_capabilities = Some(Capabilities(
                    previous.adverb_capabilities.map_or(0, |flags| flags.0) | Capabilities::NA_DA));
            }
            previous.evidence.push("adverb:contextual_judgement".into());
        }
        let sequence = chains
            .last()
            .and_then(|previous| suffix_sequence(previous, index, source, &context));
        if let Some(rule) = sequence {
            for _ in 1..rule.tokens.len() {
                merge(
                    &mut atom,
                    atoms.pop_front().expect("连续词尾成员缺失"),
                    false,
                );
            }
            atom.operators.clear();
            atom.evidence.extend(rule.phenomena.iter().cloned());
        }
        let rule_token = sequence.map_or(current, |rule| &source[index + rule.head]);
        atom.source_evidence = context.evidence(atom.char_range);
        if atom.final_state.conjugation_form.is_empty() {
            if let Some((ctype, cform)) = context
                .inflection(atom.char_range)
                .and_then(|f| f.split_once(';'))
            {
                let mut supplemented = current.clone();
                if supplemented.fields.len() >= 6 {
                    supplemented.fields[4].value = Some(ctype.into());
                    supplemented.fields[5].value = Some(cform.into());
                    atom.final_state = state(&supplemented);
                    atom.evidence
                        .push("ginza:Inflection:missing_unidic_form".into());
                }
            }
        }
        let mut linked = false;
        let previous_index = chains.len().checked_sub(1).filter(|&i| {
            chains[i].char_range[1] == atom.char_range[0] && chains[i].morpheme_range[1] == index
        });
        if let Some(previous_index) = previous_index {
            let auxiliary_depth = auxiliary_support_depth(&chains, previous_index);
            let previous = &mut chains[previous_index];
            let first = previous.core_morpheme_indices[0];
            let verb_core = (previous.morpheme_indices.len() == 1
                && field(&source[first], 0) == "名詞"
                && field(current, 0) == "助動詞")
                .then(|| {
                    context.verb_core(
                        [previous.char_range[0], atom.char_range[1]],
                        &source[first].surface,
                    )
                })
                .flatten();
            if let Some(node) = verb_core.filter(|_| sequence.is_none()) {
                merge_verb_core(previous, atom, current, node);
                continue;
            }
            let members = context.core_members(morphemes, first);
            let local_step = sequence.map_or_else(
                || transition(previous, current, &context, source),
                |rule| {
                    if config::definition(&rule.kind)
                        .is_some_and(|definition| definition.support.is_some())
                    {
                        Transition::Support(rule.kind.as_str())
                    } else {
                        Transition::Attach(vec![rule.kind.clone()])
                    }
                },
            );
            let nominalization = matches!(&local_step, Transition::Attach(kinds) if kinds.iter().any(|kind|
                config::rule_metadata(kind).is_some_and(|metadata| metadata.executor == "nominalization")));
            let semantic_connection = nominalization
                || matches!(&local_step, Transition::Attach(kinds) if kinds.iter().any(|kind|
                    config::rule_metadata(kind).is_some_and(|metadata| metadata.executor == "adverbial_predicate")))
                || matches!(&local_step, Transition::Support(_) | Transition::Insert(_));
            let standalone_discourse_conjunction =
                is_standalone_discourse_conjunction(previous, index, &atom, source, &context);
            let step = if standalone_discourse_conjunction {
                Transition::Boundary
            } else if sequence.is_none()
                && members.contains(&index)
                && !semantic_connection
                && !matches!(local_step, Transition::Boundary)
            {
                Transition::Core
            } else {
                local_step
            };
            match step {
                Transition::Core => {
                    previous.evidence.push("connection:lexical_core".into());
                    let prior = &source[previous.morpheme_range[1] - 1];
                    if field(prior, 0) == "動詞" && field(current, 0) == "名詞" {
                        previous.status = "candidate".into();
                        diagnostics.push(format!(
                            "lexical_core_pos_conflict:{}:{index}",
                            previous.chain_id
                        ));
                    }
                    previous
                        .source_evidence
                        .extend(atom.source_evidence.clone());
                    let mut rule_input = previous.clone();
                    for kind in semantic(current) {
                        apply_rule_executor(
                            &rule_input,
                            &mut atom,
                            &kind,
                            current,
                            &mut diagnostics,
                            index,
                        );
                        previous
                            .operators
                            .push(operator(&rule_input, &atom, kind, current));
                        rule_input.final_state = atom.final_state.clone();
                    }
                    merge(previous, atom, true);
                    continue;
                }
                Transition::Attach(mut kinds) => {
                    let before = previous.final_state.clone();
                    for kind in &kinds {
                        if matches!(kind.as_str(), "difficulty" | "ease") {
                            let derived = format!("{}{}", previous.surface_form, atom.dictionary_form);
                            if !previous.query_forms.iter().any(|f| f.form == derived) {
                                previous.query_forms.push(QueryForm {
                                    kind: "derived_compound".into(),
                                    form: derived,
                                    reading: None,
                                    reading_field: None,
                                });
                            }
                        }
                        if let Some(entry) = config::definition(kind) {
                            if before.category == "形状詞" {
                                if let Some(suffix) = &entry.display_suffix {
                                    previous.display_form =
                                        format!("{}{suffix}", previous.surface_form);
                                }
                            }
                        }
                    }
                    if kinds.is_empty() {
                        kinds.push("auxiliary".into());
                    }
                    let mut rule_input = previous.clone();
                    let mut attached = false;
                    for kind in kinds {
                        apply_rule_executor(
                            &rule_input,
                            &mut atom,
                            &kind,
                            rule_token,
                            &mut diagnostics,
                            index,
                        );
                        attached |= atom.status != "candidate";
                        previous
                            .operators
                            .push(operator(&rule_input, &atom, kind, rule_token));
                        rule_input.final_state = atom.final_state.clone();
                        if terminal_mode(&previous.operators.last().unwrap().kind) != "preserve" {
                            previous.terminal = may_stop(
                                &previous.operators.last().unwrap().kind,
                                &atom.final_state,
                            );
                        }
                    }
                    if attached && previous.status == "pending" {
                        previous.status = "resolved".into();
                    }
                    if let Some(e) = context.relation(
                        previous.char_range,
                        atom.char_range,
                        &["aux", "cop", "mark"],
                    ) {
                        previous.source_evidence.push(e);
                    }
                    if context.ginza.is_some()
                        && !context.same_bunsetsu(previous.char_range, atom.char_range)
                    {
                        diagnostics.push(format!("cross_bunsetsu:{}:{}", previous.chain_id, index));
                    }
                    previous
                        .source_evidence
                        .extend(atom.source_evidence.clone());
                    merge(previous, atom, false);
                    continue;
                }
                Transition::Support(kind) => {
                    AuxiliaryVerbExecutor::apply(
                        previous,
                        &mut atom,
                        kind,
                        source,
                        index,
                        auxiliary_depth,
                        &mut diagnostics,
                    );
                    atom.operators
                        .push(operator(previous, &atom, kind.into(), current));
                    if let Some(connector) = config::definition(kind)
                        .and_then(|definition| definition.connector.as_deref())
                    {
                        atom.evidence.push(format!("connector_rule:{connector}"));
                    }
                    atom.terminal = matches!(
                        terminal_mode(&kind),
                        "sentence_or_pause" | "pause_or_continue"
                    );
                    let relation = context.relation(
                        previous.char_range,
                        atom.char_range,
                        &["aux", "cop", "advcl", "xcomp"],
                    );
                    let bridged = bridge_support(previous, index, source, &context);
                    // 连接器、输入类别、连续范围和递归深度是补助构式的必要条件。
                    // GiNZA 依存边和文节范围只提供外部证据，缺少外部结果时不能否定已通过的词法连接。
                    let structural_evidence = bridged
                        || relation.is_some()
                        || context.same_word(previous.char_range, atom.char_range)
                        || context.same_bunsetsu(previous.char_range, atom.char_range);
                    if atom.status != "candidate" {
                        atom.status = "resolved".into();
                    }
                    if let Some(e) = relation {
                        atom.source_evidence.push(e);
                    }
                    if bridged {
                        atom.source_evidence
                            .extend(previous.source_evidence.clone());
                    }
                    if let Some(source) = context.ginza {
                        for node in source.nodes.iter().filter(|n| {
                            n.kind == crate::external::NodeKind::Bunsetsu
                                && n.text_ranges.len() == 1
                                && n.text_ranges[0][0] <= previous.char_range[0]
                                && atom.char_range[1] <= n.text_ranges[0][1]
                        }) {
                            atom.source_evidence
                                .push(crate::linguistic_context::SourceEvidence {
                                    provider: "ginza".into(),
                                    node_id: Some(node.id.clone()),
                                    relation_id: None,
                                    reason: "support_bunsetsu".into(),
                                });
                        }
                    }
                    if let Some([base, reading]) = config::definition(kind)
                        .and_then(|entry| entry.support.as_ref())
                        .and_then(|support| support.expanded.as_ref())
                    {
                        atom.display_form = atom
                            .operators
                            .last()
                            .and_then(|op| op.normalized_form.clone())
                            .unwrap();
                        atom.dictionary_form = base.clone();
                        atom.lookup_form = base.clone();
                        atom.query_forms.push(QueryForm {
                            kind: "expanded_auxiliary".into(),
                            form: base.clone(),
                            reading: Some(reading.clone()),
                            reading_field: Some("contraction_rule".into()),
                        });
                    }
                    if !structural_evidence || context.ginza.is_none() {
                        atom.evidence.push("support_lexical_connection_only".into());
                    }
                    linked = true;
                }
                Transition::Insert(position) => {
                    atom.evidence.push(format!("insertion_position:{position}"));
                    apply_rule_executor(
                        previous,
                        &mut atom,
                        "insertion",
                        current,
                        &mut diagnostics,
                        index,
                    );
                    if let Some(relation) = context.depends_on(
                        atom.char_range,
                        source[previous.core_morpheme_indices[0]].char_range,
                        &["case", "mark"],
                    ) {
                        atom.evidence
                            .push(format!("insertion_relation:{}", relation.reason));
                        atom.source_evidence.push(relation);
                    }
                    previous
                        .operators
                        .push(operator(previous, &atom, "insertion".into(), current));
                    previous
                        .source_evidence
                        .extend(atom.source_evidence.clone());
                    merge(previous, atom, false);
                    continue;
                }
                Transition::Boundary | Transition::Stop => {
                    if context
                        .relation(previous.char_range, atom.char_range, &["aux", "cop"])
                        .is_some()
                    {
                        diagnostics.push(format!(
                            "source_connection_conflict:{}:{}",
                            previous.chain_id, index
                        ));
                        atom.status = "candidate".into();
                    }
                }
            }
        }
        let mut has_classical_adjective = false;
        for kind in semantic(current) {
            if kind == "classical_adjective" {
                has_classical_adjective = true;
                let input = atom.clone();
                apply_rule_executor(&input, &mut atom, &kind, current, &mut diagnostics, index);
                atom.terminal = may_stop(&kind, &atom.final_state);
            }
            let mut op = operator(&atom, &atom, kind, current);
            op.input_state = atom.dictionary_form.clone();
            op.output_state = atom.surface_form.clone();
            atom.operators.push(op);
        }
        if !has_classical_adjective {
            if let Some((entry, form)) = config::classical_paradigm_form(current) {
                atom.evidence
                    .push(format!("classical_paradigm:{}:{form}", entry.class_name));
                atom.evidence
                    .push(format!("classical_lemma:{}", entry.lemma));
                atom.evidence.push(format!(
                    "classical_connection:{}",
                    entry.connection.join("／")
                ));
            }
        }
        if !linked && field(current, 0) == "助動詞" {
            atom.status = "pending".into();
        }
        chains.push(atom);
    }
    for chain in &chains {
        if chain.status == "pending" && chain.role == MorphologyRole::Functional {
            diagnostics.push(format!("unattached_auxiliary:{}", chain.anchor_morpheme));
        }
    }
    link_predicates(&mut chains, source);
    identify_connection_paths(&mut chains, source, &mut diagnostics);
    let occurrences = chains
        .iter()
        .flat_map(|chain| {
            chain
                .operators
                .iter()
                .filter(|op| !config::is_inflection(&op.kind))
                .map(|op| {
                    let mut hit_ranges = vec![op.char_range];
                    let mut members: Vec<_> =
                        (op.source_morpheme_range[0]..op.source_morpheme_range[1]).collect();
                    let mut operator_ids = vec![op.operator_id.clone()];
                    let mut context_range = chain.char_range;
                    if let Some(definition) = config::definition(&op.kind)
                        .filter(|entry| entry.connector.is_some())
                        .filter(|_| chain.parent_chain_id.is_some())
                    {
                        if let Some(parent) = chains
                            .iter()
                            .find(|c| Some(&c.chain_id) == chain.parent_chain_id.as_ref())
                        {
                            if let Some(connector) =
                                parent.operators.iter().rev().find(|o| definition.accepts_connector(&o.kind))
                            {
                                hit_ranges.insert(0, connector.char_range);
                                members.splice(
                                    0..0,
                                    connector.source_morpheme_range[0]
                                        ..connector.source_morpheme_range[1],
                                );
                                operator_ids.insert(0, connector.operator_id.clone());
                                for inserted in parent.operators.iter().filter(|inserted| {
                                    inserted.executor == "insertion"
                                        && inserted.source_morpheme_range[0]
                                            >= connector.source_morpheme_range[1]
                                        && inserted.source_morpheme_range[1]
                                            <= op.source_morpheme_range[0]
                                }) {
                                    hit_ranges.push(inserted.char_range);
                                    members.extend(
                                        inserted.source_morpheme_range[0]
                                            ..inserted.source_morpheme_range[1],
                                    );
                                    operator_ids.insert(
                                        operator_ids.len() - 1,
                                        inserted.operator_id.clone(),
                                    );
                                }
                                hit_ranges.sort_unstable_by_key(|range| range[0]);
                                members.sort_unstable();
                                members.dedup();
                            }
                        }
                    }
                    let mut parent = chain.parent_chain_id.as_ref();
                    while let Some(id) = parent {
                        let Some(ancestor) = chains.iter().find(|c| &c.chain_id == id) else {
                            break;
                        };
                        context_range[0] = ancestor.char_range[0];
                        parent = ancestor.parent_chain_id.as_ref();
                    }
                    let char_range = if hit_ranges.len() > 1 {
                        [hit_ranges[0][0], op.char_range[1]]
                    } else {
                        op.char_range
                    };
                    MorphologyOccurrence {
                        id: format!("occurrence:{}", op.operator_id),
                        chain_id: chain.chain_id.clone(),
                        operator_ids,
                        kind: op.kind.clone(),
                        char_range,
                        context_range,
                        hit_ranges,
                        morpheme_indices: members,
                        candidates: op.candidates.clone(),
                        status: chain.status.clone(),
                        source_evidence: chain.source_evidence.clone(),
                    }
                })
        })
        .collect();
    MorphologyArtifact {
        schema: SCHEMA.into(),
        chains,
        occurrences,
        diagnostics,
    }
}

