//! 词典查询后端抽象与跨端共享的纯 Rust 规范化、排序及元数据构建逻辑。
//!
//! 桌面端 `DictionaryEngine`（SQLite）与 Web/WASM 端 `KdictEngine`（OPFS/内存 `.kdict`）
//! 共同实现 `DictionaryTargetSource`，确保 `targets::build_profiled` 与 `targets::query`
//! 在两端产出同构一致的词典目标与表记矩阵。

use super::{
    aggregate,
    exact_index::ExactRouteMask,
    lookup_state,
    meta_index::DictRouteFlags,
    model::{
        DictEntry, DictionaryLookup, DictionaryLookupTiming, DictionaryMatchEvidence, PosTag,
    },
    presentation,
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use unicode_normalization::UnicodeNormalization;

/// 供 `targets::build_profiled` 使用的轻量词条元数据（不含正文、链接与诊断字段）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TargetMetaEntry {
    pub is_explicit_alias: bool,
    pub lexical: bool,
    pub normalized_match_forms: Vec<String>,
    pub normalized_reading_lookup: Option<String>,
    pub normalized_reading_identity: Option<String>,
}

/// 词典查询引擎抽象，供 `targets.rs` 统一调度桌面 SQLite 与 WASM OPFS `.kdict`。
pub trait DictionaryTargetSource {
    fn names(&self) -> Vec<String>;
    fn contains_exact_batch(&self, words: &HashSet<String>) -> HashSet<String>;
    fn lookup_target_metadata_batch(
        &self,
        words: &HashSet<String>,
    ) -> HashMap<String, Arc<Vec<TargetMetaEntry>>>;
    fn lookup_matrix_profiled(
        &self,
        query: &str,
        observed_form: Option<&str>,
        reading: Option<&str>,
        pos: Option<&PosTag>,
        selected_form: Option<&str>,
        priority_list: &[String],
    ) -> DictionaryLookup;
    fn lookup_profiled_with_pos(
        &self,
        headword: &str,
        reading: Option<&str>,
        pos: Option<&PosTag>,
    ) -> (Vec<DictEntry>, DictionaryLookupTiming);
    fn lookup_exact_form_profiled_with_pos(
        &self,
        form: &str,
        reading: Option<&str>,
        pos: Option<&PosTag>,
    ) -> (Vec<DictEntry>, DictionaryLookupTiming);
}

/// 跨端共享的词典底层检索原语 trait（由桌面 SQLite `DictionaryEngine` 与 Web `.kdict` `KdictEngine` 实现），
/// 供 `shared_lookup_*` 统一执行直接命中、别名重定向、读音回退、兼容跳转与矩阵构建。
pub(crate) trait DictionaryLookupBackend {
    fn backend_names(&self) -> Vec<String>;
    fn dict_count(&self) -> usize;
    fn route_mask(&self, query: &str, normalized: &str) -> Option<ExactRouteMask>;
    /// 按单本词典索引查询路由标志；默认回退到过渡期的 `route_mask`。
    fn route_flags(&self, dict_idx: usize, query: &str, normalized: &str) -> Option<DictRouteFlags> {
        self.route_mask(query, normalized).map(|m| DictRouteFlags {
            has_direct_key: m.has_direct_key(dict_idx),
            has_direct_headword: m.has_direct_headword(dict_idx),
            has_alias: m.has_alias(dict_idx),
        })
    }
    fn lookup_exact_in_dict(
        &self,
        dict_idx: usize,
        headword: &str,
        match_type: &str,
        timing: &mut DictionaryLookupTiming,
    ) -> Vec<DictEntry>;
    fn redirect_targets_in_dict(
        &self,
        dict_idx: usize,
        headword: &str,
        timing: &mut DictionaryLookupTiming,
    ) -> Vec<String>;
    fn query_reading_key_in_dict(
        &self,
        dict_idx: usize,
        norm_reading: &str,
        match_type: &str,
        timing: &mut DictionaryLookupTiming,
    ) -> Vec<DictEntry>;
    fn query_form_key_in_dict(
        &self,
        dict_idx: usize,
        norm_form: &str,
        match_type: &str,
        timing: &mut DictionaryLookupTiming,
    ) -> Vec<DictEntry>;
    fn query_exact_headword_in_dict(
        &self,
        dict_idx: usize,
        headword: &str,
        match_type: &str,
        timing: &mut DictionaryLookupTiming,
    ) -> Vec<DictEntry>;
    fn complete_form_availability(
        &self,
        seeds: &mut [lookup_state::DictionaryFormSeed],
        discovery_entries: &[DictEntry],
        effective_reading: Option<&str>,
        timing: &mut DictionaryLookupTiming,
    );
}

