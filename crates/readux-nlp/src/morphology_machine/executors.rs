//! L4 六类规则执行器与状态转移分发。

use crate::{
    adverb::{self, Capabilities},
    linguistic_context::Context,
    model::ProviderToken,
    morphology::*,
    morphology_config::{self as config, field, identity, Action},
};
use super::insertion::{insertion_token, InsertionExecutor};
use super::state::*;

pub(super) struct VerbCycleExecutor;

pub(super) fn connection_form_name(form: &ConnectionForm) -> &'static str {
    match form {
        ConnectionForm::Stem => "stem",
        ConnectionForm::Irrealis => "irrealis",
        ConnectionForm::Continuative => "continuative",
        ConnectionForm::Terminal => "terminal",
        ConnectionForm::Attributive => "attributive",
        ConnectionForm::Conditional => "conditional",
        ConnectionForm::Imperative => "imperative",
        ConnectionForm::Volitional => "volitional",
        ConnectionForm::Te => "te",
        ConnectionForm::Other => "other",
    }
}

impl VerbCycleExecutor {
    fn accepts(kind: &str) -> bool {
        let morph = config::current();
        matches!(
            morph.rule_metadata(kind).map(|metadata| metadata.executor.as_str()),
            Some("verb_cycle") | Some("verb_cycle+i_adjective_conversion")
        )
    }

    fn apply(
        previous: &MorphologyChain,
        atom: &mut MorphologyChain,
        kind: &str,
        diagnostics: &mut Vec<String>,
        index: usize,
    ) {
        if !Self::accepts(kind) {
            return;
        }
        declared_output(previous, atom, kind);
        let morph = config::current();
        let metadata = morph.rule_metadata(kind).expect("动词循环规则缺少元数据");
        if !accepts_input(&previous.final_state, metadata) {
            atom.status = "candidate".into();
            diagnostics.push(format!(
                "verb_cycle_input_category:{}:{}:{}",
                previous.chain_id, kind, index
            ));
        }
        if metadata.output_category == "動詞" {
            atom.final_state.category = "動詞".into();
            atom.final_state.entity_class = "动词循环类".into();
        } else if metadata.output_category == "用言" {
            atom.final_state.category = previous.final_state.category.clone();
            atom.final_state.entity_class = previous.final_state.entity_class.clone();
        } else if metadata.output_category == "名詞" {
            atom.final_state.category = "名詞".into();
        }
    }
}

/// イ形容词转换执行器：完成动词或助动词到イ形容词性整体的切换。
pub(super) struct IAdjectiveConversionExecutor;

impl IAdjectiveConversionExecutor {
    fn accepts(kind: &str) -> bool {
        let morph = config::current();
        matches!(
            morph.rule_metadata(kind).map(|metadata| metadata.executor.as_str()),
            Some("i_adjective_conversion") | Some("verb_cycle+i_adjective_conversion")
        )
    }

    fn apply(
        previous: &MorphologyChain,
        atom: &mut MorphologyChain,
        kind: &str,
        diagnostics: &mut Vec<String>,
        index: usize,
    ) {
        if !Self::accepts(kind) {
            return;
        }
        declared_output(previous, atom, kind);
        let morph = config::current();
        let metadata = morph.rule_metadata(kind).expect("イ形容词转换规则缺少元数据");
        if !accepts_input(&previous.final_state, metadata) {
            atom.status = "candidate".into();
            diagnostics.push(format!(
                "i_adjective_input_category:{}:{}:{}",
                previous.chain_id, kind, index
            ));
        }
        atom.final_state.category = "形容詞".into();
        atom.final_state.entity_class = "イ形容词转换类".into();
        if kind == "rashii_characteristic" {
            atom.evidence
                .push("judgement_usage:lexical_characteristic".into());
        }
    }

    fn continuation(previous: &MorphologyChain, next: &ProviderToken) -> Option<Vec<String>> {
        if previous.final_state.category != "形容詞"
            || previous.final_state.entity_class != "イ形容词转换类"
            || previous.final_state.form != ConnectionForm::Continuative
        {
            return None;
        }
        let rules: Vec<_> = semantic(next)
            .into_iter()
            .filter(|kind| matches!(kind.as_str(), "negative" | "past"))
            .collect();
        (!rules.is_empty()).then_some(rules)
    }
}

