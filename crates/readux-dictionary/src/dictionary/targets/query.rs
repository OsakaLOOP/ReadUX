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
                    if !existing.variants.contains(&variant) {
                        existing.variants.push(variant);
                    }
                }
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
            &merged.query,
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