pub fn merge_timing(target: &mut DictionaryLookupTiming, source: &DictionaryLookupTiming) {
    target.resource_wait_ms += source.resource_wait_ms;
    target.service_ms += source.service_ms;
    target.redirect_ms += source.redirect_ms;
    target.sqlite_ms += source.sqlite_ms;
    target.definition_ms += source.definition_ms;
    target.presentation_ms += source.presentation_ms;
    target.definition_cache_hits += source.definition_cache_hits;
    target.definition_cache_misses += source.definition_cache_misses;
    target.entries += source.entries;
}

pub(crate) fn shared_lookup_profiled_with_pos(
    backend: &impl DictionaryLookupBackend,
    headword: &str,
    reading: Option<&str>,
    pos: Option<&PosTag>,
) -> (Vec<DictEntry>, DictionaryLookupTiming) {
    #[cfg(not(target_arch = "wasm32"))]
    let started = std::time::Instant::now();
    let mut timing = DictionaryLookupTiming::default();
    if headword.is_empty() {
        return (Vec::new(), timing);
    }
    let effective_reading = reading
        .filter(|value| !value.is_empty() && *value != "*")
        .or_else(|| is_kana_query(headword).then_some(headword));
    let normalized_reading = effective_reading.map(normalize_reading);
    let mut direct = Vec::new();
    let mut seen = HashSet::new();
    let normalized_headword = normalize_form(headword);
    let count = backend.dict_count();

    for dict_idx in 0..count {
        let route = backend.route_flags(dict_idx, headword, &normalized_headword);
        let direct_in_dict = if route.map_or(true, |r| r.has_direct()) {
            backend.lookup_exact_in_dict(dict_idx, headword, "exact_form", &mut timing)
        } else {
            Vec::new()
        };
        let has_content = direct_in_dict.iter().any(|entry| {
            is_substantive(entry)
                && lookup_state::entry_matches_reading(entry, effective_reading)
        });
        for entry in direct_in_dict.iter().cloned() {
            if seen.insert(entry.occurrence_id.clone()) {
                direct.push(entry);
            }
        }
        let mut targets = if route.map_or(true, |r| r.has_alias) {
            backend.redirect_targets_in_dict(dict_idx, headword, &mut timing)
        } else {
            Vec::new()
        };
        for target in direct_in_dict
            .iter()
            .flat_map(|entry| &entry.links)
            .filter(|link| matches!(link.relation.as_str(), "candidate" | "redirect"))
            .map(|link| link.target.clone())
        {
            if !targets.contains(&target) {
                targets.push(target);
            }
        }
        let mut alias_entries = Vec::new();
        for target in targets {
            alias_entries.extend(backend.lookup_exact_in_dict(
                dict_idx,
                &target,
                "explicit_alias",
                &mut timing,
            ));
        }
        let has_compatible_alias = alias_entries.iter().any(|entry| {
            is_substantive(entry)
                && lookup_state::entry_matches_reading(entry, effective_reading)
        });
        for entry in alias_entries {
            if seen.insert(entry.occurrence_id.clone()) {
                direct.push(entry);
            }
        }
        if has_content || has_compatible_alias {
            continue;
        }
        if let Some(reading) = effective_reading.filter(|_| {
            headword
                .chars()
                .last()
                .is_some_and(|ch| is_kana_query(&ch.to_string()))
        }) {
            for candidate in reading_candidates(headword, reading) {
                let reading_entries = backend.query_reading_key_in_dict(
                    dict_idx,
                    &candidate,
                    "reading_fallback",
                    &mut timing,
                );
                let found = !reading_entries.is_empty();
                for entry in reading_entries {
                    if seen.insert(entry.occurrence_id.clone()) {
                        direct.push(entry);
                    }
                }
                if found {
                    break;
                }
            }
        }
    }
    if direct.is_empty() {
        if let Some(target) = compatibility_redirect_target(headword) {
            let norm_target = normalize_form(target);
            for dict_idx in 0..count {
                let mut entries = backend.query_form_key_in_dict(
                    dict_idx,
                    &norm_target,
                    "compatibility_alias",
                    &mut timing,
                );
                if entries.is_empty() {
                    entries = backend.query_exact_headword_in_dict(
                        dict_idx,
                        target,
                        "compatibility_alias",
                        &mut timing,
                    );
                }
                direct.extend(entries);
            }
        }
    }
    rank_entries(&mut direct, headword, normalized_reading.as_deref(), pos);
    timing.entries = direct.len();
    #[cfg(not(target_arch = "wasm32"))]
    {
        timing.service_ms = started.elapsed().as_millis() as u64;
    }
    (direct, timing)
}