/// ナ形容词判断执行器：把判断词干交给だ／な／で等后续收尾规则。
pub(super) struct NaAdjectiveJudgementExecutor;

impl NaAdjectiveJudgementExecutor {
    fn accepts(kind: &str) -> bool {
        let morph = config::current();
        matches!(
            morph.rule_metadata(kind).map(|metadata| metadata.executor.as_str()),
            Some("na_adjective_judgement")
        )
    }

    fn apply(
        previous: &MorphologyChain,
        atom: &mut MorphologyChain,
        kind: &str,
        diagnostics: &mut Vec<String>,
        _index: usize,
    ) {
        if !Self::accepts(kind) {
            return;
        }
        declared_output(previous, atom, kind);
        let morph = config::current();
        let metadata = morph.rule_metadata(kind).expect("ナ形容词判断规则缺少元数据");
        if !accepts_input(&previous.final_state, metadata) {
            atom.status = "candidate".into();
            diagnostics.push(format!(
                "na_judgement_input_state:{}:{}:{}:{}",
                previous.chain_id,
                kind,
                previous.final_state.category,
                connection_form_name(&previous.final_state.form)
            ));
        }
        atom.final_state.category = match metadata.output_category.as_str() {
            "形状詞" => "形状詞".into(),
            "名詞" => "名詞".into(),
            "用言" | "保持前项" | "" if previous.final_state.category == "副詞" => "形状詞".into(),
            "用言" | "保持前项" | "" => previous.final_state.category.clone(),
            category => category.into(),
        };
        atom.final_state.entity_class = if atom.final_state.category == "形容詞" {
            "イ形容词转换类".into()
        } else {
            "ナ形容词判断类".into()
        };
        atom.evidence.push(format!(
            "judgement_state:{}:{}->{}:{}",
            previous.final_state.category,
            connection_form_name(&previous.final_state.form),
            atom.final_state.category,
            connection_form_name(&atom.final_state.form)
        ));
        let usage = match kind {
            "sou_modality"
                if previous.final_state.form == ConnectionForm::Continuative
                    && matches!(previous.final_state.category.as_str(), "動詞" | "形容詞")
                    || kind == "sou_modality"
                        && previous.final_state.form == ConnectionForm::Stem =>
            {
                "appearance"
            }
            "sou_modality" => "hearsay",
            "you_modality" | "mitai_modality" => "simile",
            "obligation" => "normative",
            "hazu_modality" => "expectation",
            "rashii_modality" => "inference",
            "copula_de" => "copula_continuative",
            "copula_past" => "copula_past",
            "copula" | "copula_aru" => "copula",
            _ => "construction",
        };
        atom.evidence.push(format!("judgement_usage:{usage}"));
    }
}

pub(super) struct NominalizationExecutor;

impl NominalizationExecutor {
    fn apply(
        previous: &MorphologyChain,
        atom: &mut MorphologyChain,
        kind: &str,
        diagnostics: &mut Vec<String>,
        index: usize,
    ) {
        let morph = config::current();
        if morph.rule_metadata(kind).map(|metadata| metadata.executor.as_str())
            != Some("nominalization")
        {
            return;
        }
        declared_output(previous, atom, kind);
        let metadata = morph.rule_metadata(kind).unwrap();
        if !accepts_input(&previous.final_state, metadata) {
            atom.status = "candidate".into();
            diagnostics.push(format!(
                "nominalization_input_category:{}:{}:{}",
                previous.chain_id, kind, index
            ));
        }
        atom.final_state.category = "名詞".into();
        atom.final_state.entity_class.clear();
    }
}

/// 补助动词执行器：验证连接器、建立父子链，并允许补助层继续递归。
pub(super) struct AuxiliaryVerbExecutor;

impl AuxiliaryVerbExecutor {
    fn accepts(kind: &str) -> bool {
        config::current()
            .rule_metadata(kind)
            .is_some_and(|metadata| metadata.executor == "auxiliary_verb")
    }

