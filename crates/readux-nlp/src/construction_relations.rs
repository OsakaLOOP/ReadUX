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
        ClauseRelationKind, ConstructionCategory, ConstructionOccurrence, ParticleStackLayer,
        RelationExplanation, RelationTargetKind,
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

// ============================================================================
// 二、公开入口
// ============================================================================

/// 为 L7 中的所有有意义句法边生成 L9 子域 B/D `RelationExplanation` 列表。
pub(crate) fn build_relation_explanations(
    text: &str,
    source_tokens: &[ProviderToken],
    morphemes: &[MorphemeToken],
    morphology: &MorphologyArtifact,
    phrase: &PhraseArtifact,
    occurrences: &[ConstructionOccurrence],
) -> Vec<RelationExplanation> {
    let helper = RelContext::new(text, source_tokens, morphemes, morphology, phrase, occurrences);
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
    bunsetsu_by_id: HashMap<&'a str, &'a NormalizedBunsetsu>,
    chain_by_id: HashMap<&'a str, usize>,
    morpheme_to_l4_ops: HashMap<usize, Vec<(String, String)>>, // morpheme_idx -> [(op_id, op_kind)]
}

impl<'a> RelContext<'a> {
    fn new(
        text: &'a str,
        source_tokens: &'a [ProviderToken],
        morphemes: &'a [MorphemeToken],
        morphology: &'a MorphologyArtifact,
        phrase: &'a PhraseArtifact,
        occurrences: &'a [ConstructionOccurrence],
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

    fn collect_related_l4_ops(&self, morpheme_indices: &[usize], kinds: &[&str]) -> Vec<String> {
        let mut ids = Vec::new();
        for &m in morpheme_indices {
            if let Some(ops) = self.morpheme_to_l4_ops.get(&m) {
                for (op_id, op_kind) in ops {
                    if (kinds.is_empty() || kinds.iter().any(|k| k == op_kind))
                        && !ids.contains(op_id)
                    {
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
    // 四、格助词与助词叠加栈解释（子域 B1 / B2）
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
            // 补充紧随其后且属于同文节的功能助词（例如 の + に + は / と + だけ + は）
            let max_m = *marker_ms.iter().max().unwrap_or(&0);
            for &m in &arg_b.attachments.case_morpheme_indices {
                if m > max_m && !marker_ms.contains(&m) {
                    marker_ms.push(m);
                }
            }
            marker_ms.sort_unstable();
            marker_ms.dedup();
        }

        let rep_range = if !marker_ms.is_empty() {
            self.range_of_morphemes(&marker_ms)
        } else {
            source_range
        };
        let rep_surface = if !marker_ms.is_empty() {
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

        // 零标记时间/数量状语
        if cr.marker_kind == BasicCaseMarkerKind::ZeroMarked || rep_surface.is_empty() {
            return Some(RelationExplanation {
                id: format!("rel:{}", cr.id),
                target_kind: RelationTargetKind::CaseRelation,
                l7_ref_id: cr.id.clone(),
                entry_id: "relation.case.zero_temporal".into(),
                short_label: "时间".into(),
                refined_role_title: "时间与数量状语".into(),
                preserves_l7_label: false,
                status: AnalysisStatus::Observed,
                resolved_sense_id: Some("zero_temporal_quantity".into()),
                candidate_sense_ids: Vec::new(),
                representative_surface: source_surface.clone(),
                representative_range: source_range,
                representative_morpheme_indices: source_morpheme_indices.clone(),
                source_surface,
                source_range,
                source_morpheme_indices,
                target_surface,
                target_range,
                target_morpheme_indices,
                particle_stack: Vec::new(),
                related_l4_operator_ids: Vec::new(),
                related_occurrence_id: None,
                clause_relation_kind: None,
                evidence: vec!["zero_marked_adverbial".into()],
            });
        }

        // 助词叠加栈拆解
        let stack = self.decompose_particle_stack(&marker_ms);
        if stack.len() >= 2 {
            return Some(self.build_particle_stack_explanation(
                cr,
                arg_b,
                pred_b,
                stack,
                rep_surface,
                rep_range,
                marker_ms,
                source_surface,
                source_range,
                source_morpheme_indices,
                target_surface,
                target_range,
                target_morpheme_indices,
            ));
        }

        // 单助词格义项细分
        let primary = stack
            .first()
            .map(|l| l.surface.as_str())
            .unwrap_or(rep_surface.as_str());
        let pred_lemma = pred_b.map(|pb| self.bunsetsu_head_lemma(pb)).unwrap_or_default();
        let pred_ops = pred_b.map(|pb| self.bunsetsu_l4_op_kinds(pb)).unwrap_or_default();
        let arg_entity = cr
            .entity_label
            .as_deref()
            .or_else(|| self.entity_label_for_bunsetsu(arg_b));
        let arg_lemma = self.bunsetsu_head_lemma(arg_b);

        let (entry_id, short_label, role_title, preserves_l7, status, sense, candidates, ev) =
            classify_single_case(
                primary,
                cr.role,
                &source_surface,
                &arg_lemma,
                arg_entity,
                arg_b,
                &pred_lemma,
                &pred_ops,
                pred_b,
                self,
            );

        Some(RelationExplanation {
            id: format!("rel:{}", cr.id),
            target_kind: RelationTargetKind::CaseRelation,
            l7_ref_id: cr.id.clone(),
            entry_id: entry_id.into(),
            short_label: short_label.into(),
            refined_role_title: role_title.into(),
            preserves_l7_label: preserves_l7,
            status,
            resolved_sense_id: sense.map(ToOwned::to_owned),
            candidate_sense_ids: candidates.into_iter().map(ToOwned::to_owned).collect(),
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
            evidence: ev,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn build_particle_stack_explanation(
        &self,
        cr: &BasicCaseRelation,
        arg_b: &NormalizedBunsetsu,
        pred_b: Option<&NormalizedBunsetsu>,
        stack: Vec<ParticleStackLayer>,
        rep_surface: String,
        rep_range: [usize; 2],
        marker_ms: Vec<usize>,
        source_surface: String,
        source_range: [usize; 2],
        source_morpheme_indices: Vec<usize>,
        target_surface: String,
        target_range: [usize; 2],
        target_morpheme_indices: Vec<usize>,
    ) -> RelationExplanation {
        let joined: String = stack.iter().map(|l| l.surface.as_str()).collect();
        let (entry_id, short_label, role_title, sense, candidates) = match joined.as_str() {
            "には" => {
                let is_clause_like = arg_b.head_identity.ud_pos.is_inflectable_predicate();
                if is_clause_like {
                    ("relation.stack.ni_ha", "目的", "目的与前提对比", Some("purpose_condition"), vec!["topic_location_target"])
                } else {
                    ("relation.stack.ni_ha", "对比", "格关系与主题对比", Some("topic_location_target"), vec![])
                }
            }
            "では" => ("relation.stack.de_ha", "范围", "场所与范围对比", Some("scope_contrast"), vec![]),
            "とは" => {
                if cr.role == BasicArgumentRole::QuoteComplement {
                    ("relation.stack.to_ha", "引用", "引用与概念主题", Some("quote_topic"), vec![])
                } else {
                    ("relation.stack.to_ha", "主题", "共同与定义主题", Some("quote_topic"), vec!["comitative_contrast"])
                }
            }
            "にも" => ("relation.stack.ni_mo", "追加", "格关系与追加提示", None, vec![]),
            "でも" => {
                let has_wh = ["いくら", "どこ", "だれ", "誰", "なに", "何", "いつ", "どんな"]
                    .iter()
                    .any(|w| source_surface.contains(w));
                if has_wh {
                    ("relation.stack.de_mo", "让步", "全面让步条件", Some("extreme_concessive"), vec![])
                } else {
                    ("relation.stack.de_mo", "追加", "范围追加与例示", Some("case_plus_additive"), vec!["extreme_concessive", "soft_example"])
                }
            }
            "のは" | "のが" | "のを" | "のに" | "ので" => {
                let lbl = match joined.as_str() {
                    "のは" => "主题",
                    "のが" => "主语",
                    "のを" => "直宾",
                    _ => "内容",
                };
                ("relation.stack.no_case", lbl, "名词化格关系", None, vec![])
            }
            "とか" => ("relation.stack.toka", "列举", "举例列举", None, vec![]),
            _ => {
                // 按里层格助词推断主短标，若无则标为「格叠加」
                let inner_case = stack.iter().find(|l| l.role == "case").map(|l| l.surface.as_str());
                let outer_role = stack.last().map(|l| l.role.as_str()).unwrap_or("");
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
                    (_, "exemplification") => "列举",
                    _ => "格叠加",
                };
                let _ = pred_b;
                ("relation.stack.general", lbl, "多层助词组合", None, vec![])
            }
        };

        let status = if candidates.is_empty() {
            AnalysisStatus::Observed
        } else {
            AnalysisStatus::Candidate
        };
        let layer_summary = stack
            .iter()
            .map(|l| format!("{}({})", l.surface, l.role))
            .collect::<Vec<_>>()
            .join("+");

        RelationExplanation {
            id: format!("rel:{}", cr.id),
            target_kind: RelationTargetKind::CaseRelation,
            l7_ref_id: cr.id.clone(),
            entry_id: entry_id.into(),
            short_label: short_label.into(),
            refined_role_title: role_title.into(),
            preserves_l7_label: false,
            status,
            resolved_sense_id: sense.map(ToOwned::to_owned),
            candidate_sense_ids: candidates.into_iter().map(ToOwned::to_owned).collect(),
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
            evidence: vec![format!("particle_stack:{layer_summary}")],
        }
    }

    // ========================================================================
    // 五、修饰与从句关系解释（子域 B3 & 子域 D）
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

        // 收集修饰文节末尾的连接/格标记语素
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

        let head_lemma = self.bunsetsu_head_lemma(head_b);

        match mr.method {
            ModificationMethod::ClausalAdverbial => Some(self.explain_clausal_adverbial(
                mr,
                mod_b,
                head_b,
                &head_lemma,
                rep_surface,
                rep_range,
                marker_ms,
                source_surface,
                source_range,
                source_morpheme_indices,
                target_surface,
                target_range,
                target_morpheme_indices,
            )),
            ModificationMethod::AdjectivalContinuative => {
                let is_change = CHANGE_RESULT_PREDICATES.contains(&head_lemma.as_str());
                let has_comma = mod_b.attachments.punctuation_indices.iter().any(|&m| {
                    matches!(self.morphemes[m].surface.as_str(), "、" | "，")
                });
                let (short_label, role_title, sense) = if is_change {
                    ("变化", "状态变化结果", "state_change")
                } else if has_comma {
                    ("中顿", "分句连用中顿", "clause_pause")
                } else {
                    ("方式", "连用方式修饰", "manner_degree")
                };
                let related_l4 = self.collect_related_l4_ops(
                    &mod_b.morpheme_indices,
                    &["adverbial_ni", "adverbial_ku", "copula_de", "you_modality", "mitai_modality"],
                );
                Some(RelationExplanation {
                    id: format!("rel:{}", mr.id),
                    target_kind: RelationTargetKind::Modification,
                    l7_ref_id: mr.id.clone(),
                    entry_id: "relation.mod.continuative_mod".into(),
                    short_label: short_label.into(),
                    refined_role_title: role_title.into(),
                    preserves_l7_label: false,
                    status: AnalysisStatus::Observed,
                    resolved_sense_id: Some(sense.into()),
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
                    particle_stack: Vec::new(),
                    related_l4_operator_ids: related_l4,
                    related_occurrence_id: None,
                    clause_relation_kind: Some(ClauseRelationKind::MannerState),
                    evidence: vec![format!("continuative:{sense}")],
                })
            }
            ModificationMethod::NoAttributive => {
                let mod_entity = self.entity_label_for_bunsetsu(mod_b);
                let head_entity = self.entity_label_for_bunsetsu(head_b);
                let (sense, role_title, status, cands) = if head_b.is_predicate {
                    ("clause_subject", "连体从句主体", AnalysisStatus::Observed, vec![])
                } else if mod_entity.is_some_and(|e| {
                    e.starts_with("Date")
                        || e.starts_with("Time")
                        || e.starts_with("City")
                        || e.starts_with("Province")
                        || e.starts_with("Country")
                        || e.starts_with("Location")
                }) || TIME_NOUN_HINTS.iter().any(|h| source_surface.ends_with(h))
                {
                    ("location_time", "方位与时间限定", AnalysisStatus::Observed, vec![])
                } else if head_entity.is_some_and(|e| e.starts_with("Person"))
                    && !source_surface.is_empty()
                {
                    (
                        "appositive",
                        "同位与身份资格",
                        AnalysisStatus::Candidate,
                        vec!["attribute_possessive"],
                    )
                } else {
                    ("attribute_possessive", "所属与属性限定", AnalysisStatus::Observed, vec![])
                };
                Some(RelationExplanation {
                    id: format!("rel:{}", mr.id),
                    target_kind: RelationTargetKind::Modification,
                    l7_ref_id: mr.id.clone(),
                    entry_id: "relation.mod.no_attributive".into(),
                    short_label: "の连体".into(),
                    refined_role_title: role_title.into(),
                    preserves_l7_label: true,
                    status,
                    resolved_sense_id: Some(sense.into()),
                    candidate_sense_ids: cands.into_iter().map(ToOwned::to_owned).collect(),
                    representative_surface: rep_surface,
                    representative_range: rep_range,
                    representative_morpheme_indices: marker_ms,
                    source_surface,
                    source_range,
                    source_morpheme_indices,
                    target_surface,
                    target_range,
                    target_morpheme_indices,
                    particle_stack: Vec::new(),
                    related_l4_operator_ids: Vec::new(),
                    related_occurrence_id: None,
                    clause_relation_kind: None,
                    evidence: vec![format!("no_attributive:{sense}")],
                })
            }
            ModificationMethod::CaseAttributive => {
                let stack = self.decompose_particle_stack(&marker_ms);
                Some(RelationExplanation {
                    id: format!("rel:{}", mr.id),
                    target_kind: RelationTargetKind::Modification,
                    l7_ref_id: mr.id.clone(),
                    entry_id: "relation.mod.case_attributive".into(),
                    short_label: "格连体".into(),
                    refined_role_title: "格成分连体修饰".into(),
                    preserves_l7_label: true,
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
                    evidence: vec!["case_attributive".into()],
                })
            }
            ModificationMethod::AdnominalClause => {
                let is_outer = OUTER_ADNOMINAL_HEAD_NOUNS.contains(&head_lemma.as_str())
                    || OUTER_ADNOMINAL_HEAD_NOUNS.contains(&target_surface.as_str());
                let (sense, role_title) = if is_outer {
                    ("outer_appositive", "外关系同位定语")
                } else {
                    ("inner_relative", "内关系定语从句")
                };
                Some(RelationExplanation {
                    id: format!("rel:{}", mr.id),
                    target_kind: RelationTargetKind::Modification,
                    l7_ref_id: mr.id.clone(),
                    entry_id: "relation.mod.adnominal_clause".into(),
                    short_label: "连体句".into(),
                    refined_role_title: role_title.into(),
                    preserves_l7_label: true,
                    status: AnalysisStatus::Observed,
                    resolved_sense_id: Some(sense.into()),
                    candidate_sense_ids: Vec::new(),
                    representative_surface: self.slice(mod_b.head_morpheme_range),
                    representative_range: mod_b.head_morpheme_range,
                    representative_morpheme_indices: mod_b.head_morpheme_indices.clone(),
                    source_surface,
                    source_range,
                    source_morpheme_indices,
                    target_surface,
                    target_range,
                    target_morpheme_indices,
                    particle_stack: Vec::new(),
                    related_l4_operator_ids: Vec::new(),
                    related_occurrence_id: None,
                    clause_relation_kind: None,
                    evidence: vec![format!("adnominal_clause:{sense}")],
                })
            }
            ModificationMethod::CopulaAttributive => Some(RelationExplanation {
                id: format!("rel:{}", mr.id),
                target_kind: RelationTargetKind::Modification,
                l7_ref_id: mr.id.clone(),
                entry_id: "relation.mod.na_attributive".into(),
                short_label: "な连体".into(),
                refined_role_title: "ナ形容词连体修饰".into(),
                preserves_l7_label: true,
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
                particle_stack: Vec::new(),
                related_l4_operator_ids: self.collect_related_l4_ops(
                    &mod_b.morpheme_indices,
                    &["attributive_na"],
                ),
                related_occurrence_id: None,
                clause_relation_kind: None,
                evidence: vec!["copula_attributive".into()],
            }),
            ModificationMethod::Determiner => Some(RelationExplanation {
                id: format!("rel:{}", mr.id),
                target_kind: RelationTargetKind::Modification,
                l7_ref_id: mr.id.clone(),
                entry_id: "relation.mod.determiner".into(),
                short_label: "限定".into(),
                refined_role_title: "指示与限定修饰".into(),
                preserves_l7_label: true,
                status: AnalysisStatus::Observed,
                resolved_sense_id: None,
                candidate_sense_ids: Vec::new(),
                representative_surface: source_surface.clone(),
                representative_range: source_range,
                representative_morpheme_indices: source_morpheme_indices.clone(),
                source_surface,
                source_range,
                source_morpheme_indices,
                target_surface,
                target_range,
                target_morpheme_indices,
                particle_stack: Vec::new(),
                related_l4_operator_ids: Vec::new(),
                related_occurrence_id: None,
                clause_relation_kind: None,
                evidence: vec!["determiner".into()],
            }),
            ModificationMethod::AdverbialDirect => Some(RelationExplanation {
                id: format!("rel:{}", mr.id),
                target_kind: RelationTargetKind::Modification,
                l7_ref_id: mr.id.clone(),
                entry_id: "relation.mod.adverbial_direct".into(),
                short_label: "副修".into(),
                refined_role_title: "副词直接修饰".into(),
                preserves_l7_label: true,
                status: AnalysisStatus::Observed,
                resolved_sense_id: None,
                candidate_sense_ids: Vec::new(),
                representative_surface: source_surface.clone(),
                representative_range: source_range,
                representative_morpheme_indices: source_morpheme_indices.clone(),
                source_surface,
                source_range,
                source_morpheme_indices,
                target_surface,
                target_range,
                target_morpheme_indices,
                particle_stack: Vec::new(),
                related_l4_operator_ids: Vec::new(),
                related_occurrence_id: None,
                clause_relation_kind: None,
                evidence: vec!["adverbial_direct".into()],
            }),
            ModificationMethod::AppositiveToiu => Some(RelationExplanation {
                id: format!("rel:{}", mr.id),
                target_kind: RelationTargetKind::Modification,
                l7_ref_id: mr.id.clone(),
                entry_id: "construction.toiu_adnominal".into(),
                short_label: "同位".into(),
                refined_role_title: "连体同位修饰".into(),
                preserves_l7_label: true,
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
                particle_stack: Vec::new(),
                related_l4_operator_ids: Vec::new(),
                related_occurrence_id: None,
                clause_relation_kind: None,
                evidence: vec!["appositive_toiu".into()],
            }),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn explain_clausal_adverbial(
        &self,
        mr: &ModificationRelation,
        mod_b: &NormalizedBunsetsu,
        head_b: &NormalizedBunsetsu,
        head_lemma: &str,
        rep_surface: String,
        rep_range: [usize; 2],
        marker_ms: Vec<usize>,
        source_surface: String,
        source_range: [usize; 2],
        source_morpheme_indices: Vec<usize>,
        target_surface: String,
        target_range: [usize; 2],
        target_morpheme_indices: Vec<usize>,
    ) -> RelationExplanation {
        let mod_ops = self.bunsetsu_l4_op_kinds(mod_b);
        let host_is_past = self.bunsetsu_is_past(head_b);
        let mod_is_adj = mod_b.head_identity.ud_pos == UdPos::Adj;
        let mod_is_neg = self.bunsetsu_is_negative(mod_b);

        // 优先提取文节末尾有效非标点词面作为判断依据
        let tail_surface = marker_ms
            .iter()
            .map(|&m| self.morphemes[m].surface.as_str())
            .collect::<String>();
        let eff_marker = if !tail_surface.is_empty() {
            tail_surface.as_str()
        } else {
            rep_surface.as_str()
        };

        // 1. 否定付带（ないで / ずに）
        if eff_marker.ends_with("ないで")
            || eff_marker.ends_with("ずに")
            || mod_ops.iter().any(|k| matches!(*k, "negative_de" | "negative_zuni"))
        {
            let related_l4 = self.collect_related_l4_ops(
                &mod_b.morpheme_indices,
                &["negative_de", "negative_zuni"],
            );
            return self.make_mod_rel(
                mr,
                "relation.mod.negative_manner_clause",
                "否定付带",
                "否定付带状态",
                AnalysisStatus::Observed,
                None,
                vec![],
                rep_surface,
                rep_range,
                marker_ms,
                source_surface,
                source_range,
                source_morpheme_indices,
                target_surface,
                target_range,
                target_morpheme_indices,
                related_l4,
                Some(ClauseRelationKind::MannerState),
                "clausal:negative_manner",
            );
        }

        // 2. 让步条件（ても / でも）
        if eff_marker.ends_with("ても")
            || eff_marker.ends_with("でも")
            || mod_ops.iter().any(|k| matches!(*k, "temo_concessive" | "demo_concessive"))
        {
            let related_l4 = self.collect_related_l4_ops(
                &mod_b.morpheme_indices,
                &["temo_concessive", "demo_concessive", "te_connection"],
            );
            return self.make_mod_rel(
                mr,
                "relation.mod.concessive_clause",
                "让步",
                "让步条件",
                AnalysisStatus::Observed,
                None,
                vec![],
                rep_surface,
                rep_range,
                marker_ms,
                source_surface,
                source_range,
                source_morpheme_indices,
                target_surface,
                target_range,
                target_morpheme_indices,
                related_l4,
                Some(ClauseRelationKind::Concessive),
                "clausal:temo_concessive",
            );
        }

        // 3. 逆接落差 / 用途（のに）
        if eff_marker == "のに" || mod_ops.iter().any(|k| *k == "noni_connection") {
            let is_utility = UTILITY_NONI_PREDICATES.contains(&head_lemma);
            let (slabel, rtitle, sense, crk) = if is_utility {
                ("用途", "用途与基准", "utility_purpose", ClauseRelationKind::Purpose)
            } else {
                ("让步", "逆接落差", "concessive_gap", ClauseRelationKind::Concessive)
            };
            let related_l4 = self.collect_related_l4_ops(&mod_b.morpheme_indices, &["noni_connection"]);
            return self.make_mod_rel(
                mr,
                "relation.mod.noni_clause",
                slabel,
                rtitle,
                AnalysisStatus::Observed,
                Some(sense),
                vec![],
                rep_surface,
                rep_range,
                marker_ms,
                source_surface,
                source_range,
                source_morpheme_indices,
                target_surface,
                target_range,
                target_morpheme_indices,
                related_l4,
                Some(crk),
                "clausal:noni",
            );
        }

        // 4. 同时伴随 / 逆接让步（ながら / つつ）
        if eff_marker.contains("ながら")
            || eff_marker.contains("つつ")
            || mod_ops
                .iter()
                .any(|k| matches!(*k, "nagara_connection" | "tsutsu_connection"))
        {
            let is_concessive = eff_marker.ends_with("も")
                || mod_b.head_identity.ud_pos != UdPos::Verb;
            let (slabel, rtitle, sense, crk) = if is_concessive {
                ("让步", "逆接让步", "concessive", ClauseRelationKind::Concessive)
            } else {
                ("伴随", "同时伴随", "simultaneous", ClauseRelationKind::ProportionalConcomitant)
            };
            let related_l4 = self.collect_related_l4_ops(
                &mod_b.morpheme_indices,
                &["nagara_connection", "tsutsu_connection"],
            );
            return self.make_mod_rel(
                mr,
                "relation.mod.nagara_clause",
                slabel,
                rtitle,
                AnalysisStatus::Observed,
                Some(sense),
                vec![],
                rep_surface,
                rep_range,
                marker_ms,
                source_surface,
                source_range,
                source_morpheme_indices,
                target_surface,
                target_range,
                target_morpheme_indices,
                related_l4,
                Some(crk),
                "clausal:nagara_tsutsu",
            );
        }

        // 5. 原因理由（から / ので / んで）
        if matches!(eff_marker, "から" | "ので" | "んで")
            || mod_ops
                .iter()
                .any(|k| matches!(*k, "kara_connection" | "node_connection"))
        {
            let sense = if eff_marker == "から" {
                "subjective_reason"
            } else {
                "objective_cause"
            };
            let related_l4 = self.collect_related_l4_ops(
                &mod_b.morpheme_indices,
                &["kara_connection", "node_connection"],
            );
            return self.make_mod_rel(
                mr,
                "relation.mod.causal_clause",
                "原因",
                "原因理由",
                AnalysisStatus::Observed,
                Some(sense),
                vec![],
                rep_surface,
                rep_range,
                marker_ms,
                source_surface,
                source_range,
                source_morpheme_indices,
                target_surface,
                target_range,
                target_morpheme_indices,
                related_l4,
                Some(ClauseRelationKind::Causal),
                "clausal:causal",
            );
        }

        // 6. 转折・对比・铺垫（けど / けれど / けれども / が）
        if matches!(eff_marker, "けど" | "けれど" | "けれども" | "が")
            || mod_ops
                .iter()
                .any(|k| matches!(*k, "kedo_connection" | "keredomo_connection" | "ga_connection"))
        {
            let related_l4 = self.collect_related_l4_ops(
                &mod_b.morpheme_indices,
                &["kedo_connection", "keredomo_connection", "ga_connection"],
            );
            return self.make_mod_rel(
                mr,
                "relation.mod.kedo_ga_clause",
                "转折",
                "转折与对比",
                AnalysisStatus::Candidate,
                Some("adversative"),
                vec!["contrast", "background_lead_in"],
                rep_surface,
                rep_range,
                marker_ms,
                source_surface,
                source_range,
                source_morpheme_indices,
                target_surface,
                target_range,
                target_morpheme_indices,
                related_l4,
                Some(ClauseRelationKind::Concessive),
                "clausal:kedo_ga",
            );
        }

        // 7. 理由列举（し）
        if eff_marker == "し" || mod_ops.iter().any(|k| *k == "shi_connection") {
            let related_l4 = self.collect_related_l4_ops(&mod_b.morpheme_indices, &["shi_connection"]);
            return self.make_mod_rel(
                mr,
                "relation.mod.shi_clause",
                "列举",
                "理由列举与并列",
                AnalysisStatus::Candidate,
                Some("reason_listing"),
                vec!["parallel_listing"],
                rep_surface,
                rep_range,
                marker_ms,
                source_surface,
                source_range,
                source_morpheme_indices,
                target_surface,
                target_range,
                target_morpheme_indices,
                related_l4,
                Some(ClauseRelationKind::Causal),
                "clausal:shi",
            );
        }

        // 8. 动作列举（たり / だり）
        if matches!(eff_marker, "たり" | "だり")
            || mod_ops.iter().any(|k| k.contains("tari"))
        {
            let related_l4 = self.collect_related_l4_ops(&mod_b.morpheme_indices, &["tari_connection", "tari_listing"]);
            return self.make_mod_rel(
                mr,
                "relation.mod.tari_clause",
                "列举",
                "代表动作列举",
                AnalysisStatus::Observed,
                None,
                vec![],
                rep_surface,
                rep_range,
                marker_ms,
                source_surface,
                source_range,
                source_morpheme_indices,
                target_surface,
                target_range,
                target_morpheme_indices,
                related_l4,
                Some(ClauseRelationKind::ContrastParallel),
                "clausal:tari",
            );
        }

        // 9. 条件与既定发现（と / たら / だら）
        if matches!(eff_marker, "と" | "たら" | "だら")
            || mod_ops
                .iter()
                .any(|k| matches!(*k, "to_condition" | "tara_condition"))
        {
            let (slabel, rtitle, sense, crk) = if host_is_past {
                ("发现", "既定发现", "discovery", ClauseRelationKind::Discovery)
            } else {
                ("条件", "条件触发", "conditional", ClauseRelationKind::Conditional)
            };
            let related_l4 = self.collect_related_l4_ops(
                &mod_b.morpheme_indices,
                &["to_condition", "tara_condition"],
            );
            return self.make_mod_rel(
                mr,
                "relation.mod.to_tara_clause",
                slabel,
                rtitle,
                AnalysisStatus::Observed,
                Some(sense),
                vec![],
                rep_surface,
                rep_range,
                marker_ms,
                source_surface,
                source_range,
                source_morpheme_indices,
                target_surface,
                target_range,
                target_morpheme_indices,
                related_l4,
                Some(crk),
                "clausal:to_tara",
            );
        }

        // 10. 条件假定（ば / なら / ては / では）
        if matches!(eff_marker, "ば" | "なら" | "ては" | "では")
            || mod_ops.iter().any(|k| {
                matches!(
                    *k,
                    "ba_connection" | "nara_condition" | "tewa_condition" | "negative_ba" | "negative_tewa"
                )
            })
        {
            let sense = match eff_marker {
                "なら" => "topic_nara",
                "ては" | "では" => "negative_tewa",
                _ => "hypothetical_ba",
            };
            let related_l4 = self.collect_related_l4_ops(
                &mod_b.morpheme_indices,
                &["ba_connection", "nara_condition", "tewa_condition"],
            );
            return self.make_mod_rel(
                mr,
                "relation.mod.conditional_clause",
                "条件",
                "条件假定",
                AnalysisStatus::Observed,
                Some(sense),
                vec![],
                rep_surface,
                rep_range,
                marker_ms,
                source_surface,
                source_range,
                source_morpheme_indices,
                target_surface,
                target_range,
                target_morpheme_indices,
                related_l4,
                Some(ClauseRelationKind::Conditional),
                "clausal:conditional",
            );
        }

        // 11. て / で 状语从句（子域 D 核心接口：桥接 te_connection 而不屏蔽）
        if matches!(eff_marker, "て" | "で")
            || mod_ops
                .iter()
                .any(|k| matches!(*k, "te_connection" | "copula_de"))
        {
            let (slabel, rtitle, sense, cands, crk) = if mod_is_adj || mod_is_neg {
                (
                    "原因",
                    "て形原因或并列",
                    "causal",
                    vec!["parallel", "sequential"],
                    ClauseRelationKind::Causal,
                )
            } else {
                (
                    "继起",
                    "て形继起与方式",
                    "sequential",
                    vec!["manner", "causal", "parallel"],
                    ClauseRelationKind::Temporal,
                )
            };
            let related_l4 = self.collect_related_l4_ops(
                &mod_b.morpheme_indices,
                &["te_connection", "copula_de"],
            );
            return self.make_mod_rel(
                mr,
                "relation.mod.te_clause",
                slabel,
                rtitle,
                AnalysisStatus::Candidate,
                Some(sense),
                cands,
                rep_surface,
                rep_range,
                marker_ms,
                source_surface,
                source_range,
                source_morpheme_indices,
                target_surface,
                target_range,
                target_morpheme_indices,
                related_l4,
                Some(crk),
                "clausal:te_de",
            );
        }

        // 12. 移动目的（V连用 + に + 移动动词）
        if eff_marker == "に" && MOTION_PURPOSE_PREDICATES.contains(&head_lemma) {
            return self.make_mod_rel(
                mr,
                "relation.mod.ni_purpose_clause",
                "目的",
                "移动目的",
                AnalysisStatus::Observed,
                None,
                vec![],
                rep_surface,
                rep_range,
                marker_ms,
                source_surface,
                source_range,
                source_morpheme_indices,
                target_surface,
                target_range,
                target_morpheme_indices,
                Vec::new(),
                Some(ClauseRelationKind::Purpose),
                "clausal:ni_purpose",
            );
        }

        // 13. 口语引述（って）
        if eff_marker == "って" {
            return self.make_mod_rel(
                mr,
                "relation.mod.tte_quote",
                "引用",
                "口语引述标记",
                AnalysisStatus::Observed,
                Some("colloquial_quote"),
                vec!["colloquial_topic"],
                rep_surface,
                rep_range,
                marker_ms,
                source_surface,
                source_range,
                source_morpheme_indices,
                target_surface,
                target_range,
                target_morpheme_indices,
                Vec::new(),
                None,
                "clausal:tte_quote",
            );
        }

        // 14. 准体名词化从句（の / のは / のが / のを / のも）
        if eff_marker == "の" || eff_marker.starts_with("の") {
            let stack = self.decompose_particle_stack(&marker_ms);
            let mut rel = self.make_mod_rel(
                mr,
                if stack.len() >= 2 {
                    "relation.stack.no_case"
                } else {
                    "relation.mod.nominalized_no"
                },
                "内容",
                "小句名词化",
                AnalysisStatus::Observed,
                None,
                vec![],
                rep_surface,
                rep_range,
                marker_ms,
                source_surface,
                source_range,
                source_morpheme_indices,
                target_surface,
                target_range,
                target_morpheme_indices,
                Vec::new(),
                None,
                "clausal:nominalized_no",
            );
            rel.particle_stack = stack;
            return rel;
        }

        // 15. 形容词连用 / 动词连用中止（无显性接续助词）
        let is_continuative_form = mod_b
            .head_morpheme_indices
            .iter()
            .chain(mod_b.attachments.auxiliary_morpheme_indices.iter())
            .any(|&m| self.cform(m).starts_with("連用形"));
        let is_change = CHANGE_RESULT_PREDICATES.contains(&head_lemma);
        let (slabel, rtitle, sense) = if is_change && mod_is_adj {
            ("变化", "状态变化结果", "state_change")
        } else if is_continuative_form {
            ("中顿", "连用中顿", "clause_pause")
        } else {
            ("方式", "状语从句修饰", "manner_degree")
        };
        self.make_mod_rel(
            mr,
            "relation.mod.continuative_mod",
            slabel,
            rtitle,
            AnalysisStatus::Observed,
            Some(sense),
            vec![],
            rep_surface,
            rep_range,
            marker_ms,
            source_surface,
            source_range,
            source_morpheme_indices,
            target_surface,
            target_range,
            target_morpheme_indices,
            Vec::new(),
            Some(ClauseRelationKind::MannerState),
            "clausal:continuative_fallback",
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn make_mod_rel(
        &self,
        mr: &ModificationRelation,
        entry_id: &str,
        short_label: &str,
        refined_role_title: &str,
        status: AnalysisStatus,
        resolved_sense_id: Option<&str>,
        candidate_sense_ids: Vec<&str>,
        representative_surface: String,
        representative_range: [usize; 2],
        representative_morpheme_indices: Vec<usize>,
        source_surface: String,
        source_range: [usize; 2],
        source_morpheme_indices: Vec<usize>,
        target_surface: String,
        target_range: [usize; 2],
        target_morpheme_indices: Vec<usize>,
        related_l4_operator_ids: Vec<String>,
        clause_relation_kind: Option<ClauseRelationKind>,
        ev: &str,
    ) -> RelationExplanation {
        RelationExplanation {
            id: format!("rel:{}", mr.id),
            target_kind: RelationTargetKind::Modification,
            l7_ref_id: mr.id.clone(),
            entry_id: entry_id.into(),
            short_label: short_label.into(),
            refined_role_title: refined_role_title.into(),
            preserves_l7_label: false,
            status,
            resolved_sense_id: resolved_sense_id.map(ToOwned::to_owned),
            candidate_sense_ids: candidate_sense_ids.into_iter().map(ToOwned::to_owned).collect(),
            representative_surface,
            representative_range,
            representative_morpheme_indices,
            source_surface,
            source_range,
            source_morpheme_indices,
            target_surface,
            target_range,
            target_morpheme_indices,
            particle_stack: Vec::new(),
            related_l4_operator_ids,
            related_occurrence_id: None,
            clause_relation_kind,
            evidence: vec![ev.into()],
        }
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
            source_surface: self.slice(left_b.head_morpheme_range),
            source_range: left_b.head_morpheme_range,
            source_morpheme_indices: left_b.head_morpheme_indices.clone(),
            target_surface: self.slice(right_b.head_morpheme_range),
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

        // 若文节本身带副词/连体/并列特征，归类至对应关系词条
        let dep = src_b.dep_label.as_deref().unwrap_or("");
        let (entry_id, short_label, role_title, preserves) = match dep {
            "advmod" => ("relation.mod.adverbial_direct", "副修", "副词修饰", true),
            "det" => ("relation.mod.determiner", "限定", "连体限定", true),
            "conj" => ("relation.mod.coordination", "并列", "成分并列", true),
            "acl" => ("relation.mod.adnominal_clause", "连体句", "小句定语修饰", true),
            "nmod" => ("relation.mod.no_attributive", "属性", "名词修饰", false),
            _ => ("relation.mod.general_dep", "限定", "一般句法关联", false),
        };

        Some(RelationExplanation {
            id: format!("rel:bdep:{}:{}", src_b.id, tgt_b.id),
            target_kind: RelationTargetKind::BunsetsuDep,
            l7_ref_id: format!("bdep:{}->{}", src_b.id, tgt_b.id),
            entry_id: entry_id.into(),
            short_label: short_label.into(),
            refined_role_title: role_title.into(),
            preserves_l7_label: preserves,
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
// 六、单助词细分类器与助词分层识别
// ============================================================================

#[allow(clippy::too_many_arguments)]
fn classify_single_case(
    primary: &str,
    role: BasicArgumentRole,
    arg_surface: &str,
    arg_lemma: &str,
    arg_entity: Option<&str>,
    arg_b: &NormalizedBunsetsu,
    pred_lemma: &str,
    pred_ops: &[&str],
    pred_b: Option<&NormalizedBunsetsu>,
    ctx: &RelContext<'_>,
) -> (
    &'static str,
    &'static str,
    &'static str,
    bool,
    AnalysisStatus,
    Option<&'static str>,
    Vec<&'static str>,
    Vec<String>,
) {
    match primary {
        "が" => {
            let is_state_obj = STATE_OBJECT_GA_PREDICATES.contains(&pred_lemma)
                || pred_ops
                    .iter()
                    .any(|k| matches!(*k, "passive_potential" | "potential" | "desire_tai"));
            if is_state_obj {
                (
                    "relation.case.ga",
                    "主语",
                    "状态对象",
                    true,
                    AnalysisStatus::Observed,
                    Some("subject_state_object"),
                    vec![],
                    vec!["case_ga:state_object_predicate".into()],
                )
            } else {
                (
                    "relation.case.ga",
                    "主语",
                    "动作主体",
                    true,
                    AnalysisStatus::Observed,
                    Some("subject_agent"),
                    vec![],
                    vec!["case_ga:agent_subject".into()],
                )
            }
        }
        "を" => {
            if WO_DEPARTURE_PREDICATES.contains(&pred_lemma) {
                (
                    "relation.case.wo",
                    "起点",
                    "离开起点",
                    false,
                    AnalysisStatus::Observed,
                    Some("source_departure"),
                    vec![],
                    vec!["case_wo:departure_verb".into()],
                )
            } else if WO_TRAVERSAL_PREDICATES.contains(&pred_lemma) {
                (
                    "relation.case.wo",
                    "路径",
                    "经过路径",
                    false,
                    AnalysisStatus::Observed,
                    Some("route_traverse"),
                    vec![],
                    vec!["case_wo:traversal_verb".into()],
                )
            } else {
                (
                    "relation.case.wo",
                    "直宾",
                    "动作对象",
                    true,
                    AnalysisStatus::Observed,
                    Some("direct_object"),
                    vec![],
                    vec!["case_wo:direct_object".into()],
                )
            }
        }
        "に" => classify_case_ni(arg_surface, arg_lemma, arg_entity, arg_b, pred_lemma, pred_ops, pred_b, ctx),
        "で" => classify_case_de(arg_surface, arg_lemma, arg_entity),
        "へ" => (
            "relation.case.he",
            "着点",
            "移动方向",
            false,
            AnalysisStatus::Observed,
            Some("goal_destination"),
            vec![],
            vec!["case_he:direction".into()],
        ),
        "から" => (
            "relation.case.kara",
            "起点",
            "起点与来源",
            false,
            AnalysisStatus::Observed,
            Some("source_origin"),
            vec![],
            vec!["case_kara:origin".into()],
        ),
        "まで" => (
            "relation.case.made",
            "终点",
            "终点与限度",
            false,
            AnalysisStatus::Observed,
            Some("limit_extent"),
            vec![],
            vec!["case_made:extent".into()],
        ),
        "より" => (
            "relation.case.yori",
            "基准",
            "比较基准",
            false,
            AnalysisStatus::Observed,
            Some("comparison_base"),
            vec![],
            vec!["case_yori:comparison".into()],
        ),
        "と" => {
            if role == BasicArgumentRole::QuoteComplement {
                (
                    "relation.case.to",
                    "引用",
                    "引用内容",
                    true,
                    AnalysisStatus::Observed,
                    Some("quote_content"),
                    vec![],
                    vec!["case_to:quote_complement".into()],
                )
            } else if CHANGE_RESULT_PREDICATES.contains(&pred_lemma) {
                (
                    "relation.case.to",
                    "结果",
                    "变化结果",
                    false,
                    AnalysisStatus::Observed,
                    Some("result_change"),
                    vec![],
                    vec!["case_to:result_change".into()],
                )
            } else {
                (
                    "relation.case.to",
                    "共同",
                    "共同对方",
                    false,
                    AnalysisStatus::Observed,
                    Some("comitative"),
                    vec![],
                    vec!["case_to:comitative".into()],
                )
            }
        }
        "は" => {
            let is_neg = pred_b.is_some_and(|pb| ctx.bunsetsu_is_negative(pb));
            if is_neg {
                (
                    "relation.case.ha",
                    "主题",
                    "主题与对比提示",
                    true,
                    AnalysisStatus::Candidate,
                    Some("topic_theme"),
                    vec!["topic_contrast"],
                    vec!["case_ha:topic_or_contrast".into()],
                )
            } else {
                (
                    "relation.case.ha",
                    "主题",
                    "主题提示",
                    true,
                    AnalysisStatus::Observed,
                    Some("topic_theme"),
                    vec![],
                    vec!["case_ha:topic".into()],
                )
            }
        }
        "も" => (
            "relation.case.mo",
            "追加",
            "同类追加",
            false,
            AnalysisStatus::Observed,
            Some("focus_additive"),
            vec![],
            vec!["case_mo:additive".into()],
        ),
        "って" => (
            "relation.mod.tte_quote",
            "引用",
            "口语引述标记",
            true,
            AnalysisStatus::Observed,
            Some("colloquial_quote"),
            vec!["colloquial_topic"],
            vec!["case_tte:colloquial_quote".into()],
        ),
        "とか" => (
            "relation.stack.toka",
            "列举",
            "举例列举",
            false,
            AnalysisStatus::Observed,
            None,
            vec![],
            vec!["case_toka:exemplification".into()],
        ),
        _ => (
            "relation.mod.general_dep",
            "对象",
            "格成分关联",
            false,
            AnalysisStatus::Observed,
            None,
            vec![],
            vec![format!("case_other:{primary}")],
        ),
    }
}

#[allow(clippy::too_many_arguments)]
fn classify_case_ni(
    arg_surface: &str,
    arg_lemma: &str,
    arg_entity: Option<&str>,
    arg_b: &NormalizedBunsetsu,
    pred_lemma: &str,
    pred_ops: &[&str],
    _pred_b: Option<&NormalizedBunsetsu>,
    ctx: &RelContext<'_>,
) -> (
    &'static str,
    &'static str,
    &'static str,
    bool,
    AnalysisStatus,
    Option<&'static str>,
    Vec<&'static str>,
    Vec<String>,
) {
    // 1. 被动/使役施事
    let is_passive_or_causative = pred_ops
        .iter()
        .any(|k| matches!(*k, "passive_potential" | "passive" | "causative" | "causative_passive"))
        || matches!(pred_lemma, "もらう" | "いただく");
    if is_passive_or_causative {
        let is_animate = arg_entity.is_some_and(|e| e.starts_with("Person") || e.starts_with("Organization"))
            || arg_b.head_identity.ud_pos == UdPos::Pron;
        if is_animate {
            return (
                "relation.case.ni",
                "施事",
                "被动与使役参与者",
                false,
                AnalysisStatus::Observed,
                Some("agent_passive"),
                vec![],
                vec!["case_ni:passive_causative_agent".into()],
            );
        }
    }

    // 2. 时间点（ENE Date/Time 或时间名词）
    let is_time = arg_entity.is_some_and(|e| e.starts_with("Date") || e.starts_with("Time") || e.starts_with("Era"))
        || TIME_NOUN_HINTS.iter().any(|h| arg_surface.ends_with(h) || arg_lemma == *h)
        || arg_b
            .head_morpheme_indices
            .iter()
            .any(|&m| ctx.pos_sub2(m) == "副詞可能" && TIME_NOUN_HINTS.iter().any(|h| ctx.lemma(m).ends_with(h)));
    if is_time {
        return (
            "relation.case.ni",
            "时间",
            "时间点",
            false,
            AnalysisStatus::Observed,
            Some("time_point"),
            vec![],
            vec!["case_ni:time_point".into()],
        );
    }

    // 3. 移动目的（动词连用形 + に + 移动动词）
    let is_verb_cont = arg_b.head_identity.ud_pos == UdPos::Verb
        && arg_b.head_morpheme_indices.iter().any(|&m| ctx.cform(m).starts_with("連用形"));
    if is_verb_cont && MOTION_PURPOSE_PREDICATES.contains(&pred_lemma) {
        return (
            "relation.case.ni",
            "目的",
            "移动目的",
            false,
            AnalysisStatus::Observed,
            Some("purpose"),
            vec![],
            vec!["case_ni:motion_purpose".into()],
        );
    }

    // 4. 变化结果（なる・変わる・する・決める）
    if CHANGE_RESULT_PREDICATES.contains(&pred_lemma) {
        return (
            "relation.case.ni",
            "变化",
            "变化结果",
            false,
            AnalysisStatus::Observed,
            Some("result_change"),
            vec![],
            vec!["case_ni:result_change".into()],
        );
    }

    // 5. 存在场所（いる・ある・住む・立つ・置く等）
    if EXISTENTIAL_STATIC_PREDICATES.contains(&pred_lemma) {
        return (
            "relation.case.ni",
            "存在处",
            "存在场所",
            false,
            AnalysisStatus::Observed,
            Some("location_exist"),
            vec![],
            vec!["case_ni:existential_location".into()],
        );
    }

    // 6. 移动着点（行く・来る・着く・入る・向かう等）
    if MOTION_GOAL_PREDICATES.contains(&pred_lemma) {
        return (
            "relation.case.ni",
            "着点",
            "移动着点",
            false,
            AnalysisStatus::Observed,
            Some("goal_destination"),
            vec![],
            vec!["case_ni:motion_goal".into()],
        );
    }

    // 7. 方式样态（形状词或副词可能名词）
    if arg_b.head_identity.ud_pos == UdPos::Adj
        || arg_b
            .head_morpheme_indices
            .iter()
            .any(|&m| ctx.pos_sub2(m) == "形状詞可能")
    {
        return (
            "relation.case.ni",
            "方式",
            "方式与样态",
            false,
            AnalysisStatus::Observed,
            Some("manner_state"),
            vec![],
            vec!["case_ni:manner_state".into()],
        );
    }

    // 8. 明确人际/授受/言说对象
    if INTERPERSONAL_TARGET_PREDICATES.contains(&pred_lemma)
        || arg_entity.is_some_and(|e| e.starts_with("Person"))
        || arg_b.head_identity.ud_pos == UdPos::Pron
    {
        return (
            "relation.case.ni",
            "对象",
            "动作对象",
            false,
            AnalysisStatus::Observed,
            Some("target_recipient"),
            vec![],
            vec!["case_ni:target_recipient".into()],
        );
    }

    // 9. 明确地点实体 -> 着点/存在处候选
    if arg_entity.is_some_and(|e| {
        e.starts_with("City")
            || e.starts_with("Province")
            || e.starts_with("Country")
            || e.starts_with("Facility")
            || e.starts_with("Location")
    }) {
        return (
            "relation.case.ni",
            "着点",
            "场所与着点",
            false,
            AnalysisStatus::Candidate,
            Some("goal_destination"),
            vec!["location_exist"],
            vec!["case_ni:location_entity".into()],
        );
    }

    // 10. 通用未定多义候选
    let mut cands = vec!["goal_destination", "location_exist", "manner_state"];
    if is_passive_or_causative {
        cands.insert(0, "agent_passive");
    }
    (
        "relation.case.ni",
        "对象",
        "动作对象",
        false,
        AnalysisStatus::Candidate,
        Some("target_recipient"),
        cands,
        vec!["case_ni:default_candidate".into()],
    )
}

fn classify_case_de(
    arg_surface: &str,
    arg_lemma: &str,
    arg_entity: Option<&str>,
) -> (
    &'static str,
    &'static str,
    &'static str,
    bool,
    AnalysisStatus,
    Option<&'static str>,
    Vec<&'static str>,
    Vec<String>,
) {
    // 1. 地点实体 -> 动作场所
    if arg_entity.is_some_and(|e| {
        e.starts_with("City")
            || e.starts_with("Province")
            || e.starts_with("Country")
            || e.starts_with("Facility")
            || e.starts_with("Location")
            || e.starts_with("Organization")
    }) {
        return (
            "relation.case.de",
            "场所",
            "动作场所",
            false,
            AnalysisStatus::Observed,
            Some("location_action"),
            vec![],
            vec!["case_de:location_entity".into()],
        );
    }

    // 2. 手段/工具/交通/语言
    if arg_entity.is_some_and(|e| {
        e.starts_with("Product") || e.starts_with("Vehicle") || e.starts_with("Language")
    }) || MEANS_NOUN_HINTS
        .iter()
        .any(|h| arg_surface.ends_with(h) || arg_lemma == *h)
    {
        return (
            "relation.case.de",
            "手段",
            "手段与材料",
            false,
            AnalysisStatus::Observed,
            Some("means_tool"),
            vec![],
            vec!["case_de:means_tool".into()],
        );
    }

    // 3. 原因理由
    if CAUSE_NOUN_HINTS
        .iter()
        .any(|h| arg_surface.ends_with(h) || arg_lemma == *h)
    {
        return (
            "relation.case.de",
            "原因",
            "原因理由",
            false,
            AnalysisStatus::Observed,
            Some("cause_reason"),
            vec![],
            vec!["case_de:cause_reason".into()],
        );
    }

    // 4. 范围基准/数量期限
    if arg_entity.is_some_and(|e| e.starts_with("Numex") || e.starts_with("Money") || e.starts_with("Period"))
        || SCOPE_NOUN_HINTS
            .iter()
            .any(|h| arg_surface.ends_with(h) || arg_lemma == *h)
    {
        return (
            "relation.case.de",
            "范围",
            "范围与基准",
            false,
            AnalysisStatus::Observed,
            Some("scope_limit"),
            vec![],
            vec!["case_de:scope_limit".into()],
        );
    }

    // 5. 一般多义候选（场所 / 手段 / 原因）
    (
        "relation.case.de",
        "场所",
        "动作场所与手段",
        false,
        AnalysisStatus::Candidate,
        Some("location_action"),
        vec!["means_tool", "cause_reason", "scope_limit"],
        vec!["case_de:default_candidate".into()],
    )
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

        let rels = build_relation_explanations(text, &pts, &mts, &morph, &phrase, &[]);
        assert_eq!(rels.len(), 3);

        // とだけは -> 3 层助词叠加栈
        assert_eq!(rels[0].entry_id, "relation.stack.general");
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

        let rels = build_relation_explanations(text, &pts, &mts, &morph, &phrase, &[]);
        assert_eq!(rels.len(), 1);
        assert_eq!(rels[0].entry_id, "relation.mod.te_clause");
        assert_eq!(rels[0].short_label, "继起");
        assert_eq!(rels[0].related_l4_operator_ids, vec!["c0:op1".to_string()]);
    }
}
