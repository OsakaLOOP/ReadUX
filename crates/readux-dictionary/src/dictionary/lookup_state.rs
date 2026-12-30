use crate::dictionary::model::{
    DictEntry, DictionaryFormAvailability, DictionaryFormGroup, DictionaryFormVariant,
    DictionaryLookup, DictionaryLookupTiming,
};
use unicode_normalization::UnicodeNormalization;

#[derive(Debug, Clone)]
pub struct DictionaryFormVariantSeed {
    pub surface_form: String,
    pub readings: Vec<String>,
    pub evidence: Vec<String>,
    pub score: i32,
    pub dictionary_names: Vec<String>,
    order: usize,
}

#[derive(Debug, Clone)]
pub struct DictionaryFormSeed {
    pub display_form: String,
    pub normalized_form: String,
    pub readings: Vec<String>,
    pub evidence: Vec<String>,
    pub score: i32,
    pub variants: Vec<DictionaryFormVariantSeed>,
    pub available_dictionary_names: Vec<String>,
    order: usize,
    admissible: bool,
}

/// 从发现阶段的 occurrence 提取全局表记行。
/// 精确表记保留异读记录；其他表记须有读音或显式别名依据。
pub fn collect_form_seeds(
    query: &str,
    observed_form: Option<&str>,
    requested_reading: Option<&str>,
    entries: &[DictEntry],
) -> Vec<DictionaryFormSeed> {
    let query_key = normalize_form_identity(query);
    let observed_key = observed_form.map(normalize_form_identity);
    let query_surface_key = original_surface_identity(query);
    let observed_surface_key = observed_form.map(original_surface_identity);
    let reading_key = requested_reading.map(normalize_reading_identity);
    let mut seeds = Vec::<DictionaryFormSeed>::new();

    for entry in entries
        .iter()
        .filter(|entry| !matches!(entry.entry_kind.as_str(), "navigation" | "redirect"))
    {
        let entry_reading = entry
            .header
            .reading
            .as_deref()
            .or(entry.reading.as_deref())
            .map(normalize_reading_identity);
        let reading_compatible = match (&reading_key, &entry_reading) {
            (Some(requested), Some(actual)) => requested == actual,
            (Some(_), None) => true,
            (None, _) => true,
        };
        if reading_key.is_some() && !reading_compatible {
            continue;
        }
        let base_score = entry
            .match_evidence
            .as_ref()
            .map_or(0, |evidence| evidence.score);
        let evidence = format!("{}:{}", entry.match_type, entry.dict_name);

        for form in entry_forms(entry) {
            let normalized = normalize_form_identity(&form);
            if normalized.is_empty() {
                continue;
            }
            let query_exact = normalized == query_key;
            let observed_exact = observed_key.as_deref() == Some(normalized.as_str());
            let surface_key = original_surface_identity(&form);
            let query_surface_exact = surface_key == query_surface_key;
            let observed_surface_exact =
                observed_surface_key.as_deref() == Some(surface_key.as_str());
            let admissible = query_exact || observed_exact || reading_compatible;
            let score = base_score
                + if observed_exact { 240 } else { 0 }
                + if query_exact { 180 } else { 0 }
                + if reading_compatible { 40 } else { 0 }
                + if observed_surface_exact { 1_000 } else { 0 }
                + if query_surface_exact { 700 } else { 0 };

            if let Some(seed) = seeds
                .iter_mut()
                .find(|seed| seed.normalized_form == normalized)
            {
                if let Some(reading) = entry_reading.as_ref() {
                    push_unique(&mut seed.readings, reading.clone());
                }
                push_unique(&mut seed.evidence, evidence.clone());
                push_unique(
                    &mut seed.available_dictionary_names,
                    entry.dict_name.clone(),
                );
                seed.score = seed.score.max(score);
                seed.admissible |= admissible;
                if let Some(variant) = seed
                    .variants
                    .iter_mut()
                    .find(|variant| original_surface_identity(&variant.surface_form) == surface_key)
                {
                    if let Some(reading) = entry_reading.as_ref() {
                        push_unique(&mut variant.readings, reading.clone());
                    }
                    push_unique(&mut variant.evidence, evidence.clone());
                    push_unique(&mut variant.dictionary_names, entry.dict_name.clone());
                    variant.score = variant.score.max(score);
                } else {
                    seed.variants.push(DictionaryFormVariantSeed {
                        surface_form: form,
                        readings: entry_reading.clone().into_iter().collect(),
                        evidence: vec![evidence.clone()],
                        score,
                        dictionary_names: vec![entry.dict_name.clone()],
                        order: seed.variants.len(),
                    });
                }
                continue;
            }

            seeds.push(DictionaryFormSeed {
                display_form: form.clone(),
                normalized_form: normalized,
                readings: entry_reading.clone().into_iter().collect(),
                evidence: vec![evidence.clone()],
                score,
                variants: vec![DictionaryFormVariantSeed {
                    surface_form: form,
                    readings: entry_reading.clone().into_iter().collect(),
                    evidence: vec![evidence.clone()],
                    score,
                    dictionary_names: vec![entry.dict_name.clone()],
                    order: 0,
                }],
                available_dictionary_names: vec![entry.dict_name.clone()],
                order: seeds.len(),
                admissible,
            });
        }
    }

    let mut context_forms = vec![(query, "context:query", 3_000)];
    if let Some(observed) = observed_form {
        context_forms.push((observed, "context:observed", 2_000));
    }
    for (surface_form, evidence, score) in context_forms {
        let normalized = normalize_form_identity(surface_form);
        if !seeds.is_empty() && !seeds.iter().any(|seed| seed.normalized_form == normalized) {
            continue;
        }
        let surface_key = original_surface_identity(surface_form);
        if !seeds.iter().any(|seed| seed.normalized_form == normalized) {
            seeds.push(DictionaryFormSeed {
                display_form: surface_form.to_string(),
                normalized_form: normalized.clone(),
                readings: Vec::new(),
                evidence: Vec::new(),
                score,
                variants: Vec::new(),
                available_dictionary_names: Vec::new(),
                order: seeds.len(),
                admissible: true,
            });
        }
        let seed = seeds
            .iter_mut()
            .find(|seed| seed.normalized_form == normalized)
            .unwrap();
        push_unique(&mut seed.evidence, evidence.to_string());
        seed.score = seed.score.max(score);
        seed.admissible = true;
        if let Some(variant) = seed
            .variants
            .iter_mut()
            .find(|variant| original_surface_identity(&variant.surface_form) == surface_key)
        {
            push_unique(&mut variant.evidence, evidence.to_string());
            if evidence == "context:observed" {
                variant.score = variant.score.max(score);
            }
            if let Some(reading) = reading_key.as_ref() {
                push_unique(&mut variant.readings, reading.clone());
            }
        } else {
            seed.variants.push(DictionaryFormVariantSeed {
                surface_form: surface_form.to_string(),
                readings: reading_key.clone().into_iter().collect(),
                evidence: vec![evidence.to_string()],
                score,
                dictionary_names: Vec::new(),
                order: seed.variants.len(),
            });
        }
    }

    seeds.retain(|seed| seed.admissible);
    for seed in &mut seeds {
        seed.variants.sort_by(|left, right| {
            right
                .score
                .cmp(&left.score)
                .then_with(|| left.order.cmp(&right.order))
        });
        if let Some(preferred) = seed.variants.first() {
            seed.display_form = preferred.surface_form.clone();
        }
    }
    seeds.sort_by(|left, right| {
        right
            .score
            .cmp(&left.score)
            .then_with(|| left.order.cmp(&right.order))
    });
    seeds
}

