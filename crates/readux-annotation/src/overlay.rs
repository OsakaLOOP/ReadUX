//! 读时目录叠加、热重载转发与候选缺失状态判定。
use super::*;

/// 返回当前活跃构式匹配目录的修订号。
pub fn catalog_revision() -> String {
    readux_construction::construction::catalog_revision()
}

/// 热重载构式匹配目录（开发态免重启桌面端生效）。
pub fn reload_catalog_from_str(json_str: &str) -> std::result::Result<String, String> {
    readux_construction::construction::reload_catalog_from_str(json_str)
}

/// 判断给定构式匹配目录文本是否与编译期内置版本完全一致。
pub fn is_bundled_catalog_source(json_str: &str) -> bool {
    json_str == readux_construction::construction::catalog_source()
}

impl Workspace {
    pub(super) fn compute_row_option_missing(
        layer: &str,
        rule_id: Option<&str>,
        selected: Option<&str>,
        scores_raw: Option<&str>,
        options_csv: Option<&str>,
    ) -> bool {
        let sel = selected.filter(|s| !s.is_empty());
        let score_keys: Vec<String> = match scores_raw.filter(|raw| !raw.trim().is_empty()) {
            Some(raw) => match serde_json::from_str::<Value>(raw) {
                Ok(Value::Object(map)) => map.keys().cloned().collect(),
                _ => Vec::new(),
            },
            None => Vec::new(),
        };
        if sel.is_none() && score_keys.is_empty() {
            return false;
        }
        let check = |valid: &dyn Fn(&str) -> bool| -> bool {
            if let Some(s) = sel {
                if !valid(s) {
                    return true;
                }
            }
            score_keys.iter().any(|k| !valid(k))
        };
        if matches!(layer, "relation" | "construction" | "group") {
            if let Some(rid) = rule_id {
                let probe_id = sel
                    .or_else(|| score_keys.first().map(String::as_str))
                    .unwrap_or("");
                if readux_construction::construction::active_rule_has_option(rid, probe_id).is_some() {
                    return check(&|id| {
                        readux_construction::construction::active_rule_has_option(rid, id).unwrap_or(false)
                    });
                }
            }
        }
        if let Some(csv) = options_csv {
            if !csv.is_empty() {
                return check(&|id| csv.split(',').any(|o| o == id));
            }
        }
        false
    }

    pub(super) fn overlay_point_from_catalog(point: &mut DecisionPoint) {
        let Some((rule_id, entry_id)) = (match &point.target {
            DecisionTarget::L9Construction {
                rule_id, entry_id, ..
            }
            | DecisionTarget::L9Relation {
                rule_id, entry_id, ..
            }
            | DecisionTarget::L9MorphologyGroup {
                rule_id, entry_id, ..
            } => Some((rule_id.as_str(), entry_id.as_str())),
            _ => None,
        }) else {
            return;
        };
        let Some((live_tier, mut live_options)) =
            readux_construction::construction::active_rule_disambiguation(rule_id, entry_id)
        else {
            return;
        };
        if live_options.is_empty() {
            return;
        }
        if let Some(fb) = point
            .options
            .iter()
            .find(|o| o.is_fallback)
            .map(|o| o.option_id.clone())
        {
            if live_options.iter().any(|o| o.option_id == fb) {
                for opt in &mut live_options {
                    opt.is_fallback = opt.option_id == fb;
                }
            }
        }
        point.initial_tier = live_tier;
        point.options = live_options;
    }

    pub(super) fn compute_detail_option_missing(
        point: &DecisionPoint,
        selected: Option<&str>,
        scores: Option<&Value>,
    ) -> bool {
        let valid = |opt_id: &str| point.options.iter().any(|o| o.option_id == opt_id);
        if let Some(sel) = selected.filter(|s| !s.is_empty()) {
            if !valid(sel) {
                return true;
            }
        }
        if let Some(Value::Object(map)) = scores {
            if map.keys().any(|k| !valid(k)) {
                return true;
            }
        }
        false
    }
}
