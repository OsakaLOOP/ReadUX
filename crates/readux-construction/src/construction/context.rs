//! L9 构式识别运行期评估上下文与轻量分支判定。

use super::{expr::{AtomPredicate, CompiledExpr}, schema::*};
use crate::{
    model::{MorphemeToken, ProviderToken},
    morphology::MorphologyArtifact,
    phrase::{AnalysisStatus, PhraseArtifact, QuoteScope, QuoteScopeKind, UdPos},
    source_alignment::SourceAlignmentIndex,
};
use std::collections::{HashMap, HashSet};

pub(super) struct EvalContext<'a> {
    pub(super) chars: Vec<char>,
    pub(super) source_tokens: &'a [ProviderToken],
    pub(super) morphemes: &'a [MorphemeToken],
    pub(super) morphology: &'a MorphologyArtifact,
    pub(super) phrase: &'a PhraseArtifact,
    pub(super) alignment: &'a SourceAlignmentIndex,
    pub(super) morpheme_to_bunsetsu: Vec<Option<usize>>,
    pub(super) morpheme_to_clause: Vec<Option<usize>>,
    pub(super) morpheme_to_quote_scope: Vec<Option<String>>,
    pub(super) morpheme_to_chains: Vec<Vec<usize>>,
    pub(super) morpheme_l4_ops: Vec<Vec<(String, String, String)>>, // (operator_id, kind, label)
    pub(super) bunsetsu_by_id: HashMap<String, usize>,
    pub(super) clause_by_id: HashMap<String, usize>,
    pub(super) quotative_tte_breaks: HashSet<usize>,
}

impl<'a> EvalContext<'a> {
    pub(super) fn build(
        text: &str,
        source_tokens: &'a [ProviderToken],
        morphemes: &'a [MorphemeToken],
        morphology: &'a MorphologyArtifact,
        phrase: &'a PhraseArtifact,
        alignment: &'a SourceAlignmentIndex,
    ) -> Self {
        let n = morphemes.len();
        let chars: Vec<char> = text.chars().collect();
        let mut morpheme_to_bunsetsu = vec![None; n];
        let mut bunsetsu_by_id = HashMap::new();
        for (b_idx, b) in phrase.bunsetsu.iter().enumerate() {
            bunsetsu_by_id.insert(b.id.clone(), b_idx);
            for &m in &b.morpheme_indices {
                if m < n {
                    morpheme_to_bunsetsu[m] = Some(b_idx);
                }
            }
        }
        let mut morpheme_to_clause = vec![None; n];
        let mut clause_by_id = HashMap::new();
        for (c_idx, cl) in phrase.clauses.iter().enumerate() {
            clause_by_id.insert(cl.id.clone(), c_idx);
            for bid in &cl.member_bunsetsu_ids {
                if let Some(&b_idx) = bunsetsu_by_id.get(bid) {
                    for &m in &phrase.bunsetsu[b_idx].morpheme_indices {
                        if m < n {
                            morpheme_to_clause[m] = Some(c_idx);
                        }
                    }
                }
            }
        }
        // 引号作用域：取覆盖该词元的最深 QuoteScope
        let mut morpheme_to_quote_scope = vec![None; n];
        for (m_idx, m) in morphemes.iter().enumerate() {
            let mut best: Option<(usize, String)> = None;
            for qs in &phrase.quote_scopes {
                if m.char_range[0] >= qs.inner_range[0] && m.char_range[1] <= qs.inner_range[1] {
                    if best.as_ref().is_none_or(|(d, _)| qs.depth >= *d) {
                        best = Some((qs.depth, qs.id.clone()));
                    }
                }
            }
            morpheme_to_quote_scope[m_idx] = best.map(|(_, id)| id);
        }

        let mut morpheme_to_chains = vec![Vec::new(); n];
        let mut morpheme_l4_ops = vec![Vec::new(); n];
        for (c_idx, chain) in morphology.chains.iter().enumerate() {
            for &m in &chain.morpheme_indices {
                if m < n {
                    morpheme_to_chains[m].push(c_idx);
                }
            }
            for op in &chain.operators {
                if op.kind == "conjugation"
                    || op.kind == "initial_alternation"
                    || op.kind == "final_alternation"
                {
                    continue;
                }
                let [s, e] = op.source_morpheme_range;
                for m in s..e.min(n) {
                    morpheme_l4_ops[m].push((
                        op.operator_id.clone(),
                        op.kind.clone(),
                        op.label.clone(),
                    ));
                }
            }
        }

        // 识别口语引述「って」边界（排除「たって」/「だって」固定词素、同位「って話/こと」与纯体言话题「Nって」）
        let mut quotative_tte_breaks: HashSet<usize> = HashSet::new();
        for cr in &phrase.case_relations {
            if cr.role == crate::phrase::BasicArgumentRole::QuoteComplement {
                for &m in &cr.marker_morpheme_indices {
                    if morphemes.get(m).is_some_and(|tok| tok.surface == "って") {
                        quotative_tte_breaks.insert(m);
                    }
                }
            }
        }
        for (m_idx, m) in morphemes.iter().enumerate() {
            if m.surface != "って" || quotative_tte_breaks.contains(&m_idx) {
                continue;
            }
            let Some(ti) = phrase.token_identities.get(m_idx) else {
                continue;
            };
            if ti.identity.ud_pos != UdPos::Adp
                || ti.identity.has_subkind("appositive_tte")
                || ti.identity.has_subkind("topic_focus")
                || ti.identity.fixed_group.is_some()
            {
                continue;
            }
            let in_pred_bunsetsu = morpheme_to_bunsetsu[m_idx]
                .is_some_and(|bi| phrase.bunsetsu[bi].is_predicate);
            let preceded_by_non_bare_nominal = m_idx > 0 && {
                let prev_surf = morphemes[m_idx - 1].surface.as_str();
                let prev_pos = morphemes[m_idx - 1].pos[0].as_deref().unwrap_or("");
                matches!(prev_surf, "…" | "、" | "，" | "」" | "』" | "）")
                    || matches!(prev_pos, "助動詞" | "助詞" | "動詞" | "形容詞")
            };
            if in_pred_bunsetsu || preceded_by_non_bare_nominal {
                quotative_tte_breaks.insert(m_idx);
            }
        }

        Self {
            chars,
            source_tokens,
            morphemes,
            morphology,
            phrase,
            alignment,
            morpheme_to_bunsetsu,
            morpheme_to_clause,
            morpheme_to_quote_scope,
            morpheme_to_chains,
            morpheme_l4_ops,
            bunsetsu_by_id,
            clause_by_id,
            quotative_tte_breaks,
        }
    }

