//! 算子连续语素路径核验与规则冲突检测。

use super::state::accepts_category;
use crate::{
    model::ProviderToken,
    morphology::*,
    morphology_config as config,
};

/// 核对路径声明的连续语素和输入状态，保留全部匹配以检测规则冲突。
pub(super) fn identify_connection_paths(
    chains: &mut [MorphologyChain],
    source: &[ProviderToken],
    diagnostics: &mut Vec<String>,
) {
    let morph = config::current();
    let history: std::collections::BTreeMap<_, _> = chains.iter().map(|chain| (chain.chain_id.clone(),
        chain.operators.iter().map(|op| (op.kind.clone(), op.executor.clone(), op.char_range[1]))
            .collect::<Vec<_>>())).collect();
    for chain in chains.iter_mut() {
        for index in 0..chain.operators.len() {
            let op = &chain.operators[index];
            let Some((rule_id, rule)) = morph.connection_rule(&op.kind) else { continue };
            let start = op.source_morpheme_range[0];
            let own_form = rule.scope == "inflection" && start == chain.anchor_morpheme;
            // 独立词条没有前接对象，其词法边界由原分析保留。
            if !own_form && (start == 0
                || (start == chain.morpheme_range[0] && chain.parent_chain_id.is_none())
                || source[start - 1].char_range[1] != op.char_range[0]) { continue; }
            let state = if own_form { &op.state_after } else { &op.state_before };
            let following = source.get(op.source_morpheme_range[1])
                .filter(|token| token.char_range[0] == op.char_range[1]);
            let previous_kind = chain.operators[..index].iter().rev()
                .find(|previous| previous.executor != "insertion" && previous.char_range[1] <= op.char_range[0])
                .map(|previous| previous.kind.as_str())
                .or_else(|| history.get(chain.parent_chain_id.as_ref()?)
                    .and_then(|operators| operators.iter().rev()
                        .find(|(_, executor, end)| executor != "insertion" && *end <= op.char_range[0])
                        .map(|(kind, _, _)| kind.as_str())));
            // 补助子链自带连接规则时，允许透过连接器读取前接语态或否定算子。
            let pre_connector_kind = if !chain.operators[..index].iter().any(|previous| {
                previous.executor != "insertion" && previous.char_range[1] <= op.char_range[0]
            }) {
                chain.parent_chain_id.as_ref().and_then(|parent_id| {
                    let operators = history.get(parent_id)?;
                    let mut iter = operators.iter().rev()
                        .filter(|(_, executor, end)| executor != "insertion" && *end <= op.char_range[0]);
                    let connector = iter.next()?;
                    morph.definition(&op.kind)
                        .filter(|def| def.accepts_connector(&connector.0))
                        .and_then(|_| iter.next().map(|(kind, _, _)| kind.as_str()))
                })
            } else {
                None
            };
            let matches_previous = |kind: &str| {
                previous_kind.is_some_and(|prev| prev == kind)
                    || pre_connector_kind.is_some_and(|prev| prev == kind)
            };
            let matched: Vec<_> = rule.paths.iter().filter(|path| {
                (path.capabilities == 0 || chain.adverb_capabilities
                    .is_some_and(|flags| flags.0 & path.capabilities == path.capabilities))
                    && (path.categories.is_empty() || if path.exact_category || state.category == "副詞" {
                    path.categories.contains(&state.category)
                } else { accepts_category(state, &path.categories) })
                    && (path.forms.is_empty() || path.forms.contains(&state.form))
                    && (path.ctypes.is_empty() || path.ctypes.iter().any(|v| rule.matches_ctype(&state.conjugation_type, v)))
                    && !path.exclude_ctypes.iter().any(|v| rule.matches_ctype(&state.conjugation_type, v))
                    && (path.cform_contains.is_empty() || path.cform_contains.iter().any(|v| state.conjugation_form.contains(v)))
                    && !path.exclude_cform_contains.iter().any(|v| state.conjugation_form.contains(v))
                    && (path.previous_operators.is_empty()
                        || path.previous_operators.iter().any(|expected| matches_previous(expected)))
                    && !path.exclude_previous_operators.iter().any(|excluded| matches_previous(excluded))
                    && path.evidence.iter().all(|evidence| op.evidence.contains(evidence))
                    && path.next.matches(&source[start])
                    && path.connector.as_ref().is_none_or(|kind|
                        chain.operators[..index].iter().rev()
                            .find(|previous| previous.executor != "insertion")
                            .is_some_and(|previous| &previous.kind == kind
                                && previous.char_range[1] == op.char_range[0]
                                && previous.connection.as_ref().and_then(|connection| connection.path.as_ref())
                                    .is_some_and(|id| path.connector_paths.contains(id))))
                    && path.following.as_ref().is_none_or(|pattern|
                        following.is_some_and(|token| pattern.matches(token)))
                    && path.exclude_following.as_ref().is_none_or(|pattern|
                        following.is_none_or(|token| !pattern.matches(token)))
                    && start >= path.predecessors.len()
                    && path.predecessors.iter().rev().zip(source[..start].iter().rev())
                        .all(|(pattern, token)| pattern.matches(token))
                    && source[start.saturating_sub(if own_form { 0 } else { path.predecessors.len().max(1) })..=start]
                        .windows(2).all(|pair| pair[0].char_range[1] == pair[1].char_range[0])
            }).collect();
            let mut messages = Vec::new();
            if matched.len() != 1 {
                let message = format!("connection_path_count:{}:{}:{}", op.operator_id, rule_id, matched.len());
                diagnostics.push(message.clone());
                messages.push(message);
            }
            let count = if own_form { 0 } else {
                matched.iter().map(|path| path.predecessors.len().max(1)).max().unwrap_or(1)
            };
            let range = if own_form { op.char_range } else {
                [source[start.saturating_sub(count)].char_range[0], op.char_range[0]]
            };
            let predecessor_surface: String = if own_form {
                source[op.source_morpheme_range[0]..op.source_morpheme_range[1]]
                    .iter().map(|token| token.surface.as_str()).collect()
            } else {
                source[start.saturating_sub(count)..start].iter().map(|token| token.surface.as_str()).collect()
            };
            let connection = MorphologyConnection {
                rule: rule_id.to_owned(),
                path: (matched.len() == 1).then(|| matched[0].id.clone()),
                matched_paths: matched.iter().map(|path| path.id.clone()).collect(),
                predecessor_range: range,
                context_surface: predecessor_surface.clone(),
                predecessor_surface,
                connector_operator_id: None,
                dependency_type: morph.connection_type(&op.kind).into(),
                context_range: range,
                diagnostics: messages,
            };
            if connection.path.is_none() { chain.status = "candidate".into(); }
            chain.operators[index].connection = Some(connection);
        }
    }
    // 路径连接器位于同链，补助连接器位于父链；前项范围均采用连接器的输入。
    let all_chains = &*chains;
    let morph_ref = morph.as_ref();
    let inherited: Vec<_> = all_chains.iter().enumerate().flat_map(|(ci, chain)| {
        chain.operators.iter().enumerate().filter_map(move |(oi, op)| {
            let path = op.connection.as_ref().and_then(|connection|
                morph_ref.config.connection_rules.get(&connection.rule)?.paths.iter()
                    .find(|path| Some(&path.id) == connection.path.as_ref() && path.connector.is_some()));
            let connector = if let Some(path) = path {
                chain.operators[..oi].iter().rev()
                    .find(|previous| previous.executor != "insertion")
                    .filter(|previous| Some(&previous.kind) == path.connector.as_ref())?
            } else {
                let definition = morph_ref.definition(&op.kind).filter(|entry| entry.connector.is_some())?;
                let parent = all_chains.iter().find(|p| Some(&p.chain_id) == chain.parent_chain_id.as_ref())?;
                parent.operators.iter().rev().find(|p| definition.accepts_connector(&p.kind))?
            };
            let mut connection = connector.connection.clone()?;
            if let Some(own) = op.connection.as_ref().filter(|own| own.rule != connection.rule) {
                connection.rule = own.rule.clone();
                connection.path = own.path.clone();
                connection.matched_paths = own.matched_paths.clone();
                connection.diagnostics = own.diagnostics.clone();
            }
            connection.connector_operator_id = Some(connector.operator_id.clone());
            connection.dependency_type = if path.is_some() { "connector" } else { morph_ref.connection_type(&op.kind) }.into();
            connection.context_range = [connection.predecessor_range[0], op.char_range[0]];
            let context_start = source.partition_point(|token| token.char_range[0] < connection.context_range[0]);
            connection.context_surface = source[context_start..op.source_morpheme_range[0]].iter()
                .map(|token| token.surface.as_str()).collect();
            Some((ci, oi, connection))
        })
    }).collect();
    for (ci, oi, connection) in inherited {
        if connection.path.is_none() { chains[ci].status = "candidate".into(); }
        chains[ci].operators[oi].connection = Some(connection);
    }
}