pub fn build_form_groups(
    seeds: Vec<DictionaryFormSeed>,
    dictionary_names: &[String],
) -> Vec<DictionaryFormGroup> {
    let mut groups = seeds
        .into_iter()
        .map(|seed| {
            let available = seed.available_dictionary_names;
            DictionaryFormGroup {
                form_id: form_id(&seed.normalized_form),
                display_form: seed.display_form,
                normalized_form: seed.normalized_form,
                readings: seed.readings,
                evidence: seed.evidence,
                score: seed.score,
                variants: seed
                    .variants
                    .into_iter()
                    .map(|variant| DictionaryFormVariant {
                        surface_form: variant.surface_form,
                        readings: variant.readings,
                        evidence: variant.evidence,
                        score: variant.score,
                        dictionary_names: variant.dictionary_names,
                    })
                    .collect(),
                dictionaries: dictionary_names
                    .iter()
                    .map(|dictionary_name| DictionaryFormAvailability {
                        dictionary_name: dictionary_name.clone(),
                        available: available.contains(dictionary_name),
                    })
                    .collect(),
            }
        })
        .collect::<Vec<_>>();
    groups.sort_by(|left, right| {
        right.score.cmp(&left.score).then_with(|| {
            let left_count = left
                .dictionaries
                .iter()
                .filter(|item| item.available)
                .count();
            let right_count = right
                .dictionaries
                .iter()
                .filter(|item| item.available)
                .count();
            right_count.cmp(&left_count)
        })
    });
    groups
}