    pub(super) fn apply(
        previous: &MorphologyChain,
        atom: &mut MorphologyChain,
        kind: &str,
        source: &[ProviderToken],
        index: usize,
        depth: usize,
        diagnostics: &mut Vec<String>,
    ) {
        if !Self::accepts(kind) {
            return;
        }
        declared_output(previous, atom, kind);
        let morph = config::current();
        let metadata = morph.rule_metadata(kind).expect("补助动词规则缺少元数据");
        if !accepts_input(&previous.final_state, metadata) {
            atom.status = "candidate".into();
            diagnostics.push(format!(
                "auxiliary_input_category:{}:{}:{}",
                previous.chain_id, kind, index
            ));
        }
        let support_group = morph
            .definition(kind)
            .and_then(|definition| definition.support.as_ref())
            .map(|support| support.group.as_str());
        let connector = previous
            .operators
            .iter()
            .rev()
            .find(|operator| operator.executor != "insertion");
        let has_te_connector = previous.final_state.form == ConnectionForm::Te;
        let has_connector = match support_group {
            Some("te") => {
                has_te_connector
                    || morph.definition(kind).is_some_and(|definition| {
                        connector.is_some_and(|op| definition.connector_alternatives.contains(&op.kind))
                    })
            }
            Some("contracted") => {
                has_te_connector || previous.final_state.form == ConnectionForm::Continuative
            }
            Some("continuative") => {
                previous.final_state.form == ConnectionForm::Continuative
                    || (kind == "excessive"
                        && previous.final_state.form == ConnectionForm::Stem
                        && accepts_category(
                            &previous.final_state,
                            &["形容詞".to_string(), "形状詞".to_string()],
                        ))
            }
            Some("enumerative") => connector.is_some_and(|op| op.kind == "enumerative"),
            Some("volitional") => connector.is_some_and(|op| op.kind == "volitional_to_connection"),
            Some("nominal_change") => connector
                .is_some_and(|op| matches!(op.kind.as_str(), "nominal_change_ni" | "adverbial_ni")),
            Some("adjectival_change") => previous.final_state.form == ConnectionForm::Continuative,
            _ => false,
        };
        if !has_connector {
            atom.status = "candidate".into();
            diagnostics.push(format!(
                "auxiliary_missing_connector:{}:{}",
                previous.chain_id, index
            ));
        }
        let contiguous_or_inserted = previous.morpheme_range[1] <= index
            && source
                .get(previous.morpheme_range[1]..index)
                .is_some_and(|skipped| {
                    skipped.iter().all(insertion_token)
                        && std::iter::once(previous.char_range[1])
                            .chain(skipped.iter().map(|token| token.char_range[1]))
                            .zip(
                                skipped
                                    .iter()
                                    .chain(std::iter::once(&source[index]))
                                    .map(|token| token.char_range[0]),
                            )
                            .all(|(end, start)| end == start)
                });
        if !contiguous_or_inserted {
            atom.status = "candidate".into();
            diagnostics.push(format!(
                "auxiliary_non_contiguous:{}:{}",
                previous.chain_id, index
            ));
        }
        atom.role = MorphologyRole::Functional;
        atom.parent_chain_id = Some(previous.chain_id.clone());
        // 后项保留自身活用型和活用形；缩约助动词按展开后的动词身份继续，
        // ほしい与整体否定构式则进入形容词活用。
        atom.final_state.category = metadata.output_category.clone();
        atom.final_state.entity_class = if atom.final_state.category == "形容詞" {
            "イ形容词转换类"
        } else {
            "补助动词类"
        }
        .into();
        atom.evidence
            .push(format!("connector:{}", metadata.rule_group));
        if let Some(connector) =
            morph.definition(kind).and_then(|definition| definition.connector.as_deref())
        {
            atom.evidence.push(format!("connector_rule:{connector}"));
        }
        if depth >= morph.config.max_auxiliary_depth {
            atom.status = "candidate".into();
            diagnostics.push(format!(
                "auxiliary_depth_limit:{}:{}",
                previous.chain_id, index
            ));
        }
    }
}

pub(super) fn auxiliary_support_depth(chains: &[MorphologyChain], previous_index: usize) -> usize {
    let morph = config::current();
    let mut depth = 0;
    let mut current = Some(previous_index);
    while let Some(index) = current {
        let chain = &chains[index];
        depth += chain
            .operators
            .iter()
            .filter(|operator| {
                morph
                    .definition(&operator.kind)
                    .is_some_and(|definition| definition.support.is_some())
            })
            .count();
        current = chain.parent_chain_id.as_ref().and_then(|parent_id| {
            chains
                .iter()
                .position(|candidate| &candidate.chain_id == parent_id)
        });
    }
    depth
}

