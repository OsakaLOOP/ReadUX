//! 查词目标的多形式矩阵查询与诊断报告生成。

use super::{LookupQuerySpec, LookupTargetGroup, MatrixRequest};
use crate::dictionary::{
    aggregate, lookup_state,
    model::{DictEntry, DictionaryLookup, DictionaryLookupTiming},
    target_source::{
        is_kana_query, merge_timing, normalize_reading, rank_entries, DictionaryTargetSource,
    },
};
use std::collections::HashSet;

/// Stage 3 无状态矩阵查词：不依赖 `DocumentSession`、`MatrixRequest` 包装或滑窗存活状态。
pub fn query_spec(
    dictionary: &impl DictionaryTargetSource,
    spec: &LookupQuerySpec,
    selected_form: Option<&str>,
    dictionary_order: &[String],
) -> DictionaryLookup {
    let mut merged = DictionaryLookup {
        query: spec
            .lookup_forms
            .first()
            .map(|form| form.form.clone())
            .unwrap_or_default(),
        observed_form: Some(spec.observed_form.clone()),
        reading: spec
            .lookup_forms
            .first()
            .and_then(|form| form.reading.clone()),
        pos: spec.pos.clone(),
        selected_form_id: None,
        mode: "lookup_target".into(),
        forms: Vec::new(),
        dictionary_names: dictionary.names(),
        entries: Vec::new(),
        timing: Some(DictionaryLookupTiming::default()),
    };
    let mut entries = Vec::new();
    let mut selected_by_reading = false;
    let mut seen_forms = HashSet::new();
    for form in spec
        .lookup_forms
        .iter()
        .filter(|form| seen_forms.insert((form.form.clone(), form.reading.clone())))
    {
        let preferred_form = selected_form.or_else(|| {
            if !selected_by_reading {
                merged.selected_form_id.as_deref()
            } else {
                None
            }
        });
        let matrix = dictionary.lookup_matrix_profiled(
            &form.form,
            Some(&spec.observed_form),
            form.reading.as_deref(),
            spec.pos.as_ref(),
            preferred_form,
            dictionary_order,
        );
        if let (Some(total), Some(current)) = (merged.timing.as_mut(), matrix.timing.as_ref()) {
            merge_timing(total, current);
        }
        let explicit_match = matrix.forms.iter().find(|group| {
            group.normalized_form == lookup_state::normalize_form_identity(&form.form)
                && group
                    .dictionaries
                    .iter()
                    .any(|dictionary| dictionary.available)
                && form.reading.as_ref().is_none_or(|reading| {
                    group.readings.iter().any(|actual| {
                        lookup_state::normalize_reading_identity(actual)
                            == lookup_state::normalize_reading_identity(reading)
                    })
                })
        });
        if merged.selected_form_id.is_none() {
            merged.selected_form_id = matrix.selected_form_id.clone();
            merged.reading = form.reading.clone();
            selected_by_reading = is_kana_query(&form.form) && explicit_match.is_none();
        }
        // 同音发现之后仍须考虑来源明确提供的词元，如ある → 有る。
        if selected_by_reading {
            if let Some(group) = explicit_match {
                if selected_form.is_none() {
                    merged.selected_form_id = Some(group.form_id.clone());
                }
                merged.query = form.form.clone();
                merged.reading = form.reading.clone();
                selected_by_reading = false;
            }
        }
        for group in matrix.forms {
            if let Some(existing) = merged
                .forms
                .iter_mut()
                .find(|existing| existing.form_id == group.form_id)
            {
                existing.score = existing.score.max(group.score);
                for reading in group.readings {
                    if !existing.readings.contains(&reading) {
                        existing.readings.push(reading);
                    }
                }
                for evidence in group.evidence {
                    if !existing.evidence.contains(&evidence) {
                        existing.evidence.push(evidence);
                    }
                }
                for variant in group.variants {
                    let key = variant.surface_form.trim();
                    if let Some(target) = existing
                        .variants
                        .iter_mut()
                        .find(|item| item.surface_form.trim() == key)
                    {
                        for reading in variant.readings {
                            if !target.readings.contains(&reading) {
                                target.readings.push(reading);
                            }
                        }
                        for evidence in variant.evidence {
                            if !target.evidence.contains(&evidence) {
                                target.evidence.push(evidence);
                            }
                        }
                        for dict_name in variant.dictionary_names {
                            if !target.dictionary_names.contains(&dict_name) {
                                target.dictionary_names.push(dict_name);
                            }
                        }
                        target.score = target.score.max(variant.score);
                    } else {
                        existing.variants.push(variant);
                    }
                }
                existing
                    .variants
                    .sort_by(|left, right| right.score.cmp(&left.score));
                for availability in group.dictionaries {
                    if let Some(current) = existing
                        .dictionaries
                        .iter_mut()
                        .find(|current| current.dictionary_name == availability.dictionary_name)
                    {
                        current.available |= availability.available;
                    }
                }
            } else {
                merged.forms.push(group);
            }
        }
        for entry in matrix.entries {
            if !entries
                .iter()
                .any(|existing: &DictEntry| existing.occurrence_id == entry.occurrence_id)
            {
                entries.push(entry);
            }
        }
    }
    if let Some(selected) = selected_form {
        merged.selected_form_id = merged
            .forms
            .iter()
            .find(|form| form.form_id == selected || form.display_form == selected)
            .map(|form| form.form_id.clone());
    }
    // 当已存在可用词典表记行时，清理仅因未映射查询词元引入的 0 词典幽灵行（保留原文表记与当前选中项）。
    if merged
        .forms
        .iter()
        .any(|form| form.dictionaries.iter().any(|dict| dict.available))
    {
        let observed_key = lookup_state::normalize_form_identity(&spec.observed_form);
        let selected_id = merged.selected_form_id.clone();
        merged.forms.retain(|form| {
            form.dictionaries.iter().any(|dict| dict.available)
                || form.normalized_form == observed_key
                || selected_id.as_deref() == Some(form.form_id.as_str())
        });
    }
    if let Some(active) = merged
        .forms
        .iter()
        .find(|form| Some(&form.form_id) == merged.selected_form_id.as_ref())
    {
        merged.entries = entries
            .into_iter()
            .filter(|entry| lookup_state::entry_matches_form(entry, &active.display_form))
            .collect();
        let normalized_reading = merged.reading.as_deref().map(normalize_reading);
        rank_entries(
            &mut merged.entries,
            &active.display_form,
            normalized_reading.as_deref(),
            spec.pos.as_ref(),
        );
        merged.entries = aggregate::sort_definitions(merged.entries, dictionary_order);
    }
    merged
}