pub(crate) fn shared_lookup_exact_form_profiled_with_pos(
    backend: &impl DictionaryLookupBackend,
    form: &str,
    reading: Option<&str>,
    pos: Option<&PosTag>,
) -> (Vec<DictEntry>, DictionaryLookupTiming) {
    #[cfg(not(target_arch = "wasm32"))]
    let started = std::time::Instant::now();
    let mut timing = DictionaryLookupTiming::default();
    let mut entries = Vec::new();
    let mut seen = HashSet::new();
    let alias_reading = reading
        .filter(|value| !value.is_empty() && *value != "*")
        .or_else(|| is_kana_query(form).then_some(form));
    let normalized_form = normalize_form(form);

    for dict_idx in 0..backend.dict_count() {
        let route = backend.route_flags(dict_idx, form, &normalized_form);
        if route.map_or(true, |r| r.has_direct()) {
            for entry in backend.lookup_exact_in_dict(dict_idx, form, "exact_form", &mut timing) {
                if is_substantive(&entry) && seen.insert(entry.occurrence_id.clone()) {
                    entries.push(entry);
                }
            }
        }
        // 连续候选沿词典自身的别名查询，例如めいっぱい→目一杯。
        if route.map_or(true, |r| r.has_alias) {
            for target in backend.redirect_targets_in_dict(dict_idx, form, &mut timing) {
                for mut entry in backend.lookup_exact_in_dict(
                    dict_idx,
                    &target,
                    "explicit_alias",
                    &mut timing,
                ) {
                    if !is_substantive(&entry)
                        || !lookup_state::entry_matches_reading(&entry, alias_reading)
                        || !seen.insert(entry.occurrence_id.clone())
                    {
                        continue;
                    }
                    if let Some(evidence) = entry.match_evidence.as_mut() {
                        evidence.query_form = form.to_string();
                    }
                    entries.push(entry);
                }
            }
        }
    }
    let normalized_reading = alias_reading.map(normalize_reading);
    rank_entries(&mut entries, form, normalized_reading.as_deref(), pos);
    timing.entries = entries.len();
    #[cfg(not(target_arch = "wasm32"))]
    {
        timing.service_ms = started.elapsed().as_millis() as u64;
    }
    (entries, timing)
}

