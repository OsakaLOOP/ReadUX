//! L7 语言分析模块：词元基础语法身份、接辞与复合构词、语法文节、句法小句、词组范围、修饰并列及基础格关系。
pub mod bunsetsu;
pub mod clause;
pub mod identity;
pub mod structure;
pub mod word_formation;

use crate::{
    model::{MorphemeToken, ProviderToken},
    morphology::MorphologyArtifact,
    source_alignment::SourceAlignmentIndex,
};
use serde::{Deserialize, Serialize};

pub const SCHEMA: &str = "readux.phrase-artifact.v1";
/// L7 分句、文节合并、名词化从句与修饰范围展开的算法修订号，供分析缓存失效校验使用。
pub const ALGORITHM_REVISION: u32 = 8;

/// 判断表面形是否为连体同位引述形式（という／といった 及其汉字异体）。
pub(crate) fn is_toiu_appositive_surface(surface: &str) -> bool {
    matches!(
        surface,
        "といった"
            | "という"
            | "と云う"
            | "と云った"
            | "と言う"
            | "と言った"
            | "と謂う"
            | "と謂った"
    )
}

/// 判断指定位置「と」是否属于代词词汇化情态副词「〜となく／〜となしに」（如「何となく」「それとなく」「どことなく」「なんとなしに」）。
/// 不覆盖「幾世となく」「何年となく」等数量限度表达。
pub(crate) fn is_lexicalized_pronoun_to_naku(
    morphemes: &[MorphemeToken],
    to_idx: usize,
) -> bool {
    let Some(to) = morphemes.get(to_idx) else {
        return false;
    };
    if to_idx == 0 || to.surface != "と" || to.pos[0].as_deref() != Some("助詞") {
        return false;
    }
    let prev = &morphemes[to_idx - 1];
    let Some(next) = morphemes.get(to_idx + 1) else {
        return false;
    };
    if prev.char_range[1] != to.char_range[0] || to.char_range[1] != next.char_range[0] {
        return false;
    }
    if prev.pos[0].as_deref() != Some("代名詞")
        || !matches!(
            prev.surface.as_str(),
            "何" | "なに" | "なん" | "それ" | "其れ" | "どこ" | "何処" | "いつ" | "何時" | "誰" | "だれ" | "どれ"
        )
    {
        return false;
    }
    let next_lem = next.lemma.as_deref().unwrap_or("");
    if next.surface == "なく" && matches!(next_lem, "ない" | "無い") {
        return true;
    }
    next.surface == "なし"
        && matches!(next_lem, "ない" | "無い" | "無し")
        && morphemes
            .get(to_idx + 2)
            .is_some_and(|n2| next.char_range[1] == n2.char_range[0] && n2.surface == "に")
}

/// 判断指定位置「と」是否为训读「一(ひと)〜」送假名（如「一と月」「一と通り」「一と口」「一と息」「一としきり」）。
/// 排除「一と二」（数词并列）及「一と書く／一と言う／一とする／一と同様」等真实格助词与比较表达。
pub(crate) fn is_kunyomi_ichito_okurigana(
    morphemes: &[MorphemeToken],
    to_idx: usize,
    source_tokens: Option<&[ProviderToken]>,
) -> bool {
    let Some(to) = morphemes.get(to_idx) else {
        return false;
    };
    if to_idx == 0 || to.surface != "と" || to.pos[0].as_deref() != Some("助詞") {
        return false;
    }
    let prev = &morphemes[to_idx - 1];
    let Some(next) = morphemes.get(to_idx + 1) else {
        return false;
    };
    if prev.char_range[1] != to.char_range[0] || to.char_range[1] != next.char_range[0] {
        return false;
    }
    if prev.surface != "一"
        || prev.pos[0].as_deref() != Some("名詞")
        || prev.pos[1].as_deref() != Some("数詞")
    {
        return false;
    }
    let next_pos0 = next.pos[0].as_deref().unwrap_or("");
    let next_pos1 = next.pos[1].as_deref().unwrap_or("");
    let next_lem = next.lemma.as_deref().unwrap_or(next.surface.as_str());
    match next_pos0 {
        "名詞" => {
            next_pos1 == "普通名詞"
                && !matches!(
                    next_lem,
                    "違い" | "同様" | "反対" | "逆" | "一緒" | "別" | "比較" | "一致" | "相違"
                )
        }
        "副詞" => matches!(next.surface.as_str(), "しきり" | "まず"),
        "動詞" => {
            if matches!(
                next_lem,
                "言う"
                    | "いう"
                    | "云う"
                    | "謂う"
                    | "書く"
                    | "読む"
                    | "呼ぶ"
                    | "称する"
                    | "思う"
                    | "感じる"
                    | "知る"
                    | "聞く"
                    | "見る"
                    | "する"
                    | "為る"
                    | "なる"
                    | "成る"
                    | "違う"
                    | "異なる"
                    | "似る"
                    | "比べる"
                    | "決める"
                    | "定める"
                    | "みなす"
                    | "見なす"
                    | "見做す"
            ) {
                return false;
            }
            if next.surface == next_lem || next.surface.ends_with(['っ', 'ん']) {
                return false;
            }
            if let Some(tok) = source_tokens.and_then(|st| st.get(to_idx + 1)) {
                let cform = tok.fields.get(5).and_then(|f| f.value.as_deref()).unwrap_or("");
                if !cform.starts_with("連用形") || cform.contains("音便") {
                    return false;
                }
            } else if morphemes.get(to_idx + 2).is_some_and(|n2| {
                next.char_range[1] == n2.char_range[0]
                    && matches!(n2.surface.as_str(), "た" | "だ" | "て" | "で" | "ない" | "ます")
            }) {
                return false;
            }
            true
        }
        _ => false,
    }
}

