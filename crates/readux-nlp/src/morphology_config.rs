//! 活用链配置的类型与词法条件匹配；默认从 `readux-pack` 知识包（`READUX_KNOWLEDGE_PACK` 或内嵌 `packs/free.rkpack`）装载。
use crate::{external::fast_digest, model::ProviderToken, morphology::ConnectionForm};
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    sync::{Arc, OnceLock, RwLock},
};

/// 运行期编译后的活用配置快照，消除对 `'static` 生命周期的静态绑定，支持 `.rkpack` 热装载。
pub struct CompiledMorphology {
    pub config: Config,
    pub digest: String,
    connection_rules_by_operator: BTreeMap<String, String>,
    connection_types_by_operator: BTreeMap<String, String>,
}

impl CompiledMorphology {
    pub fn from_config(config: Config, digest: Option<String>) -> Self {
        let connection_rules_by_operator = config
            .connection_rules
            .iter()
            .flat_map(|(id, rule)| {
                rule.operators
                    .iter()
                    .map(move |kind| (kind.clone(), id.clone()))
            })
            .collect();
        let connection_types_by_operator = config
            .connection_types
            .iter()
            .flat_map(|(category, kinds)| {
                kinds
                    .iter()
                    .map(move |kind| (kind.clone(), category.clone()))
            })
            .collect();
        let digest = digest.unwrap_or_else(|| {
            let mut hasher = crate::external::FastHasher128::new();
            hasher.update_usize(config.operators.len());
            for (k, op) in &config.operators {
                hasher.update_str(k);
                hasher.update_str(&op.concept);
                hasher.update_str(&op.prototype);
            }
            hasher.update_usize(config.connection_rules.len());
            hasher.update_usize(config.adverb_capabilities.len());
            hasher.finish_hex()
        });
        Self {
            config,
            digest,
            connection_rules_by_operator,
            connection_types_by_operator,
        }
    }

    pub fn definition(&self, kind: &str) -> Option<&Operator> {
        self.config.operators.get(kind)
    }

    pub fn rule_metadata(&self, kind: &str) -> Option<&RuleMetadata> {
        self.config.rule_metadata.get(kind)
    }

    pub fn connection_rule(&self, kind: &str) -> Option<(&str, &ConnectionPaths)> {
        let rule_id = self.connection_rules_by_operator.get(kind)?;
        let rule = self.config.connection_rules.get(rule_id)?;
        Some((rule_id.as_str(), rule))
    }

    pub fn connection_type(&self, kind: &str) -> &str {
        self.connection_types_by_operator
            .get(kind)
            .map(String::as_str)
            .unwrap_or("direct")
    }

    pub fn support_kind(&self, group: &str, token: &ProviderToken) -> Option<&str> {
        self.config
            .operators
            .iter()
            .find(|(_, entry)| {
                entry.support.as_ref().is_some_and(|support| {
                    support.group == group
                        && support.bases.iter().any(|base| base == identity(token))
                })
            })
            .map(|(kind, _)| kind.as_str())
    }

    pub fn is_insertion(&self, token: &ProviderToken) -> bool {
        self.config
            .insertion
            .iter()
            .any(|pattern| pattern.matches(token))
    }

    pub fn is_inflection(&self, kind: &str) -> bool {
        self.config
            .intrinsic_features
            .iter()
            .any(|value| value == kind)
    }

    pub fn concept(&self, kind: &str, token: &ProviderToken) -> Option<&str> {
        let entry = self.definition(kind)?;
        entry
            .variants
            .iter()
            .find(|variant| variant.token.matches(token))
            .and_then(|variant| variant.concept.as_deref())
            .or(Some(entry.concept.as_str()))
    }

    pub fn prototype(&self, kind: &str, token: &ProviderToken) -> Option<String> {
        let entry = self.definition(kind)?;
        if let Some(form) = entry.variants.iter().find(|v| v.token.matches(token)) {
            return Some(form.form.clone());
        }
        if entry.token_lemma && !field(token, 7).is_empty() {
            return Some(field(token, 7).into());
        }
        (!entry.prototype.is_empty()).then(|| entry.prototype.clone())
    }

    pub fn display_form(
        &self,
        kind: &str,
        observed_form: &str,
        token: &ProviderToken,
    ) -> Option<String> {
        let entry = self.definition(kind)?;
        if let Some(variant) = entry
            .variants
            .iter()
            .find(|variant| variant.observed_form.as_deref() == Some(observed_form))
        {
            return Some(variant.form.clone());
        }
        entry
            .normalized
            .clone()
            .or_else(|| self.prototype(kind, token))
    }

    pub fn classical_paradigm_form(
        &self,
        token: &ProviderToken,
    ) -> Option<(&ClassicalForm, &'static str)> {
        self.classical_paradigm_match(
            &[identity(token), field(token, 7)],
            &token.surface,
            field(token, 4),
            field(token, 5),
        )
    }