/// 文言活用执行器：使用独立的文言活用表，不与现代判断结构共用状态。
pub(super) struct ClassicalConjugationExecutor;

impl ClassicalConjugationExecutor {
    /// 复合词条继承ごとし的前接状态，范围覆盖ごとく与なり的完整成员。
    pub(super) fn project_composition(chain: &MorphologyChain, operator: &mut MorphologyOperator) {
        if operator.kind != "classical_gotokunari"
            || !operator
                .evidence
                .iter()
                .any(|item| item == "classical_composition:ごとし+なり")
        {
            return;
        }
        if let Some(prefix) = chain
            .operators
            .iter()
            .rev()
            .find(|item| item.kind == "classical_gotoshi")
        {
            operator.source_morpheme_range[0] = prefix.source_morpheme_range[0];
            operator.char_range[0] = prefix.char_range[0];
            operator.state_before = prefix.state_before.clone();
            operator.input_state = prefix.input_state.clone();
        }
    }

    fn accepts(kind: &str) -> bool {
        config::current()
            .rule_metadata(kind)
            .is_some_and(|metadata| metadata.executor == "classical_conjugation")
    }

    fn apply(
        previous: &MorphologyChain,
        atom: &mut MorphologyChain,
        kind: &str,
        token: &ProviderToken,
        diagnostics: &mut Vec<String>,
        index: usize,
    ) {
        if !Self::accepts(kind) {
            return;
        }
        if kind == "classical_gotokunari"
            && previous
                .operators
                .iter()
                .any(|operator| operator.kind == "classical_gotoshi")
            && previous.final_state.form == ConnectionForm::Continuative
            && field(token, 4).starts_with("文語助動詞-ナリ")
        {
            atom.final_state.category = "文語用言".into();
            atom.final_state.entity_class = "文言活用类".into();
            atom.final_state.form =
                config::classical_connection_form(&atom.final_state.conjugation_form)
                    .unwrap_or_else(|| atom.final_state.form.clone());
            atom.evidence.extend([
                "classical_composition:ごとし+なり".into(),
                "classical_lemma:ごとくなり".into(),
            ]);
            return;
        }
        // UniDic 常将「やうなり」切分为「やう（形状詞-助動詞語幹）+ なり（文語助動詞-ナリ-断定）」，
        // 此时以末尾「なり」的活用形作为整体文言活用状态，并核对「classical_yaunari」前接约束。
        if kind == "classical_yaunari"
            && (field(token, 4).starts_with("文語助動詞-ナリ")
                || field(token, 4) == "助動詞-ナリ")
        {
            let morph = config::current();
            if let Some(entry) = morph
                .config
                .classical_auxiliaries
                .iter()
                .find(|entry| entry.rule == "classical_yaunari")
            {
                let Some(form_name) = config::classical_form_name(field(token, 5)) else {
                    atom.status = "candidate".into();
                    diagnostics.push(format!(
                        "classical_form_unmapped:{}:{}:{}",
                        previous.chain_id, kind, index
                    ));
                    return;
                };
                if !config::classical_accepts(entry, &previous.final_state) {
                    atom.status = "candidate".into();
                    diagnostics.push(format!(
                        "classical_input_state:{}:{}:{}",
                        previous.chain_id, kind, index
                    ));
                }
                atom.final_state.entity_class = "文言活用类".into();
                atom.final_state.category = "文語用言".into();
                atom.final_state.form =
                    config::classical_connection_form(&atom.final_state.conjugation_form)
                        .unwrap_or_else(|| atom.final_state.form.clone());
                atom.evidence.extend([
                    format!("classical_paradigm:{}:{}", entry.class_name, form_name),
                    format!("classical_connection:{}", entry.connection.join("／")),
                    format!(
                        "classical_input:{}:{}",
                        previous.final_state.category,
                        connection_form_name(&previous.final_state.form)
                    ),
                    format!("classical_lemma:{}", entry.lemma),
                    "classical_composition:やう+なり".into(),
                ]);
                return;
            }
        }
        if kind == "classical_adjective" {
            let morph = config::current();
            let Some((entry, form_name)) = morph.classical_paradigm_match(
                &[atom.base_lexeme.as_str(), atom.dictionary_form.as_str()],
                &atom.surface_form,
                &atom.final_state.conjugation_type,
                &atom.final_state.conjugation_form,
            ) else {
                atom.status = "candidate".into();
                diagnostics.push(format!(
                    "classical_paradigm_unmapped:{}:{}",
                    atom.chain_id, index
                ));
                return;
            };
            atom.final_state.category = "文語用言".into();
            atom.final_state.entity_class = "文言活用类".into();
            atom.evidence.extend([
                format!("classical_paradigm:{}:{}", entry.class_name, form_name),
                format!("classical_lemma:{}", entry.lemma),
                format!("classical_connection:{}", entry.connection.join("／")),
            ]);
            return;
        }
        // UniDic 在「泣かざりし」等真实文言输入中偶尔将「し」标为接续助词，
        // 词元失去助动词 cType。前项已由「ざり」确认文言否定时，保留受限的
        // き连体形接续，避免把普通接续助词泛化为文言过去。
        if kind == "classical_ki"
            && token.surface == "し"
            && field(token, 0) == "助詞"
            && field(token, 1) == "接続助詞"
            && previous
                .operators
                .iter()
                .any(|operator| operator.kind == "negative_zuni")
        {
            atom.final_state.category = "文語用言".into();
            atom.final_state.entity_class = "文言活用类".into();
            atom.final_state.form = ConnectionForm::Attributive;
            atom.evidence.extend([
                "classical_paradigm:特殊型:連体形".into(),
                "classical_lemma:き".into(),
                "classical_connection:連用形".into(),
                "classical_unidic_pos_fallback".into(),
            ]);
            return;
        }
        let morph = config::current();
        morph.rule_metadata(kind).expect("文言规则缺少元数据");
        let Some((entry, form_name)) = morph
            .config
            .classical_auxiliaries
            .iter()
            .filter(|entry| entry.rule == kind)
            .find_map(|entry| {
                entry
                    .form(
                        identity(token),
                        &token.surface,
                        field(token, 4),
                        field(token, 5),
                    )
                    .map(|form| (entry, form))
            })
        else {
            atom.status = "candidate".into();
            diagnostics.push(format!(
                "classical_form_unmapped:{}:{}:{}",
                previous.chain_id, kind, index
            ));
            return;
        };
        if !config::classical_accepts(entry, &previous.final_state) {
            atom.status = "candidate".into();
            diagnostics.push(format!(
                "classical_input_state:{}:{}:{}",
                previous.chain_id, kind, index
            ));
        }
        atom.final_state.entity_class = "文言活用类".into();
        atom.final_state.category = "文語用言".into();
        atom.final_state.form =
            config::classical_connection_form(&atom.final_state.conjugation_form)
                .unwrap_or_else(|| atom.final_state.form.clone());
        atom.evidence.extend([
            format!("classical_paradigm:{}:{}", entry.class_name, form_name),
            format!("classical_connection:{}", entry.connection.join("／")),
            format!(
                "classical_input:{}:{}",
                previous.final_state.category,
                connection_form_name(&previous.final_state.form)
            ),
            format!("classical_lemma:{}", entry.lemma),
        ]);
    }
}