/// 判断表面形是否为连体复合助词或「格助词＋の」连体形式（不包含单格助词「の」与同位「という/といった」）。
pub(crate) fn is_adnominal_compound_case_surface(surface: &str) -> bool {
    matches!(
        surface,
        "における"
            | "による"
            | "に対する"
            | "にたいする"
            | "に関する"
            | "にかんする"
            | "を通じた"
            | "を通した"
            | "をめぐる"
            | "を巡る"
            | "としての"
            | "についての"
            | "にあたっての"
            | "に当たっての"
            | "に対しての"
            | "にたいしての"
            | "においての"
            | "によっての"
            | "にとっての"
            | "をめぐっての"
            | "を通じての"
            | "を通しての"
            | "にわたっての"
            | "との"
            | "への"
            | "からの"
            | "までの"
            | "での"
            | "よりの"
    )
}

pub(crate) const QUOTE_SPEECH_PREDICATE_LEMMAS: &[&str] = &[
    "言う", "いう", "話す", "はなす", "語る", "述べる", "伝える", "答える", "尋ねる", "聞く",
    "叫ぶ", "呟く", "つぶやく", "囁く", "口走る", "思う", "おもう", "考える", "かんがえる",
    "感じる", "気づく", "気付く", "知る", "信じる", "判断", "発表", "主張", "説明", "報告",
    "指摘", "確認", "認める", "限る", "見える", "聞こえる", "安心", "浮かれる", "笑う", "怒る",
    "驚く", "慌てる", "頷く", "称する", "呼ぶ", "名付ける", "自白", "朗吟", "記す", "書く",
    "論断", "断念", "心得る", "評する",
];

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum AnalysisStatus {
    #[default]
    Observed,
    Candidate,
    Pending,
}

/// 对齐 Universal Dependencies (UPOS) 的句法主词类体系。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum UdPos {
    Noun,
    Propn,
    Pron,
    Num,
    Verb,
    Adj,
    Adv,
    Det,
    Adp,
    Sconj,
    Cconj,
    Aux,
    Part,
    Punct,
    Intj,
    Sym,
}

impl UdPos {
    pub fn from_str_tag(value: &str) -> Option<Self> {
        match value {
            "NOUN" => Some(Self::Noun),
            "PROPN" => Some(Self::Propn),
            "PRON" => Some(Self::Pron),
            "NUM" => Some(Self::Num),
            "VERB" => Some(Self::Verb),
            "ADJ" => Some(Self::Adj),
            "ADV" => Some(Self::Adv),
            "DET" => Some(Self::Det),
            "ADP" => Some(Self::Adp),
            "SCONJ" => Some(Self::Sconj),
            "CCONJ" => Some(Self::Cconj),
            "AUX" => Some(Self::Aux),
            "PART" => Some(Self::Part),
            "PUNCT" => Some(Self::Punct),
            "INTJ" => Some(Self::Intj),
            "SYM" => Some(Self::Sym),
            _ => None,
        }
    }