pub fn selected_form_id(forms: &[DictionaryFormGroup], requested: Option<&str>) -> Option<String> {
    if let Some(requested) = requested {
        let requested_key = normalize_form_identity(requested);
        if let Some(form) = forms.iter().find(|form| {
            form.form_id == requested
                || form.normalized_form == requested_key
                || normalize_form_identity(&form.display_form) == requested_key
        }) {
            return Some(form.form_id.clone());
        }
    }
    forms.first().map(|form| form.form_id.clone())
}

pub fn selected_form<'a>(
    forms: &'a [DictionaryFormGroup],
    selected_form_id: Option<&str>,
) -> Option<&'a DictionaryFormGroup> {
    selected_form_id
        .and_then(|selected| forms.iter().find(|form| form.form_id == selected))
        .or_else(|| forms.first())
}

pub fn entry_matches_form(entry: &DictEntry, form: &str) -> bool {
    let target = normalize_form_identity(form);
    entry_forms(entry)
        .into_iter()
        .any(|candidate| normalize_form_identity(&candidate) == target)
        || entry.match_evidence.as_ref().is_some_and(|evidence| {
            evidence.kind == "explicit_alias"
                && evidence.dictionary_local
                && normalize_form_identity(&evidence.query_form) == target
        })
}

pub fn entry_matches_reading(entry: &DictEntry, requested_reading: Option<&str>) -> bool {
    let Some(requested) = requested_reading
        .filter(|value| !value.is_empty() && *value != "*")
        .map(normalize_reading_identity)
    else {
        return true;
    };
    entry
        .header
        .reading
        .as_deref()
        .or(entry.reading.as_deref())
        .map(normalize_reading_identity)
        .is_none_or(|actual| actual == requested)
}

pub fn build_lookup(
    query: &str,
    observed_form: Option<&str>,
    reading: Option<&str>,
    pos: Option<&crate::dictionary::model::PosTag>,
    selected_form_id: Option<String>,
    mode: &str,
    forms: Vec<DictionaryFormGroup>,
    dictionary_names: Vec<String>,
    entries: Vec<DictEntry>,
    timing: Option<DictionaryLookupTiming>,
) -> DictionaryLookup {
    DictionaryLookup {
        query: query.to_string(),
        observed_form: observed_form.map(str::to_string),
        reading: reading.map(str::to_string),
        pos: pos.cloned(),
        selected_form_id,
        mode: mode.to_string(),
        forms,
        dictionary_names,
        entries,
        timing,
    }
}

pub fn normalize_form_identity(value: &str) -> String {
    let normalized = normalize_surface_identity(value);
    let kana_only = normalized.chars().any(is_kana)
        && normalized
            .chars()
            .all(|character| is_kana(character) || matches!(character, 'ー' | '・' | '-' | '‐'));
    if kana_only {
        normalized.chars().map(katakana_to_hiragana).collect()
    } else {
        normalized
    }
}