/// 按规则元数据选择唯一的状态转换执行器。
pub(super) fn apply_rule_executor(
    previous: &MorphologyChain,
    atom: &mut MorphologyChain,
    kind: &str,
    token: &ProviderToken,
    diagnostics: &mut Vec<String>,
    index: usize,
) {
    let morph = config::current();
    let Some(metadata) = morph.rule_metadata(kind) else {
        return;
    };
    match metadata.executor.as_str() {
        "verb_cycle" => VerbCycleExecutor::apply(previous, atom, kind, diagnostics, index),
        "i_adjective_conversion" => {
            IAdjectiveConversionExecutor::apply(previous, atom, kind, diagnostics, index)
        }
        "verb_cycle+i_adjective_conversion"
            if metadata.output_category == "形容詞"
                || previous.final_state.category == "形容詞" =>
        {
            IAdjectiveConversionExecutor::apply(previous, atom, kind, diagnostics, index)
        }
        "verb_cycle+i_adjective_conversion" => {
            VerbCycleExecutor::apply(previous, atom, kind, diagnostics, index)
        }
        "na_adjective_judgement" => {
            NaAdjectiveJudgementExecutor::apply(previous, atom, kind, diagnostics, index)
        }
        "nominalization" => NominalizationExecutor::apply(previous, atom, kind, diagnostics, index),
        "adverbial_predicate" => {
            let flag = if kind == "adverb_suru" { Capabilities::SURU } else { Capabilities::TO_SURU };
            if !previous.adverb_capabilities.is_some_and(|f| f.has(flag)) {
                atom.status = "candidate".into();
                diagnostics.push(format!("adverb_input_capability:{}:{kind}", previous.chain_id));
            }
            if kind == "adverb_to" {
                atom.final_state = previous.final_state.clone();
                atom.final_state.form = ConnectionForm::Other;
            } else {
                atom.final_state.category = "動詞".into();
                atom.final_state.entity_class = "动词循环类".into();
            }
        }
        "auxiliary_verb" if kind == "te_connection" => declared_output(previous, atom, kind),
        "classical_conjugation" => {
            ClassicalConjugationExecutor::apply(previous, atom, kind, token, diagnostics, index)
        }
        "insertion" => InsertionExecutor::apply(previous, atom, kind, token, diagnostics, index),
        executor => {
            atom.status = "candidate".into();
            diagnostics.push(format!("unknown_rule_executor:{kind}:{executor}:{index}"));
        }
    }
}