pub(crate) fn shared_lookup_matrix_profiled(
    backend: &impl DictionaryLookupBackend,
    query: &str,
    observed_form: Option<&str>,
    reading: Option<&str>,
    pos: Option<&PosTag>,
    selected_form: Option<&str>,
    priority_list: &[String],
) -> DictionaryLookup {
    #[cfg(not(target_arch = "wasm32"))]
    let started = std::time::Instant::now();
    let effective_reading = reading
        .filter(|value| !value.is_empty() && *value != "*")
        .or_else(|| is_kana_query(query).then_some(query));
    let (discovery_entries, mut timing) =
        shared_lookup_profiled_with_pos(backend, query, effective_reading, pos);
    let dictionary_names = ordered_dictionary_names(backend.backend_names(), priority_list);
    let mut seeds = lookup_state::collect_form_seeds(
        query,
        observed_form,
        effective_reading,
        &discovery_entries,
    );
    backend.complete_form_availability(
        &mut seeds,
        &discovery_entries,
        effective_reading,
        &mut timing,
    );
    let forms = lookup_state::build_form_groups(seeds, &dictionary_names);
    let preferred = selected_form.or_else(|| {
        is_kana_query(query)
            .then(|| {
                forms
                    .iter()
                    .find(|form| form.dictionaries.iter().any(|d| d.available))
                    .map(|form| form.form_id.as_str())
            })
            .flatten()
    });
    let selected_form_id = lookup_state::selected_form_id(&forms, preferred);
    let mut entries = Vec::new();
    if let Some(active_form) = lookup_state::selected_form(&forms, selected_form_id.as_deref()) {
        let mut seen = HashSet::new();
        let mut exact_entries = Vec::new();
        for variant in &active_form.variants {
            let (variant_entries, exact_timing) = shared_lookup_exact_form_profiled_with_pos(
                backend,
                &variant.surface_form,
                effective_reading,
                pos,
            );
            merge_timing(&mut timing, &exact_timing);
            exact_entries.extend(variant_entries);
        }
        for entry in exact_entries
            .into_iter()
            .chain(discovery_entries.iter().cloned())
            .filter(|entry| {
                is_substantive(entry)
                    && lookup_state::entry_matches_reading(entry, effective_reading)
                    && lookup_state::entry_matches_form(entry, &active_form.display_form)
            })
        {
            if seen.insert(entry.occurrence_id.clone()) {
                entries.push(entry);
            }
        }
        let normalized_reading = effective_reading.map(normalize_reading);
        rank_entries(&mut entries, query, normalized_reading.as_deref(), pos);
    }
    entries = aggregate::sort_definitions(entries, priority_list);
    timing.entries = entries.len();
    #[cfg(not(target_arch = "wasm32"))]
    {
        timing.service_ms = started.elapsed().as_millis() as u64;
    }
    lookup_state::build_lookup(
        query,
        observed_form,
        reading,
        pos,
        selected_form_id,
        "contextual",
        forms,
        dictionary_names,
        entries,
        Some(timing),
    )
}

#[inline]
pub fn normalize_form(value: &str) -> String {
    value
        .nfkc()
        .map(|character| match character {
            '繋' => '繫',
            _ => character,
        })
        .filter(|character| {
            !character.is_whitespace()
                && !matches!(
                    character,
                    '・' | '･' | '-' | '‐' | '‑' | '‒' | '–' | '—' | '―'
                )
        })
        .collect()
}

#[inline]
pub fn normalize_reading(value: &str) -> String {
    normalize_form(value)
        .chars()
        .map(|character| {
            if ('\u{3041}'..='\u{3096}').contains(&character) {
                char::from_u32(character as u32 + 0x60).unwrap_or(character)
            } else {
                character
            }
        })
        .collect()
}

pub fn is_kana_query(value: &str) -> bool {
    let mut has_kana = false;
    for character in normalize_form(value).chars() {
        if ('\u{3041}'..='\u{30ff}').contains(&character) || character == 'ー' {
            has_kana = true;
        } else {
            return false;
        }
    }
    has_kana
}

pub fn reading_candidates(headword: &str, reading: &str) -> Vec<String> {
    let normalized = normalize_reading(reading);
    let mut candidates = vec![normalized.clone()];
    let Some(base_ending) = headword
        .chars()
        .last()
        .filter(|character| ('\u{3041}'..='\u{30ff}').contains(character))
    else {
        return candidates;
    };
    let normalized_ending = normalize_reading(&base_ending.to_string());
    let Some(ending) = normalized_ending.chars().next() else {
        return candidates;
    };
    let mut characters = normalized.chars().collect::<Vec<_>>();
    if let Some(last) = characters.last_mut() {
        if ('\u{30a1}'..='\u{30ff}').contains(last) && *last != ending {
            let inflection_row = match ending {
                'ウ' => "ワイウエオッ",
                'ク' => "カキクケコイッ",
                'グ' => "ガギグゲゴイッ",
                'ス' => "サシスセソ",
                'ツ' => "タチツテトッ",
                'ヌ' => "ナニヌネノン",
                'ブ' => "バビブベボン",
                'ム' => "マミムメモン",
                'ル' => "ラリルレロッ",
                _ => "",
            };
            let candidate = if inflection_row.contains(*last) {
                *last = ending;
                characters.into_iter().collect()
            } else {
                format!("{normalized}{ending}")
            };
            candidates.push(candidate);
        }
    }
    candidates
}