    pub fn classical_paradigm_match(
        &self,
        lemmas: &[&str],
        surface: &str,
        ctype: &str,
        cform: &str,
    ) -> Option<(&ClassicalForm, &'static str)> {
        let form_name = classical_form_name(cform)?;
        self.config.classical_forms.iter().find_map(|entry| {
            lemmas
                .iter()
                .copied()
                .filter(|lemma| !lemma.is_empty())
                .find_map(|lemma| {
                    let stem = lemma.strip_suffix(&entry.lemma_suffix)?;
                    let known_lemma = entry.lemma == lemma
                        || entry.aliases.iter().any(|alias| alias == lemma)
                        || entry.ctype.iter().any(|prefix| ctype.starts_with(prefix));
                    if !known_lemma {
                        return None;
                    }
                    let suffixes = entry.forms.get(form_name)?;
                    suffixes
                        .iter()
                        .any(|suffix| surface == format!("{stem}{suffix}"))
                        .then_some((entry, form_name))
                })
        })
    }

    pub fn classical_auxiliary_form(
        &self,
        lemma: &str,
        surface: &str,
        ctype: &str,
        cform: &str,
    ) -> Option<(&ClassicalAuxiliary, &'static str)> {
        self.config.classical_auxiliaries.iter().find_map(|entry| {
            entry
                .form(lemma, surface, ctype, cform)
                .map(|form| (entry, form))
        })
    }

    pub fn classical_auxiliary(
        &self,
        token: &ProviderToken,
    ) -> Option<(&ClassicalAuxiliary, &'static str)> {
        if field(token, 0) != "助動詞"
            && !(field(token, 0) == "形容詞" && matches!(identity(token), "ごとし" | "如し"))
        {
            return None;
        }
        let lemma = [identity(token), field(token, 7)]
            .into_iter()
            .find(|candidate| {
                !candidate.is_empty()
                    && self.config.classical_auxiliaries.iter().any(|entry| {
                        (entry.lemma == *candidate
                            || entry.aliases.iter().any(|alias| alias == candidate))
                            && (entry.ctype.is_empty()
                                || entry
                                    .ctype
                                    .iter()
                                    .any(|prefix| ctype_matches(field(token, 4), prefix)))
                    })
            })?;
        self.classical_auxiliary_form(&lemma, &token.surface, field(token, 4), field(token, 5))
    }

    pub fn classical_rule_for_input(
        &self,
        token: &ProviderToken,
        state: &crate::morphology::MorphologyState,
    ) -> Option<&str> {
        self.config
            .classical_auxiliaries
            .iter()
            .find(|entry| {
                [identity(token), field(token, 7)].iter().any(|lemma| {
                    entry
                        .form(lemma, &token.surface, field(token, 4), field(token, 5))
                        .is_some()
                }) && classical_accepts(entry, state)
            })
            .map(|entry| entry.rule.as_str())
    }

    pub fn entity_class_for_token(&self, token: &ProviderToken) -> &'static str {
        let pos = field(token, 0);
        let sub = field(token, 1);
        let lemma = identity(token);
        if self.is_insertion(token) {
            return "插入语类";
        }
        if pos == "助詞" {
            return "";
        }
        if matches!(pos, "助動詞") {
            if self.classical_auxiliary(token).is_some() {
                return "文言活用类";
            }
            return match lemma {
                "ない" | "たい" | "らしい" => "イ形容词转换类",
                "そう" | "よう" | "みたい" | "はず" => "ナ形容词判断类",
                "べし" | "ず" | "ぬ" | "ごとし" | "ごとき" => "文言活用类",
                _ => "动词循环类",
            };
        }
        if matches!(pos, "形容詞" | "形状詞") && self.classical_paradigm_form(token).is_some() {
            return "文言活用类";
        }
        if pos == "動詞"
            && (sub.contains("非自立")
                || self.config.operators.values().any(|entry| {
                    entry
                        .support
                        .as_ref()
                        .is_some_and(|support| support.bases.iter().any(|base| base == lemma))
                }))
        {
            return "补助动词类";
        }
        if pos == "形容詞" {
            return "イ形容词转换类";
        }
        if pos == "形状詞" {
            return "ナ形容词判断类";
        }
        if pos == "動詞" {
            return "动词循环类";
        }
        "动词循环类"
    }

    pub fn features(&self, token: &ProviderToken) -> Vec<String> {
        if let Some((entry, _)) = self.classical_auxiliary(token) {
            return vec![entry.rule.clone()];
        }
        let mut kinds = Vec::new();
        for rule in &self.config.features {
            if rule.token.matches(token)
                && !rule.exclude.iter().any(|pattern| pattern.matches(token))
                && !kinds.contains(&rule.kind)
            {
                kinds.push(rule.kind.clone());
            }
        }
        if self.classical_paradigm_form(token).is_some()
            && !kinds.iter().any(|kind| kind == "classical_adjective")
        {
            kinds.push("classical_adjective".into());
        }
        kinds
    }
}