pub(super) fn transition(
    previous: &MorphologyChain,
    next: &ProviderToken,
    context: &Context<'_>,
    source: &[ProviderToken],
) -> Transition {
    let anchor = &source[previous.anchor_morpheme];
    let lexical_stem = previous.morpheme_indices.len() == 1;
    let flags = previous.adverb_capabilities;
    // する资格先于词汇核心及外部来源判定，独立する保留自身动词链。
    if adverb::is_suru(next) && matches!(field(anchor, 0), "副詞" | "形状詞") {
        if lexical_stem {
            return if flags.is_some_and(|f| f.has(Capabilities::SURU)) {
                Transition::Attach(vec!["adverb_suru".into()])
            } else { Transition::Boundary };
        }
        if previous.operators.last().is_some_and(|op| op.kind == "adverb_to") {
            return if flags.is_some_and(|f| f.has(Capabilities::TO_SURU)) {
                Transition::Attach(vec!["adverb_to_suru".into()])
            } else { Transition::Boundary };
        }
    }
    if lexical_stem && flags.is_some_and(|f| f.has(Capabilities::TO_SURU))
        && field(next, 0) == "助詞" && field(next, 1) == "格助詞" && next.surface == "と" {
        return Transition::Attach(vec!["adverb_to".into()]);
    }
    if lexical_stem && field(anchor, 0) == "副詞" && field(next, 4).contains("タリ")
        && !flags.is_some_and(|f| f.has(Capabilities::TARI)) {
        return Transition::Boundary;
    }
    let morph = config::current();
    if let Some((entry, _)) = morph.classical_auxiliary(next) {
        if entry.rule == "classical_nari_copula"
            && previous.final_state.form == ConnectionForm::Continuative
            && previous
                .operators
                .iter()
                .any(|operator| operator.kind == "classical_gotoshi")
        {
            return Transition::Attach(vec!["classical_gotokunari".into()]);
        }
        // 独立成链的「やう（様）」后接文言断定「なり」时，合并识别为「classical_yaunari」。
        if entry.rule == "classical_nari_copula"
            && lexical_stem
            && field(anchor, 0) == "形状詞"
            && field(anchor, 1) == "助動詞語幹"
            && identity(anchor) == "様"
            && matches!(anchor.surface.as_str(), "やう" | "よう")
        {
            return Transition::Attach(vec!["classical_yaunari".into()]);
        }
        // べき后接现代判断词尾时，作为现代规范判断词干参与同一条链。
        if next.surface == "べき"
            && source.get(next.index + 1).is_some_and(|following| {
                field(following, 0) == "助動詞"
                    && matches!(field(following, 4), "助動詞-ダ" | "助動詞-デス")
            })
        {
            return Transition::Attach(vec!["obligation".into()]);
        }
        return Transition::Attach(vec![morph
            .classical_rule_for_input(next, &previous.final_state)
            .unwrap_or(&entry.rule)
            .to_owned()]);
    }
    if let Some(position) = InsertionExecutor::position(previous, next, context, source) {
        return Transition::Insert(position.id);
    }
    if let Some(rules) = IAdjectiveConversionExecutor::continuation(previous, next) {
        return Transition::Attach(rules);
    }
    // 跳过末尾的 insertion 算子（如插入「は」「も」），取真正的实词/助词词尾供接续条件判定。
    let mut last_end = previous.morpheme_range[1];
    for op in previous.operators.iter().rev() {
        if op.executor == "insertion" && op.source_morpheme_range[1] == last_end {
            if op.source_morpheme_range[0] > previous.morpheme_range[0] {
                last_end = op.source_morpheme_range[0];
            } else {
                break;
            }
        } else {
            break;
        }
    }
    let last = &source[last_end - 1];
    let inserted_bytes: usize = source[last_end..previous.morpheme_range[1]]
        .iter()
        .map(|token| token.surface.len())
        .sum();
    let effective_surface = previous
        .surface_form
        .get(..previous.surface_form.len().saturating_sub(inserted_bytes))
        .unwrap_or(&previous.surface_form);
    let following = source.get(next.index + 1);
    let aux_relation = context
        .relation(previous.char_range, next.char_range, &["aux", "cop"])
        .is_some();
    for rule in &morph.config.connections {
        let matched = rule.when.iter().any(|condition| {
            condition.next.matches(next)
                && condition.last.matches(last)
                && condition
                    .following
                    .as_ref()
                    .is_none_or(|pattern| following.is_some_and(|token| pattern.matches(token)))
                && (!condition.at_end || following.is_none())
                && (condition.forms.is_empty()
                    || condition.forms.contains(&previous.final_state.form))
                && (condition.categories.is_empty()
                    || accepts_category(&previous.final_state, &condition.categories))
                && (condition.operators.is_empty()
                    || follows_operator(previous, &condition.operators))
                && (condition.suffixes.is_empty()
                    || condition
                        .suffixes
                        .iter()
                        .any(|suffix| effective_surface.ends_with(suffix)))
                && (!condition.auxiliary_relation || aux_relation)
                && (!condition.functional
                    || field(next, 1).starts_with("非自立")
                    || context.auxiliary(next.char_range)
                    || context.functional_position(next.char_range)
                    || aux_relation)
                && (!condition.sahen
                    || (field(last, 0) == "名詞"
                        && (field(last, 2).contains("サ変")
                            || context
                                .tag(last.char_range)
                                .is_some_and(|tag| tag.contains("サ変")))))
        });
        if !matched {
            continue;
        }
        match rule.action {
            Action::Core => return Transition::Core,
            Action::Stop => return Transition::Boundary,
            Action::Attach => {
                return Transition::Attach(if rule.kinds.is_empty() {
                    semantic(next)
                } else {
                    rule.kinds.clone()
                })
            }
            Action::Support => {
                if let Some(kind) = morph.support_kind(&rule.support_group, next) {
                    return Transition::Support(kind.to_owned());
                }
            }
        }
    }
    Transition::Stop
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{FeatureField, MorphemeToken};
    use crate::morphology::collect_atoms;

    fn mock_provider_token(
        index: usize,
        surface: &str,
        char_range: [usize; 2],
        pos: [&str; 4],
        ctype: &str,
        cform: &str,
        lemma: &str,
    ) -> ProviderToken {
        let vals = [
            pos[0], pos[1], pos[2], pos[3], ctype, cform, "", lemma, surface, "", lemma,
        ];
        let fields = vals
            .iter()
            .enumerate()
            .map(|(i, v)| FeatureField {
                index: i,
                name: format!("f{i}"),
                label: format!("f{i}"),
                raw: (!v.is_empty()).then(|| (*v).to_string()),
                value: (!v.is_empty()).then(|| (*v).to_string()),
            })
            .collect();
        ProviderToken {
            index,
            surface: surface.into(),
            char_range,
            byte_range: char_range,
            lexicon_type: String::new(),
            left_id: 0,
            right_id: 0,
            word_cost: 0,
            total_cost: 0,
            raw_feature: String::new(),
            fields,
        }
    }

    fn to_morpheme(t: &ProviderToken) -> MorphemeToken {
        MorphemeToken {
            id: format!("m{}", t.index),
            source_index: t.index,
            surface: t.surface.clone(),
            char_range: t.char_range,
            pos: std::array::from_fn(|i| t.fields.get(i).and_then(|f| f.value.clone())),
            lemma: t.fields.get(7).and_then(|f| f.value.clone()),
            reading: None,
            query_forms: Vec::new(),
        }
    }

    #[test]
    fn transition_skips_trailing_insertion_for_copula_aru_and_sahen() {
        // 1) 直接构造末尾带 insertion 算子的サ変名词链「勉強 + も(insertion)」，验证 transition 跳过 insertion 命中 sahen。
        let sahen_tokens = vec![
            mock_provider_token(0, "勉強", [0, 2], ["名詞", "普通名詞", "サ変可能", ""], "", "", "勉強"),
            mock_provider_token(1, "も", [2, 3], ["助詞", "係助詞", "", ""], "", "", "も"),
            mock_provider_token(2, "する", [3, 5], ["動詞", "非自立可能", "", ""], "サ行変格", "終止形-一般", "為る"),
        ];
        let sahen_morphs: Vec<MorphemeToken> = sahen_tokens.iter().map(to_morpheme).collect();
        let mut sahen_atoms = collect_atoms(&sahen_tokens, &sahen_morphs).unwrap();
        let mut prev = sahen_atoms.remove(0);
        prev.surface_form.push_str("も");
        prev.morpheme_range = [0, 2];
        prev.char_range = [0, 3];
        prev.morpheme_indices.push(1);
        prev.operators.push(MorphologyOperator {
            operator_id: "morphology:1:insertion".into(),
            kind: "insertion".into(),
            source_morpheme_range: [1, 2],
            char_range: [2, 3],
            input_state: "勉強".into(),
            output_state: "勉強も".into(),
            state_before: prev.final_state.clone(),
            state_after: prev.final_state.clone(),
            normalized_form: Some("も".into()),
            concept_id: String::new(),
            confidence: 1.0,
            evidence: Vec::new(),
            candidates: Vec::new(),
            description: String::new(),
            label: String::new(),
            stage: String::new(),
            executor: "insertion".into(),
            rule_group: String::new(),
            input_category: String::new(),
            output_category: String::new(),
            terminal_mode: "preserve".into(),
            order_rank: 0,
            connection: None,
            resolution_kind: None,
            resolved_sense_id: None,
            sense_scores: Vec::new(),
        });
        let context = Context::with_morphemes(&[], &sahen_morphs);
        let step = transition(&prev, &sahen_tokens[2], &context, &sahen_tokens);
        assert!(
            matches!(step, Transition::Core),
            "跳过末尾 insertion 后サ変名词应能接续 する"
        );

        // 2) Full 档包激活时，端到端验证「静かではある」在插入「は」后正常接续 copula_aru。
        if !readux_pack::is_full_tier_active() {
            return;
        }
        let tokens = vec![
            mock_provider_token(0, "静か", [0, 2], ["形状詞", "一般", "", ""], "", "", "静か"),
            mock_provider_token(1, "で", [2, 3], ["助動詞", "", "", ""], "助動詞-ダ", "連用形-一般", "だ"),
            mock_provider_token(2, "は", [3, 4], ["助詞", "係助詞", "", ""], "", "", "は"),
            mock_provider_token(3, "ある", [4, 6], ["動詞", "非自立可能", "", ""], "五段-ラ行", "終止形-一般", "有る"),
        ];
        let morphs: Vec<MorphemeToken> = tokens.iter().map(to_morpheme).collect();
        let atoms = collect_atoms(&tokens, &morphs).unwrap();
        let artifact = crate::morphology_machine::compose(atoms, &tokens, &morphs, &[]);
        assert_eq!(
            artifact.chains.len(),
            1,
            "静かではある 应合并为单链: {:?}",
            artifact.chains
        );
        let kinds: Vec<&str> = artifact.chains[0]
            .operators
            .iter()
            .map(|op| op.kind.as_str())
            .collect();
        assert!(
            kinds.contains(&"copula_de")
                && kinds.contains(&"insertion")
                && kinds.contains(&"copula_aru"),
            "缺少 copula_aru 接续: {kinds:?}"
        );
    }
}