    pub(super) fn slice(&self, range: [usize; 2]) -> String {
        let s = range[0].min(self.chars.len());
        let e = range[1].min(self.chars.len());
        if s >= e {
            return String::new();
        }
        self.chars[s..e].iter().collect()
    }

    pub(super) fn lemma_candidates(&self, m_idx: usize) -> Vec<String> {
        let mut out = Vec::new();
        let m = &self.morphemes[m_idx];
        if let Some(l) = &m.lemma {
            out.push(l.clone());
            // UniDic 词元有时带读音后缀，如「為る-する」或「居る-オル」
            if let Some((head, _)) = l.split_once('-') {
                out.push(head.to_string());
            }
        }
        for qf in &m.query_forms {
            if !out.contains(&qf.form) {
                out.push(qf.form.clone());
            }
        }
        if let Some(gt) = self.alignment.primary_token_for_morpheme(m_idx) {
            if let Some(l) = &gt.lemma {
                if !out.contains(l) {
                    out.push(l.clone());
                }
            }
            if let Some(nm) = &gt.norm {
                if !out.contains(nm) {
                    out.push(nm.clone());
                }
            }
        }
        if !out.contains(&m.surface) {
            out.push(m.surface.clone());
        }
        out
    }

    pub(super) fn primary_lemma(&self, m_idx: usize) -> String {
        if let Some(gt) = self.alignment.primary_token_for_morpheme(m_idx) {
            if let Some(l) = &gt.lemma {
                return l.clone();
            }
        }
        if let Some(l) = &self.morphemes[m_idx].lemma {
            return l.split_once('-').map(|(a, _)| a).unwrap_or(l).to_string();
        }
        self.morphemes[m_idx].surface.clone()
    }

    pub(super) fn pos_major(&self, m_idx: usize) -> &str {
        self.morphemes[m_idx].pos[0].as_deref().unwrap_or("")
    }

    pub(super) fn unidic_cform(&self, m_idx: usize) -> &str {
        self.source_tokens
            .get(m_idx)
            .and_then(|t| t.fields.get(5))
            .and_then(|f| f.value.as_deref())
            .unwrap_or("")
    }

    pub(super) fn ud_pos(&self, m_idx: usize) -> Option<UdPos> {
        self.phrase
            .token_identities
            .get(m_idx)
            .map(|ti| ti.identity.ud_pos)
    }

    pub(super) fn is_hard_punct(&self, m_idx: usize) -> bool {
        matches!(
            self.morphemes[m_idx].surface.as_str(),
            "。" | "！" | "？" | "!" | "?" | "「" | "」" | "『" | "』" | "（" | "）"
                | "―" | "—" | "–"
        )
    }

    pub(super) fn is_punct_or_comma(&self, m_idx: usize) -> bool {
        self.is_hard_punct(m_idx) || matches!(self.morphemes[m_idx].surface.as_str(), "、" | "，" | ",")
    }

    pub(super) fn has_l4_operator(&self, m_idx: usize, kind: &str) -> bool {
        if self.morpheme_l4_ops[m_idx].iter().any(|(_, k, _)| k == kind) {
            return true;
        }
        // 也检查所属链的 operators（如谓语主词干对应的否定/过去在同链尾）
        for &c_idx in &self.morpheme_to_chains[m_idx] {
            let chain = &self.morphology.chains[c_idx];
            if chain.operators.iter().any(|op| op.kind == kind) {
                return true;
            }
        }
        false
    }

    pub(super) fn bunsetsu_has_l4_operator(&self, b_idx: usize, kind: &str) -> bool {
        let b = &self.phrase.bunsetsu[b_idx];
        for &m in &b.morpheme_indices {
            if self.morpheme_l4_ops[m].iter().any(|(_, k, _)| k == kind) {
                return true;
            }
        }
        // 否定词兜底（覆盖 L4 未成链时的单语素「ない／ません／ず」）
        if kind == "negative" {
            for &m in &b.morpheme_indices {
                if matches!(
                    self.morphemes[m].surface.as_str(),
                    "ない" | "なかっ" | "なく" | "ません" | "ず" | "ぬ" | "ん"
                ) && matches!(self.pos_major(m), "助動詞" | "形容詞")
                {
                    return true;
                }
            }
        }
        false
    }

    pub(super) fn bunsetsu_has_past(&self, b_idx: usize) -> bool {
        if self.bunsetsu_has_l4_operator(b_idx, "past")
            || self.bunsetsu_has_l4_operator(b_idx, "copula_past")
        {
            return true;
        }
        let b = &self.phrase.bunsetsu[b_idx];
        b.morpheme_indices.iter().any(|&m| {
            matches!(self.morphemes[m].surface.as_str(), "た" | "だ")
                && self.pos_major(m) == "助動詞"
        })
    }

    pub(super) fn bunsetsu_has_polite(&self, b_idx: usize) -> bool {
        self.bunsetsu_has_l4_operator(b_idx, "politeness_masu")
            || self.bunsetsu_has_l4_operator(b_idx, "politeness_desu")
            || self.bunsetsu_has_l4_operator(b_idx, "polite_negative")
    }

