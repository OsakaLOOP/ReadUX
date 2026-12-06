//! L9 子域 B & D：UD 句法关系、格助词语义细分、助词叠加栈解析与形态—句法接口桥接引擎。
//!
//! 设计原则：
//! - 直接绑定到 L7 的有意义句法边（`case_relations`、`modifications`、`coordinations` 与有效兜底 `bunsetsu` 依存），
//!   实现「图上精化/保留短标签 + 右侧可展开完整词条」双层结构。
//! - 格助词与助词叠加栈按语言学层级（名词化 / 格 / 举例 / 限定 / 强调 / 主题对比 / 追加 / 接续 / 句末语气）通用分解，
//!   避免针对特定样本做硬编码覆盖。
//! - 子域 D 仅通过 `related_l4_operator_ids` 建立形态—句法桥接，绝不屏蔽底层 L4 算子。

use crate::{
    construction::{
        ConstructionCategory, ConstructionOccurrence, ParticleStackLayer, RelationExplanation,
        RelationMatchSpec, RelationRuleSpec, RelationTargetKind,
    },
    model::{MorphemeToken, ProviderToken},
    morphology::MorphologyArtifact,
    phrase::{
        AnalysisStatus, BasicArgumentRole, BasicCaseMarkerKind, BasicCaseRelation,
        ModificationMethod, ModificationRelation, NormalizedBunsetsu, PhraseArtifact, UdPos,
    },
};
use std::collections::{HashMap, HashSet};

// ============================================================================
// 一、通用语言学词表（非样本特化，按现代日语教育语法格框分类）
// ============================================================================

const EXISTENTIAL_STATIC_PREDICATES: &[&str] = &[
    "いる", "居る", "ある", "有る", "在る", "住む", "暮らす", "残る", "立つ", "座る", "並ぶ",
    "置く", "載る", "乗る", "泊まる", "勤める", "通う", "属する", "含まれる", "位置する",
];

const MOTION_GOAL_PREDICATES: &[&str] = &[
    "行く", "いく", "来る", "くる", "帰る", "戻る", "着く", "到着", "入る", "向かう", "届く",
    "近づく", "寄る", "登る", "上がる", "下りる", "落ちる", "乗る", "出かける", "移る", "進む",
    "入れる", "運ぶ", "送る",
];

const MOTION_PURPOSE_PREDICATES: &[&str] = &[
    "行く", "いく", "来る", "くる", "帰る", "戻る", "出かける", "寄る", "参る", "伺う", "立ち寄る",
];

const CHANGE_RESULT_PREDICATES: &[&str] = &[
    "なる", "成る", "変わる", "変える", "する", "為る", "決める", "決まる", "分ける", "分かれる",
    "選ぶ", "仕立てる", "育つ", "化す", "転じる",
];

const STATE_OBJECT_GA_PREDICATES: &[&str] = &[
    "好き", "嫌い", "得意", "苦手", "上手", "下手", "欲しい", "ほしい", "必要", "大切", "大事",
    "分かる", "わかる", "できる", "出来る", "見える", "聞こえる", "ある", "いる", "怖い", "こわい",
    "嬉しい", "悲しい", "楽しい", "羨ましい", "懐かしい", "気になる",
];

const WO_TRAVERSAL_PREDICATES: &[&str] = &[
    "歩く", "走る", "渡る", "通る", "飛ぶ", "泳ぐ", "進む", "登る", "下る", "曲がる", "過ぎる",
    "越える", "巡る", "駆ける", "散歩", "通過", "横断",
];

const WO_DEPARTURE_PREDICATES: &[&str] = &[
    "出る", "離れる", "降りる", "去る", "抜ける", "卒業", "出発", "退く", "降り",
];

const INTERPERSONAL_TARGET_PREDICATES: &[&str] = &[
    "言う", "話す", "聞く", "尋ねる", "答える", "教える", "伝える", "渡す", "あげる", "やる",
    "くれる", "もらう", "いただく", "会う", "頼む", "謝る", "感謝", "連絡", "相談", "対する",
    "向ける", "勝つ", "負ける", "似る", "慣れる", "従う", "逆らう", "賛成", "反対",
];

const UTILITY_NONI_PREDICATES: &[&str] = &[
    "使う", "用いる", "利用", "必要", "便利", "不便", "役立つ", "役に立つ", "適する", "向く",
    "いい", "良い", "よい", "かかる", "掛かる", "十分", "足りる", "欠かせない", "有効",
];

const OUTER_ADNOMINAL_HEAD_NOUNS: &[&str] = &[
    "こと", "事", "もの", "物", "わけ", "訳", "ところ", "所", "はず", "筈", "つもり", "積もり",
    "話", "事実", "理由", "原因", "結果", "予定", "計画", "可能性", "記憶", "思い出", "気持ち",
    "気", "感じ", "感覚", "印象", "噂", "ニュース", "情報", "音", "声", "匂い", "臭い", "味",
    "姿", "様子", "光景", "場面", "瞬間", "時間", "場合", "状況", "条件", "目的", "方法", "意味",
    "考え", "意見", "主張", "証拠", "約束", "決意", "自信", "不安", "心配", "恐れ", "疑い",
];

const TIME_NOUN_HINTS: &[&str] = &[
    "時", "とき", "分", "秒", "日", "月", "年", "週", "朝", "昼", "夜", "晩", "夕方", "深夜",
    "午前", "午後", "頃", "ころ", "際", "さい", "前", "後", "間", "春", "夏", "秋", "冬",
    "曜日", "週末", "休日", "平日", "当時", "翌日", "当日", "最初", "最後", "途中", "現在",
    "将来", "未来", "過去", "今", "昔", "同時", "瞬間",
];

const MEANS_NOUN_HINTS: &[&str] = &[
    "手", "足", "目", "口", "声", "力", "頭", "心", "車", "電車", "バス", "自転車", "飛行機",
    "船", "徒歩", "電話", "メール", "手紙", "言葉", "日本語", "英語", "中国語", "方法", "手段",
    "道具", "機械", "ペン", "鉛筆", "パソコン", "スマホ", "お金", "現金", "カード", "水", "火",
    "木", "紙", "布", "鉄", "石", "塩",
];

const CAUSE_NOUN_HINTS: &[&str] = &[
    "雨", "雪", "風", "台風", "地震", "火事", "事故", "病気", "風邪", "熱", "怪我", "疲れ",
    "仕事", "用事", "理由", "事情", "都合", "影響", "せい", "おかげ", "ショック", "驚き",
    "喜び", "悲しみ", "怒り", "緊張", "ストレス", "失敗", "ミス", "トラブル",
];

const SCOPE_NOUN_HINTS: &[&str] = &[
    "中", "なか", "うち", "内", "全体", "全員", "みんな", "一人", "二人", "三人", "自分",
    "世界", "日本", "クラス", "チーム", "家族", "人生", "全部", "合計", "以上", "以下", "以内",
];

const MANNER_NI_NOUN_HINTS: &[&str] = &[
    "後ろ手", "片手", "両手", "素手", "一足飛び", "大股", "小股", "横目", "斜め",
    "早足", "駆け足", "裸足", "素足", "丸腰", "無言", "無意識", "交互", "順番",
    "一緒", "別々", "勝手", "無理", "一直線", "一斉", "逆さ", "逆さま", "真っ二つ",
    "通り", "思い通り", "予定通り", "期待通り",
];

const WH_HINT_WORDS: &[&str] = &["いくら", "どこ", "だれ", "誰", "なに", "何", "いつ", "どんな"];

// ============================================================================
// 二、公开入口
// ============================================================================

/// 为 L7 中的所有有意义句法边生成 L9 子域 B/D `RelationExplanation` 列表。
///
/// 匹配与语义分支优先由已编译的 R1/R2 声明式规则清单（`rules`，已按优先级降序排列）驱动。
pub(crate) fn build_relation_explanations(
    text: &str,
    source_tokens: &[ProviderToken],
    morphemes: &[MorphemeToken],
    morphology: &MorphologyArtifact,
    phrase: &PhraseArtifact,
    occurrences: &[ConstructionOccurrence],
    rules: &[RelationRuleSpec],
) -> Vec<RelationExplanation> {
    let helper = RelContext::new(text, source_tokens, morphemes, morphology, phrase, occurrences, rules);
    let mut out: Vec<RelationExplanation> = Vec::new();
    let mut covered_bunsetsu_edges: HashSet<(String, String)> = HashSet::new();

    // 1. 格关系（含单格助词细类、助词叠加栈、零标记时间/数量与复合格助词关联）
    for cr in &phrase.case_relations {
        if let Some(rel) = helper.explain_case_relation(cr) {
            if let Some(pred_id) = &cr.predicate_bunsetsu_id {
                covered_bunsetsu_edges.insert((cr.argument_bunsetsu_id.clone(), pred_id.clone()));
            }
            out.push(rel);
        }
    }

    // 2. 修饰与从句关系（含状修细化、连用细化、の连体、格连体、连体句内外关系、副修、限定等）
    for mr in &phrase.modifications {
        if let Some(rel) = helper.explain_modification(mr) {
            covered_bunsetsu_edges.insert((mr.modifier_id.clone(), mr.head_id.clone()));
            out.push(rel);
        }
    }

    // 3. 并列关系
    for co in &phrase.coordinations {
        if let Some(rel) = helper.explain_coordination(co) {
            covered_bunsetsu_edges.insert((co.left_bunsetsu_id.clone(), co.right_bunsetsu_id.clone()));
            out.push(rel);
        }
    }

    // 4. 其余有意义的文节兜底依存（排除根、标点、独立感叹语以及已由上述三类覆盖的边）
    for b in &phrase.bunsetsu {
        let Some(target_id) = &b.dep_target_bunsetsu_id else {
            continue;
        };
        if covered_bunsetsu_edges.contains(&(b.id.clone(), target_id.clone())) {
            continue;
        }
        if matches!(
            b.dep_label.as_deref(),
            Some("root") | Some("punct") | Some("fixed") | Some("aux") | Some("case") | Some("mark")
        ) {
            continue;
        }
        if matches!(b.head_identity.ud_pos, UdPos::Punct | UdPos::Intj | UdPos::Sym) {
            continue;
        }
        if let Some(rel) = helper.explain_bunsetsu_dep(b, target_id) {
            out.push(rel);
        }
    }

    out.sort_by_key(|r| (r.source_range[0], r.representative_range[0], r.target_range[0]));
    out
}

// ============================================================================
// 三、上下文索引与公共辅助
// ============================================================================

struct RelContext<'a> {
    chars: Vec<char>,
    source_tokens: &'a [ProviderToken],
    morphemes: &'a [MorphemeToken],
    morphology: &'a MorphologyArtifact,
    phrase: &'a PhraseArtifact,
    occurrences: &'a [ConstructionOccurrence],
    rules: &'a [RelationRuleSpec],
    bunsetsu_by_id: HashMap<&'a str, &'a NormalizedBunsetsu>,
    chain_by_id: HashMap<&'a str, usize>,
    morpheme_to_l4_ops: HashMap<usize, Vec<(String, String)>>, // morpheme_idx -> [(op_id, op_kind)]
}