    /// 映射到兼容 UniDic 词典查询与旧版接口的大类标签。
    pub fn to_unidic_pos_major(self, subkind: Option<&str>) -> &'static str {
        match self {
            Self::Noun | Self::Propn | Self::Num => "名詞",
            Self::Pron => "代名詞",
            Self::Verb => "動詞",
            Self::Adj => match subkind {
                Some("na_adjective") => "形状詞",
                Some("adnominal") => "連体詞",
                _ => "形容詞",
            },
            Self::Adv => "副詞",
            Self::Det => "連体詞",
            Self::Adp | Self::Sconj | Self::Part => "助詞",
            Self::Cconj => "接続詞",
            Self::Aux => "助動詞",
            Self::Punct => "補助記号",
            Self::Intj => "感動詞",
            Self::Sym => "記号",
        }
    }

    pub fn is_nominal(self) -> bool {
        matches!(self, Self::Noun | Self::Propn | Self::Pron | Self::Num)
    }

    pub fn is_inflectable_predicate(self) -> bool {
        matches!(self, Self::Verb | Self::Adj)
    }
}

/// 复合功能表达成员归属信息。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FixedGroupRef {
    pub head_morpheme_index: usize,
    pub member_morpheme_indices: Vec<usize>,
    pub surface: String,
    pub group_kind: String,
}

/// 词元或组合单位在本句中的基础语法身份。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct GrammaticalIdentity {
    pub ud_pos: UdPos,
    #[serde(default)]
    pub subkind: Option<String>,
    #[serde(default)]
    pub fixed_group: Option<FixedGroupRef>,
    #[serde(default)]
    pub entity_label: Option<String>,
    #[serde(default)]
    pub evidence: Vec<String>,
    #[serde(default)]
    pub candidate_identities: Vec<(UdPos, Option<String>)>,
    pub status: AnalysisStatus,
}

impl GrammaticalIdentity {
    pub fn observed(ud_pos: UdPos, subkind: Option<&str>, evidence: Vec<String>) -> Self {
        Self {
            ud_pos,
            subkind: subkind.map(ToOwned::to_owned),
            fixed_group: None,
            entity_label: None,
            evidence,
            candidate_identities: Vec::new(),
            status: AnalysisStatus::Observed,
        }
    }

    pub fn has_subkind(&self, value: &str) -> bool {
        self.subkind.as_deref() == Some(value)
    }
}

/// 形态素级基础语法身份条目（L7.1 输出）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TokenIdentity {
    pub morpheme_index: usize,
    pub ginza_token_id: Option<String>,
    pub char_range: [usize; 2],
    pub bunsetu_position: Option<String>,
    #[serde(default)]
    pub bunsetu_bi_label: Option<String>,
    pub norm_form: Option<String>,
    pub identity: GrammaticalIdentity,
}

/// 接辞构词与复合词类别。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum WordFormationKind {
    PrefixedWord,
    SuffixedWord,
    CompoundNominal,
}

/// 独立于词典整词收录的词级构词与整体词类推导对象（L7.1 输出）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WordFormationUnit {
    pub id: String,
    pub kind: WordFormationKind,
    pub char_range: [usize; 2],
    pub morpheme_indices: Vec<usize>,
    pub head_morpheme_index: usize,
    /// Sudachi B/A 级子词字符范围列表（外层按粒度层级排列），供多粒度内部查词使用。
    #[serde(default)]
    pub sub_token_levels: Vec<Vec<[usize; 2]>>,
    pub overall_identity: GrammaticalIdentity,
    #[serde(default)]
    pub evidence: Vec<String>,
    pub status: AnalysisStatus,
}

/// 语法文节的附属功能成分分类。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct BunsetsuAttachments {
    #[serde(default)]
    pub case_morpheme_indices: Vec<usize>,
    #[serde(default)]
    pub connective_morpheme_indices: Vec<usize>,
    #[serde(default)]
    pub auxiliary_morpheme_indices: Vec<usize>,
    #[serde(default)]
    pub discourse_conjunction_indices: Vec<usize>,
    #[serde(default)]
    pub final_particle_indices: Vec<usize>,
    #[serde(default)]
    pub punctuation_indices: Vec<usize>,
}

/// 规范化语法文节（L7.2 输出，主辞短语与附属成分分离）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NormalizedBunsetsu {
    pub id: String,
    pub char_range: [usize; 2],
    pub morpheme_indices: Vec<usize>,
    pub ginza_token_ids: Vec<String>,
    pub head_morpheme_range: [usize; 2],
    #[serde(default)]
    pub head_morpheme_indices: Vec<usize>,
    pub head_chain_id: Option<String>,
    pub head_identity: GrammaticalIdentity,
    pub attachments: BunsetsuAttachments,
    #[serde(default)]
    pub is_predicate: bool,
    #[serde(default)]
    pub dep_target_bunsetsu_id: Option<String>,
    #[serde(default)]
    pub dep_label: Option<String>,
    #[serde(default)]
    pub adjustments: Vec<String>,
    pub status: AnalysisStatus,
}