    pub(super) fn bunsetsu_has_te_iru(&self, b_idx: usize) -> bool {
        if self.bunsetsu_has_l4_operator(b_idx, "te_iru")
            || self.bunsetsu_has_l4_operator(b_idx, "contracted_te_iru")
        {
            return true;
        }
        let b = &self.phrase.bunsetsu[b_idx];
        let mut saw_te = false;
        for &m in &b.morpheme_indices {
            let s = self.morphemes[m].surface.as_str();
            if matches!(s, "て" | "で") {
                saw_te = true;
            } else if saw_te
                && (matches!(s, "いる" | "い" | "おる" | "おり" | "てる" | "でる")
                    || self.primary_lemma(m) == "居る"
                    || self.primary_lemma(m) == "いる")
            {
                return true;
            }
        }
        false
    }

    pub(super) fn quote_scope_ending_at(&self, char_end: usize) -> Option<&'a QuoteScope> {
        self.phrase
            .quote_scopes
            .iter()
            .filter(|qs| matches!(qs.kind, QuoteScopeKind::Quote | QuoteScopeKind::BookQuote))
            .filter(|qs| qs.char_range[1] == char_end)
            .max_by_key(|qs| qs.char_range[1].saturating_sub(qs.char_range[0]))
    }

    pub(super) fn host_clause_for_morpheme(&self, m_idx: usize) -> Option<usize> {
        if let Some(c_idx) = self.morpheme_to_clause[m_idx] {
            if let Some(pid) = self.phrase.clauses[c_idx].parent_clause_id.as_deref() {
                if let Some(&pc) = self.clause_by_id.get(pid) {
                    return Some(pc);
                }
            }
        }
        if let Some(b_idx) = self.morpheme_to_bunsetsu[m_idx] {
            if let Some(tid) = self.phrase.bunsetsu[b_idx].dep_target_bunsetsu_id.as_deref() {
                if let Some(&tb) = self.bunsetsu_by_id.get(tid) {
                    if let Some(&tm) = self.phrase.bunsetsu[tb].morpheme_indices.first() {
                        if let Some(tc) = self.morpheme_to_clause[tm] {
                            if self.morpheme_to_clause[m_idx] != Some(tc) {
                                return Some(tc);
                            }
                        }
                    }
                }
            }
        }
        None
    }

    pub(super) fn host_head_bunsetsu_for_morpheme(&self, m_idx: usize) -> Option<usize> {
        if let Some(hc) = self.host_clause_for_morpheme(m_idx) {
            if let Some(&hb) = self.bunsetsu_by_id.get(&self.phrase.clauses[hc].head_bunsetsu_id) {
                return Some(hb);
            }
        }
        if let Some(b_idx) = self.morpheme_to_bunsetsu[m_idx] {
            if let Some(tid) = self.phrase.bunsetsu[b_idx].dep_target_bunsetsu_id.as_deref() {
                if let Some(&tb) = self.bunsetsu_by_id.get(tid) {
                    return Some(tb);
                }
            }
        }
        None
    }

    /// 校验两个词元在 L7 小句树与文节依存树上的有向拓扑关系。
    pub(super) fn check_clause_topology(
        &self,
        m_a: usize,
        m_b: usize,
        topology: &str,
        max_hops: usize,
    ) -> bool {
        if !self.same_quote_scope(m_a, m_b)
            || !self.same_logical_sentence(m_a, m_b)
            || self.crosses_quotative_break(m_a, m_b)
        {
            return false;
        }
        let ca = self.morpheme_to_clause[m_a];
        let cb = self.morpheme_to_clause[m_b];
        // 无 GiNZA 来源时，本地文节缺少跨从句 parent_clause_id 与 dep_target 边，采用同逻辑句有界小句距离回退
        if !self.alignment.has_ginza {
            return match topology {
                "same_clause" => match (ca, cb) {
                    (Some(a), Some(b)) => a.abs_diff(b) <= 1,
                    _ => true,
                },
                _ => match (ca, cb) {
                    (Some(a), Some(b)) => a.abs_diff(b) <= max_hops + 3,
                    _ => true,
                },
            };
        }
        match topology {
            "same_clause" => match (ca, cb) {
                (Some(a), Some(b)) => a == b,
                _ => true,
            },
            "dep_to_parent_clause" => {
                // 沿小句父链向上最多 max_hops 跳
                if let (Some(a), Some(b)) = (ca, cb) {
                    if a == b {
                        return true;
                    }
                    let mut cur = a;
                    for _ in 0..max_hops {
                        let Some(pid) = self.phrase.clauses[cur].parent_clause_id.as_deref() else {
                            break;
                        };
                        let Some(&next) = self.clause_by_id.get(pid) else {
                            break;
                        };
                        if next == b {
                            return true;
                        }
                        cur = next;
                    }
                }
                // 回退沿文节依存目标向上查找最多 max_hops + 2 跳
                if let (Some(ba), Some(bb)) =
                    (self.morpheme_to_bunsetsu[m_a], self.morpheme_to_bunsetsu[m_b])
                {
                    let mut cur = ba;
                    for _ in 0..=(max_hops + 2) {
                        if cur == bb {
                            return true;
                        }
                        let Some(tid) = self.phrase.bunsetsu[cur].dep_target_bunsetsu_id.as_deref()
                        else {
                            break;
                        };
                        let Some(&next) = self.bunsetsu_by_id.get(tid) else {
                            break;
                        };
                        cur = next;
                    }
                }
                false
            }
            "sibling_clauses" => match (ca, cb) {
                (Some(a), Some(b)) => {
                    if a == b {
                        return true;
                    }
                    let pa = self.phrase.clauses[a].parent_clause_id.as_deref();
                    let pb = self.phrase.clauses[b].parent_clause_id.as_deref();
                    if pa.is_some() && pa == pb {
                        return true;
                    }
                    // 也允许一方是另一方的直接子句（GiNZA 常把「し〜し」「も〜ば〜も」标成左从右主）
                    self.clause_hops(m_a, m_b).is_some_and(|h| h <= max_hops)
                }
                _ => self.clause_hops(m_a, m_b).is_some_and(|h| h <= max_hops),
            },
            "advmod_chain" => {
                if let (Some(ba), Some(bb)) =
                    (self.morpheme_to_bunsetsu[m_a], self.morpheme_to_bunsetsu[m_b])
                {
                    let mut cur = ba;
                    for _ in 0..=(max_hops + 2) {
                        if cur == bb {
                            return true;
                        }
                        let Some(tid) = self.phrase.bunsetsu[cur].dep_target_bunsetsu_id.as_deref()
                        else {
                            break;
                        };
                        let Some(&next) = self.bunsetsu_by_id.get(tid) else {
                            break;
                        };
                        cur = next;
                    }
                }
                self.check_clause_topology(m_a, m_b, "dep_to_parent_clause", max_hops)
            }
            _ => self.clause_hops(m_a, m_b).is_some_and(|h| h <= max_hops),
        }
    }

    pub(super) fn same_quote_scope(&self, m_a: usize, m_b: usize) -> bool {
        self.morpheme_to_quote_scope[m_a] == self.morpheme_to_quote_scope[m_b]
    }

    pub(super) fn is_quotative_break(&self, m_idx: usize) -> bool {
        self.quotative_tte_breaks.contains(&m_idx)
    }

    pub(super) fn crosses_quotative_break(&self, m_a: usize, m_b: usize) -> bool {
        let lo = m_a.min(m_b);
        let hi = m_a.max(m_b);
        self.quotative_tte_breaks.iter().any(|&q| q >= lo && q < hi)
    }

    pub(super) fn same_logical_sentence(&self, m_a: usize, m_b: usize) -> bool {
        let ca = self.morpheme_to_clause[m_a];
        let cb = self.morpheme_to_clause[m_b];
        match (ca, cb) {
            (Some(a), Some(b)) => {
                self.phrase.clauses[a].logical_sentence_id
                    == self.phrase.clauses[b].logical_sentence_id
            }
            _ => {
                let lo = m_a.min(m_b);
                let hi = m_a.max(m_b);
                !(lo..hi).any(|i| self.is_hard_punct(i))
            }
        }
    }

    pub(super) fn clause_hops(&self, m_a: usize, m_b: usize) -> Option<usize> {
        if !self.same_quote_scope(m_a, m_b)
            || !self.same_logical_sentence(m_a, m_b)
            || self.crosses_quotative_break(m_a, m_b)
        {
            return None;
        }
        let (Some(ca), Some(cb)) = (self.morpheme_to_clause[m_a], self.morpheme_to_clause[m_b])
        else {
            return Some(1);
        };
        if ca == cb {
            return Some(0);
        }
        let a_parent = self.phrase.clauses[ca]
            .parent_clause_id
            .as_deref()
            .and_then(|id| self.clause_by_id.get(id).copied());
        let b_parent = self.phrase.clauses[cb]
            .parent_clause_id
            .as_deref()
            .and_then(|id| self.clause_by_id.get(id).copied());
        if a_parent == Some(cb) || b_parent == Some(ca) {
            return Some(1);
        }
        // 同父兄弟小句或相邻小句
        if a_parent.is_some() && a_parent == b_parent {
            return Some(1);
        }
        // 2 跳祖先
        let a_grand = a_parent.and_then(|p| {
            self.phrase.clauses[p]
                .parent_clause_id
                .as_deref()
                .and_then(|id| self.clause_by_id.get(id).copied())
        });
        let b_grand = b_parent.and_then(|p| {
            self.phrase.clauses[p]
                .parent_clause_id
                .as_deref()
                .and_then(|id| self.clause_by_id.get(id).copied())
        });
        if a_grand == Some(cb)
            || b_grand == Some(ca)
            || (a_grand.is_some() && a_grand == b_parent)
            || (b_grand.is_some() && b_grand == a_parent)
        {
            return Some(2);
        }
        if ca.abs_diff(cb) <= 2 {
            return Some(ca.abs_diff(cb));
        }
        None
    }

    /// 检查两组词元之间是否存在符合容错 DepClass 的 UD 依存连接（允许双向容错）。
    pub(super) fn check_dep_class(
        &self,
        left_morphemes: &[usize],
        right_morphemes: &[usize],
        dep_class: &str,
    ) -> Option<String> {
        if !self.alignment.has_ginza {
            return Some(format!("local_adjacent:{dep_class}"));
        }
        let left_tokens: HashSet<usize> = left_morphemes
            .iter()
            .flat_map(|&m| self.alignment.morpheme_to_tokens[m].iter().copied())
            .collect();
        let right_tokens: HashSet<usize> = right_morphemes
            .iter()
            .flat_map(|&m| self.alignment.morpheme_to_tokens[m].iter().copied())
            .collect();

        let allowed = |label: &str| -> bool {
            match dep_class {
                "any_connected" => label != "punct",
                "adnominal_or_compound" => matches!(
                    label,
                    "acl" | "compound" | "nmod" | "advcl" | "ccomp" | "amod" | "csubj" | "mark" | "aux" | "case" | "obl"
                ),
                "case_or_fixed" => matches!(
                    label,
                    "case" | "mark" | "aux" | "fixed" | "obl" | "obj" | "advcl" | "nmod" | "compound"
                ),
                "nominal_modifier" => matches!(
                    label,
                    "nmod" | "acl" | "amod" | "det" | "obl" | "advcl" | "compound" | "case"
                ),
                "argument_to_predicate" => matches!(
                    label,
                    "obj" | "obl" | "nsubj" | "advcl" | "ccomp" | "iobj" | "nmod"
                ),
                _ => label != "punct",
            }
        };

        // 1. 直接双向 UD 边
        for &lt in &left_tokens {
            if let Some(edge) = &self.alignment.tokens[lt].outgoing_dep {
                if let Some(h) = edge.head_index {
                    if right_tokens.contains(&h) && allowed(&edge.label) {
                        return Some(format!(
                            "ud:{} --[{}]--> {}",
                            self.alignment.tokens[lt].surface,
                            edge.label,
                            self.alignment.tokens[h].surface
                        ));
                    }
                }
            }
        }
        for &rt in &right_tokens {
            if let Some(edge) = &self.alignment.tokens[rt].outgoing_dep {
                if let Some(h) = edge.head_index {
                    if left_tokens.contains(&h) && allowed(&edge.label) {
                        return Some(format!(
                            "ud:{} --[{}]--> {}",
                            self.alignment.tokens[rt].surface,
                            edge.label,
                            self.alignment.tokens[h].surface
                        ));
                    }
                }
            }
        }
        // 2. 共享同一直接主辞（如「経験 --[obj]--> 広がっ」与「を --[case]--> 経験」，或「成功する --[advcl]--> 限ら」与「と --[case]--> 成功する」）
        for &lt in &left_tokens {
            let lh = self.alignment.tokens[lt]
                .outgoing_dep
                .as_ref()
                .and_then(|e| e.head_index);
            if let Some(h) = lh {
                for &rt in &right_tokens {
                    let rh = self.alignment.tokens[rt]
                        .outgoing_dep
                        .as_ref()
                        .and_then(|e| e.head_index);
                    if rh == Some(h) && dep_class != "argument_to_predicate" {
                        return Some(format!(
                            "ud_shared_head:{}/{} -> {}",
                            self.alignment.tokens[lt].surface,
                            self.alignment.tokens[rt].surface,
                            self.alignment.tokens[h].surface
                        ));
                    }
                }
            }
        }
        // 3. 同规范文节内紧邻（L7.2 已修正文节边界，如「移り変わるにつれて」）
        if dep_class != "argument_to_predicate" {
            if let (Some(&lm), Some(&rm)) = (left_morphemes.last(), right_morphemes.first()) {
                if self.morpheme_to_bunsetsu[lm].is_some()
                    && self.morpheme_to_bunsetsu[lm] == self.morpheme_to_bunsetsu[rm]
                {
                    return Some("same_normalized_bunsetsu".into());
                }
            }
        }
        None
    }

    /// 检查给定词元区间内是否存在被构式吸收屏蔽的 L4 伪活用算子。
    pub(super) fn collect_shadowed_l4(&self, morpheme_indices: &[usize]) -> Vec<String> {
        let set: HashSet<usize> = morpheme_indices.iter().copied().collect();
        let mut ids = Vec::new();
        for chain in &self.morphology.chains {
            for op in &chain.operators {
                if matches!(
                    op.kind.as_str(),
                    "conjugation" | "initial_alternation" | "final_alternation"
                ) {
                    continue;
                }
                let [s, e] = op.source_morpheme_range;
                if s < e && (s..e).all(|m| set.contains(&m)) && !ids.contains(&op.operator_id) {
                    ids.push(op.operator_id.clone());
                }
            }
        }
        ids
    }

    /// 提取骨架尾部 1 层外延 L4 活用步骤（如过去、持续、变化、敬体、接续助词），不构建递归构式。
    pub(super) fn extract_tail_inflection(
        &self,
        tail_morpheme_idx: usize,
        skeleton_end_morpheme: usize,
    ) -> Option<TailInflectionSummary> {
        let mut steps = Vec::new();
        let mut seen_ops = HashSet::new();
        let mut max_m = skeleton_end_morpheme;
        let mut min_m = usize::MAX;

        // 沿同一文节或同一 L4 活用链向右收集紧接在骨架之后的非标点功能活用与终助词
        let tail_b = self.morpheme_to_bunsetsu[tail_morpheme_idx];
        let tail_chains: HashSet<usize> = self.morpheme_to_chains[tail_morpheme_idx]
            .iter()
            .copied()
            .collect();
        let mut scan_end = (skeleton_end_morpheme + 1).min(self.morphemes.len());
        while scan_end < self.morphemes.len() {
            let m = scan_end;
            if self.is_punct_or_comma(m) {
                break;
            }
            let same_b = tail_b.is_some() && self.morpheme_to_bunsetsu[m] == tail_b;
            let same_chain = !tail_chains.is_empty()
                && self.morpheme_to_chains[m]
                    .iter()
                    .any(|c| tail_chains.contains(c));
            let has_any_l4 = !self.morpheme_l4_ops[m].is_empty();
            let is_final_pt = matches!(
                self.morphemes[m].surface.as_str(),
                "よ" | "ね" | "ねえ" | "ねぇ" | "さ" | "な" | "わ" | "ぞ" | "ぜ" | "か" | "かな"
            ) && self.pos_major(m) == "助詞";
            if same_b || same_chain || (has_any_l4 && self.pos_major(m) != "名詞") || is_final_pt {
                scan_end += 1;
            } else {
                break;
            }
        }

        let mut min_char = usize::MAX;
        let mut max_char = 0usize;
        for m in (skeleton_end_morpheme + 1)..scan_end {
            for (op_id, kind, label) in &self.morpheme_l4_ops[m] {
                if seen_ops.insert(op_id.clone()) {
                    // 找到完整算子区间
                    let (op_range, op_surf) = self
                        .find_operator_span(op_id)
                        .unwrap_or((self.morphemes[m].char_range, self.morphemes[m].surface.clone()));
                    steps.push(TailInflectionStep {
                        operator_id: op_id.clone(),
                        kind: kind.clone(),
                        label: simplify_l4_label(kind, label),
                        surface: op_surf,
                        char_range: op_range,
                    });
                    min_m = min_m.min(m);
                    max_m = max_m.max(m);
                    min_char = min_char.min(op_range[0]);
                    max_char = max_char.max(op_range[1]);
                }
            }
        }
        if steps.is_empty() || min_m == usize::MAX {
            return None;
        }
        let char_range = [
            self.morphemes[min_m].char_range[0].min(min_char),
            self.morphemes[max_m].char_range[1].max(max_char),
        ];
        let surface = self.slice(char_range);
        let morpheme_indices: Vec<usize> = (0..self.morphemes.len())
            .filter(|&i| {
                self.morphemes[i].char_range[0] >= char_range[0]
                    && self.morphemes[i].char_range[1] <= char_range[1]
            })
            .collect();
        let summary_label = steps
            .iter()
            .map(|s| format!("{}({})", s.label, s.surface))
            .collect::<Vec<_>>()
            .join(" → ");
        Some(TailInflectionSummary {
            surface,
            char_range,
            morpheme_indices,
            steps,
            summary_label,
        })
    }

    pub(super) fn find_operator_span(&self, op_id: &str) -> Option<([usize; 2], String)> {
        for chain in &self.morphology.chains {
            for op in &chain.operators {
                if op.operator_id == op_id {
                    return Some((op.char_range, self.slice(op.char_range)));
                }
            }
        }
        None
    }

    /// 展开前接引数槽（根据模式读取 L7 闭合 PhraseUnit 或 SyntacticClause，并剔除尾标点）。
    pub(super) fn expand_antecedent_slot(
        &self,
        head_m: usize,
        skeleton_start_m: usize,
        expand_mode: &str,
    ) -> (String, [usize; 2], Vec<usize>, Option<String>) {
        let skel_char_start = self.morphemes[skeleton_start_m].char_range[0];
        let head_char = self.morphemes[head_m].char_range;
        let head_b = self.morpheme_to_bunsetsu[head_m];
        let form_summary = self.describe_morpheme_grammar_form(head_m);

        let mut char_range = head_char;

        if expand_mode == "head_chain" {
            // 仅展开当前词所属的 L4 活用链或规范文节主辞（截断在骨架之前）
            if let Some(b_idx) = head_b {
                let b = &self.phrase.bunsetsu[b_idx];
                let ms: Vec<usize> = b
                    .morpheme_indices
                    .iter()
                    .copied()
                    .filter(|&m| m < skeleton_start_m && !self.is_punct_or_comma(m))
                    .collect();
                if !ms.is_empty() {
                    char_range = [
                        self.morphemes[*ms.first().unwrap()].char_range[0],
                        self.morphemes[*ms.last().unwrap()].char_range[1],
                    ];
                }
            }
        } else if expand_mode == "phrase" || expand_mode == "clause_or_phrase" {
            // 优先匹配包含 head_m 且不越过骨架起点的最大闭合词组
            if let Some(b_idx) = head_b {
                let b_id = &self.phrase.bunsetsu[b_idx].id;
                let mut best_phrase: Option<[usize; 2]> = None;
                for p in &self.phrase.phrases {
                    if p.head_bunsetsu_id == *b_id
                        && p.char_range[0] <= head_char[0]
                        && p.char_range[1] >= head_char[1]
                        && p.char_range[1] <= skel_char_start
                    {
                        if best_phrase
                            .is_none_or(|bp| (p.char_range[1] - p.char_range[0]) > (bp[1] - bp[0]))
                        {
                            best_phrase = Some(p.char_range);
                        }
                    }
                }
                if let Some(pr) = best_phrase {
                    char_range = pr;
                } else {
                    // 回退至规范文节主辞范围（不含骨架）
                    let ms: Vec<usize> = self.phrase.bunsetsu[b_idx]
                        .morpheme_indices
                        .iter()
                        .copied()
                        .filter(|&m| m < skeleton_start_m && !self.is_punct_or_comma(m))
                        .collect();
                    if !ms.is_empty() {
                        char_range = [
                            self.morphemes[*ms.first().unwrap()].char_range[0],
                            self.morphemes[*ms.last().unwrap()].char_range[1],
                        ];
                    }
                }
            }
        }

        if expand_mode == "clause"
            || (expand_mode == "clause_or_phrase"
                && (self.ud_pos(head_m).is_some_and(|p| p.is_inflectable_predicate())
                    || (self.pos_major(head_m) == "助詞"
                        && matches!(self.morphemes[head_m].surface.as_str(), "か" | "かしら"))))
        {
            if let Some(c_idx) = self.morpheme_to_clause[head_m] {
                let cl = &self.phrase.clauses[c_idx];
                // 收集小句内在骨架起点之前的片段，并在最后一个顿号/话语连词之后截断，避免吞入前分句尾巴
                let mut ms: Vec<usize> = cl
                    .member_bunsetsu_ids
                    .iter()
                    .filter_map(|bid| self.bunsetsu_by_id.get(bid).copied())
                    .flat_map(|bi| self.phrase.bunsetsu[bi].morpheme_indices.iter().copied())
                    .filter(|&m| m < skeleton_start_m)
                    .collect();
                ms.sort_unstable();
                ms.dedup();
                if let Some(last_comma_pos) = ms.iter().rposition(|&m| self.is_punct_or_comma(m)) {
                    if last_comma_pos + 1 < ms.len() {
                        ms = ms[last_comma_pos + 1..].to_vec();
                    }
                }
                while ms
                    .first()
                    .is_some_and(|&m| self.is_punct_or_comma(m) || self.ud_pos(m) == Some(UdPos::Cconj))
                {
                    ms.remove(0);
                }
                while ms.last().is_some_and(|&m| self.is_punct_or_comma(m)) {
                    ms.pop();
                }
                if !ms.is_empty() {
                    char_range = [
                        self.morphemes[*ms.first().unwrap()].char_range[0],
                        self.morphemes[*ms.last().unwrap()].char_range[1],
                    ];
                }
            }
        }

        // 重新对齐 indices 至 char_range
        let indices: Vec<usize> = (0..self.morphemes.len())
            .filter(|&i| {
                self.morphemes[i].char_range[0] >= char_range[0]
                    && self.morphemes[i].char_range[1] <= char_range[1]
            })
            .collect();
        // 剔除结尾冗余格助词「の」（若为 N+の+ため 等，保留完整短语）
        let surface = self.slice(char_range);
        (surface, char_range, indices, form_summary)
    }

    pub(super) fn describe_morpheme_grammar_form(&self, m_idx: usize) -> Option<String> {
        let mut parts = Vec::new();
        if let Some(pos) = self.ud_pos(m_idx) {
            let p_zh = match pos {
                UdPos::Noun | UdPos::Propn | UdPos::Pron => "体言",
                UdPos::Verb => "动词",
                UdPos::Adj => "形容词/形容动词",
                UdPos::Num => "数词",
                _ => "",
            };
            if !p_zh.is_empty() {
                parts.push(p_zh.to_string());
            }
        }
        let cf = self.unidic_cform(m_idx);
        if !cf.is_empty() && cf != "*" {
            if let Some((head, _)) = cf.split_once('-') {
                parts.push(head.to_string());
            } else {
                parts.push(cf.to_string());
            }
        }
        if let Some(b_idx) = self.morpheme_to_bunsetsu[m_idx] {
            if self.bunsetsu_has_l4_operator(b_idx, "negative") {
                parts.push("否定".into());
            }
            if self.bunsetsu_has_past(b_idx) {
                parts.push("过去/完了".into());
            }
            if self.bunsetsu_has_l4_operator(b_idx, "volitional") {
                parts.push("意向形".into());
            }
        }
        if parts.is_empty() {
            None
        } else {
            Some(parts.join(" · "))
        }
    }
}