struct RelEvalInput<'a> {
    target_kind: RelationTargetKind,
    arg_b: &'a NormalizedBunsetsu,
    head_b: Option<&'a NormalizedBunsetsu>,
    source_surface: &'a str,
    target_surface: &'a str,
    arg_lemma: String,
    head_lemma: String,
    arg_entity: Option<&'a str>,
    head_entity: Option<&'a str>,
    pred_ops: Vec<&'a str>,
    arg_ops: Vec<&'a str>,
    cr_role: Option<BasicArgumentRole>,
    marker_kind: Option<BasicCaseMarkerKind>,
    method: Option<ModificationMethod>,
    eff_marker: String,
    primary_particle: Option<String>,
    stack: &'a [ParticleStackLayer],
    dep_label: Option<&'a str>,
}

impl<'a> RelContext<'a> {
    fn new(
        text: &'a str,
        source_tokens: &'a [ProviderToken],
        morphemes: &'a [MorphemeToken],
        morphology: &'a MorphologyArtifact,
        phrase: &'a PhraseArtifact,
        occurrences: &'a [ConstructionOccurrence],
        rules: &'a [RelationRuleSpec],
    ) -> Self {
        let bunsetsu_by_id = phrase
            .bunsetsu
            .iter()
            .map(|b| (b.id.as_str(), b))
            .collect();
        let chain_by_id = morphology
            .chains
            .iter()
            .enumerate()
            .map(|(idx, c)| (c.chain_id.as_str(), idx))
            .collect();
        let mut morpheme_to_l4_ops: HashMap<usize, Vec<(String, String)>> = HashMap::new();
        for chain in &morphology.chains {
            for op in &chain.operators {
                let [s, e] = op.source_morpheme_range;
                for m in s..e {
                    morpheme_to_l4_ops
                        .entry(m)
                        .or_default()
                        .push((op.operator_id.clone(), op.kind.clone()));
                }
            }
        }
        Self {
            chars: text.chars().collect(),
            source_tokens,
            morphemes,
            morphology,
            phrase,
            occurrences,
            rules,
            bunsetsu_by_id,
            chain_by_id,
            morpheme_to_l4_ops,
        }
    }

    fn slice(&self, range: [usize; 2]) -> String {
        let s = range[0].min(self.chars.len());
        let e = range[1].min(self.chars.len());
        if s >= e {
            return String::new();
        }
        self.chars[s..e].iter().collect()
    }

    fn lemma(&self, m_idx: usize) -> &str {
        self.morphemes
            .get(m_idx)
            .and_then(|m| m.lemma.as_deref())
            .or_else(|| self.morphemes.get(m_idx).map(|m| m.surface.as_str()))
            .unwrap_or("")
    }

    fn cform(&self, m_idx: usize) -> &str {
        self.source_tokens
            .get(m_idx)
            .and_then(|t| t.fields.get(5))
            .and_then(|f| f.value.as_deref())
            .unwrap_or("")
    }

    fn pos_sub2(&self, m_idx: usize) -> &str {
        self.morphemes
            .get(m_idx)
            .and_then(|m| m.pos[2].as_deref())
            .unwrap_or("")
    }

    fn entity_label_for_bunsetsu(&self, b: &'a NormalizedBunsetsu) -> Option<&'a str> {
        if let Some(lbl) = b.head_identity.entity_label.as_deref() {
            return Some(lbl);
        }
        for &m in &b.head_morpheme_indices {
            if let Some(ti) = self.phrase.token_identities.get(m) {
                if let Some(lbl) = ti.identity.entity_label.as_deref() {
                    return Some(lbl);
                }
            }
        }
        None
    }

    fn bunsetsu_head_lemma(&self, b: &NormalizedBunsetsu) -> String {
        if let Some(cid) = b.head_chain_id.as_deref() {
            if let Some(&cidx) = self.chain_by_id.get(cid) {
                let c = &self.morphology.chains[cidx];
                if !c.dictionary_form.is_empty() {
                    return c.dictionary_form.clone();
                }
                if !c.lemma_form.is_empty() {
                    return c.lemma_form.clone();
                }
            }
        }
        for &m in b.head_morpheme_indices.iter().rev() {
            let lem = self.lemma(m);
            if !lem.is_empty() {
                return lem.to_string();
            }
        }
        self.slice(b.head_morpheme_range)
    }

    fn bunsetsu_l4_op_kinds(&self, b: &NormalizedBunsetsu) -> Vec<&str> {
        let mut out = Vec::new();
        if let Some(cid) = b.head_chain_id.as_deref() {
            if let Some(&cidx) = self.chain_by_id.get(cid) {
                for op in &self.morphology.chains[cidx].operators {
                    out.push(op.kind.as_str());
                }
            }
        }
        out
    }

    fn bunsetsu_is_past(&self, b: &NormalizedBunsetsu) -> bool {
        let ops = self.bunsetsu_l4_op_kinds(b);
        if ops
            .iter()
            .any(|k| matches!(*k, "past" | "copula_past" | "polite_past"))
        {
            return true;
        }
        b.morpheme_indices.iter().any(|&m| {
            let surf = self.morphemes[m].surface.as_str();
            let pos0 = self.morphemes[m].pos[0].as_deref().unwrap_or("");
            pos0 == "助動詞" && matches!(surf, "た" | "だ" | "まし" | "でし")
        })
    }

    fn bunsetsu_is_negative(&self, b: &NormalizedBunsetsu) -> bool {
        let ops = self.bunsetsu_l4_op_kinds(b);
        ops.iter().any(|k| k.contains("negative"))
    }

    fn find_governing_occurrence(
        &self,
        marker_range: [usize; 2],
        categories: &[ConstructionCategory],
    ) -> Option<&'a ConstructionOccurrence> {
        if marker_range[1] <= marker_range[0] {
            return None;
        }
        self.occurrences.iter().find(|occ| {
            occ.superseded_by_occurrence_id.is_none()
                && categories.contains(&occ.category)
                && occ
                    .skeleton_ranges
                    .iter()
                    .any(|sr| sr[0] < marker_range[1] && marker_range[0] < sr[1])
        })
    }

    fn collect_related_l4_ops(&self, morpheme_indices: &[usize], kinds: &[String]) -> Vec<String> {
        let mut ids = Vec::new();
        if kinds.is_empty() {
            return ids;
        }
        for &m in morpheme_indices {
            if let Some(ops) = self.morpheme_to_l4_ops.get(&m) {
                for (op_id, op_kind) in ops {
                    if kinds.iter().any(|k| k == op_kind) && !ids.contains(op_id) {
                        ids.push(op_id.clone());
                    }
                }
            }
        }
        ids
    }

    fn range_of_morphemes(&self, indices: &[usize]) -> [usize; 2] {
        let Some(&first) = indices.first() else {
            return [0, 0];
        };
        let Some(&last) = indices.last() else {
            return [0, 0];
        };
        let start = self.morphemes.get(first).map(|m| m.char_range[0]).unwrap_or(0);
        let end = self.morphemes.get(last).map(|m| m.char_range[1]).unwrap_or(start);
        [start, end]
    }

    /// 通用多层助词叠加栈拆解：识别连续功能助词并标明各层语法职能。
    fn decompose_particle_stack(&self, indices: &[usize]) -> Vec<ParticleStackLayer> {
        let mut layers: Vec<ParticleStackLayer> = Vec::new();
        for &m in indices {
            let Some(tok) = self.morphemes.get(m) else {
                continue;
            };
            let surf = tok.surface.as_str();
            let lem = self.lemma(m);
            let pos0 = tok.pos[0].as_deref().unwrap_or("");
            let pos1 = tok.pos[1].as_deref().unwrap_or("");
            if pos0 == "補助記号" || pos0 == "記号" {
                continue;
            }
            let (role, role_label, entry_id) = classify_particle_layer(surf, lem, pos0, pos1);
            layers.push(ParticleStackLayer {
                surface: surf.to_string(),
                lemma: lem.to_string(),
                role: role.to_string(),
                role_label: role_label.to_string(),
                entry_id: entry_id.map(ToOwned::to_owned),
                char_range: tok.char_range,
                morpheme_indices: vec![m],
            });
        }
        layers
    }

    // ========================================================================
    // 四、声明式规则评估器
    // ========================================================================