pub fn is_substantive(entry: &DictEntry) -> bool {
    !matches!(entry.entry_kind.as_str(), "navigation" | "redirect")
        && (entry.has_definition
            || !entry.senses.is_empty()
            || !entry.sections.is_empty()
            || !entry.content_blocks.is_empty())
}

pub fn ordered_dictionary_names(available: Vec<String>, priority_list: &[String]) -> Vec<String> {
    let mut ordered = priority_list
        .iter()
        .filter(|name| available.contains(name))
        .cloned()
        .collect::<Vec<_>>();
    for name in available {
        if !ordered.contains(&name) {
            ordered.push(name);
        }
    }
    ordered
}

pub fn compatibility_redirect_target(headword: &str) -> Option<&'static str> {
    match normalize_form(headword).as_str() {
        "だっせえ" => Some("ダサい"),
        _ => None,
    }
}

pub fn target_meta_from_dict_entry(entry: &DictEntry, is_explicit_alias: bool) -> TargetMetaEntry {
    let mut functional = false;
    let mut component = matches!(
        entry.entry_kind.as_str(),
        "prefix" | "suffix" | "bound_morpheme" | "kanji"
    );
    for label in entry
        .header
        .pos_tags
        .iter()
        .chain(entry.metadata_pos_tags.iter())
        .map(|t| t.label.as_str())
        .chain(entry.senses.iter().flat_map(|s| {
            s.tags
                .iter()
                .filter(|t| t.kind == "pos")
                .map(|t| t.label.as_str())
        }))
    {
        if label.contains("助動") || label.contains("助詞") {
            functional = true;
        }
        if label.contains("接尾") || label.contains("接頭") {
            component = true;
        }
    }
    let substantive = is_substantive(entry);
    let reading_ref = entry.header.reading.as_deref().or(entry.reading.as_deref());
    let normalized_match_forms = if is_explicit_alias {
        Vec::new()
    } else {
        lookup_state::compute_normalized_match_forms(
            &entry.headword,
            &entry.header.display_form,
            entry
                .header
                .scoped_forms
                .iter()
                .map(|f| (f.kind.as_str(), f.form.as_str())),
        )
    };
    TargetMetaEntry {
        is_explicit_alias,
        lexical: !functional && !component && substantive,
        normalized_match_forms,
        normalized_reading_lookup: entry.reading.as_deref().map(normalize_reading),
        normalized_reading_identity: reading_ref.map(lookup_state::normalize_reading_identity),
    }
}

/// 将已解析的词典展示发生项转换为 `DictEntry` 列表，供跨端缓存复用。
#[allow(clippy::too_many_arguments)]
pub fn presentations_to_dict_entries(
    dict_name: &str,
    entry_id: i64,
    headword: &str,
    definition: &str,
    structured_reading: Option<&str>,
    match_type: &str,
    content_loaded: bool,
    presentations: Vec<presentation::DictionaryPresentation>,
) -> Vec<DictEntry> {
    let source_entry_key = format!("{dict_name}\u{1f}{entry_id}");
    presentations
        .into_iter()
        .map(|pres| {
            let has_definition = !pres.definition_html.trim().is_empty();
            let occurrence_id = if pres.occurrence_suffix.is_empty() {
                source_entry_key.clone()
            } else {
                format!("{source_entry_key}\u{1f}{}", pres.occurrence_suffix)
            };
            let display_form = if pres.header.display_form.is_empty() {
                headword.to_string()
            } else {
                pres.header.display_form.clone()
            };
            let reading = pres
                .header
                .reading
                .clone()
                .or_else(|| structured_reading.map(str::to_string));
            DictEntry {
                entry_key: source_entry_key.clone(),
                dict_name: dict_name.to_string(),
                headword: display_form,
                reading,
                is_preferred: false,
                definition_html: if content_loaded {
                    pres.definition_html
                } else {
                    String::new()
                },
                style_profile: pres.style_profile,
                content_blocks: if content_loaded {
                    pres.content_blocks
                } else {
                    Vec::new()
                },
                match_type: match_type.to_string(),
                links: pres.links,
                occurrence_id,
                source_record_index: pres.source_record_index,
                entry_kind: pres.entry_kind,
                header: pres.header,
                senses: if content_loaded { pres.senses } else { Vec::new() },
                sections: if content_loaded {
                    pres.sections
                } else {
                    Vec::new()
                },
                adapter_diagnostics: pres.diagnostics,
                match_evidence: Some(DictionaryMatchEvidence {
                    kind: match_type.to_string(),
                    query_form: String::new(),
                    matched_form: Some(headword.to_string()),
                    requested_reading: None,
                    reading_match: "absent".to_string(),
                    pos_match: "unknown".to_string(),
                    dictionary_local: matches!(match_type, "explicit_alias"),
                    penalties: Vec::new(),
                    score: 0,
                }),
                raw_definition: if content_loaded {
                    Some(definition.to_string())
                } else {
                    None
                },
                content_loaded,
                has_definition,
                metadata_pos_tags: Vec::new(),
            }
        })
        .collect()
}