/// 成对嵌套域类型。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum QuoteScopeKind {
    Quote,
    BookQuote,
    Parenthesis,
    DashInsertion,
}

/// 引号、括号与成对破折号嵌套范围节点（L7.3 输出）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct QuoteScope {
    pub id: String,
    pub kind: QuoteScopeKind,
    pub char_range: [usize; 2],
    pub inner_range: [usize; 2],
    pub parent_scope_id: Option<String>,
    pub depth: usize,
}

/// 引号、括号与破折号感知重整后的逻辑句（L7.3 输出）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LogicalSentence {
    pub id: String,
    pub char_range: [usize; 2],
    pub text_ranges: Vec<[usize; 2]>,
    pub bunsetsu_ids: Vec<String>,
    pub root_bunsetsu_id: Option<String>,
    pub reconstructed: bool,
    #[serde(default)]
    pub diagnostics: Vec<String>,
}

/// 句法小句类型。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ClauseKind {
    Main,
    Adnominal,
    Adverbial,
    ComplementQuote,
    SubjectClause,
}

/// 以谓语语法文节为中心的句法小句（L7.3 输出，原生保留多段非连续区间）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SyntacticClause {
    pub id: String,
    pub kind: ClauseKind,
    #[serde(default)]
    pub logical_sentence_id: Option<String>,
    pub quote_scope_id: Option<String>,
    pub parent_clause_id: Option<String>,
    pub head_bunsetsu_id: String,
    pub member_bunsetsu_ids: Vec<String>,
    pub text_ranges: Vec<[usize; 2]>,
    pub connective_surface: Option<String>,
    pub status: AnalysisStatus,
}

/// 词组类型。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PhraseKind {
    CompoundNominal,
    NominalPhrase,
    NominalizedPhrase,
    CoordinationPhrase,
    AdverbialPhrase,
    PredicatePhrase,
    ClausalModifier,
}

/// 组合推导整体语法身份的词组单位（L7.4 输出）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PhraseUnit {
    pub id: String,
    pub kind: PhraseKind,
    pub overall_identity: GrammaticalIdentity,
    pub head_bunsetsu_id: String,
    pub member_bunsetsu_ids: Vec<String>,
    pub child_phrase_ids: Vec<String>,
    pub char_range: [usize; 2],
    pub status: AnalysisStatus,
}

/// 九类基础修饰方法（含复合连体格修饰）。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ModificationMethod {
    NoAttributive,
    CaseAttributive,
    AdnominalClause,
    CopulaAttributive,
    AppositiveToiu,
    Determiner,
    AdverbialDirect,
    AdjectivalContinuative,
    ClausalAdverbial,
}

/// 体言并列相邻链接（L7.4 输出，供前端投射相邻并列箭头）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CoordinationLink {
    pub id: String,
    pub left_bunsetsu_id: String,
    pub right_bunsetsu_id: String,
    pub marker_surface: Option<String>,
    pub phrase_id: Option<String>,
    #[serde(default)]
    pub evidence: Vec<String>,
    pub status: AnalysisStatus,
}

/// 小句内基础修饰关系（L7.4 输出）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ModificationRelation {
    pub id: String,
    pub modifier_id: String,
    pub head_id: String,
    pub modifier_range: [usize; 2],
    /// 修饰前项展开后的完整句法成分区间集合（非连续成分保留分段），默认回退为 `[modifier_range]`。
    #[serde(default)]
    pub modifier_constituent_ranges: Vec<[usize; 2]>,
    pub head_range: [usize; 2],
    pub method: ModificationMethod,
    pub marker_surface: Option<String>,
    pub evidence: Vec<String>,
    pub status: AnalysisStatus,
}

/// 基础格标记分类（与 L8 格分析契约保持一致）。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BasicCaseMarkerKind {
    SimpleCase,
    TopicFocus,
    CompoundCase,
    ZeroMarked,
}

/// 基础格依存论元角色分类。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BasicArgumentRole {
    Subject,
    Topic,
    DirectObject,
    IndirectTarget,
    Oblique,
    QuoteComplement,
    CompoundOblique,
}

