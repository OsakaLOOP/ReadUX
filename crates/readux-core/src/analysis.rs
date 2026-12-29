use crate::analysis_engine::AnalysisEngine;
pub use crate::document_session::SessionPushCallback;
use readux_nlp::{
    model::{QueryForm, Register, StageTiming},
    prepare::prepare_text,
    routing::{route_text, RegisterPolicy},
    syntax::SyntaxArtifact,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Instant,
};

#[derive(Debug, Clone)]
pub struct ResourcePaths {
    pub cwj: PathBuf,
    pub csj: PathBuf,
    pub dictionary_sources: PathBuf,
    pub dictionaries: PathBuf,
    pub provider_config: PathBuf,
    pub provider_script: PathBuf,
    pub frozen_store: PathBuf,
    pub extra_frozen_stores: Vec<PathBuf>,
    pub provider_defaults: crate::providers::ProviderSettings,
}

/// 从 `READUX_EXTRA_FROZEN_STORES` 环境变量解析附加只读冻结库路径列表。
pub fn extra_frozen_stores_from_env() -> Vec<PathBuf> {
    std::env::var_os("READUX_EXTRA_FROZEN_STORES")
        .map(|raw| {
            std::env::split_paths(&raw)
                .filter(|path| !path.as_os_str().is_empty())
                .collect()
        })
        .unwrap_or_default()
}