/// 将底层词条原文经特定词典适配器（大辞林/小学馆/Crown/通用）转换为 `DictEntry`。
#[allow(clippy::too_many_arguments)]
pub fn adapt_entry_to_dict_entries(
    dict_name: &str,
    entry_id: i64,
    headword: &str,
    raw_headword: &str,
    definition: &str,
    structured_reading: Option<&str>,
    match_type: &str,
    content_loaded: bool,
) -> Vec<DictEntry> {
    let presentations = presentation::present(
        dict_name,
        headword,
        raw_headword,
        structured_reading,
        definition,
    );
    presentations_to_dict_entries(
        dict_name,
        entry_id,
        headword,
        definition,
        structured_reading,
        match_type,
        content_loaded,
        presentations,
    )
}

pub fn rank_entries(
    entries: &mut [DictEntry],
    query: &str,
    requested: Option<&str>,
    requested_pos: Option<&PosTag>,
) {
    let normalized_query = normalize_form(query);
    for entry in entries.iter_mut() {
        let mut score = match entry.match_type.as_str() {
            "exact_headword" => 180,
            "exact_form" => 160,
            "explicit_alias" => 120,
            "compatibility_alias" => 105,
            "reading_fallback" => 55,
            "fuzzy" => 10,
            _ => 80,
        };
        let mut penalties = Vec::new();
        if normalize_form(&entry.header.display_form) == normalized_query
            || normalize_form(&entry.headword) == normalized_query
        {
            score += 45;
        }
        let reading_match = match (requested, entry.reading.as_deref()) {
            (Some(requested), Some(reading)) if normalize_reading(reading) == requested => {
                score += 30;
                "exact"
            }
            (Some(_), Some(_)) => {
                score -= 45;
                penalties.push("reading_conflict".to_string());
                "conflict"
            }
            (Some(_), None) => "absent",
            (None, _) => "absent",
        };
        let pos_match = pos_compatibility(requested_pos, entry);
        match pos_match {
            "exact" => score += 24,
            "compatible" => score += 12,
            "conflict" => {
                score -= 20;
                penalties.push("pos_conflict".to_string());
            }
            _ => {}
        }
        match entry.entry_kind.as_str() {
            "kanji" => {
                score -= 80;
                penalties.push("kanji_entry".to_string());
            }
            "surname" => {
                score -= 65;
                penalties.push("surname".to_string());
            }
            "prefix" | "suffix" | "bound_morpheme" => {
                if !query.starts_with('-') && !query.ends_with('-') {
                    score -= 75;
                    penalties.push("bound_morpheme".to_string());
                }
            }
            "navigation" | "redirect" => {
                score -= 120;
                penalties.push("navigation_only".to_string());
            }
            _ => {}
        }
        if entry.reading.as_deref().is_some_and(|reading| {
            (reading.starts_with('-') || reading.ends_with('-'))
                && !query.starts_with('-')
                && !query.ends_with('-')
        }) {
            score -= 60;
            if !penalties.iter().any(|penalty| penalty == "bound_morpheme") {
                penalties.push("bound_morpheme".to_string());
            }
        }
        entry.is_preferred = false;
        let matches_form = lookup_state::entry_matches_form(entry, query);
        if let Some(evidence) = entry.match_evidence.as_mut() {
            if entry.match_type == "explicit_alias" {
                evidence.kind = "explicit_alias".to_string();
            } else {
                evidence.kind = if matches_form && reading_match == "conflict" {
                    "form_fallback"
                } else if !matches_form && reading_match == "exact" {
                    "reading_fallback"
                } else {
                    &entry.match_type
                }
                .to_string();
                evidence.query_form = query.to_string();
            }
            evidence.requested_reading = requested.map(str::to_string);
            evidence.reading_match = reading_match.to_string();
            evidence.pos_match = pos_match.to_string();
            evidence.penalties = penalties;
            evidence.score = score;
        }
    }
    entries.sort_by(|left, right| {
        let reading_order = |entry: &DictEntry| match entry
            .match_evidence
            .as_ref()
            .map(|evidence| evidence.reading_match.as_str())
        {
            Some("exact") => 0,
            Some("conflict") => 2,
            _ => 1,
        };
        let left_score = left.match_evidence.as_ref().map_or(0, |value| value.score);
        let right_score = right.match_evidence.as_ref().map_or(0, |value| value.score);
        reading_order(left)
            .cmp(&reading_order(right))
            .then_with(|| right_score.cmp(&left_score))
            .then_with(|| left.dict_name.cmp(&right.dict_name))
            .then_with(|| left.source_record_index.cmp(&right.source_record_index))
    });
    let mut dictionary_indices = HashMap::<String, Vec<usize>>::new();
    for (index, entry) in entries.iter().enumerate() {
        dictionary_indices
            .entry(entry.dict_name.clone())
            .or_default()
            .push(index);
    }
    for indices in dictionary_indices.values() {
        let substantive = indices
            .iter()
            .copied()
            .filter(|index| {
                !matches!(
                    entries[*index].entry_kind.as_str(),
                    "navigation" | "redirect"
                )
            })
            .collect::<Vec<_>>();
        let candidates = if substantive.is_empty() {
            indices.as_slice()
        } else {
            substantive.as_slice()
        };
        let Some(best_index) = candidates.first().copied() else {
            continue;
        };
        let best_score = entries[best_index]
            .match_evidence
            .as_ref()
            .map_or(i32::MIN, |evidence| evidence.score);
        let second_score = candidates.get(1).and_then(|index| {
            entries[*index]
                .match_evidence
                .as_ref()
                .map(|evidence| evidence.score)
        });
        let has_clear_margin = second_score.is_none_or(|score| best_score - score >= 16);
        if best_score >= 80 && has_clear_margin {
            entries[best_index].is_preferred = true;
        }
    }
}