pub fn normalize_surface_identity(value: &str) -> String {
    const AFFIX_DASHES: [char; 8] = ['-', '－', '‐', '‑', '‒', '–', '—', '―'];
    let compact = value
        .nfkc()
        .map(|character| match character {
            '繋' => '繫',
            _ => character,
        })
        .filter(|character| !character.is_whitespace())
        .collect::<String>();
    let has_leading_dash = compact.starts_with(AFFIX_DASHES);
    let has_trailing_dash = compact.ends_with(AFFIX_DASHES);
    let core = compact.trim_matches(AFFIX_DASHES);
    if core.is_empty() {
        return String::new();
    }
    let mut normalized = String::with_capacity(
        core.len() + usize::from(has_leading_dash) + usize::from(has_trailing_dash),
    );
    if has_leading_dash {
        normalized.push('-');
    }
    normalized.push_str(core);
    if has_trailing_dash {
        normalized.push('-');
    }
    normalized
}

fn original_surface_identity(value: &str) -> String {
    value.trim().to_string()
}

pub fn normalize_reading_identity(value: &str) -> String {
    normalize_form_identity(value)
        .chars()
        .filter(|character| !matches!(character, '・' | '･'))
        .map(katakana_to_hiragana)
        .collect()
}

fn form_id(normalized: &str) -> String {
    format!("form:{normalized}")
}

pub(crate) fn compute_normalized_match_forms<'a>(
    headword: &str,
    display_form: &str,
    scoped_forms: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> Vec<String> {
    let mut forms = Vec::new();
    for (kind, form) in scoped_forms {
        if matches!(kind, "original" | "stem") {
            continue;
        }
        for expanded in expand_form(form) {
            push_unique(&mut forms, normalize_form_identity(&expanded));
        }
    }
    if forms.is_empty() {
        let base = if display_form.is_empty() {
            headword
        } else {
            display_form
        };
        for expanded in expand_form(base) {
            push_unique(&mut forms, normalize_form_identity(&expanded));
        }
    }
    forms
}

fn entry_forms(entry: &DictEntry) -> Vec<String> {
    let mut forms = Vec::new();
    for scoped in &entry.header.scoped_forms {
        if matches!(scoped.kind.as_str(), "original" | "stem") {
            continue;
        }
        for form in expand_form(&scoped.form) {
            push_unique(&mut forms, form);
        }
    }
    if forms.is_empty() {
        let form = if entry.header.display_form.is_empty() {
            &entry.headword
        } else {
            &entry.header.display_form
        };
        for form in expand_form(form) {
            push_unique(&mut forms, form);
        }
    }
    forms
}

pub(crate) fn expand_parenthesized_alternative(value: &str) -> Option<Vec<String>> {
    let value = value.trim();
    let (open_ch, close_ch) = if value.ends_with('）') {
        ('（', '）')
    } else if value.ends_with(')') {
        ('(', ')')
    } else {
        return None;
    };
    let open = value.find(open_ch)?;
    let after_open = open + open_ch.len_utf8();
    let close = value.len() - close_ch.len_utf8();
    if open == 0 || after_open >= close {
        return None;
    }
    let outer = value[..open].trim();
    let inner = value[after_open..close].trim();
    if outer.is_empty()
        || inner.is_empty()
        || inner.contains(open_ch)
        || inner.contains(close_ch)
        || !outer.chars().any(is_han)
        || !inner.chars().any(is_han)
    {
        return None;
    }
    let is_okurigana_variant = outer.chars().next() == inner.chars().next()
        && outer.chars().next().is_some_and(is_han)
        && outer.chars().last().is_some_and(is_kana)
        && inner.chars().last().is_some_and(is_kana);
    let is_single_kanji_variant = outer.chars().count() == 1 && inner.chars().count() == 1;
    if is_okurigana_variant || is_single_kanji_variant {
        Some(vec![outer.to_string(), inner.to_string()])
    } else {
        None
    }
}