pub(crate) fn simplify_l4_label(kind: &str, raw_label: &str) -> String {
    match kind {
        "past" | "copula_past" => "过去".into(),
        "negative" => "否定".into(),
        "polite_negative" => "敬体否定".into(),
        "politeness_masu" | "politeness_desu" => "敬体".into(),
        "copula" | "copula_aru" => "断定".into(),
        "copula_de" => "断定连用".into(),
        "te_connection" | "te_form" | "de_form" => "て形接续".into(),
        "te_iru" | "contracted_te_iru" => "进行／持续".into(),
        "te_aru" => "结果存续".into(),
        "te_shimau" | "contracted_te_shimau" => "完成／遗憾".into(),
        "te_oku" | "contracted_te_oku" => "预先处置".into(),
        "te_kuru" => "趋近变化".into(),
        "te_iku" | "te_yuku" | "contracted_te_iku" => "持续发展".into(),
        "te_miru" => "尝试".into(),
        "te_ageru" | "te_yaru" => "给予".into(),
        "te_kureru" | "te_morau" | "te_itadaku" | "te_kudasaru" => "受惠".into(),
        "te_hoshii" => "希望".into(),
        "te_ii" => "许可".into(),
        "passive_potential" => "被动／可能".into(),
        "causative" => "使役".into(),
        "adjectival_naru" | "ni_naru" => "状态变化".into(),
        "darou_modality" | "deshou_modality" | "darou_question" => "推量".into(),
        "kamoshirenai" => "可能性".into(),
        "sou_modality" => "样态／传闻".into(),
        "you_modality" | "mitai_modality" => "比况／推量".into(),
        "rashii_modality" => "推量".into(),
        "hazu_modality" => "预期".into(),
        "obligation" => "当为".into(),
        "ga_connection" => "逆接／铺垫".into(),
        "node_connection" => "客观原因".into(),
        "kara_connection" => "主观理由".into(),
        "kedo_connection" | "keredomo_connection" => "口语转折".into(),
        "noni_connection" => "逆接／用途".into(),
        "ba_connection" | "tara_condition" | "nara_condition" | "to_condition" => "条件接续".into(),
        "volitional" => "意向形".into(),
        "imperative" => "命令形".into(),
        _ => raw_label.to_string(),
    }
}