fn pos_compatibility(requested: Option<&PosTag>, entry: &DictEntry) -> &'static str {
    let Some(requested) = requested else {
        return "unknown";
    };
    let labels = entry
        .header
        .pos_tags
        .iter()
        .chain(
            entry
                .senses
                .iter()
                .flat_map(dictionary_sense_tags)
                .filter(|tag| tag.kind == "pos"),
        )
        .map(|tag| tag.label.as_str())
        .collect::<Vec<_>>();
    if labels.is_empty() {
        return match entry.entry_kind.as_str() {
            "surname" if requested.major == "名詞" => "compatible",
            "prefix" | "suffix" | "bound_morpheme"
                if requested.sub1.contains("接尾") || requested.sub1.contains("接頭") =>
            {
                "compatible"
            }
            "surname" | "kanji" | "prefix" | "suffix" | "bound_morpheme" => "conflict",
            _ => "unknown",
        };
    }
    if labels.iter().all(|label| label.contains("連語")) {
        return "unknown";
    }
    let markers = match requested.major.as_str() {
        "動詞" => &["動"][..],
        "形容詞" => &["形"][..],
        "副詞" => &["副"][..],
        "連体詞" => &["連体"][..],
        "接続詞" => &["接続", "接"][..],
        "名詞" => &["名", "姓"][..],
        "助詞" => &["助詞"][..],
        "助動詞" => &["助動"][..],
        "感動詞" => &["感"][..],
        _ => &[][..],
    };
    if markers.is_empty() {
        return "unknown";
    }
    if labels
        .iter()
        .any(|label| markers.iter().any(|marker| label.contains(marker)))
    {
        "exact"
    } else {
        "conflict"
    }
}

fn dictionary_sense_tags(
    sense: &super::model::DictionarySense,
) -> Box<dyn Iterator<Item = &super::model::DictionaryTag> + '_> {
    Box::new(
        sense
            .tags
            .iter()
            .chain(sense.children.iter().flat_map(dictionary_sense_tags)),
    )
}