fn expand_form(value: &str) -> Vec<String> {
    let value = value.trim();
    if value.is_empty() {
        return Vec::new();
    }
    let alternatives = value.split('・').collect::<Vec<_>>();
    if alternatives.len() > 1
        && alternatives
            .iter()
            .all(|alternative| alternative.chars().any(is_han))
    {
        return alternatives
            .into_iter()
            .flat_map(expand_single_form)
            .collect();
    }
    expand_single_form(value)
}

fn expand_single_form(value: &str) -> Vec<String> {
    if let Some(expanded) = expand_parenthesized_alternative(value) {
        return expanded;
    }
    expand_optional_kana(value)
}

fn expand_optional_kana(value: &str) -> Vec<String> {
    let Some(open) = value.find('（') else {
        return vec![value.to_string()];
    };
    let after_open = open + '（'.len_utf8();
    let Some(relative_close) = value[after_open..].find('）') else {
        return vec![value.to_string()];
    };
    let close = after_open + relative_close;
    let optional = &value[after_open..close];
    if optional.is_empty() || !optional.chars().all(is_kana) {
        return vec![value.to_string()];
    }
    let suffix = &value[close + '）'.len_utf8()..];
    vec![
        format!("{}{}{}", &value[..open], optional, suffix),
        format!("{}{}", &value[..open], suffix),
    ]
}

fn is_han(character: char) -> bool {
    matches!(
        character,
        '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{f900}'..='\u{faff}'
    )
}

fn is_kana(character: char) -> bool {
    matches!(character, '\u{3040}'..='\u{30ff}' | '\u{31f0}'..='\u{31ff}')
}

fn katakana_to_hiragana(character: char) -> char {
    if ('\u{30a1}'..='\u{30f6}').contains(&character)
        || ('\u{30fd}'..='\u{30fe}').contains(&character)
    {
        char::from_u32(character as u32 - 0x60).unwrap_or(character)
    } else {
        character
    }
}