pub(super) struct RawCandidate {
    pub(super) priority: i32,
    pub(super) sense_resolution: Option<BranchResolution>,
    pub(super) occurrence: ConstructionOccurrence,
}

pub(super) struct BranchEvaluation {
    pub(super) matched_connection_id: Option<String>,
    pub(super) resolved_sense_id: Option<String>,
    pub(super) matched_sense_resolution: Option<BranchResolution>,
    pub(super) candidate_sense_ids: Vec<String>,
    pub(super) status: AnalysisStatus,
}

fn eval_branch_expr(
    expr: &CompiledExpr,
    inflection_form_key: Option<&str>,
    variant_ids: &[String],
    matched_antecedent_kind: Option<&str>,
    antecedent_is_negative: bool,
    antecedent_is_past: bool,
    antecedent_is_te_iru: bool,
    antecedent_is_non_volitional: bool,
    host_is_past: bool,
    host_is_negative: bool,
) -> bool {
    match expr {
        CompiledExpr::True => true,
        CompiledExpr::Not(inner) => !eval_branch_expr(
            inner,
            inflection_form_key,
            variant_ids,
            matched_antecedent_kind,
            antecedent_is_negative,
            antecedent_is_past,
            antecedent_is_te_iru,
            antecedent_is_non_volitional,
            host_is_past,
            host_is_negative,
        ),
        CompiledExpr::And(items) => items.iter().all(|item| {
            eval_branch_expr(
                item,
                inflection_form_key,
                variant_ids,
                matched_antecedent_kind,
                antecedent_is_negative,
                antecedent_is_past,
                antecedent_is_te_iru,
                antecedent_is_non_volitional,
                host_is_past,
                host_is_negative,
            )
        }),
        CompiledExpr::Or(items) => items.iter().any(|item| {
            eval_branch_expr(
                item,
                inflection_form_key,
                variant_ids,
                matched_antecedent_kind,
                antecedent_is_negative,
                antecedent_is_past,
                antecedent_is_te_iru,
                antecedent_is_non_volitional,
                host_is_past,
                host_is_negative,
            )
        }),
        CompiledExpr::Atom(atom) => match atom {
            AtomPredicate::BranchForm(freq) => inflection_form_key == Some(freq.as_str()),
            AtomPredicate::BranchVariant(vreq) => variant_ids.iter().any(|v| v == vreq),
            AtomPredicate::AntecedentKind(kind) => matched_antecedent_kind == Some(kind.as_str()),
            AtomPredicate::AntecedentIsClause => matches!(
                matched_antecedent_kind,
                Some(
                    "clause"
                        | "clause_past"
                        | "clause_plain"
                        | "clause_negative"
                        | "verb_dict"
                        | "verb_past"
                        | "verb_te_iru"
                )
            ),
            AtomPredicate::AntecedentIsNegative => {
                antecedent_is_negative
                    || matches!(
                        matched_antecedent_kind,
                        Some("verb_negative" | "clause_negative")
                    )
            }
            AtomPredicate::AntecedentIsPast => {
                antecedent_is_past
                    || matches!(matched_antecedent_kind, Some("verb_past" | "clause_past"))
            }
            AtomPredicate::AntecedentIsTeIru => {
                antecedent_is_te_iru || matched_antecedent_kind == Some("verb_te_iru")
            }
            AtomPredicate::AntecedentIsNonVolitional => antecedent_is_non_volitional,
            AtomPredicate::HostIsPast => host_is_past,
            AtomPredicate::HostIsNegative => host_is_negative,
            _ => false,
        },
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn evaluate_branch_rules(
    branch_rules: &BranchRulesSpec,
    variant_ids: &[String],
    inflection_form_key: Option<&str>,
    matched_antecedent_kind: Option<&str>,
    antecedent_is_negative: bool,
    antecedent_is_past: bool,
    antecedent_is_te_iru: bool,
    antecedent_is_non_volitional: bool,
    host_is_past: bool,
    host_is_negative: bool,
) -> BranchEvaluation {
    // 1. 判定命中的接续分支 ID：形态分支（form:* / variant:*）优先级高于通用前接条件
    let mut matched_conn_id: Option<String> = None;
    let eval_conn = |cb: &BranchConditionSpec| {
        cb.compiled_when.as_ref().is_some_and(|expr| {
            eval_branch_expr(
                expr,
                inflection_form_key,
                variant_ids,
                matched_antecedent_kind,
                antecedent_is_negative,
                antecedent_is_past,
                antecedent_is_te_iru,
                antecedent_is_non_volitional,
                host_is_past,
                host_is_negative,
            )
        })
    };
    if inflection_form_key.is_some() {
        for cb in &branch_rules.connections {
            if cb
                .compiled_when
                .as_ref()
                .is_some_and(CompiledExpr::contains_branch_form)
                && eval_conn(cb)
            {
                matched_conn_id = Some(cb.branch_id.clone());
                break;
            }
        }
    }
    if matched_conn_id.is_none() {
        for cb in &branch_rules.connections {
            if cb
                .compiled_when
                .as_ref()
                .is_some_and(CompiledExpr::contains_branch_variant)
                && eval_conn(cb)
            {
                matched_conn_id = Some(cb.branch_id.clone());
                break;
            }
        }
    }
    if matched_conn_id.is_none() {
        for cb in &branch_rules.connections {
            let is_morph = cb.compiled_when.as_ref().is_some_and(|e| {
                e.contains_branch_form() || e.contains_branch_variant()
            });
            if is_morph {
                continue;
            }
            if eval_conn(cb) {
                matched_conn_id = Some(cb.branch_id.clone());
                break;
            }
        }
    }
    if matched_conn_id.is_none() {
        if let Some(first) = branch_rules.connections.first() {
            matched_conn_id = Some(first.branch_id.clone());
        }
    }

    // 2. 判定语义分支 ID（Observed vs Candidate）
    let mut resolved_sense_id: Option<String> = None;
    let mut matched_sense_resolution: Option<BranchResolution> = None;
    let mut candidate_sense_ids: Vec<String> = Vec::new();
    let mut status = AnalysisStatus::Observed;
    if !branch_rules.senses.is_empty() {
        for sb in &branch_rules.senses {
            let cond_hit = sb.compiled_when.as_ref().is_some_and(|expr| {
                eval_branch_expr(
                    expr,
                    inflection_form_key,
                    variant_ids,
                    matched_antecedent_kind,
                    antecedent_is_negative,
                    antecedent_is_past,
                    antecedent_is_te_iru,
                    antecedent_is_non_volitional,
                    host_is_past,
                    host_is_negative,
                )
            });
            if cond_hit && resolved_sense_id.is_none() {
                resolved_sense_id = Some(sb.branch_id.clone());
                matched_sense_resolution = sb.resolution;
            } else {
                candidate_sense_ids.push(sb.branch_id.clone());
            }
        }
        if resolved_sense_id.is_none() && !candidate_sense_ids.is_empty() {
            resolved_sense_id = Some(candidate_sense_ids.remove(0));
            status = AnalysisStatus::Candidate;
        }
    }

    BranchEvaluation {
        matched_connection_id: matched_conn_id,
        resolved_sense_id,
        matched_sense_resolution,
        candidate_sense_ids,
        status,
    }
}