/// 小句及逻辑句内基础格依存关系（L7.4 输出，向 L8 提供基础论元边界与目标谓语）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BasicCaseRelation {
    pub id: String,
    pub argument_bunsetsu_id: String,
    pub argument_phrase_id: Option<String>,
    pub argument_char_range: [usize; 2],
    pub marker_kind: BasicCaseMarkerKind,
    pub marker_surface: String,
    pub marker_morpheme_indices: Vec<usize>,
    pub role: BasicArgumentRole,
    pub predicate_bunsetsu_id: Option<String>,
    pub clause_id: Option<String>,
    pub entity_label: Option<String>,
    pub evidence: Vec<String>,
    pub status: AnalysisStatus,
}

/// L7 完整产出结构体。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PhraseArtifact {
    pub schema: String,
    #[serde(default)]
    pub token_identities: Vec<TokenIdentity>,
    #[serde(default)]
    pub word_formations: Vec<WordFormationUnit>,
    #[serde(default)]
    pub quote_scopes: Vec<QuoteScope>,
    #[serde(default)]
    pub logical_sentences: Vec<LogicalSentence>,
    #[serde(default)]
    pub bunsetsu: Vec<NormalizedBunsetsu>,
    #[serde(default)]
    pub clauses: Vec<SyntacticClause>,
    #[serde(default)]
    pub phrases: Vec<PhraseUnit>,
    #[serde(default)]
    pub modifications: Vec<ModificationRelation>,
    #[serde(default)]
    pub case_relations: Vec<BasicCaseRelation>,
    #[serde(default)]
    pub coordinations: Vec<CoordinationLink>,
}

impl Default for PhraseArtifact {
    fn default() -> Self {
        Self {
            schema: SCHEMA.into(),
            token_identities: Vec::new(),
            word_formations: Vec::new(),
            quote_scopes: Vec::new(),
            logical_sentences: Vec::new(),
            bunsetsu: Vec::new(),
            clauses: Vec::new(),
            phrases: Vec::new(),
            modifications: Vec::new(),
            case_relations: Vec::new(),
            coordinations: Vec::new(),
        }
    }
}

/// 顺序执行 L7.1–L7.4 完整分析流程。
pub fn analyze(
    text: &str,
    source_tokens: &[ProviderToken],
    morphemes: &[MorphemeToken],
    morphology: &MorphologyArtifact,
    alignment: &SourceAlignmentIndex,
) -> PhraseArtifact {
    analyze_with_pipeline(text, source_tokens, morphemes, morphology, alignment,
        &mut crate::disambiguation::Pipeline::new(&mut crate::disambiguation::NoOpDisambiguationEngine))
}

pub(crate) fn analyze_with_pipeline(
    text: &str,
    source_tokens: &[ProviderToken],
    morphemes: &[MorphemeToken],
    morphology: &MorphologyArtifact,
    alignment: &SourceAlignmentIndex,
    pipeline: &mut crate::disambiguation::Pipeline<'_>,
) -> PhraseArtifact {
    let token_identities =
        identity::resolve_token_identities(source_tokens, morphemes, morphology, alignment);
    let word_formations = word_formation::derive_word_formations(
        text,
        source_tokens,
        morphemes,
        &token_identities,
        alignment,
    );
    let mut bunsetsu_list = bunsetsu::build_normalized_bunsetsu(
        text,
        morphemes,
        morphology,
        &token_identities,
        &word_formations,
        alignment,
    );
    let (quote_scopes, logical_sentences, mut clauses) = clause::build_clauses_and_scopes(
        text,
        morphemes,
        &token_identities,
        &mut bunsetsu_list,
        alignment,
    );
    pipeline.prepare(text, morphemes, &token_identities, &bunsetsu_list, &quote_scopes, &logical_sentences);
    if pipeline.repair_attachments(morphemes, &token_identities, &mut bunsetsu_list,
        &quote_scopes, &logical_sentences, &clauses) {
        clauses = clause::build_syntactic_clauses(morphemes, &token_identities,
            &bunsetsu_list, &quote_scopes, &logical_sentences);
    }
    let (phrases, modifications, case_relations, coordinations) = structure::build_phrases_and_relations(
        text,
        morphemes,
        morphology,
        &token_identities,
        &word_formations,
        &quote_scopes,
        &logical_sentences,
        &bunsetsu_list,
        &clauses,
        alignment,
    );
    PhraseArtifact {
        schema: SCHEMA.into(),
        token_identities,
        word_formations,
        quote_scopes,
        logical_sentences,
        bunsetsu: bunsetsu_list,
        clauses,
        phrases,
        modifications,
        case_relations,
        coordinations,
    }
}