pub fn query(
    dictionary: &impl DictionaryTargetSource,
    request: &MatrixRequest,
    selected_form: Option<&str>,
) -> DictionaryLookup {
    let spec = LookupQuerySpec {
        observed_form: request.observed_form.clone(),
        lookup_forms: request.lookup_forms.clone(),
        pos: request.pos_constraints.clone(),
    };
    query_spec(dictionary, &spec, selected_form, &request.dictionary_order)
}

pub fn report(
    dictionary: &impl DictionaryTargetSource,
    group: &LookupTargetGroup,
) -> Result<serde_json::Value, String> {
    let mut result = serde_json::to_value(group).map_err(|error| error.to_string())?;
    for (row, target) in result["outer_targets"]
        .as_array_mut()
        .ok_or("查询目标序列化失败")?
        .iter_mut()
        .zip(&group.outer_targets)
    {
        let request = target
            .matrix_request
            .as_ref()
            .ok_or("外层目标缺少矩阵请求")?;
        let matrix = query(dictionary, request, None);
        let mut entries = matrix.entries.clone();
        for form in &request.lookup_forms {
            for entry in dictionary
                .lookup_profiled_with_pos(
                    &form.form,
                    form.reading.as_deref(),
                    request.pos_constraints.as_ref(),
                )
                .0
            {
                if lookup_state::entry_matches_reading(&entry, form.reading.as_deref())
                    && request.metadata_entry_ids.contains(&entry.occurrence_id)
                    && !entries
                        .iter()
                        .any(|existing| existing.occurrence_id == entry.occurrence_id)
                {
                    entries.push(entry);
                }
            }
        }
        row["entries"] = serde_json::to_value(entries).map_err(|error| error.to_string())?;
        row["selected_form_id"] = serde_json::json!(matrix.selected_form_id);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dictionary::{
        model::{
            DictEntry, DictionaryFormAvailability, DictionaryFormGroup, DictionaryFormVariant,
            PosTag,
        },
        target_source::TargetMetaEntry,
    };
    use readux_nlp::model::QueryForm;
    use std::collections::HashMap;
    use std::sync::Arc;

    struct StubSource;

    impl DictionaryTargetSource for StubSource {
        fn names(&self) -> Vec<String> {
            vec!["DictA".to_string()]
        }
        fn contains_exact_batch(&self, _words: &HashSet<String>) -> HashSet<String> {
            HashSet::new()
        }
        fn lookup_target_metadata_batch(
            &self,
            _words: &HashSet<String>,
        ) -> HashMap<String, Arc<Vec<TargetMetaEntry>>> {
            HashMap::new()
        }
        fn lookup_matrix_profiled(
            &self,
            query: &str,
            observed_form: Option<&str>,
            reading: Option<&str>,
            pos: Option<&PosTag>,
            _selected_form: Option<&str>,
            _priority_list: &[String],
        ) -> DictionaryLookup {
            let score = if query == "わかる" { 1000 } else { 1500 };
            let ev = format!("exact:{query}");
            DictionaryLookup {
                query: query.to_string(),
                observed_form: observed_form.map(str::to_string),
                reading: reading.map(str::to_string),
                pos: pos.cloned(),
                selected_form_id: Some("form:分かる".to_string()),
                mode: "contextual".to_string(),
                forms: vec![DictionaryFormGroup {
                    form_id: "form:分かる".to_string(),
                    display_form: "分かる".to_string(),
                    normalized_form: "分かる".to_string(),
                    readings: vec!["わかる".to_string()],
                    evidence: vec![ev.clone()],
                    score,
                    variants: vec![DictionaryFormVariant {
                        surface_form: "分かる".to_string(),
                        readings: vec!["わかる".to_string()],
                        evidence: vec![ev],
                        score,
                        dictionary_names: vec!["DictA".to_string()],
                    }],
                    dictionaries: vec![DictionaryFormAvailability {
                        dictionary_name: "DictA".to_string(),
                        available: true,
                    }],
                }],
                dictionary_names: vec!["DictA".to_string()],
                entries: Vec::new(),
                timing: None,
            }
        }
        fn lookup_profiled_with_pos(
            &self,
            _headword: &str,
            _reading: Option<&str>,
            _pos: Option<&PosTag>,
        ) -> (Vec<DictEntry>, DictionaryLookupTiming) {
            (Vec::new(), DictionaryLookupTiming::default())
        }
        fn lookup_exact_form_profiled_with_pos(
            &self,
            _form: &str,
            _reading: Option<&str>,
            _pos: Option<&PosTag>,
        ) -> (Vec<DictEntry>, DictionaryLookupTiming) {
            (Vec::new(), DictionaryLookupTiming::default())
        }
    }

    #[test]
    fn merges_duplicate_surface_variants_across_lookup_forms() {
        let spec = LookupQuerySpec {
            observed_form: "わかる".to_string(),
            lookup_forms: vec![
                QueryForm {
                    kind: "observed".to_string(),
                    form: "わかる".to_string(),
                    reading: Some("ワカル".to_string()),
                    reading_field: None,
                },
                QueryForm {
                    kind: "lemma".to_string(),
                    form: "分かる".to_string(),
                    reading: Some("ワカル".to_string()),
                    reading_field: None,
                },
            ],
            pos: None,
        };
        let lookup = query_spec(&StubSource, &spec, None, &["DictA".to_string()]);
        assert_eq!(lookup.forms.len(), 1);
        assert_eq!(lookup.forms[0].variants.len(), 1);
        assert_eq!(lookup.forms[0].variants[0].surface_form, "分かる");
        assert_eq!(lookup.forms[0].variants[0].score, 1500);
        assert_eq!(lookup.forms[0].variants[0].evidence.len(), 2);
    }
}