    fn select_rule(&self, eval: &RelEvalInput<'_>) -> Option<&'a RelationRuleSpec> {
        self.rules
            .iter()
            .find(|rule| rule.target_kind == eval.target_kind && self.rule_matches(&rule.r#match, eval))
    }

    fn rule_matches(&self, m: &RelationMatchSpec, eval: &RelEvalInput<'_>) -> bool {
        if let Some(tk) = m.target_kind.as_deref() {
            let expected = match tk {
                "case_relation" => Some(RelationTargetKind::CaseRelation),
                "modification" => Some(RelationTargetKind::Modification),
                "coordination" => Some(RelationTargetKind::Coordination),
                "clause_link" => Some(RelationTargetKind::ClauseLink),
                "bunsetsu_dep" => Some(RelationTargetKind::BunsetsuDep),
                _ => None,
            };
            if expected != Some(eval.target_kind) {
                return false;
            }
        }
        if let Some(mk) = m.marker_kind.as_deref() {
            let matches_mk = match mk {
                "zero_marked" => {
                    eval.marker_kind == Some(BasicCaseMarkerKind::ZeroMarked)
                        || eval.eff_marker.is_empty()
                }
                "simple_case" => eval.marker_kind == Some(BasicCaseMarkerKind::SimpleCase),
                "topic_focus" => eval.marker_kind == Some(BasicCaseMarkerKind::TopicFocus),
                "compound_case" => eval.marker_kind == Some(BasicCaseMarkerKind::CompoundCase),
                _ => false,
            };
            if !matches_mk {
                return false;
            }
        }

        if let Some(min_l) = m.min_layers {
            if eval.stack.len() < min_l {
                return false;
            }
        }

        if let Some(surf) = m.stack_surface.as_deref() {
            if eval.eff_marker != surf {
                return false;
            }
        }

        if let Some(pref) = m.stack_prefix.as_deref() {
            if !eval.eff_marker.starts_with(pref) {
                return false;
            }
        }

        if let Some(suf) = m.stack_suffix.as_deref() {
            if !eval.eff_marker.ends_with(suf) {
                return false;
            }
        }

        if let Some(pp) = m.primary_particle.as_deref() {
            if eval.stack.len() >= 2 {
                return false;
            }
            if eval.primary_particle.as_deref() != Some(pp) {
                return false;
            }
        }

        if let Some(method_str) = m.method.as_deref() {
            let cur_method = eval.method.map(mod_method_name);
            if cur_method != Some(method_str) {
                return false;
            }
        }

        if !m.markers.is_empty() || !m.l4_op_kinds.is_empty() {
            let marker_hit = !m.markers.is_empty()
                && m.markers.iter().any(|pat| {
                    match m.marker_mode.as_deref().unwrap_or("exact") {
                        "suffix" => eval.eff_marker.ends_with(pat.as_str()),
                        "prefix" => eval.eff_marker.starts_with(pat.as_str()),
                        "contains" => eval.eff_marker.contains(pat.as_str()),
                        _ => eval.eff_marker == pat.as_str(),
                    }
                });
            let op_hit = !m.l4_op_kinds.is_empty()
                && eval
                    .arg_ops
                    .iter()
                    .any(|op| m.l4_op_kinds.iter().any(|req| op == req || (req.ends_with('*') && op.contains(req.trim_end_matches('*')))));
            if !marker_hit && !op_hit {
                return false;
            }
        }

        if !m.dep_labels.is_empty() {
            let Some(dl) = eval.dep_label else {
                return false;
            };
            if !m.dep_labels.iter().any(|d| d == dl) {
                return false;
            }
        }

        if let Some(cond) = m.condition.as_deref() {
            if !self.eval_condition(cond, eval) {
                return false;
            }
        }

        true
    }

    fn eval_condition(&self, expr: &str, eval: &RelEvalInput<'_>) -> bool {
        let trimmed = expr.trim();
        if trimmed.is_empty() || trimmed == "default" {
            return true;
        }
        // 支持 `|` 与 `&` 及 `!` 逻辑组合（`|` 优先级低于 `&`）
        if trimmed.contains('|') {
            return trimmed.split('|').any(|part| self.eval_condition(part, eval));
        }
        if trimmed.contains('&') {
            return trimmed.split('&').all(|part| self.eval_condition(part, eval));
        }
        if let Some(inner) = trimmed.strip_prefix('!') {
            return !self.eval_atomic_condition(inner.trim(), eval);
        }
        self.eval_atomic_condition(trimmed, eval)
    }

    fn eval_atomic_condition(&self, cond: &str, eval: &RelEvalInput<'_>) -> bool {
        match cond {
            "arg_animate" => {
                eval.arg_entity
                    .is_some_and(|e| e.starts_with("Person") || e.starts_with("Organization"))
                    || eval.arg_b.head_identity.ud_pos == UdPos::Pron
            }
            "arg_person_entity" => eval.arg_entity.is_some_and(|e| e.starts_with("Person")),
            "arg_pron" => eval.arg_b.head_identity.ud_pos == UdPos::Pron,
            "arg_location_entity" => eval.arg_entity.is_some_and(|e| {
                e.starts_with("City")
                    || e.starts_with("Province")
                    || e.starts_with("Country")
                    || e.starts_with("Facility")
                    || e.starts_with("Location")
            }),
            "arg_org_entity" => eval.arg_entity.is_some_and(|e| e.starts_with("Organization")),
            "arg_time_entity_or_hint" => {
                eval.arg_entity
                    .is_some_and(|e| e.starts_with("Date") || e.starts_with("Time") || e.starts_with("Era"))
                    || TIME_NOUN_HINTS
                        .iter()
                        .any(|h| eval.source_surface.ends_with(h) || eval.arg_lemma == *h)
                    || eval.arg_b.head_morpheme_indices.iter().any(|&m| {
                        self.pos_sub2(m) == "副詞可能"
                            && TIME_NOUN_HINTS.iter().any(|h| self.lemma(m).ends_with(h))
                    })
            }
            "arg_time_location_entity" => {
                eval.arg_entity.is_some_and(|e| {
                    e.starts_with("Date")
                        || e.starts_with("Time")
                        || e.starts_with("City")
                        || e.starts_with("Province")
                        || e.starts_with("Country")
                        || e.starts_with("Location")
                }) || TIME_NOUN_HINTS
                    .iter()
                    .any(|h| eval.source_surface.ends_with(h))
            }
            "arg_verb_continuative" => {
                eval.arg_b.head_identity.ud_pos == UdPos::Verb
                    && eval
                        .arg_b
                        .head_morpheme_indices
                        .iter()
                        .any(|&m| self.cform(m).starts_with("連用形"))
            }
            "arg_continuative_form" => eval
                .arg_b
                .head_morpheme_indices
                .iter()
                .chain(eval.arg_b.attachments.auxiliary_morpheme_indices.iter())
                .any(|&m| self.cform(m).starts_with("連用形")),
            "arg_adj" => eval.arg_b.head_identity.ud_pos == UdPos::Adj,
            "arg_adj_or_keiyoushi_noun" => {
                eval.arg_b.head_identity.ud_pos == UdPos::Adj
                    || eval
                        .arg_b
                        .head_morpheme_indices
                        .iter()
                        .any(|&m| self.pos_sub2(m) == "形状詞可能")
            }
            "arg_adverb_manner" => is_manner_ni_argument(
                self,
                eval.arg_b,
                eval.source_surface,
                &eval.arg_lemma,
                eval.arg_entity,
                &eval.head_lemma,
            ),
            "arg_clause_like" => eval.arg_b.head_identity.ud_pos.is_inflectable_predicate(),
            "arg_has_wh" => WH_HINT_WORDS.iter().any(|w| eval.source_surface.contains(w)),
            "arg_means_tool" => {
                eval.arg_entity.is_some_and(|e| {
                    e.starts_with("Product") || e.starts_with("Vehicle") || e.starts_with("Language")
                }) || MEANS_NOUN_HINTS
                    .iter()
                    .any(|h| eval.source_surface.ends_with(h) || eval.arg_lemma == *h)
            }
            "arg_cause_reason" => CAUSE_NOUN_HINTS
                .iter()
                .any(|h| eval.source_surface.ends_with(h) || eval.arg_lemma == *h),
            "arg_scope_limit" => {
                eval.arg_entity.is_some_and(|e| {
                    e.starts_with("Numex") || e.starts_with("Money") || e.starts_with("Period")
                }) || SCOPE_NOUN_HINTS
                    .iter()
                    .any(|h| eval.source_surface.ends_with(h) || eval.arg_lemma == *h)
            }
            "arg_negative" => self.bunsetsu_is_negative(eval.arg_b),
            "arg_not_verb" => eval.arg_b.head_identity.ud_pos != UdPos::Verb,
            "mod_has_comma" => eval
                .arg_b
                .attachments
                .punctuation_indices
                .iter()
                .any(|&m| matches!(self.morphemes[m].surface.as_str(), "、" | "，")),
            "role_quote_complement" => eval.cr_role == Some(BasicArgumentRole::QuoteComplement),
            "pred_passive_or_causative" => {
                eval.pred_ops.iter().any(|k| {
                    matches!(
                        *k,
                        "passive_potential" | "passive" | "causative" | "causative_passive"
                    )
                }) || matches!(eval.head_lemma.as_str(), "もらう" | "いただく")
            }
            "pred_state_object_ga" => {
                STATE_OBJECT_GA_PREDICATES.contains(&eval.head_lemma.as_str())
                    || eval
                        .pred_ops
                        .iter()
                        .any(|k| matches!(*k, "passive_potential" | "potential" | "desire_tai"))
            }
            "pred_wo_departure" => WO_DEPARTURE_PREDICATES.contains(&eval.head_lemma.as_str()),
            "pred_wo_traversal" => WO_TRAVERSAL_PREDICATES.contains(&eval.head_lemma.as_str()),
            "pred_motion_purpose" => MOTION_PURPOSE_PREDICATES.contains(&eval.head_lemma.as_str()),
            "pred_change_result" => CHANGE_RESULT_PREDICATES.contains(&eval.head_lemma.as_str()),
            "pred_existential_static" => {
                EXISTENTIAL_STATIC_PREDICATES.contains(&eval.head_lemma.as_str())
            }
            "pred_motion_goal" => MOTION_GOAL_PREDICATES.contains(&eval.head_lemma.as_str()),
            "pred_interpersonal" => {
                INTERPERSONAL_TARGET_PREDICATES.contains(&eval.head_lemma.as_str())
            }
            "pred_utility_noni" => UTILITY_NONI_PREDICATES.contains(&eval.head_lemma.as_str()),
            "pred_negative" => eval.head_b.is_some_and(|hb| self.bunsetsu_is_negative(hb)),
            "pred_past" => eval.head_b.is_some_and(|hb| self.bunsetsu_is_past(hb)),
            "pred_is_predicate" => eval.head_b.is_some_and(|hb| hb.is_predicate),
            "head_person_entity" => eval.head_entity.is_some_and(|e| e.starts_with("Person")),
            "head_outer_adnominal_noun" => {
                OUTER_ADNOMINAL_HEAD_NOUNS.contains(&eval.head_lemma.as_str())
                    || OUTER_ADNOMINAL_HEAD_NOUNS.contains(&eval.target_surface)
            }
            "marker_is_kara" => eval.eff_marker == "から",
            "marker_is_nara" => eval.eff_marker == "なら",
            "marker_is_tewa_dewa" => matches!(eval.eff_marker.as_str(), "ては" | "では"),
            "marker_ends_mo" => eval.eff_marker.ends_with('も'),
            "stack_inner_kara" => eval
                .stack
                .iter()
                .any(|l| l.role == "case" && l.surface == "から"),
            "stack_inner_made" => eval
                .stack
                .iter()
                .any(|l| l.role == "case" && l.surface == "まで"),
            "stack_inner_yori" => eval
                .stack
                .iter()
                .any(|l| l.role == "case" && l.surface == "より"),
            "stack_inner_he" => eval
                .stack
                .iter()
                .any(|l| l.role == "case" && l.surface == "へ"),
            "stack_outer_topic" => eval
                .stack
                .last()
                .is_some_and(|l| l.role == "topic_contrast"),
            "stack_outer_additive" => eval.stack.last().is_some_and(|l| l.role == "additive"),
            "stack_outer_limitative" => eval.stack.last().is_some_and(|l| l.role == "limitative"),
            "stack_outer_emphatic" => eval.stack.last().is_some_and(|l| l.role == "emphatic"),
            _ => false,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn build_explanation_from_rule(
        &self,
        rule: &RelationRuleSpec,
        eval: &RelEvalInput<'_>,
        id: String,
        l7_ref_id: String,
        representative_surface: String,
        representative_range: [usize; 2],
        representative_morpheme_indices: Vec<usize>,
        source_range: [usize; 2],
        source_morpheme_indices: Vec<usize>,
        target_range: [usize; 2],
        target_morpheme_indices: Vec<usize>,
        include_stack: bool,
    ) -> RelationExplanation {
        let particle_stack = if include_stack {
            eval.stack.to_vec()
        } else {
            Vec::new()
        };
        let mut short_label = rule.short_label.clone();
        let mut refined_role_title = rule.refined_role_title.clone();
        let mut preserves_l7_label = rule.preserves_l7_label;
        let mut clause_relation_kind = rule.clause_relation_kind;
        let mut resolved_sense_id = rule.default_sense_id.clone();
        let mut candidate_sense_ids: Vec<String> = Vec::new();
        let mut status = AnalysisStatus::Observed;
        let mut matched_branch_tag: Option<String> = None;

        for branch in &rule.sense_branches {
            let cond_ok = branch
                .when
                .as_deref()
                .is_none_or(|c| self.eval_condition(c, eval));
            if cond_ok {
                if let Some(dyn_lbl) = branch.dynamic_short_label.as_deref() {
                    if let Some(resolved_lbl) = resolve_dynamic_short_label(dyn_lbl, eval, &rule.short_label) {
                        short_label = resolved_lbl;
                    }
                }
                if let Some(sl) = &branch.short_label {
                    short_label = sl.clone();
                }
                if let Some(rt) = &branch.refined_role_title {
                    refined_role_title = rt.clone();
                }
                if let Some(pres) = branch.preserves_l7_label {
                    preserves_l7_label = pres;
                }
                if let Some(crk) = branch.clause_relation_kind {
                    clause_relation_kind = Some(crk);
                }
                if branch.sense_id.is_some() {
                    resolved_sense_id = branch.sense_id.clone();
                }
                if !branch.candidate_sense_ids.is_empty() {
                    candidate_sense_ids = branch.candidate_sense_ids.clone();
                }
                if let Some(st) = branch.status {
                    status = st;
                } else if !candidate_sense_ids.is_empty() {
                    status = AnalysisStatus::Candidate;
                }
                matched_branch_tag = branch.sense_id.clone().or_else(|| branch.when.clone());
                break;
            }
        }

        let related_l4_operator_ids =
            self.collect_related_l4_ops(&eval.arg_b.morpheme_indices, &rule.related_l4_ops);

        let mut evidence = vec![format!("rule:{}", rule.id)];
        if let Some(tag) = matched_branch_tag {
            evidence.push(format!("branch:{tag}"));
        }
        if !particle_stack.is_empty() {
            let layer_summary = particle_stack
                .iter()
                .map(|l| format!("{}({})", l.surface, l.role))
                .collect::<Vec<_>>()
                .join("+");
            evidence.push(format!("particle_stack:{layer_summary}"));
        }

        RelationExplanation {
            id,
            target_kind: rule.target_kind,
            l7_ref_id,
            entry_id: rule.entry_id.clone(),
            short_label,
            refined_role_title,
            preserves_l7_label,
            status,
            resolved_sense_id,
            candidate_sense_ids,
            representative_surface,
            representative_range,
            representative_morpheme_indices,
            source_surface: eval.source_surface.to_string(),
            source_range,
            source_morpheme_indices,
            target_surface: eval.target_surface.to_string(),
            target_range,
            target_morpheme_indices,
            particle_stack,
            related_l4_operator_ids,
            related_occurrence_id: None,
            clause_relation_kind,
            evidence,
        }
    }

    // ========================================================================
    // 五、格助词与助词叠加栈解释（子域 B1 / B2）
    // ========================================================================

    fn explain_case_relation(&self, cr: &BasicCaseRelation) -> Option<RelationExplanation> {
        let arg_b = self.bunsetsu_by_id.get(cr.argument_bunsetsu_id.as_str()).copied()?;
        let pred_b = cr
            .predicate_bunsetsu_id
            .as_deref()
            .and_then(|id| self.bunsetsu_by_id.get(id).copied());

        let source_range = cr.argument_char_range;
        let source_surface = self.slice(source_range);
        let source_morpheme_indices = arg_b.head_morpheme_indices.clone();

        let (target_range, target_surface, target_morpheme_indices) = if let Some(pb) = pred_b {
            (
                pb.head_morpheme_range,
                self.slice(pb.head_morpheme_range),
                pb.head_morpheme_indices.clone(),
            )
        } else {
            ([source_range[1], source_range[1]], String::new(), Vec::new())
        };

        // 收集论元文节末尾所有格/附属助词（以完整捕获助词叠加栈）
        let mut marker_ms = cr.marker_morpheme_indices.clone();
        if marker_ms.is_empty() {
            marker_ms = arg_b.attachments.case_morpheme_indices.clone();
        } else {
            let max_m = *marker_ms.iter().max().unwrap_or(&0);
            for &m in &arg_b.attachments.case_morpheme_indices {
                if m > max_m && !marker_ms.contains(&m) {
                    marker_ms.push(m);
                }
            }
            marker_ms.sort_unstable();
            marker_ms.dedup();
        }

        let mut rep_range = if !marker_ms.is_empty() {
            self.range_of_morphemes(&marker_ms)
        } else {
            source_range
        };
        let mut rep_surface = if !marker_ms.is_empty() {
            self.slice(rep_range)
        } else {
            cr.marker_surface.clone()
        };

        // 若该格标记已被子域 A 复合格助词（G1）吸收，直接关联该构式
        if cr.marker_kind == BasicCaseMarkerKind::CompoundCase
            || cr.role == BasicArgumentRole::CompoundOblique
        {
            if let Some(occ) = self.find_governing_occurrence(
                rep_range,
                &[ConstructionCategory::CompoundPostposition],
            ) {
                let short_label = compact_short_label(
                    occ.refined_role.as_deref().unwrap_or("复合格"),
                );
                return Some(RelationExplanation {
                    id: format!("rel:{}", cr.id),
                    target_kind: RelationTargetKind::CaseRelation,
                    l7_ref_id: cr.id.clone(),
                    entry_id: occ.entry_id.clone(),
                    short_label,
                    refined_role_title: occ
                        .refined_role
                        .clone()
                        .unwrap_or_else(|| "复合格助词".into()),
                    preserves_l7_label: false,
                    status: occ.status,
                    resolved_sense_id: occ.resolved_sense_id.clone(),
                    candidate_sense_ids: occ.candidate_sense_ids.clone(),
                    representative_surface: occ.actual_surface.clone(),
                    representative_range: occ.skeleton_ranges.first().copied().unwrap_or(rep_range),
                    representative_morpheme_indices: marker_ms,
                    source_surface,
                    source_range,
                    source_morpheme_indices,
                    target_surface,
                    target_range,
                    target_morpheme_indices,
                    particle_stack: Vec::new(),
                    related_l4_operator_ids: Vec::new(),
                    related_occurrence_id: Some(occ.id.clone()),
                    clause_relation_kind: occ.clause_relation_kind,
                    evidence: vec![format!("governed_by:{}", occ.rule_id)],
                });
            }
        }

        let stack = if cr.marker_kind == BasicCaseMarkerKind::ZeroMarked || rep_surface.is_empty() {
            rep_surface = source_surface.clone();
            rep_range = source_range;
            marker_ms = source_morpheme_indices.clone();
            Vec::new()
        } else {
            self.decompose_particle_stack(&marker_ms)
        };

        let eff_marker = if !stack.is_empty() {
            stack.iter().map(|l| l.surface.as_str()).collect::<String>()
        } else if cr.marker_kind == BasicCaseMarkerKind::ZeroMarked {
            String::new()
        } else {
            rep_surface.clone()
        };
        let primary_particle = if cr.marker_kind == BasicCaseMarkerKind::ZeroMarked {
            None
        } else {
            stack
                .first()
                .map(|l| l.surface.clone())
                .or_else(|| (!rep_surface.is_empty()).then(|| rep_surface.clone()))
        };

        let head_lemma = pred_b.map(|pb| self.bunsetsu_head_lemma(pb)).unwrap_or_default();
        let pred_ops = pred_b.map(|pb| self.bunsetsu_l4_op_kinds(pb)).unwrap_or_default();
        let arg_ops = self.bunsetsu_l4_op_kinds(arg_b);
        let arg_entity = cr
            .entity_label
            .as_deref()
            .or_else(|| self.entity_label_for_bunsetsu(arg_b));
        let arg_lemma = self.bunsetsu_head_lemma(arg_b);

        let eval = RelEvalInput {
            target_kind: RelationTargetKind::CaseRelation,
            arg_b,
            head_b: pred_b,
            source_surface: &source_surface,
            target_surface: &target_surface,
            arg_lemma,
            head_lemma,
            arg_entity,
            head_entity: pred_b.and_then(|pb| self.entity_label_for_bunsetsu(pb)),
            pred_ops,
            arg_ops,
            cr_role: Some(cr.role),
            marker_kind: Some(cr.marker_kind),
            method: None,
            eff_marker,
            primary_particle,
            stack: &stack,
            dep_label: arg_b.dep_label.as_deref(),
        };

        if let Some(rule) = self.select_rule(&eval) {
            return Some(self.build_explanation_from_rule(
                rule,
                &eval,
                format!("rel:{}", cr.id),
                cr.id.clone(),
                rep_surface,
                rep_range,
                marker_ms,
                source_range,
                source_morpheme_indices,
                target_range,
                target_morpheme_indices,
                stack.len() >= 2,
            ));
        }

        Some(RelationExplanation {
            id: format!("rel:{}", cr.id),
            target_kind: RelationTargetKind::CaseRelation,
            l7_ref_id: cr.id.clone(),
            entry_id: "relation.mod.general_dep".into(),
            short_label: "对象".into(),
            refined_role_title: "格成分关联".into(),
            preserves_l7_label: false,
            status: AnalysisStatus::Observed,
            resolved_sense_id: None,
            candidate_sense_ids: Vec::new(),
            representative_surface: rep_surface,
            representative_range: rep_range,
            representative_morpheme_indices: marker_ms,
            source_surface,
            source_range,
            source_morpheme_indices,
            target_surface,
            target_range,
            target_morpheme_indices,
            particle_stack: stack,
            related_l4_operator_ids: Vec::new(),
            related_occurrence_id: None,
            clause_relation_kind: None,
            evidence: vec!["case_fallback".into()],
        })
    }

    // ========================================================================
    // 六、修饰与从句关系解释（子域 B3 & 子域 D）
    // ========================================================================

    fn explain_modification(&self, mr: &ModificationRelation) -> Option<RelationExplanation> {
        let mod_b = self.bunsetsu_by_id.get(mr.modifier_id.as_str()).copied()?;
        let head_b = self.bunsetsu_by_id.get(mr.head_id.as_str()).copied()?;

        let source_range = mr.modifier_range;
        let source_surface = self.slice(source_range);
        let source_morpheme_indices = mod_b.head_morpheme_indices.clone();

        let target_range = mr.head_range;
        let target_surface = self.slice(target_range);
        let target_morpheme_indices = head_b.head_morpheme_indices.clone();

        let mut marker_ms: Vec<usize> = Vec::new();
        marker_ms.extend_from_slice(&mod_b.attachments.connective_morpheme_indices);
        if marker_ms.is_empty() {
            marker_ms.extend_from_slice(&mod_b.attachments.case_morpheme_indices);
        }
        marker_ms.sort_unstable();
        marker_ms.dedup();

        let rep_range = if !marker_ms.is_empty() {
            self.range_of_morphemes(&marker_ms)
        } else {
            mod_b.head_morpheme_range
        };
        let rep_surface = mr
            .marker_surface
            .clone()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| self.slice(rep_range));

        // 检查是否已由子域 A（G1/G2/G5）主导
        if let Some(occ) = self.find_governing_occurrence(
            rep_range,
            &[
                ConstructionCategory::CompoundPostposition,
                ConstructionCategory::ClausalConnective,
                ConstructionCategory::AdnominalQuotation,
            ],
        ) {
            let short_label = compact_short_label(
                occ.refined_role
                    .as_deref()
                    .unwrap_or_else(|| default_mod_short_label(mr.method)),
            );
            return Some(RelationExplanation {
                id: format!("rel:{}", mr.id),
                target_kind: RelationTargetKind::Modification,
                l7_ref_id: mr.id.clone(),
                entry_id: occ.entry_id.clone(),
                short_label,
                refined_role_title: occ
                    .refined_role
                    .clone()
                    .unwrap_or_else(|| occ.category.zh_label().into()),
                preserves_l7_label: false,
                status: occ.status,
                resolved_sense_id: occ.resolved_sense_id.clone(),
                candidate_sense_ids: occ.candidate_sense_ids.clone(),
                representative_surface: occ.actual_surface.clone(),
                representative_range: occ.skeleton_ranges.first().copied().unwrap_or(rep_range),
                representative_morpheme_indices: marker_ms,
                source_surface,
                source_range,
                source_morpheme_indices,
                target_surface,
                target_range,
                target_morpheme_indices,
                particle_stack: Vec::new(),
                related_l4_operator_ids: Vec::new(),
                related_occurrence_id: Some(occ.id.clone()),
                clause_relation_kind: occ.clause_relation_kind,
                evidence: vec![format!("governed_by:{}", occ.rule_id)],
            });
        }

        let tail_surface: String = marker_ms
            .iter()
            .map(|&m| self.morphemes[m].surface.as_str())
            .collect();
        let eff_marker = if !tail_surface.is_empty() {
            tail_surface
        } else {
            rep_surface.clone()
        };

        let needs_stack = matches!(
            mr.method,
            ModificationMethod::CaseAttributive | ModificationMethod::ClausalAdverbial
        );
        let stack = if needs_stack && !marker_ms.is_empty() {
            self.decompose_particle_stack(&marker_ms)
        } else {
            Vec::new()
        };

        let (eff_rep_surface, eff_rep_range, eff_rep_ms) = match mr.method {
            ModificationMethod::AdnominalClause => (
                self.slice(mod_b.head_morpheme_range),
                mod_b.head_morpheme_range,
                mod_b.head_morpheme_indices.clone(),
            ),
            ModificationMethod::Determiner | ModificationMethod::AdverbialDirect => (
                source_surface.clone(),
                source_range,
                source_morpheme_indices.clone(),
            ),
            _ => (rep_surface, rep_range, marker_ms),
        };

        let head_lemma = self.bunsetsu_head_lemma(head_b);
        let arg_lemma = self.bunsetsu_head_lemma(mod_b);
        let pred_ops = self.bunsetsu_l4_op_kinds(head_b);
        let arg_ops = self.bunsetsu_l4_op_kinds(mod_b);

        let eval = RelEvalInput {
            target_kind: RelationTargetKind::Modification,
            arg_b: mod_b,
            head_b: Some(head_b),
            source_surface: &source_surface,
            target_surface: &target_surface,
            arg_lemma,
            head_lemma,
            arg_entity: self.entity_label_for_bunsetsu(mod_b),
            head_entity: self.entity_label_for_bunsetsu(head_b),
            pred_ops,
            arg_ops,
            cr_role: None,
            marker_kind: None,
            method: Some(mr.method),
            eff_marker,
            primary_particle: None,
            stack: &stack,
            dep_label: mod_b.dep_label.as_deref(),
        };

        if let Some(rule) = self.select_rule(&eval) {
            return Some(self.build_explanation_from_rule(
                rule,
                &eval,
                format!("rel:{}", mr.id),
                mr.id.clone(),
                eff_rep_surface,
                eff_rep_range,
                eff_rep_ms,
                source_range,
                source_morpheme_indices,
                target_range,
                target_morpheme_indices,
                !stack.is_empty(),
            ));
        }

        Some(RelationExplanation {
            id: format!("rel:{}", mr.id),
            target_kind: RelationTargetKind::Modification,
            l7_ref_id: mr.id.clone(),
            entry_id: "relation.mod.general_dep".into(),
            short_label: default_mod_short_label(mr.method).into(),
            refined_role_title: "一般修饰关联".into(),
            preserves_l7_label: true,
            status: AnalysisStatus::Observed,
            resolved_sense_id: None,
            candidate_sense_ids: Vec::new(),
            representative_surface: eff_rep_surface,
            representative_range: eff_rep_range,
            representative_morpheme_indices: eff_rep_ms,
            source_surface,
            source_range,
            source_morpheme_indices,
            target_surface,
            target_range,
            target_morpheme_indices,
            particle_stack: stack,
            related_l4_operator_ids: Vec::new(),
            related_occurrence_id: None,
            clause_relation_kind: None,
            evidence: vec!["mod_fallback".into()],
        })
    }

    fn explain_coordination(
        &self,
        co: &crate::phrase::CoordinationLink,
    ) -> Option<RelationExplanation> {
        let left_b = self.bunsetsu_by_id.get(co.left_bunsetsu_id.as_str()).copied()?;
        let right_b = self.bunsetsu_by_id.get(co.right_bunsetsu_id.as_str()).copied()?;
        let marker_ms = left_b.attachments.case_morpheme_indices.clone();
        let rep_range = if !marker_ms.is_empty() {
            self.range_of_morphemes(&marker_ms)
        } else {
            left_b.head_morpheme_range
        };
        let rep_surface = co
            .marker_surface
            .clone()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| self.slice(rep_range));
        let source_surface = self.slice(left_b.head_morpheme_range);
        let target_surface = self.slice(right_b.head_morpheme_range);

        let eval = RelEvalInput {
            target_kind: RelationTargetKind::Coordination,
            arg_b: left_b,
            head_b: Some(right_b),
            source_surface: &source_surface,
            target_surface: &target_surface,
            arg_lemma: self.bunsetsu_head_lemma(left_b),
            head_lemma: self.bunsetsu_head_lemma(right_b),
            arg_entity: self.entity_label_for_bunsetsu(left_b),
            head_entity: self.entity_label_for_bunsetsu(right_b),
            pred_ops: self.bunsetsu_l4_op_kinds(right_b),
            arg_ops: self.bunsetsu_l4_op_kinds(left_b),
            cr_role: None,
            marker_kind: None,
            method: None,
            eff_marker: rep_surface.clone(),
            primary_particle: None,
            stack: &[],
            dep_label: left_b.dep_label.as_deref(),
        };

        if let Some(rule) = self.select_rule(&eval) {
            let mut rel = self.build_explanation_from_rule(
                rule,
                &eval,
                format!("rel:{}", co.id),
                co.id.clone(),
                rep_surface,
                rep_range,
                marker_ms,
                left_b.head_morpheme_range,
                left_b.head_morpheme_indices.clone(),
                right_b.head_morpheme_range,
                right_b.head_morpheme_indices.clone(),
                false,
            );
            rel.status = co.status;
            return Some(rel);
        }

        Some(RelationExplanation {
            id: format!("rel:{}", co.id),
            target_kind: RelationTargetKind::Coordination,
            l7_ref_id: co.id.clone(),
            entry_id: "relation.mod.coordination".into(),
            short_label: "并列".into(),
            refined_role_title: "成分并列".into(),
            preserves_l7_label: true,
            status: co.status,
            resolved_sense_id: None,
            candidate_sense_ids: Vec::new(),
            representative_surface: rep_surface,
            representative_range: rep_range,
            representative_morpheme_indices: marker_ms,
            source_surface,
            source_range: left_b.head_morpheme_range,
            source_morpheme_indices: left_b.head_morpheme_indices.clone(),
            target_surface,
            target_range: right_b.head_morpheme_range,
            target_morpheme_indices: right_b.head_morpheme_indices.clone(),
            particle_stack: Vec::new(),
            related_l4_operator_ids: Vec::new(),
            related_occurrence_id: None,
            clause_relation_kind: None,
            evidence: vec!["coordination".into()],
        })
    }

    fn explain_bunsetsu_dep(
        &self,
        src_b: &NormalizedBunsetsu,
        target_id: &str,
    ) -> Option<RelationExplanation> {
        let tgt_b = self.bunsetsu_by_id.get(target_id).copied()?;
        let source_range = src_b.head_morpheme_range;
        let source_surface = self.slice(source_range);
        let target_range = tgt_b.head_morpheme_range;
        let target_surface = self.slice(target_range);

        // 若该文节命中了子域 A 话语接续（G6），直接关联
        if let Some(occ) = self.find_governing_occurrence(
            src_b.char_range,
            &[ConstructionCategory::DiscourseConnective],
        ) {
            let slabel = compact_short_label(occ.refined_role.as_deref().unwrap_or("衔接"));
            return Some(RelationExplanation {
                id: format!("rel:bdep:{}:{}", src_b.id, tgt_b.id),
                target_kind: RelationTargetKind::BunsetsuDep,
                l7_ref_id: format!("bdep:{}->{}", src_b.id, tgt_b.id),
                entry_id: occ.entry_id.clone(),
                short_label: slabel,
                refined_role_title: occ
                    .refined_role
                    .clone()
                    .unwrap_or_else(|| "话语接续".into()),
                preserves_l7_label: false,
                status: occ.status,
                resolved_sense_id: occ.resolved_sense_id.clone(),
                candidate_sense_ids: occ.candidate_sense_ids.clone(),
                representative_surface: occ.actual_surface.clone(),
                representative_range: occ.skeleton_ranges.first().copied().unwrap_or(src_b.char_range),
                representative_morpheme_indices: src_b.head_morpheme_indices.clone(),
                source_surface,
                source_range,
                source_morpheme_indices: src_b.head_morpheme_indices.clone(),
                target_surface,
                target_range,
                target_morpheme_indices: tgt_b.head_morpheme_indices.clone(),
                particle_stack: Vec::new(),
                related_l4_operator_ids: Vec::new(),
                related_occurrence_id: Some(occ.id.clone()),
                clause_relation_kind: occ.clause_relation_kind,
                evidence: vec![format!("bunsetsu_dep:governed_by:{}", occ.rule_id)],
            });
        }

        let dep = src_b.dep_label.as_deref().unwrap_or("");
        let eval = RelEvalInput {
            target_kind: RelationTargetKind::BunsetsuDep,
            arg_b: src_b,
            head_b: Some(tgt_b),
            source_surface: &source_surface,
            target_surface: &target_surface,
            arg_lemma: self.bunsetsu_head_lemma(src_b),
            head_lemma: self.bunsetsu_head_lemma(tgt_b),
            arg_entity: self.entity_label_for_bunsetsu(src_b),
            head_entity: self.entity_label_for_bunsetsu(tgt_b),
            pred_ops: self.bunsetsu_l4_op_kinds(tgt_b),
            arg_ops: self.bunsetsu_l4_op_kinds(src_b),
            cr_role: None,
            marker_kind: None,
            method: None,
            eff_marker: dep.to_string(),
            primary_particle: None,
            stack: &[],
            dep_label: Some(dep),
        };

        if let Some(rule) = self.select_rule(&eval) {
            return Some(self.build_explanation_from_rule(
                rule,
                &eval,
                format!("rel:bdep:{}:{}", src_b.id, tgt_b.id),
                format!("bdep:{}->{}", src_b.id, tgt_b.id),
                source_surface.clone(),
                source_range,
                src_b.head_morpheme_indices.clone(),
                source_range,
                src_b.head_morpheme_indices.clone(),
                target_range,
                tgt_b.head_morpheme_indices.clone(),
                false,
            ));
        }

        Some(RelationExplanation {
            id: format!("rel:bdep:{}:{}", src_b.id, tgt_b.id),
            target_kind: RelationTargetKind::BunsetsuDep,
            l7_ref_id: format!("bdep:{}->{}", src_b.id, tgt_b.id),
            entry_id: "relation.mod.general_dep".into(),
            short_label: "限定".into(),
            refined_role_title: "一般句法关联".into(),
            preserves_l7_label: false,
            status: AnalysisStatus::Observed,
            resolved_sense_id: None,
            candidate_sense_ids: Vec::new(),
            representative_surface: source_surface.clone(),
            representative_range: source_range,
            representative_morpheme_indices: src_b.head_morpheme_indices.clone(),
            source_surface,
            source_range,
            source_morpheme_indices: src_b.head_morpheme_indices.clone(),
            target_surface,
            target_range,
            target_morpheme_indices: tgt_b.head_morpheme_indices.clone(),
            particle_stack: Vec::new(),
            related_l4_operator_ids: Vec::new(),
            related_occurrence_id: None,
            clause_relation_kind: None,
            evidence: vec![format!("bunsetsu_dep:{dep}")],
        })
    }
}

// ============================================================================
// 七、辅助判断与助词分层识别
// ============================================================================

fn mod_method_name(method: ModificationMethod) -> &'static str {
    match method {
        ModificationMethod::NoAttributive => "no_attributive",
        ModificationMethod::CaseAttributive => "case_attributive",
        ModificationMethod::AdnominalClause => "adnominal_clause",
        ModificationMethod::CopulaAttributive => "copula_attributive",
        ModificationMethod::AppositiveToiu => "appositive_toiu",
        ModificationMethod::Determiner => "determiner",
        ModificationMethod::AdverbialDirect => "adverbial_direct",
        ModificationMethod::AdjectivalContinuative => "adjectival_continuative",
        ModificationMethod::ClausalAdverbial => "clausal_adverbial",
    }
}

fn resolve_dynamic_short_label(
    strategy: &str,
    eval: &RelEvalInput<'_>,
    default_label: &str,
) -> Option<String> {
    match strategy {
        "no_case_suffix" => {
            let lbl = match eval.eff_marker.as_str() {
                "のは" => "主题",
                "のが" => "主语",
                "のを" => "直宾",
                _ => "内容",
            };
            Some(lbl.into())
        }
        "stack_role_inferred" => {
            let inner_case = eval.stack.iter().find(|l| l.role == "case").map(|l| l.surface.as_str());
            let outer_role = eval.stack.last().map(|l| l.role.as_str()).unwrap_or("");
            let lbl = match (inner_case, outer_role) {
                (Some("から"), _) => "起点",
                (Some("まで"), _) => "终点",
                (Some("より"), _) => "基准",
                (Some("へ"), _) => "着点",
                (Some("と"), "topic_contrast") => "对比",
                (Some("に"), _) => "对象",
                (Some("で"), _) => "范围",
                (_, "topic_contrast") => "对比",
                (_, "additive") => "追加",
                (_, "limitative") => "限定",
                (_, "emphatic") => "强调",
                (_, "exemplification") => "列举",
                _ => default_label,
            };
            Some(lbl.into())
        }
        _ => None,
    }
}

fn is_manner_ni_argument(
    ctx: &RelContext<'_>,
    arg_b: &NormalizedBunsetsu,
    arg_surface: &str,
    arg_lemma: &str,
    arg_entity: Option<&str>,
    pred_lemma: &str,
) -> bool {
    if arg_b.head_identity.ud_pos == UdPos::Adj
        || arg_b
            .head_morpheme_indices
            .iter()
            .any(|&m| ctx.pos_sub2(m) == "形状詞可能")
    {
        return true;
    }
    let is_time_like = arg_entity
        .is_some_and(|e| e.starts_with("Date") || e.starts_with("Time") || e.starts_with("Era"))
        || TIME_NOUN_HINTS
            .iter()
            .any(|h| arg_surface.ends_with(h) || arg_lemma == *h);
    if is_time_like {
        return false;
    }
    if MANNER_NI_NOUN_HINTS
        .iter()
        .any(|h| arg_surface.ends_with(h) || arg_lemma == *h)
    {
        return true;
    }
    if arg_b
        .head_morpheme_indices
        .iter()
        .any(|&m| ctx.pos_sub2(m) == "副詞可能")
    {
        return true;
    }
    if arg_b.head_morpheme_indices.iter().any(|&m| {
        ctx.source_tokens
            .get(m)
            .and_then(crate::adverb::for_token)
            .is_some()
    }) {
        return true;
    }
    if arg_entity.is_some_and(|e| e.starts_with("Animal_Part") || e.starts_with("Body_Part"))
        && !EXISTENTIAL_STATIC_PREDICATES.contains(&pred_lemma)
        && !MOTION_GOAL_PREDICATES.contains(&pred_lemma)
        && !CHANGE_RESULT_PREDICATES.contains(&pred_lemma)
        && !INTERPERSONAL_TARGET_PREDICATES.contains(&pred_lemma)
        && !matches!(
            pred_lemma,
            "取る" | "入る" | "入れる" | "置く" | "触る" | "触れる" | "乗る" | "載る"
        )
    {
        return true;
    }
    false
}

fn classify_particle_layer(
    surface: &str,
    lemma: &str,
    _pos0: &str,
    pos1: &str,
) -> (&'static str, &'static str, Option<&'static str>) {
    match surface {
        "が" => ("case", "格关系", Some("relation.case.ga")),
        "を" => ("case", "格关系", Some("relation.case.wo")),
        "に" => ("case", "格关系", Some("relation.case.ni")),
        "で" => ("case", "格关系", Some("relation.case.de")),
        "へ" => ("case", "格关系", Some("relation.case.he")),
        "から" if pos1 != "接続助詞" => ("case", "格关系", Some("relation.case.kara")),
        "まで" => ("case", "格关系", Some("relation.case.made")),
        "より" => ("case", "格关系", Some("relation.case.yori")),
        "と" if pos1 != "接続助詞" => ("case", "格关系", Some("relation.case.to")),
        "の" | "ん" => ("nominalizer", "名词化", Some("relation.mod.nominalized_no")),
        "は" => ("topic_contrast", "主题与对比", Some("relation.case.ha")),
        "も" => ("additive", "同类追加", Some("relation.case.mo")),
        "だけ" | "ばかり" | "しか" | "くらい" | "ぐらい" | "ほど" | "きり" | "のみ" => {
            ("limitative", "范围限定", None)
        }
        "こそ" | "さえ" | "すら" | "だって" => ("emphatic", "强调凸显", None),
        "とか" | "など" | "なんか" | "なんて" | "やら" | "だの" => {
            ("exemplification", "举例列举", Some("relation.stack.toka"))
        }
        "って" => ("quotative", "引述标记", Some("relation.mod.tte_quote")),
        "て" | "のに" | "けど" | "けれど" | "けれども" | "ながら" | "つつ" | "から" | "ので"
        | "ば" | "たら" | "なら" | "し" | "たり" | "だり" => ("conjunctive", "分句接续", None),
        "か" | "ね" | "よ" | "な" | "さ" | "わ" | "ぞ" | "ぜ" | "かな" | "よね" | "じゃん" => {
            ("sentence_final", "句末语气", None)
        }
        _ => match lemma {
            "の" => ("nominalizer", "名词化", Some("relation.mod.nominalized_no")),
            _ => ("case", "格关系", None),
        },
    }
}

fn default_mod_short_label(method: ModificationMethod) -> &'static str {
    match method {
        ModificationMethod::NoAttributive => "の连体",
        ModificationMethod::CaseAttributive => "格连体",
        ModificationMethod::AdnominalClause => "连体句",
        ModificationMethod::CopulaAttributive => "な连体",
        ModificationMethod::AppositiveToiu => "同位",
        ModificationMethod::Determiner => "限定",
        ModificationMethod::AdverbialDirect => "副修",
        ModificationMethod::AdjectivalContinuative => "方式",
        ModificationMethod::ClausalAdverbial => "继起",
    }
}

fn compact_short_label(label: &str) -> String {
    let chars: Vec<char> = label.chars().collect();
    if chars.len() <= 4 {
        label.to_string()
    } else {
        chars.into_iter().take(4).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{FeatureField, FIELD_LABELS, FIELD_NAMES};
    use crate::morphology::{MorphologyChain, MorphologyOperator, MorphologyRole, MorphologyState};
    use crate::phrase::{BunsetsuAttachments, GrammaticalIdentity, TokenIdentity};

    fn tok(idx: usize, surface: &str, start: usize, pos0: &str, pos1: &str, lemma: &str) -> (ProviderToken, MorphemeToken) {
        let end = start + surface.chars().count();
        let mut fields: Vec<FeatureField> = (0..29)
            .map(|i| FeatureField {
                index: i,
                name: FIELD_NAMES[i].into(),
                label: FIELD_LABELS[i].into(),
                raw: None,
                value: None,
            })
            .collect();
        fields[0].value = Some(pos0.into());
        fields[1].value = Some(pos1.into());
        fields[7].value = Some(lemma.into());
        let pt = ProviderToken {
            index: idx,
            surface: surface.into(),
            char_range: [start, end],
            byte_range: [0, 0],
            lexicon_type: "test".into(),
            left_id: 0,
            right_id: 0,
            word_cost: 0,
            total_cost: 0,
            raw_feature: String::new(),
            fields,
        };
        let mt = MorphemeToken {
            id: format!("m{idx}"),
            source_index: idx,
            surface: surface.into(),
            char_range: [start, end],
            pos: [Some(pos0.into()), Some(pos1.into()), None, None],
            lemma: Some(lemma.into()),
            reading: None,
            query_forms: Vec::new(),
        };
        (pt, mt)
    }

    #[test]
    fn decomposes_multi_layer_particle_stack_and_classifies_case_ni_and_de() {
        // 句例：「彼とだけは七時に電車で部屋にいる」的合成结构检验
        let text = "彼とだけは七時に電車でいる";
        let specs = [
            ("彼", "代名詞", "一般", "彼", UdPos::Pron),
            ("と", "助詞", "格助詞", "と", UdPos::Adp),
            ("だけ", "助詞", "副助詞", "だけ", UdPos::Adp),
            ("は", "助詞", "係助詞", "は", UdPos::Adp),
            ("七時", "名詞", "普通名詞", "七時", UdPos::Noun),
            ("に", "助詞", "格助詞", "に", UdPos::Adp),
            ("電車", "名詞", "普通名詞", "電車", UdPos::Noun),
            ("で", "助詞", "格助詞", "で", UdPos::Adp),
            ("いる", "動詞", "非自立可能", "いる", UdPos::Verb),
        ];
        let mut pts = Vec::new();
        let mut mts = Vec::new();
        let mut tis = Vec::new();
        let mut c = 0usize;
        for (i, (surf, p0, p1, lem, ud)) in specs.iter().enumerate() {
            let (pt, mt) = tok(i, surf, c, p0, p1, lem);
            tis.push(TokenIdentity {
                morpheme_index: i,
                ginza_token_id: None,
                char_range: mt.char_range,
                bunsetu_position: None,
                bunsetu_bi_label: None,
                norm_form: None,
                identity: GrammaticalIdentity::observed(*ud, None, vec![]),
            });
            c = mt.char_range[1];
            pts.push(pt);
            mts.push(mt);
        }

        let b0 = NormalizedBunsetsu {
            id: "b0".into(),
            char_range: [0, 5],
            morpheme_indices: vec![0, 1, 2, 3],
            ginza_token_ids: vec![],
            head_morpheme_range: [0, 1],
            head_morpheme_indices: vec![0],
            head_chain_id: None,
            head_identity: GrammaticalIdentity::observed(UdPos::Pron, None, vec![]),
            attachments: BunsetsuAttachments {
                case_morpheme_indices: vec![1, 2, 3],
                ..Default::default()
            },
            is_predicate: false,
            dep_target_bunsetsu_id: Some("b3".into()),
            dep_label: Some("obl".into()),
            adjustments: vec![],
            status: AnalysisStatus::Observed,
        };
        let b1 = NormalizedBunsetsu {
            id: "b1".into(),
            char_range: [5, 8],
            morpheme_indices: vec![4, 5],
            ginza_token_ids: vec![],
            head_morpheme_range: [5, 7],
            head_morpheme_indices: vec![4],
            head_chain_id: None,
            head_identity: GrammaticalIdentity::observed(UdPos::Noun, None, vec![]),
            attachments: BunsetsuAttachments {
                case_morpheme_indices: vec![5],
                ..Default::default()
            },
            is_predicate: false,
            dep_target_bunsetsu_id: Some("b3".into()),
            dep_label: Some("obl".into()),
            adjustments: vec![],
            status: AnalysisStatus::Observed,
        };
        let b2 = NormalizedBunsetsu {
            id: "b2".into(),
            char_range: [8, 11],
            morpheme_indices: vec![6, 7],
            ginza_token_ids: vec![],
            head_morpheme_range: [8, 10],
            head_morpheme_indices: vec![6],
            head_chain_id: None,
            head_identity: GrammaticalIdentity::observed(UdPos::Noun, None, vec![]),
            attachments: BunsetsuAttachments {
                case_morpheme_indices: vec![7],
                ..Default::default()
            },
            is_predicate: false,
            dep_target_bunsetsu_id: Some("b3".into()),
            dep_label: Some("obl".into()),
            adjustments: vec![],
            status: AnalysisStatus::Observed,
        };
        let b3 = NormalizedBunsetsu {
            id: "b3".into(),
            char_range: [11, 13],
            morpheme_indices: vec![8],
            ginza_token_ids: vec![],
            head_morpheme_range: [11, 13],
            head_morpheme_indices: vec![8],
            head_chain_id: None,
            head_identity: GrammaticalIdentity::observed(UdPos::Verb, None, vec![]),
            attachments: BunsetsuAttachments::default(),
            is_predicate: true,
            dep_target_bunsetsu_id: None,
            dep_label: Some("root".into()),
            adjustments: vec![],
            status: AnalysisStatus::Observed,
        };

        let phrase = PhraseArtifact {
            schema: crate::phrase::SCHEMA.into(),
            token_identities: tis,
            bunsetsu: vec![b0, b1, b2, b3],
            case_relations: vec![
                BasicCaseRelation {
                    id: "case:0".into(),
                    argument_bunsetsu_id: "b0".into(),
                    argument_phrase_id: None,
                    argument_char_range: [0, 1],
                    marker_kind: BasicCaseMarkerKind::TopicFocus,
                    marker_surface: "とだけは".into(),
                    marker_morpheme_indices: vec![1, 2, 3],
                    role: BasicArgumentRole::Oblique,
                    predicate_bunsetsu_id: Some("b3".into()),
                    clause_id: None,
                    entity_label: None,
                    evidence: vec![],
                    status: AnalysisStatus::Observed,
                },
                BasicCaseRelation {
                    id: "case:1".into(),
                    argument_bunsetsu_id: "b1".into(),
                    argument_phrase_id: None,
                    argument_char_range: [5, 7],
                    marker_kind: BasicCaseMarkerKind::SimpleCase,
                    marker_surface: "に".into(),
                    marker_morpheme_indices: vec![5],
                    role: BasicArgumentRole::IndirectTarget,
                    predicate_bunsetsu_id: Some("b3".into()),
                    clause_id: None,
                    entity_label: None,
                    evidence: vec![],
                    status: AnalysisStatus::Observed,
                },
                BasicCaseRelation {
                    id: "case:2".into(),
                    argument_bunsetsu_id: "b2".into(),
                    argument_phrase_id: None,
                    argument_char_range: [8, 10],
                    marker_kind: BasicCaseMarkerKind::SimpleCase,
                    marker_surface: "で".into(),
                    marker_morpheme_indices: vec![7],
                    role: BasicArgumentRole::Oblique,
                    predicate_bunsetsu_id: Some("b3".into()),
                    clause_id: None,
                    entity_label: None,
                    evidence: vec![],
                    status: AnalysisStatus::Observed,
                },
            ],
            ..PhraseArtifact::default()
        };
        let morph = MorphologyArtifact {
            schema: crate::morphology::SCHEMA.into(),
            chains: vec![],
            occurrences: vec![],
            diagnostics: vec![],
        };

        let rels = build_relation_explanations(
            text,
            &pts,
            &mts,
            &morph,
            &phrase,
            &[],
            crate::construction::builtin_relation_rules(),
        );
        assert_eq!(rels.len(), 3);

        // とだけは -> 专属词条 3 层助词叠加栈
        assert_eq!(rels[0].entry_id, "relation.stack.to_dake_ha");
        assert_eq!(
            rels[0].resolved_sense_id.as_deref(),
            Some("exclusive_comitative_topic")
        );
        assert_eq!(rels[0].particle_stack.len(), 3);
        assert_eq!(rels[0].particle_stack[0].role, "case");
        assert_eq!(rels[0].particle_stack[1].role, "limitative");
        assert_eq!(rels[0].particle_stack[2].role, "topic_contrast");

        // 七時に -> 时间点
        assert_eq!(rels[1].entry_id, "relation.case.ni");
        assert_eq!(rels[1].short_label, "时间");
        assert_eq!(rels[1].resolved_sense_id.as_deref(), Some("time_point"));

        // 電車で -> 手段
        assert_eq!(rels[2].entry_id, "relation.case.de");
        assert_eq!(rels[2].short_label, "手段");
        assert_eq!(rels[2].resolved_sense_id.as_deref(), Some("means_tool"));
    }

    #[test]
    fn bridges_te_clausal_adverbial_with_l4_operator_without_shadowing() {
        let text = "食べて寝る";
        let (pt0, mt0) = tok(0, "食べ", 0, "動詞", "一般", "食べる");
        let (pt1, mt1) = tok(1, "て", 2, "助詞", "接続助詞", "て");
        let (pt2, mt2) = tok(2, "寝る", 3, "動詞", "一般", "寝る");
        let pts = vec![pt0, pt1, pt2];
        let mts = vec![mt0, mt1, mt2];
        let morph = MorphologyArtifact {
            schema: crate::morphology::SCHEMA.into(),
            chains: vec![MorphologyChain {
                adverb_capabilities: None,
                chain_id: "c0".into(),
                anchor_morpheme: 0,
                anchor_range: [0, 2],
                morpheme_range: [0, 2],
                char_range: [0, 3],
                role: MorphologyRole::Lexical,
                base_lexeme: "食べる".into(),
                surface_form: "食べて".into(),
                dictionary_form: "食べる".into(),
                lemma_form: "食べる".into(),
                lookup_form: "食べる".into(),
                display_form: "食べる".into(),
                parent_chain_id: None,
                source_ranges: vec![[0, 3]],
                operators: vec![MorphologyOperator {
                    operator_id: "c0:op1".into(),
                    kind: "te_connection".into(),
                    source_morpheme_range: [1, 2],
                    char_range: [2, 3],
                    output_state: String::new(),
                    input_state: String::new(),
                    concept_id: "te_connection".into(),
                    confidence: 1.0,
                    evidence: vec![],
                    candidates: vec![],
                    label: "て形".into(),
                    description: String::new(),
                    state_before: MorphologyState::default(),
                    state_after: MorphologyState::default(),
                    normalized_form: None,
                    stage: String::new(),
                    executor: String::new(),
                    rule_group: String::new(),
                    input_category: String::new(),
                    output_category: String::new(),
                    terminal_mode: String::new(),
                    order_rank: 0,
                    connection: None,
                }],
                connection_forms: vec![],
                evidence: vec![],
                morpheme_indices: vec![0, 1],
                final_state: MorphologyState::default(),
                core_morpheme_indices: vec![0],
                query_forms: vec![],
                source_evidence: vec![],
                status: "observed".into(),
                terminal: false,
            }],
            occurrences: vec![],
            diagnostics: vec![],
        };
        let phrase = PhraseArtifact {
            schema: crate::phrase::SCHEMA.into(),
            bunsetsu: vec![
                NormalizedBunsetsu {
                    id: "b0".into(),
                    char_range: [0, 3],
                    morpheme_indices: vec![0, 1],
                    ginza_token_ids: vec![],
                    head_morpheme_range: [0, 2],
                    head_morpheme_indices: vec![0],
                    head_chain_id: Some("c0".into()),
                    head_identity: GrammaticalIdentity::observed(UdPos::Verb, None, vec![]),
                    attachments: BunsetsuAttachments {
                        connective_morpheme_indices: vec![1],
                        ..Default::default()
                    },
                    is_predicate: true,
                    dep_target_bunsetsu_id: Some("b1".into()),
                    dep_label: Some("advcl".into()),
                    adjustments: vec![],
                    status: AnalysisStatus::Observed,
                },
                NormalizedBunsetsu {
                    id: "b1".into(),
                    char_range: [3, 5],
                    morpheme_indices: vec![2],
                    ginza_token_ids: vec![],
                    head_morpheme_range: [3, 5],
                    head_morpheme_indices: vec![2],
                    head_chain_id: None,
                    head_identity: GrammaticalIdentity::observed(UdPos::Verb, None, vec![]),
                    attachments: BunsetsuAttachments::default(),
                    is_predicate: true,
                    dep_target_bunsetsu_id: None,
                    dep_label: Some("root".into()),
                    adjustments: vec![],
                    status: AnalysisStatus::Observed,
                },
            ],
            modifications: vec![ModificationRelation {
                id: "mod:0".into(),
                modifier_id: "b0".into(),
                head_id: "b1".into(),
                modifier_range: [0, 3],
                modifier_constituent_ranges: vec![[0, 3]],
                head_range: [3, 5],
                method: ModificationMethod::ClausalAdverbial,
                marker_surface: Some("て".into()),
                evidence: vec![],
                status: AnalysisStatus::Observed,
            }],
            ..PhraseArtifact::default()
        };

        let rels = build_relation_explanations(
            text,
            &pts,
            &mts,
            &morph,
            &phrase,
            &[],
            crate::construction::builtin_relation_rules(),
        );
        assert_eq!(rels.len(), 1);
        assert_eq!(rels[0].entry_id, "relation.mod.te_clause");
        assert_eq!(rels[0].short_label, "继起");
        assert_eq!(rels[0].related_l4_operator_ids, vec!["c0:op1".to_string()]);
    }

    #[test]
    fn classifies_manner_ni_and_dedicated_stacks_via_declarative_rules() {
        let text = "後ろ手に閉めた。金曜までには届く。経験からこそ学ぶ。";
        let specs = [
            ("後ろ手", "名詞", "普通名詞", "後ろ手", UdPos::Noun),
            ("に", "助詞", "格助詞", "に", UdPos::Adp),
            ("閉めた", "動詞", "一般", "閉める", UdPos::Verb),
            ("。", "補助記号", "句点", "。", UdPos::Punct),
            ("金曜", "名詞", "普通名詞", "金曜", UdPos::Noun),
            ("まで", "助詞", "副助詞", "まで", UdPos::Adp),
            ("に", "助詞", "格助詞", "に", UdPos::Adp),
            ("は", "助詞", "係助詞", "は", UdPos::Adp),
            ("届く", "動詞", "一般", "届く", UdPos::Verb),
            ("。", "補助記号", "句点", "。", UdPos::Punct),
            ("経験", "名詞", "普通名詞", "経験", UdPos::Noun),
            ("から", "助詞", "格助詞", "から", UdPos::Adp),
            ("こそ", "助詞", "係助詞", "こそ", UdPos::Adp),
            ("学ぶ", "動詞", "一般", "学ぶ", UdPos::Verb),
            ("。", "補助記号", "句点", "。", UdPos::Punct),
        ];
        let mut pts = Vec::new();
        let mut mts = Vec::new();
        let mut tis = Vec::new();
        let mut c = 0usize;
        for (i, (surf, p0, p1, lem, ud)) in specs.iter().enumerate() {
            let (pt, mt) = tok(i, surf, c, p0, p1, lem);
            tis.push(TokenIdentity {
                morpheme_index: i,
                ginza_token_id: None,
                char_range: mt.char_range,
                bunsetu_position: None,
                bunsetu_bi_label: None,
                norm_form: None,
                identity: GrammaticalIdentity::observed(*ud, None, vec![]),
            });
            c = mt.char_range[1];
            pts.push(pt);
            mts.push(mt);
        }

        let b0 = NormalizedBunsetsu {
            id: "b0".into(),
            char_range: [0, 4],
            morpheme_indices: vec![0, 1],
            ginza_token_ids: vec![],
            head_morpheme_range: [0, 3],
            head_morpheme_indices: vec![0],
            head_chain_id: None,
            head_identity: GrammaticalIdentity::observed(UdPos::Noun, None, vec![]),
            attachments: BunsetsuAttachments {
                case_morpheme_indices: vec![1],
                ..Default::default()
            },
            is_predicate: false,
            dep_target_bunsetsu_id: Some("b1".into()),
            dep_label: Some("obl".into()),
            adjustments: vec![],
            status: AnalysisStatus::Observed,
        };
        let b1 = NormalizedBunsetsu {
            id: "b1".into(),
            char_range: [4, 7],
            morpheme_indices: vec![2],
            ginza_token_ids: vec![],
            head_morpheme_range: [4, 7],
            head_morpheme_indices: vec![2],
            head_chain_id: None,
            head_identity: GrammaticalIdentity::observed(UdPos::Verb, None, vec![]),
            attachments: BunsetsuAttachments::default(),
            is_predicate: true,
            dep_target_bunsetsu_id: None,
            dep_label: Some("root".into()),
            adjustments: vec![],
            status: AnalysisStatus::Observed,
        };
        let b2 = NormalizedBunsetsu {
            id: "b2".into(),
            char_range: [8, 14],
            morpheme_indices: vec![4, 5, 6, 7],
            ginza_token_ids: vec![],
            head_morpheme_range: [8, 10],
            head_morpheme_indices: vec![4],
            head_chain_id: None,
            head_identity: GrammaticalIdentity::observed(UdPos::Noun, None, vec![]),
            attachments: BunsetsuAttachments {
                case_morpheme_indices: vec![5, 6, 7],
                ..Default::default()
            },
            is_predicate: false,
            dep_target_bunsetsu_id: Some("b3".into()),
            dep_label: Some("obl".into()),
            adjustments: vec![],
            status: AnalysisStatus::Observed,
        };
        let b3 = NormalizedBunsetsu {
            id: "b3".into(),
            char_range: [14, 16],
            morpheme_indices: vec![8],
            ginza_token_ids: vec![],
            head_morpheme_range: [14, 16],
            head_morpheme_indices: vec![8],
            head_chain_id: None,
            head_identity: GrammaticalIdentity::observed(UdPos::Verb, None, vec![]),
            attachments: BunsetsuAttachments::default(),
            is_predicate: true,
            dep_target_bunsetsu_id: None,
            dep_label: Some("root".into()),
            adjustments: vec![],
            status: AnalysisStatus::Observed,
        };
        let b4 = NormalizedBunsetsu {
            id: "b4".into(),
            char_range: [17, 23],
            morpheme_indices: vec![10, 11, 12],
            ginza_token_ids: vec![],
            head_morpheme_range: [17, 19],
            head_morpheme_indices: vec![10],
            head_chain_id: None,
            head_identity: GrammaticalIdentity::observed(UdPos::Noun, None, vec![]),
            attachments: BunsetsuAttachments {
                case_morpheme_indices: vec![11, 12],
                ..Default::default()
            },
            is_predicate: false,
            dep_target_bunsetsu_id: Some("b5".into()),
            dep_label: Some("obl".into()),
            adjustments: vec![],
            status: AnalysisStatus::Observed,
        };
        let b5 = NormalizedBunsetsu {
            id: "b5".into(),
            char_range: [23, 25],
            morpheme_indices: vec![13],
            ginza_token_ids: vec![],
            head_morpheme_range: [23, 25],
            head_morpheme_indices: vec![13],
            head_chain_id: None,
            head_identity: GrammaticalIdentity::observed(UdPos::Verb, None, vec![]),
            attachments: BunsetsuAttachments::default(),
            is_predicate: true,
            dep_target_bunsetsu_id: None,
            dep_label: Some("root".into()),
            adjustments: vec![],
            status: AnalysisStatus::Observed,
        };

        let phrase = PhraseArtifact {
            schema: crate::phrase::SCHEMA.into(),
            token_identities: tis,
            bunsetsu: vec![b0, b1, b2, b3, b4, b5],
            case_relations: vec![
                BasicCaseRelation {
                    id: "c0".into(),
                    argument_bunsetsu_id: "b0".into(),
                    argument_phrase_id: None,
                    argument_char_range: [0, 3],
                    marker_kind: BasicCaseMarkerKind::SimpleCase,
                    marker_surface: "に".into(),
                    marker_morpheme_indices: vec![1],
                    role: BasicArgumentRole::Oblique,
                    predicate_bunsetsu_id: Some("b1".into()),
                    clause_id: None,
                    entity_label: Some("Animal_Part".into()),
                    evidence: vec![],
                    status: AnalysisStatus::Observed,
                },
                BasicCaseRelation {
                    id: "c1".into(),
                    argument_bunsetsu_id: "b2".into(),
                    argument_phrase_id: None,
                    argument_char_range: [8, 10],
                    marker_kind: BasicCaseMarkerKind::TopicFocus,
                    marker_surface: "までには".into(),
                    marker_morpheme_indices: vec![5, 6, 7],
                    role: BasicArgumentRole::Oblique,
                    predicate_bunsetsu_id: Some("b3".into()),
                    clause_id: None,
                    entity_label: None,
                    evidence: vec![],
                    status: AnalysisStatus::Observed,
                },
                BasicCaseRelation {
                    id: "c2".into(),
                    argument_bunsetsu_id: "b4".into(),
                    argument_phrase_id: None,
                    argument_char_range: [17, 19],
                    marker_kind: BasicCaseMarkerKind::TopicFocus,
                    marker_surface: "からこそ".into(),
                    marker_morpheme_indices: vec![11, 12],
                    role: BasicArgumentRole::Oblique,
                    predicate_bunsetsu_id: Some("b5".into()),
                    clause_id: None,
                    entity_label: None,
                    evidence: vec![],
                    status: AnalysisStatus::Observed,
                },
            ],
            ..PhraseArtifact::default()
        };
        let morph = MorphologyArtifact {
            schema: crate::morphology::SCHEMA.into(),
            chains: vec![],
            occurrences: vec![],
            diagnostics: vec![],
        };

        let rels = build_relation_explanations(
            text,
            &pts,
            &mts,
            &morph,
            &phrase,
            &[],
            crate::construction::builtin_relation_rules(),
        );
        assert_eq!(rels.len(), 3);
        assert_eq!(rels[0].entry_id, "relation.case.ni");
        assert_eq!(rels[0].short_label, "方式");
        assert_eq!(rels[0].resolved_sense_id.as_deref(), Some("manner_state"));

        assert_eq!(rels[1].entry_id, "relation.stack.made_ni_ha");
        assert_eq!(
            rels[1].resolved_sense_id.as_deref(),
            Some("deadline_topic_contrast")
        );

        assert_eq!(rels[2].entry_id, "relation.stack.kara_koso");
        assert_eq!(
            rels[2].resolved_sense_id.as_deref(),
            Some("emphatic_reason_origin")
        );
    }
}