static MORPHOLOGY: OnceLock<RwLock<Arc<CompiledMorphology>>> = OnceLock::new();

fn compile_from_source(json_str: &str) -> Result<CompiledMorphology, String> {
    let parsed: Config =
        serde_json::from_str(json_str).map_err(|e| format!("活用链配置解析失败：{e}"))?;
    let digest = fast_digest(json_str.as_bytes());
    Ok(CompiledMorphology::from_config(parsed, Some(digest)))
}

fn default_compiled_morphology() -> CompiledMorphology {
    let pack = readux_pack::default_knowledge_pack()
        .expect("默认知识包装载失败（请检查 packs/free.rkpack 或 READUX_KNOWLEDGE_PACK）");
    let bytes = pack
        .read_l4_morphology_bytes()
        .expect("默认知识包读取 l4_morphology 段失败");
    let parsed: Config =
        rmp_serde::from_slice(&bytes).expect("默认知识包 l4_morphology MessagePack 解析失败");
    let digest = pack.section_digests().l4_morphology;
    CompiledMorphology::from_config(parsed, (!digest.is_empty()).then_some(digest))
}

/// 获取当前活跃的活用配置快照。
pub fn current() -> Arc<CompiledMorphology> {
    let lock = MORPHOLOGY.get_or_init(|| RwLock::new(Arc::new(default_compiled_morphology())));
    Arc::clone(&lock.read().unwrap())
}

/// 预编译但尚未写入全局槽位的活用配置，供多段知识包原子热装载使用。
pub struct PreparedMorphology(Arc<CompiledMorphology>);

/// 从 MessagePack 字节流预解析并编译活用链配置（不修改全局状态）。
pub fn prepare_morphology_from_msgpack(
    bytes: &[u8],
    digest: Option<String>,
) -> Result<PreparedMorphology, String> {
    let parsed: Config =
        rmp_serde::from_slice(bytes).map_err(|e| format!("活用链 MessagePack 解析失败：{e}"))?;
    let effective_digest = digest.unwrap_or_else(|| fast_digest(bytes));
    Ok(PreparedMorphology(Arc::new(CompiledMorphology::from_config(
        parsed,
        Some(effective_digest),
    ))))
}

/// 原子提交预编译的活用配置至全局槽位（不可失败）。
pub fn commit_prepared_morphology(prepared: PreparedMorphology) -> String {
    let compiled = prepared.0;
    let out_digest = compiled.digest.clone();
    let mut initialized = false;
    let lock = MORPHOLOGY.get_or_init(|| {
        initialized = true;
        RwLock::new(Arc::clone(&compiled))
    });
    if !initialized {
        *lock.write().unwrap_or_else(|e| e.into_inner()) = compiled;
    }
    out_digest
}

/// 安装已反序列化的活用链配置对象（供 `readux-pack` 运行期装载）。
pub fn install_morphology_config(config: Config, digest: Option<String>) -> String {
    commit_prepared_morphology(PreparedMorphology(Arc::new(CompiledMorphology::from_config(
        config, digest,
    ))))
}

/// 从 JSON 字符串热装载活用链配置。
pub fn reload_morphology_from_str(json_str: &str) -> Result<String, String> {
    let compiled = Arc::new(compile_from_source(json_str)?);
    Ok(commit_prepared_morphology(PreparedMorphology(compiled)))
}

/// 从 MessagePack 字节流热装载活用链配置（`.rkpack` `l4_morphology` 段入口）。
pub fn reload_morphology_from_msgpack(
    bytes: &[u8],
    digest: Option<String>,
) -> Result<String, String> {
    let prepared = prepare_morphology_from_msgpack(bytes, digest)?;
    Ok(commit_prepared_morphology(prepared))
}

/// 返回当前活跃 L4 活用配置的内容摘要（纳入 Layer B1 与 B2 缓存键）。
pub fn l4_config_digest() -> String {
    current().digest.clone()
}