impl ResourcePaths {
    pub fn development(root: &Path) -> Self {
        let data = std::env::var_os("READUX_DATA_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| root.join("data"));
        let dict_sources = if std::env::var_os("READUX_DATA_DIR").is_some() {
            data.join("dict-sources")
        } else {
            let local_dicts = data.join("dict-sources");
            let has_non_starter = std::fs::read_dir(&local_dicts).is_ok_and(|entries| {
                entries.flatten().any(|entry| {
                    let p = entry.path();
                    p.is_file()
                        && p.extension().is_some_and(|ext| ext == "kdict")
                        && p.file_name().is_some_and(|name| name != "starter.kdict")
                })
            });
            if has_non_starter {
                local_dicts
            } else {
                readux_nlp::sources::resolve_dev_resource(
                    root,
                    None,
                    &[
                        "data/dict-sources/daijirin.kdict",
                        "data/dict-sources/shogakukan.kdict",
                    ],
                )
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or(local_dicts)
            }
        };
        let frozen_store = std::env::var_os("READUX_FROZEN_STORE")
            .map(PathBuf::from)
            .unwrap_or_else(|| data.join("frozen-sources.sqlite"));
        let mut extra_frozen_stores = extra_frozen_stores_from_env();
        if !frozen_store.is_file() {
            if let Some(main_root) = readux_nlp::sources::main_worktree_root(root) {
                let main_frozen = main_root.join("data/frozen-sources.sqlite");
                if main_frozen.is_file() && !extra_frozen_stores.contains(&main_frozen) {
                    extra_frozen_stores.push(main_frozen);
                }
            }
        }
        Self {
            cwj: readux_nlp::sources::resolve_dev_resource(
                root,
                Some("READUX_UNIDIC_CWJ"),
                &[
                    "experiments/unidic-source/unidic-cwj-202512.vibrato.dic",
                    "release-resources/nlp/cwj.dic",
                ],
            ),
            csj: readux_nlp::sources::resolve_dev_resource(
                root,
                Some("READUX_UNIDIC_CSJ"),
                &[
                    "experiments/unidic-source/unidic-csj-202512.vibrato.dic",
                    "release-resources/nlp/csj.dic",
                ],
            ),
            dictionary_sources: dict_sources,
            dictionaries: data.join("dicts"),
            provider_config: data.join("providers.local.json"),
            provider_script: root.join("scripts/nlp_provider.py"),
            frozen_store,
            extra_frozen_stores,
            provider_defaults: crate::providers::ProviderSettings::development(root),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(tag = "command", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    Status,
    ProviderStatus,
    CheckProviders,
    ConfigureProviders {
        settings: crate::providers::ProviderSettings,
    },
    SetAnalysisTiming {
        enabled: bool,
    },
    PerformanceStats {
        #[serde(default)]
        clear: bool,
    },
    Enrich {
        analysis_id: String,
    },
    CancelExternal,
    Analyze {
        text: String,
        register: Register,
    },
    AnalyzeRouted {
        text: String,
        policy: RegisterPolicy,
    },
    OpenDocument {
        document_id: Option<String>,
        text: String,
        #[serde(default)]
        policy: RegisterPolicy,
        #[serde(default)]
        initial_offset: usize,
    },
    RequestRange {
        session_id: String,
        text_version: String,
        generation: u64,
        range: [usize; 2],
        after_revision: Option<u64>,
    },
    ContinueDocument {
        session_id: String,
        text_version: String,
        generation: u64,
        after_revision: Option<u64>,
    },
    CancelDocument {
        session_id: String,
        text_version: String,
        generation: u64,
    },
    RetryDocument {
        session_id: String,
        text_version: String,
        generation: u64,
        unit_id: Option<String>,
    },
    CloseDocument {
        session_id: String,
    },
    SyncDocument {
        session_id: String,
    },
    PollDocument {
        session_id: String,
        text_version: String,
        generation: u64,
        after_revision: u64,
    },
    QueryDocument {
        session_id: String,
        text_version: String,
        generation: u64,
        unit_id: String,
        artifact_revision: u64,
        token_id: String,
        #[serde(default)]
        selected_form: Option<String>,
    },
    ListRules,
    PreviewRule {
        session_id: String,
        text_version: String,
        generation: u64,
        unit_id: String,
        artifact_revision: u64,
        rule: readux_nlp::rules::Rule,
    },
    SaveRule {
        rule: readux_nlp::rules::Rule,
    },
    SetRuleEnabled {
        id: String,
        enabled: bool,
    },
    DeleteRule {
        id: String,
    },
    AnalyzeWithArtifacts {
        text: String,
        register: Register,
        artifacts: Vec<SyntaxArtifact>,
        #[serde(default)]
        grammar: Option<readux_nlp::grammar::GrammarArtifact>,
        #[serde(default)]
        expression: Option<readux_nlp::expression::ExpressionArtifact>,
    },
    Query {
        analysis_id: String,
        token_id: String,
        #[serde(default)]
        selected_form: Option<String>,
    },
    QueryCandidate {
        analysis_id: String,
        candidate_id: String,
        #[serde(default)]
        selected_form: Option<String>,
    },
    LookupTargets {
        analysis_id: String,
        range: [usize; 2],
    },
    LookupReport {
        analysis_id: String,
    },
    LookupDocument {
        session_id: String,
        text_version: String,
        generation: u64,
        unit_id: String,
        artifact_revision: u64,
        range: [usize; 2],
    },
    QueryLookupDocument {
        session_id: String,
        text_version: String,
        generation: u64,
        unit_id: String,
        artifact_revision: u64,
        target_id: String,
        #[serde(default)]
        selected_form: Option<String>,
    },
    QueryTarget {
        analysis_id: String,
        target_id: String,
        #[serde(default)]
        selected_form: Option<String>,
    },
    QueryTargetSpec {
        observed_form: String,
        lookup_forms: Vec<QueryForm>,
        #[serde(default)]
        pos: Option<crate::dictionary::model::PosTag>,
        #[serde(default)]
        selected_form: Option<String>,
        #[serde(default)]
        dictionary_order: Vec<String>,
    },
    QueryEntry {
        entry_key: String,
    },
    Search {
        word: String,
    },
    FrozenStatus,
    ListFrozenPacks,
    ImportFrozenSources {
        path: PathBuf,
        #[serde(default)]
        pack_name: Option<String>,
        #[serde(default)]
        origin: Option<String>,
    },
    ExportFrozenSources {
        path: PathBuf,
        #[serde(default)]
        book_id: Option<String>,
        #[serde(default)]
        pack_id: Option<String>,
    },
    DeleteFrozenPack {
        pack_id: String,
    },
    BookFrozenCoverage {
        #[serde(default)]
        book_id: Option<String>,
        text: String,
        #[serde(default)]
        policy: RegisterPolicy,
    },
}

#[derive(Debug, Serialize)]
pub struct Response {
    pub result: Option<Value>,
    pub error: Option<String>,
}

pub struct AnalysisService {
    engine: Arc<AnalysisEngine>,
    sessions: crate::document_session::DocumentSessions,
}

impl AnalysisService {
    pub fn new(paths: ResourcePaths) -> Self {
        let engine = Arc::new(AnalysisEngine::new(paths));
        Self {
            sessions: crate::document_session::DocumentSessions::new(engine.clone()),
            engine,
        }
    }
    pub fn cancellation(&self) -> std::sync::Arc<std::sync::atomic::AtomicU64> {
        self.engine.cancellation.clone()
    }
    pub fn engine(&self) -> &Arc<AnalysisEngine> {
        &self.engine
    }
    pub fn warmup_background(&self) {
        self.engine.warmup_background();
    }
    pub fn subscribe_session(
        &self,
        session_id: &str,
        after_revision: Option<u64>,
        callback: crate::document_session::SessionPushCallback,
    ) -> Result<u64, String> {
        self.sessions
            .subscribe(session_id, after_revision, callback)
    }
    pub fn unsubscribe_session(&self, session_id: &str, token: u64) {
        self.sessions.unsubscribe(session_id, token);
    }
    pub fn dispatch(&self, request: Request) -> Response {
        if matches!(request, Request::CancelExternal) {
            self.engine
                .cancellation
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        let generation = self
            .engine
            .cancellation
            .load(std::sync::atomic::Ordering::Relaxed);
        self.dispatch_at(request, generation)
    }
    pub fn dispatch_at(&self, request: Request, generation: u64) -> Response {
        match self.execute(request, generation) {
            Ok(value) => Response {
                result: Some(value),
                error: None,
            },
            Err(error) => Response {
                result: None,
                error: Some(error),
            },
        }
    }
    fn execute(&self, request: Request, generation: u64) -> Result<Value, String> {
        match request {
            Request::CancelExternal => Ok(json!({"cancelled": true})),
            Request::ProviderStatus => self.engine.external.status(),
            Request::CheckProviders => {
                let result = self.engine.external.check(generation);
                self.sessions.invalidate_sources();
                result
            }
            Request::ConfigureProviders { settings } => {
                let result = self.engine.external.configure(settings);
                if result.is_ok() {
                    self.sessions.invalidate_sources();
                }
                result
            }
            Request::SetAnalysisTiming { enabled } => {
                self.engine.external.set_analysis_timing(enabled)
            }
            Request::PerformanceStats { clear } => {
                serde_json::to_value(self.engine.performance_snapshot(clear))
                    .map_err(|error| error.to_string())
            }
            Request::OpenDocument {
                document_id,
                text,
                policy,
                initial_offset,
            } => self
                .sessions
                .open(document_id, &text, policy, initial_offset),
            Request::RequestRange {
                session_id,
                text_version,
                generation,
                range,
                after_revision,
            } => self.sessions.control(
                &session_id,
                &text_version,
                generation,
                "range",
                Some(range),
                None,
                after_revision,
            ),
            Request::ContinueDocument {
                session_id,
                text_version,
                generation,
                after_revision,
            } => self.sessions.control(
                &session_id,
                &text_version,
                generation,
                "continue",
                None,
                None,
                after_revision,
            ),
            Request::CancelDocument {
                session_id,
                text_version,
                generation,
            } => self.sessions.control(
                &session_id,
                &text_version,
                generation,
                "cancel",
                None,
                None,
                None,
            ),
            Request::RetryDocument {
                session_id,
                text_version,
                generation,
                unit_id,
            } => self.sessions.control(
                &session_id,
                &text_version,
                generation,
                "retry",
                None,
                unit_id.as_deref(),
                None,
            ),
            Request::CloseDocument { session_id } => self.sessions.close(&session_id),
            Request::SyncDocument { session_id } => self.sessions.snapshot(&session_id),
            Request::PollDocument {
                session_id,
                text_version,
                generation,
                after_revision,
            } => self
                .sessions
                .poll(&session_id, &text_version, generation, after_revision),
            Request::QueryDocument {
                session_id,
                text_version,
                generation,
                unit_id,
                artifact_revision,
                token_id,
                selected_form,
            } => {
                let document = self.sessions.document(
                    &session_id,
                    &text_version,
                    generation,
                    &unit_id,
                    artifact_revision,
                )?;
                let token = document
                    .morphemes
                    .iter()
                    .find(|token| token.id == token_id)
                    .ok_or("词引用无效")?;
                let mut result = self.engine.query(
                    Some(document.id.clone()),
                    Some(token),
                    &token.query_forms,
                    selected_form.as_deref(),
                )?;
                result["target"] = json!({"session_id": session_id, "text_version": text_version, "generation": generation, "unit_id": unit_id, "artifact_revision": artifact_revision, "token_id": token_id});
                Ok(result)
            }
            Request::ListRules => serde_json::to_value(self.engine.rules.snapshot())
                .map_err(|error| error.to_string()),
            Request::PreviewRule {
                session_id,
                text_version,
                generation,
                unit_id,
                artifact_revision,
                rule,
            } => {
                rule.validate()?;
                let document = self.sessions.document(
                    &session_id,
                    &text_version,
                    generation,
                    &unit_id,
                    artifact_revision,
                )?;
                let matches = crate::language_analysis::preview(&document, &rule)?;
                Ok(json!({"rule": rule, "matches": matches}))
            }
            Request::SaveRule { rule } => {
                let snapshot = self.engine.save_rule(rule)?;
                self.sessions.refresh_language()?;
                serde_json::to_value(snapshot).map_err(|error| error.to_string())
            }
            Request::SetRuleEnabled { id, enabled } => {
                let snapshot = self.engine.set_rule_enabled(&id, enabled)?;
                self.sessions.refresh_language()?;
                serde_json::to_value(snapshot).map_err(|error| error.to_string())
            }
            Request::DeleteRule { id } => {
                let snapshot = self.engine.delete_rule(&id)?;
                self.sessions.refresh_language()?;
                serde_json::to_value(snapshot).map_err(|error| error.to_string())
            }
            Request::Enrich { analysis_id } => {
                let document = self.engine.document(&analysis_id)?;
                let (document, providers) = self.engine.enrich(&document, generation)?;
                Ok(json!({"document": document.as_ref(), "providers": providers}))
            }
            Request::Status => Ok(self.engine.status()),
            Request::Analyze { text, register } => {
                self.analyze_document(text, register.into(), &[], None, None)
            }
            Request::AnalyzeRouted { text, policy } => {
                self.analyze_document(text, policy, &[], None, None)
            }
            Request::AnalyzeWithArtifacts {
                text,
                register,
                artifacts,
                grammar,
                expression,
            } => self.analyze_document(text, register.into(), &artifacts, grammar, expression),
            Request::Query {
                analysis_id,
                token_id,
                selected_form,
            } => {
                let document = self.engine.document(&analysis_id)?;
                let token = document
                    .morphemes
                    .iter()
                    .find(|t| t.id == token_id)
                    .cloned()
                    .ok_or("词引用无效")?;
                self.engine.query(
                    Some(analysis_id),
                    Some(&token),
                    &token.query_forms,
                    selected_form.as_deref(),
                )
            }
            Request::QueryCandidate {
                analysis_id,
                candidate_id,
                selected_form,
            } => {
                let candidate = self
                    .engine
                    .document(&analysis_id)?
                    .dictionary_candidates
                    .candidates
                    .iter()
                    .find(|candidate| candidate.id == candidate_id)
                    .cloned()
                    .ok_or("词典候选引用无效")?;
                let mut result = self.engine.query(
                    Some(analysis_id.clone()),
                    None,
                    &candidate.query_forms,
                    selected_form.as_deref(),
                )?;
                result["target"] = json!({"analysis_id":analysis_id,"candidate_id":candidate.id,"source_id":candidate.source_id,
                    "char_range":candidate.char_range,"members":candidate.morpheme_indices});
                let matched = result["groups"].as_array().is_some_and(|groups| {
                    groups.iter().any(|g| g["total"].as_u64().unwrap_or(0) > 0)
                });
                result["dictionary_status"] = json!(if matched { "matched" } else { "no_match" });
                Ok(result)
            }
            Request::LookupTargets { analysis_id, range } => {
                let document = self.engine.document(&analysis_id)?;
                self.engine.lookup_targets(&document, range)
            }
            Request::LookupReport { analysis_id } => self
                .engine
                .lookup_report(self.engine.document(&analysis_id)?.as_ref()),
            Request::LookupDocument {
                session_id,
                text_version,
                generation,
                unit_id,
                artifact_revision,
                range,
            } => {
                let document = self.sessions.document(
                    &session_id,
                    &text_version,
                    generation,
                    &unit_id,
                    artifact_revision,
                )?;
                let mut result = self.engine.lookup_targets(&document, range)?;
                result["target"] = json!({"session_id": session_id, "text_version": text_version, "generation": generation, "unit_id": unit_id, "artifact_revision": artifact_revision});
                Ok(result)
            }
            Request::QueryLookupDocument {
                session_id,
                text_version,
                generation,
                unit_id,
                artifact_revision,
                target_id,
                selected_form,
            } => {
                let group = match self.sessions.lookup_access(
                    &session_id,
                    &text_version,
                    generation,
                    &unit_id,
                    artifact_revision,
                )? {
                    crate::document_session::LookupAccess::Ready(group) => group,
                    crate::document_session::LookupAccess::ReloadFromCache { plan, index } => {
                        let (prepared, routing) = plan.unit_input(index);
                        let unit = &plan.units[index];
                        let range = [
                            unit.anchor.char_range[0] - unit.context_range[0],
                            unit.anchor.char_range[1] - unit.context_range[0],
                        ];
                        self.engine
                            .load_cached_lookup_group(&prepared, &routing, range)?
                            .ok_or_else(|| "正文范围已释放，请重新请求该范围".to_string())?
                    }
                };
                let mut result =
                    self.engine
                        .query_indexed_group(&group, &target_id, selected_form.as_deref())?;
                result["target"] = json!({"session_id": session_id, "text_version": text_version, "generation": generation, "unit_id": unit_id, "artifact_revision": artifact_revision, "target_id": target_id});
                Ok(result)
            }
            Request::QueryTarget {
                analysis_id,
                target_id,
                selected_form,
            } => {
                let document = self.engine.document(&analysis_id)?;
                self.engine
                    .query_target(&document, &target_id, selected_form.as_deref())
            }
            Request::QueryTargetSpec {
                observed_form,
                lookup_forms,
                pos,
                selected_form,
                dictionary_order,
            } => {
                let spec = crate::dictionary::targets::LookupQuerySpec {
                    observed_form,
                    lookup_forms,
                    pos,
                };
                self.engine.query_target_spec(
                    &spec,
                    selected_form.as_deref(),
                    &dictionary_order,
                )
            }
            Request::QueryEntry { entry_key } => self.engine.query_entry(&entry_key),
            Request::Search { word } => {
                let word = word.trim();
                if word.is_empty() || word.chars().count() > 100 {
                    return Err("查询词应为 1 至 100 字符".into());
                }
                let forms = [QueryForm {
                    kind: "search".into(),
                    form: word.into(),
                    reading: None,
                    reading_field: None,
                }];
                self.engine.query(None, None, &forms, None)
            }
            Request::FrozenStatus => serde_json::to_value(self.engine.frozen.stats()?)
                .map_err(|error| error.to_string()),
            Request::ListFrozenPacks => serde_json::to_value(self.engine.frozen.list_packs()?)
                .map_err(|error| error.to_string()),
            Request::ImportFrozenSources {
                path,
                pack_name,
                origin,
            } => {
                let report = self.engine.frozen.import_jsonl_gz(
                    &path,
                    pack_name.as_deref(),
                    origin.as_deref(),
                )?;
                self.sessions.invalidate_sources();
                serde_json::to_value(report).map_err(|error| error.to_string())
            }
            Request::ExportFrozenSources {
                path,
                book_id,
                pack_id,
            } => {
                let report = self.engine.frozen.export_jsonl_gz(
                    &path,
                    book_id.as_deref(),
                    pack_id.as_deref(),
                )?;
                serde_json::to_value(report).map_err(|error| error.to_string())
            }
            Request::DeleteFrozenPack { pack_id } => {
                let deleted = self.engine.frozen.delete_pack(&pack_id)?;
                if deleted {
                    self.sessions.invalidate_sources();
                }
                Ok(json!({"deleted": deleted, "pack_id": pack_id}))
            }
            Request::BookFrozenCoverage {
                book_id,
                text,
                policy,
            } => {
                let plan = crate::document_plan::DocumentPlan::new(book_id.clone(), &text, policy);
                let preferred = self
                    .engine
                    .external
                    .settings()
                    .map(|s| s.preferred_models)
                    .unwrap_or_default();
                let coverage =
                    self.engine
                        .frozen
                        .coverage(book_id.as_deref(), &plan, &preferred)?;
                serde_json::to_value(coverage).map_err(|error| error.to_string())
            }
        }
    }

    fn analyze_document(
        &self,
        text: String,
        policy: RegisterPolicy,
        artifacts: &[SyntaxArtifact],
        grammar: Option<readux_nlp::grammar::GrammarArtifact>,
        expression: Option<readux_nlp::expression::ExpressionArtifact>,
    ) -> Result<Value, String> {
        if text.chars().count() > 20000 {
            return Err("单次分析支持 20,000 字符，长文档请使用文档会话".into());
        }
        if text.trim().is_empty() {
            return Err("请输入日文正文".into());
        }
        let mut stage_timings = Vec::new();
        let prepare_started = Instant::now();
        let prepared = prepare_text(&text);
        stage_timings.push(StageTiming::new("prepare", prepare_started));
        let routing_started = Instant::now();
        let routing = route_text(&prepared.text, policy);
        stage_timings.push(StageTiming::new("routing", routing_started));
        let document = self.engine.analyze(
            &prepared,
            routing,
            artifacts,
            grammar,
            expression,
            stage_timings,
        )?;
        serde_json::to_value(document.as_ref()).map_err(|e| e.to_string())
    }
}