fn push_unique(values: &mut Vec<String>, value: String) {
    if !value.is_empty() && !values.contains(&value) {
        values.push(value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dictionary::model::{DictionaryForm, DictionaryMatchEvidence};

    fn entry(
        dictionary: &str,
        occurrence: &str,
        form: &str,
        reading: &str,
        match_type: &str,
        score: i32,
    ) -> DictEntry {
        DictEntry {
            entry_key: occurrence.to_string(),
            dict_name: dictionary.to_string(),
            headword: form.to_string(),
            reading: Some(reading.to_string()),
            is_preferred: false,
            definition_html: String::new(),
            style_profile: String::new(),
            content_blocks: Vec::new(),
            match_type: match_type.to_string(),
            links: Vec::new(),
            occurrence_id: occurrence.to_string(),
            source_record_index: 0,
            entry_kind: "lexical".to_string(),
            header: crate::dictionary::model::DictionaryOccurrenceHeader {
                display_form: form.to_string(),
                reading: Some(reading.to_string()),
                scoped_forms: vec![DictionaryForm {
                    form: form.to_string(),
                    reading: Some(reading.to_string()),
                    kind: "canonical".to_string(),
                }],
                ..Default::default()
            },
            senses: Vec::new(),
            sections: Vec::new(),
            adapter_diagnostics: Default::default(),
            match_evidence: Some(DictionaryMatchEvidence {
                kind: match_type.to_string(),
                score,
                ..Default::default()
            }),
            raw_definition: None,
            content_loaded: true,
            has_definition: true,
            metadata_pos_tags: Vec::new(),
        }
    }

    #[test]
    fn same_form_across_dictionaries_is_one_reading_scoped_row() {
        let entries = vec![
            entry("大辞林", "one", "行く", "いく", "exact_form", 200),
            entry("小学馆", "two", "行く", "ゆく", "exact_form", 150),
            entry("Crown", "three", "行く", "いく", "exact_form", 160),
        ];
        let seeds = collect_form_seeds("行く", Some("行く"), Some("イク"), &entries);
        assert_eq!(seeds.len(), 1);
        assert_eq!(seeds[0].display_form, "行く");
        assert_eq!(seeds[0].readings, vec!["いく"]);
        assert_eq!(seeds[0].available_dictionary_names, vec!["大辞林", "Crown"]);
    }

    #[test]
    fn normalization_keeps_original_forms_and_observed_form_priority() {
        let entries = vec![entry(
            "大辞林",
            "one",
            "イク",
            "いく",
            "reading_fallback",
            300,
        )];
        let seeds = collect_form_seeds("いく", Some("いく"), Some("イク"), &entries);
        assert_eq!(seeds.len(), 1);
        assert_eq!(seeds[0].display_form, "いく");
        assert_eq!(seeds[0].variants.len(), 2);
        assert_eq!(seeds[0].variants[0].surface_form, "いく");
        assert_eq!(seeds[0].variants[1].surface_form, "イク");
        assert!(seeds[0].variants[0].score > seeds[0].variants[1].score);
        assert!(seeds[0].variants[0].dictionary_names.is_empty());
    }

    #[test]
    fn compatibility_group_keeps_each_original_surface_and_source() {
        let entries = vec![
            entry("大辞林", "one", "繫ぐ", "つなぐ", "exact_form", 200),
            entry("小学馆", "two", "繋ぐ", "つなぐ", "exact_form", 200),
        ];
        let seeds = collect_form_seeds("繫ぐ", Some("繋ぐ"), Some("ツナグ"), &entries);
        assert_eq!(seeds.len(), 1);
        assert_eq!(seeds[0].display_form, "繋ぐ");
        assert_eq!(seeds[0].variants.len(), 2);
        assert_eq!(seeds[0].variants[0].surface_form, "繋ぐ");
        assert_eq!(seeds[0].variants[0].dictionary_names, vec!["小学馆"]);
        assert_eq!(seeds[0].variants[1].surface_form, "繫ぐ");
        assert_eq!(seeds[0].variants[1].dictionary_names, vec!["大辞林"]);
    }

    #[test]
    fn incompatible_readings_do_not_enter_an_admitted_form() {
        let entries = vec![
            entry("大辞林", "one", "熟れる", "なれる", "explicit_alias", 170),
            entry("小学馆", "two", "熟れる", "うれる", "explicit_alias", 70),
            entry("大辞林", "three", "縄", "なわ", "explicit_alias", 70),
        ];
        let seeds = collect_form_seeds("なれる", None, Some("ナレル"), &entries);
        assert_eq!(seeds.len(), 1);
        assert_eq!(seeds[0].display_form, "熟れる");
        assert_eq!(seeds[0].readings, vec!["なれる"]);
        assert_eq!(seeds[0].available_dictionary_names, vec!["大辞林"]);
    }

    #[test]
    fn requested_reading_rejects_conflicts_but_keeps_missing_readings() {
        let exact = entry("大辞林", "one", "私", "わたし", "exact_form", 170);
        let conflict = entry("大辞林", "two", "私", "わたくし", "exact_form", 70);
        let mut missing = entry("大辞林", "three", "私", "", "exact_form", 60);
        missing.reading = None;
        missing.header.reading = None;

        assert!(entry_matches_reading(&exact, Some("ワタシ")));
        assert!(!entry_matches_reading(&conflict, Some("ワタシ")));
        assert!(entry_matches_reading(&missing, Some("ワタシ")));
        assert!(entry_matches_reading(&conflict, None));
    }

    #[test]
    fn expands_kanji_alternatives_without_splitting_katakana_compounds() {
        assert_eq!(
            expand_form("擦る・磨る・摺る"),
            vec!["擦る", "磨る", "摺る"]
        );
        assert_eq!(expand_form("オープン・カー"), vec!["オープン・カー"]);
        assert_eq!(
            expand_form("寄り掛（か）る"),
            vec!["寄り掛かる", "寄り掛る"]
        );
    }

    #[test]
    fn every_form_contains_the_global_dictionary_columns() {
        let seeds = vec![DictionaryFormSeed {
            display_form: "頑張る".to_string(),
            normalized_form: "頑張る".to_string(),
            readings: vec!["がんばる".to_string()],
            evidence: Vec::new(),
            score: 1,
            variants: vec![DictionaryFormVariantSeed {
                surface_form: "頑張る".to_string(),
                readings: vec!["がんばる".to_string()],
                evidence: Vec::new(),
                score: 1,
                dictionary_names: vec!["大辞林".to_string(), "Crown".to_string()],
                order: 0,
            }],
            available_dictionary_names: vec!["大辞林".to_string(), "Crown".to_string()],
            order: 0,
            admissible: true,
        }];
        let names = vec![
            "大辞林".to_string(),
            "小学馆".to_string(),
            "Crown".to_string(),
        ];
        let groups = build_form_groups(seeds, &names);
        assert_eq!(groups[0].dictionaries.len(), 3);
        assert!(groups[0].dictionaries[0].available);
        assert!(!groups[0].dictionaries[1].available);
        assert!(groups[0].dictionaries[2].available);
    }

    #[test]
    fn equal_scores_prefer_broader_dictionary_coverage_without_dropping_forms() {
        let make_seed = |form: &str, dictionaries: Vec<String>, order: usize| DictionaryFormSeed {
            display_form: form.to_string(),
            normalized_form: form.to_string(),
            readings: Vec::new(),
            evidence: Vec::new(),
            score: 100,
            variants: vec![DictionaryFormVariantSeed {
                surface_form: form.to_string(),
                readings: Vec::new(),
                evidence: Vec::new(),
                score: 100,
                dictionary_names: dictionaries.clone(),
                order: 0,
            }],
            available_dictionary_names: dictionaries,
            order,
            admissible: true,
        };
        let groups = build_form_groups(
            vec![
                make_seed("眼張る", vec!["大辞林".to_string()], 0),
                make_seed(
                    "頑張る",
                    vec![
                        "大辞林".to_string(),
                        "小学馆".to_string(),
                        "Crown".to_string(),
                    ],
                    1,
                ),
            ],
            &[
                "大辞林".to_string(),
                "小学馆".to_string(),
                "Crown".to_string(),
            ],
        );
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].display_form, "頑張る");
        assert_eq!(groups[1].display_form, "眼張る");
    }

    #[test]
    fn preserves_affix_boundaries_and_excludes_stem_forms() {
        assert_eq!(normalize_surface_identity("本"), "本");
        assert_eq!(normalize_surface_identity("本－"), "本-");
        assert_eq!(normalize_surface_identity("－本"), "-本");
        assert_ne!(
            normalize_form_identity("本"),
            normalize_form_identity("本－")
        );
        assert_ne!(
            normalize_form_identity("本"),
            normalize_form_identity("－本")
        );
        assert_ne!(
            normalize_reading_identity("ほん"),
            normalize_reading_identity("ほん－")
        );
        assert_ne!(
            normalize_reading_identity("よく"),
            normalize_reading_identity("よく－")
        );
        assert_eq!(
            normalize_reading_identity("あ・す"),
            normalize_reading_identity("アス")
        );

        let match_forms = compute_normalized_match_forms(
            "規定する",
            "規定する",
            [("canonical", "規定する"), ("stem", "規定"), ("original", "kitei")],
        );
        assert_eq!(match_forms, vec!["規定する"]);
        assert_eq!(expand_form("表す（表わす）"), vec!["表す", "表わす"]);
        assert_eq!(expand_form("行う(行なう)"), vec!["行う", "行なう"]);
        assert_eq!(expand_form("缶（罐）"), vec!["缶", "罐"]);
        assert_eq!(expand_form("語（別義）"), vec!["語（別義）"]);
    }
}