#[derive(Deserialize)]
#[serde(default)]
pub struct Config {
    pub adverb_capabilities: BTreeMap<String, crate::adverb::LexemeCapabilities>,
    pub schema: ConfigSchema,
    pub intrinsic_features: Vec<String>,
    pub operators: BTreeMap<String, Operator>,
    pub rule_metadata: BTreeMap<String, RuleMetadata>,
    pub entity_classes: BTreeMap<String, EntityClass>,
    pub rule_tree: Vec<RuleTreeNode>,
    pub features: Vec<FeatureRule>,
    pub connections: Vec<ConnectionRule>,
    pub sequences: Vec<Sequence>,
    pub predicate_links: Vec<PredicateLink>,
    pub forms: Vec<FormRule>,
    pub insertion: Vec<TokenPattern>,
    pub insertion_positions: Vec<InsertionPosition>,
    pub presentation: serde_json::Value,
    pub connection_rules: BTreeMap<String, ConnectionPaths>,
    pub connection_types: BTreeMap<String, Vec<String>>,
    pub input_recoveries: Vec<InputRecovery>,
    pub max_auxiliary_depth: usize,
    pub classical_forms: Vec<ClassicalForm>,
    pub classical_auxiliaries: Vec<ClassicalAuxiliary>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            adverb_capabilities: BTreeMap::new(),
            schema: ConfigSchema::V1,
            intrinsic_features: Vec::new(),
            operators: BTreeMap::new(),
            rule_metadata: BTreeMap::new(),
            entity_classes: BTreeMap::new(),
            rule_tree: Vec::new(),
            features: Vec::new(),
            connections: Vec::new(),
            sequences: Vec::new(),
            predicate_links: Vec::new(),
            forms: Vec::new(),
            insertion: Vec::new(),
            insertion_positions: Vec::new(),
            presentation: serde_json::Value::Null,
            connection_rules: BTreeMap::new(),
            connection_types: BTreeMap::new(),
            input_recoveries: Vec::new(),
            max_auxiliary_depth: 6,
            classical_forms: Vec::new(),
            classical_auxiliaries: Vec::new(),
        }
    }
}

#[derive(Default, Deserialize)]
pub enum ConfigSchema {
    #[default]
    #[serde(rename = "readux.morphology-config.v1")]
    V1,
}

/// 接续路径同时用于识别与词条图示；显示字段不参与匹配。
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct ConnectionPaths {
    pub label: String,
    pub operators: Vec<String>,
    pub paths: Vec<ConnectionPath>,
    pub scope: String,
    pub source: String,
    pub ctype_mode: CTypeMatch,
}

#[derive(Clone, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CTypeMatch {
    #[default]
    Prefix,
    ClassicalPrefix,
}

impl ConnectionPaths {
    pub fn matches_ctype(&self, actual: &str, prefix: &str) -> bool {
        match self.ctype_mode {
            CTypeMatch::Prefix => actual.starts_with(prefix),
            CTypeMatch::ClassicalPrefix => ctype_matches(actual, prefix),
        }
    }
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct ConnectionPath {
    /// 前接词干必须具备的副词接续资格。
    pub capabilities: u8,
    pub id: String,
    pub group: String,
    pub label: String,
    pub steps: Vec<String>,
    /// て／で连接器分支标记，供展示层替代从 steps 末项推断。
    pub branch: Option<String>,
    pub categories: Vec<String>,
    pub forms: Vec<ConnectionForm>,
    pub ctypes: Vec<String>,
    pub exclude_ctypes: Vec<String>,
    pub cform_contains: Vec<String>,
    pub exclude_cform_contains: Vec<String>,
    pub previous_operators: Vec<String>,
    pub exclude_previous_operators: Vec<String>,
    /// 新增的词类分组保留名词谓语身份，判断兼容路径沿用原条件。
    pub exact_category: bool,
    pub evidence: Vec<String>,
    pub next: TokenPattern,
    /// 从当前词条向前读取声明数量的连续语素。
    pub predecessors: Vec<TokenPattern>,
    /// 当前路径经由连接器，复用该连接器中列出的前接路径。
    pub connector: Option<String>,
    pub connector_paths: Vec<String>,
    /// 核对当前词条之后紧邻的语素，用于区分后续接续用途。
    pub following: Option<TokenPattern>,
    pub exclude_following: Option<TokenPattern>,
    /// 标记为仅用于内部切分／语境兜底的兼容路径，不在学习者接续树中主动展示。
    pub internal: bool,
    /// 路径预置例句（内置保留供后续使用，暂不在正式阅读界面展示）。
    pub examples: Vec<String>,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct InputRecovery {
    pub id: String,
    pub previous: TokenPattern,
    pub next: TokenPattern,
    pub following: Vec<TokenPattern>,
    pub lemma: String,
    pub reading: String,
    pub surface_reading: String,
    pub ctype: String,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct ClassicalForm {
    pub lemma: String,
    pub aliases: Vec<String>,
    pub lemma_suffix: String,
    pub ctype: Vec<String>,
    pub class_name: String,
    pub forms: BTreeMap<String, Vec<String>>,
    pub connection: Vec<String>,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct ClassicalAuxiliary {
    pub lemma: String,
    pub aliases: Vec<String>,
    pub rule: String,
    pub class_name: String,
    pub ctype: Vec<String>,
    pub forms: BTreeMap<String, Vec<String>>,
    pub connection: Vec<String>,
    pub inputs: Vec<ClassicalInput>,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct ClassicalInput {
    pub categories: Vec<String>,
    pub forms: Vec<ConnectionForm>,
    pub ctype: Vec<String>,
    pub exclude_ctype: Vec<String>,
}

impl ClassicalAuxiliary {
    pub fn form(
        &self,
        lemma: &str,
        surface: &str,
        ctype: &str,
        cform: &str,
    ) -> Option<&'static str> {
        let form = classical_form_name(cform)?;
        ((self.ctype.is_empty() || self.ctype.iter().any(|prefix| ctype_matches(ctype, prefix)))
            && (self.lemma == lemma || self.aliases.iter().any(|alias| alias == lemma))
            && self.forms.get(form)?.iter().any(|value| value == surface))
        .then_some(form)
    }
}

fn ctype_matches(actual: &str, prefix: &str) -> bool {
    actual.starts_with(prefix)
        || actual
            .strip_prefix("文語")
            .is_some_and(|normalized| normalized.starts_with(prefix))
        || prefix
            .strip_prefix("文語")
            .is_some_and(|normalized| actual.starts_with(normalized))
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct RuleMetadata {
    pub stage: String,
    pub executor: String,
    pub rule_group: String,
    pub input_label: String,
    pub input_category_mode: InputCategoryMode,
    pub output_category: String,
    pub output_form: Option<ConnectionForm>,
    pub preserve_state: bool,
    pub terminal_mode: String,
    pub order_rank: i32,
    pub input_categories: Vec<String>,
    pub input_forms: Vec<ConnectionForm>,
    pub exclude_input_ctypes: Vec<String>,
}

#[derive(Clone, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InputCategoryMode {
    #[default]
    Any,
    Exact,
    JudgementCompatible,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct EntityClass {
    pub label: String,
    pub executor: String,
    pub summary: String,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct RuleTreeNode {
    pub id: String,
    pub label: String,
    pub summary: String,
    pub input_examples: Vec<String>,
    pub output: String,
    pub children: Vec<RuleTreeNode>,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Operator {
    pub label: String,
    pub title: String,
    pub concept: String,
    pub prototype: String,
    pub display_forms: Vec<String>,
    pub variants: Vec<PrototypeVariant>,
    pub token_lemma: bool,
    pub normalized: Option<String>,
    pub candidates: Vec<String>,
    pub support: Option<Support>,
    pub compound_candidate: bool,
    pub connector: Option<String>,
    pub connector_alternatives: Vec<String>,
    pub display_suffix: Option<String>,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct PrototypeVariant {
    pub token: TokenPattern,
    pub form: String,
    pub observed_form: Option<String>,
    pub concept: Option<String>,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Support {
    pub group: String,
    pub bases: Vec<String>,
    pub expanded: Option<[String; 2]>,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct InsertionPosition {
    pub id: String,
    pub connector: String,
    pub support_group: String,
    pub categories: Vec<String>,
    pub forms: Vec<ConnectionForm>,
    pub bases: Vec<String>,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct TokenPattern {
    pub equals: BTreeMap<TokenField, Vec<String>>,
    pub starts_with: BTreeMap<TokenField, Vec<String>>,
    pub contains: BTreeMap<TokenField, Vec<String>>,
}

#[derive(Clone, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
pub enum TokenField {
    #[serde(rename = "pos")]
    Pos,
    #[serde(rename = "sub")]
    Sub,
    #[serde(rename = "detail")]
    Detail,
    #[serde(rename = "ctype")]
    CType,
    #[serde(rename = "cform")]
    CForm,
    #[serde(rename = "lemma")]
    Lemma,
    #[serde(rename = "base")]
    Base,
    #[serde(rename = "surface")]
    Surface,
}

pub fn field(token: &ProviderToken, index: usize) -> &str {
    token
        .fields
        .get(index)
        .and_then(|f| f.value.as_deref())
        .unwrap_or("")
}

pub fn identity(token: &ProviderToken) -> &str {
    let base = field(token, 10);
    if base.is_empty() {
        field(token, 7)
    } else {
        base
    }
}

pub fn support_kind(group: &str, token: &ProviderToken) -> Option<String> {
    current().support_kind(group, token).map(str::to_owned)
}

pub fn is_insertion(token: &ProviderToken) -> bool {
    current().is_insertion(token)
}

impl TokenField {
    fn value<'a>(&self, token: &'a ProviderToken) -> &'a str {
        match self {
            Self::Pos => field(token, 0),
            Self::Sub => field(token, 1),
            Self::Detail => field(token, 2),
            Self::CType => field(token, 4),
            Self::CForm => field(token, 5),
            Self::Lemma => field(token, 7),
            Self::Base => identity(token),
            Self::Surface => &token.surface,
        }
    }
}

impl TokenPattern {
    pub fn matches(&self, token: &ProviderToken) -> bool {
        self.equals
            .iter()
            .all(|(f, values)| values.iter().any(|v| f.value(token) == v))
            && self
                .starts_with
                .iter()
                .all(|(f, values)| values.iter().any(|v| f.value(token).starts_with(v)))
            && self
                .contains
                .iter()
                .all(|(f, values)| values.iter().any(|v| f.value(token).contains(v)))
    }
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct FeatureRule {
    pub kind: String,
    pub token: TokenPattern,
    pub exclude: Vec<TokenPattern>,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct FormRule {
    pub prefixes: Vec<String>,
    pub form: ConnectionForm,
}

#[derive(Clone, Deserialize)]
pub struct ConnectionRule {
    pub action: Action,
    #[serde(default)]
    pub kinds: Vec<String>,
    #[serde(default)]
    pub support_group: String,
    #[serde(default)]
    pub when: Vec<ConnectionCondition>,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Core,
    Attach,
    Support,
    Stop,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct ConnectionCondition {
    pub next: TokenPattern,
    pub last: TokenPattern,
    pub following: Option<TokenPattern>,
    pub at_end: bool,
    pub forms: Vec<ConnectionForm>,
    pub categories: Vec<String>,
    pub operators: Vec<String>,
    pub suffixes: Vec<String>,
    pub functional: bool,
    pub auxiliary_relation: bool,
    pub sahen: bool,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Sequence {
    pub kind: String,
    pub tokens: Vec<TokenPattern>,
    pub head: usize,
    pub forms: Vec<ConnectionForm>,
    pub categories: Vec<String>,
    pub operators: Vec<String>,
    pub terminal_only: bool,
    pub exclude_following: Option<TokenPattern>,
    pub phenomena: Vec<String>,
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct PredicateLink {
    pub prefix: String,
    pub next: TokenPattern,
    pub kind: String,
    pub required_operators: Vec<String>,
}

pub fn concept(kind: &str, token: &ProviderToken) -> Option<String> {
    current().concept(kind, token).map(str::to_owned)
}

impl Operator {
    pub fn accepts_connector(&self, kind: &str) -> bool {
        self.connector.as_deref() == Some(kind)
            || self
                .connector_alternatives
                .iter()
                .any(|alternative| alternative == kind)
    }
}

pub fn classical_form_name(cform: &str) -> Option<&'static str> {
    [
        ("未然形", "未然形"),
        ("連用形", "連用形"),
        ("終止形", "終止形"),
        ("連体形", "連体形"),
        ("已然形", "已然形"),
        ("仮定形", "已然形"),
        ("命令形", "命令形"),
        ("基本形", "終止形"),
    ]
    .into_iter()
    .find_map(|(prefix, form)| cform.starts_with(prefix).then_some(form))
}

pub fn classical_connection_form(cform: &str) -> Option<ConnectionForm> {
    Some(match classical_form_name(cform)? {
        "未然形" => ConnectionForm::Irrealis,
        "連用形" => ConnectionForm::Continuative,
        "終止形" => ConnectionForm::Terminal,
        "連体形" => ConnectionForm::Attributive,
        "已然形" => ConnectionForm::Conditional,
        "命令形" => ConnectionForm::Imperative,
        _ => return None,
    })
}

pub fn classical_accepts(
    entry: &ClassicalAuxiliary,
    state: &crate::morphology::MorphologyState,
) -> bool {
    entry.inputs.iter().any(|input| {
        input.categories.contains(&state.category)
            && input.forms.contains(&state.form)
            && (input.ctype.is_empty()
                || input
                    .ctype
                    .iter()
                    .any(|prefix| ctype_matches(&state.conjugation_type, prefix)))
            && !input
                .exclude_ctype
                .iter()
                .any(|prefix| ctype_matches(&state.conjugation_type, prefix))
    })
}

/// 将来源 token 映射到六类实体。阶段和优先级不参与此判断。
pub fn entity_class_for_token(token: &ProviderToken) -> &'static str {
    current().entity_class_for_token(token)
}

pub fn is_inflection(kind: &str) -> bool {
    current().is_inflection(kind)
}

pub fn prototype(kind: &str, token: &ProviderToken) -> Option<String> {
    current().prototype(kind, token)
}

pub fn display_form(kind: &str, observed_form: &str, token: &ProviderToken) -> Option<String> {
    current().display_form(kind, observed_form, token)
}

pub fn features(token: &ProviderToken) -> Vec<String> {
    current().features(token)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn references_resolve_within_the_single_configuration() {
        let morph = current();
        let cfg = &morph.config;
        if cfg.operators.contains_key("insertion") {
            assert!(!cfg.insertion.is_empty());
            assert!(!cfg.insertion_positions.is_empty());
        }
        for position in &cfg.insertion_positions {
            assert!(!position.id.is_empty());
            if position.connector.is_empty() {
                assert!(!position.categories.is_empty(), "{}", position.id);
                assert!(!position.forms.is_empty(), "{}", position.id);
                assert!(!position.bases.is_empty(), "{}", position.id);
            } else {
                assert_eq!(
                    cfg.rule_metadata[&position.connector].executor, "auxiliary_verb",
                    "{}",
                    position.id
                );
                assert!(cfg.operators.values().any(|operator| operator
                    .support
                    .as_ref()
                    .is_some_and(|support| support.group == position.support_group)));
            }
        }
        for sequence in &cfg.sequences {
            assert!(
                sequence.head < sequence.tokens.len(),
                "{} 的序列核心越界",
                sequence.kind
            );
        }
        for entry in &cfg.classical_auxiliaries {
            assert!(
                !entry.forms.is_empty() && !entry.inputs.is_empty(),
                "{}",
                entry.rule
            );
            assert_eq!(
                cfg.rule_metadata[&entry.rule].executor,
                "classical_conjugation"
            );
            assert!(cfg.operators[&entry.rule]
                .concept
                .starts_with("grammar.classical."));
        }
        for rule in &cfg.features {
            assert!(cfg.operators.contains_key(&rule.kind), "{}", rule.kind);
        }
        for rule in &cfg.connections {
            assert!(!rule.when.is_empty());
            for kind in &rule.kinds {
                assert!(cfg.operators.contains_key(kind), "{kind}");
            }
            if matches!(rule.action, Action::Support) {
                assert!(cfg.operators.iter().any(|(kind, entry)| {
                    entry
                        .support
                        .as_ref()
                        .is_some_and(|support| support.group == rule.support_group)
                        && cfg.rule_metadata[kind].executor == "auxiliary_verb"
                }));
            }
        }
        for entry in cfg.operators.values() {
            assert!(!entry.title.is_empty() && !entry.concept.is_empty());
            if let Some(connector) = &entry.connector {
                assert!(cfg.operators.contains_key(connector));
            }
            for variant in &entry.variants {
                assert!(!variant.form.is_empty());
            }
        }
        for (kind, entry) in &cfg.operators {
            if entry.support.is_some() {
                assert_eq!(
                    cfg.rule_metadata[kind].executor, "auxiliary_verb",
                    "{kind}"
                );
            }
        }
        assert!(!cfg.intrinsic_features.is_empty());
        for (kind, metadata) in &cfg.rule_metadata {
            assert!(!metadata.stage.is_empty(), "{kind} 缺少阶段");
            assert!(!metadata.executor.is_empty(), "{kind} 缺少执行器");
            assert!(
                matches!(
                    metadata.executor.as_str(),
                    "verb_cycle"
                        | "i_adjective_conversion"
                        | "verb_cycle+i_adjective_conversion"
                        | "na_adjective_judgement"
                        | "nominalization"
                        | "auxiliary_verb"
                        | "classical_conjugation"
                        | "insertion"
                        | "adverbial_predicate"
                ),
                "{kind} 使用未知执行器 {}",
                metadata.executor
            );
        }
        assert_eq!(
            cfg
                .rule_metadata
                .get("nominalization")
                .map(|metadata| metadata.executor.as_str()),
            Some("nominalization")
        );
        let tree_labels = cfg
            .rule_tree
            .iter()
            .map(|node| node.label.as_str())
            .collect::<Vec<_>>();
        assert_eq!(
            tree_labels,
            vec![
                "动词循环类",
                "补助动词类",
                "插入语类",
                "ナ形容词判断类",
                "イ形容词转换类",
                "文言活用类",
            ]
        );
        for label in ["ナ形容词判断类", "イ形容词转换类", "文言活用类"] {
            let node = cfg
                .rule_tree
                .iter()
                .find(|node| node.label == label)
                .unwrap();
            assert!(
                (2..=3).contains(&node.children.len()),
                "{label} 的规则树分支应保持可读规模"
            );
            assert!(node.children.iter().all(|child| !child.label.is_empty()));
        }
        if !readux_pack::is_full_tier_active() {
            return;
        }
        for kind in [
            "excessive",
            "inceptive",
            "continuative_aspect",
            "terminative",
            "iterative_aspect",
            "inchoative",
            "corrective",
            "incomplete",
            "completion",
            "reluctance",
            "failure",
            "missed_opportunity",
        ] {
            let metadata = cfg.rule_metadata.get(kind).unwrap();
            assert_eq!(
                metadata.executor, "auxiliary_verb",
                "{kind} 应由补助动词执行器处理"
            );
            assert_eq!(metadata.stage, "te_support", "{kind} 应位于补助层");
            assert!(
                !metadata.rule_group.is_empty() && metadata.rule_group != "连用形补助",
                "{kind} 应使用细化后的教育文法分组"
            );
            assert_eq!(
                cfg.operators.get(kind).unwrap().concept,
                format!(
                    "grammar.auxiliary.{}",
                    match kind {
                        "excessive" => "sugiru",
                        "inceptive" => "hajimeru",
                        "continuative_aspect" => "tsuzukeru",
                        "terminative" => "owaru",
                        "iterative_aspect" => "makuru",
                        "inchoative" => "dasu",
                        "corrective" => "naosu",
                        "incomplete" => "kakeru",
                        "completion" => "kiru",
                        "reluctance" => "kaneru",
                        "failure" => "sokonau",
                        "missed_opportunity" => "sobireru",
                        _ => unreachable!(),
                    }
                )
            );
        }
        for kind in [
            "te_connection",
            "te_hoshii",
            "te_goran",
            "te_miseru",
            "te_tamaranai",
            "te_naranai",
            "te_yamanai",
        ] {
            assert_ne!(
                cfg.operators.get(kind).unwrap().concept,
                "morphology.chain",
                "{kind} 不应继续使用通用活用链概念"
            );
            assert_eq!(
                cfg.rule_metadata.get(kind).unwrap().executor,
                "auxiliary_verb",
                "{kind} 应由补助动词执行器处理"
            );
        }

        for (kind, concept) in [
            ("desire_outward", "grammar.modality.tagaru"),
            ("copula_aru", "grammar.copula.de_aru"),
            ("nominalization", "grammar.functional.sa"),
            ("ba_connection", "grammar.particle.ba"),
            ("tara_condition", "grammar.conditional.tara"),
            ("nagara_connection", "grammar.connective.nagara"),
            ("tsutsu_connection", "grammar.connective.tsutsu"),
            ("concessive_connection", "grammar.classical.do"),
            ("prohibitive", "grammar.sentence_particle.na"),
            ("enumerative", "grammar.connective.tari"),
            ("insertion", "grammar.morphology.insertion"),
            ("exemplification", "grammar.connective.toka"),
            ("degree", "grammar.particle.kurai"),
            ("imperative", "morphology.form.imperative"),
            ("ga_connection", "grammar.connective.ga"),
            ("node_connection", "grammar.connective.node"),
            ("negative_de", "grammar.connective.naide"),
            (
                "prohibition_tewa_condition_naru",
                "grammar.prohibition.tewa_naranai",
            ),
            (
                "prohibition_tewa_condition_ikeru",
                "grammar.prohibition.tewa_ikenai",
            ),
            (
                "prohibition_tewa_condition_dame",
                "grammar.prohibition.tewa_dame",
            ),
        ] {
            assert_eq!(cfg.operators[kind].concept, concept, "{kind}");
            assert_ne!(cfg.operators[kind].concept, "morphology.chain");
        }
    }

    #[test]
    fn classifies_only_declared_particles_as_insertion_entities() {
        if !readux_pack::is_full_tier_active() {
            return;
        }
        let mut values = vec![None; crate::model::FIELD_NAMES.len()];
        let set = |values: &mut Vec<Option<String>>, name: &str, value: &str| {
            let index = crate::model::FIELD_NAMES
                .iter()
                .position(|item| *item == name)
                .unwrap();
            values[index] = Some(value.into());
        };
        set(&mut values, "pos1", "助詞");
        set(&mut values, "pos2", "接続助詞");
        set(&mut values, "lemma", "て");
        set(&mut values, "orthBase", "て");
        let mut token = ProviderToken {
            index: 0,
            surface: "て".into(),
            char_range: [0, 1],
            byte_range: [0, 3],
            lexicon_type: "test".into(),
            left_id: 0,
            right_id: 0,
            word_cost: 0,
            total_cost: 0,
            raw_feature: String::new(),
            fields: values
                .into_iter()
                .enumerate()
                .map(|(index, value)| crate::model::FeatureField {
                    index,
                    name: crate::model::FIELD_NAMES[index].into(),
                    label: crate::model::FIELD_LABELS[index].into(),
                    raw: value.clone(),
                    value,
                })
                .collect(),
        };
        assert_eq!(entity_class_for_token(&token), "");

        for (lemma, sub, expected_concept) in [
            ("は", "係助詞", "grammar.particle.wa"),
            ("も", "係助詞", "grammar.particle.mo"),
            ("さえ", "副助詞", "grammar.particle.sae"),
            ("こそ", "係助詞", "grammar.particle.koso"),
            ("だけ", "副助詞", "grammar.particle.dake"),
            ("まで", "副助詞", "grammar.particle.made"),
            ("しか", "副助詞", "grammar.particle.shika"),
            ("すら", "副助詞", "grammar.particle.sura"),
            ("なんて", "副助詞", "grammar.particle.nante"),
            ("など", "副助詞", "grammar.particle.nado"),
            ("とか", "副助詞", "grammar.particle.toka"),
        ] {
            token.fields[1].value = Some(sub.into());
            token.fields[7].value = Some(lemma.into());
            token.fields[10].value = Some(lemma.into());
            token.surface = lemma.into();
            assert!(is_insertion(&token), "{lemma}");
            assert_eq!(entity_class_for_token(&token), "插入语类", "{lemma}");
            assert_eq!(concept("insertion", &token).as_deref(), Some(expected_concept), "{lemma}");
        }

        token.fields[1].value = Some("格助詞".into());
        token.fields[7].value = Some("に".into());
        token.fields[10].value = Some("に".into());
        token.surface = "に".into();
        assert!(!is_insertion(&token));
        assert_eq!(entity_class_for_token(&token), "");

        token.fields[7].value = Some("は".into());
        token.fields[10].value = Some("は".into());
        token.surface = "は".into();
        assert!(!is_insertion(&token));
        assert_eq!(entity_class_for_token(&token), "");
    }
}
