use flate2::{write::GzEncoder, Compression};
use readux_annotation as annotation;
use readux_construction::{construction, model::UnifiedDocument};
use readux_core::{
    analysis::{AnalysisService, Request, ResourcePaths, Response},
    document_plan::DocumentPlan,
    frozen_sources::{routing_digest, SourcePolicy},
    library::ReaderLibrary,
    reader_markdown::compile_analysis_text,
};
use readux_nlp::{model::Register, routing::RegisterPolicy};
use serde_json::json;
use std::{
    collections::{BTreeMap, HashSet},
    fs::{self, File},
    io::{self, BufRead, BufWriter, Write},
    path::PathBuf,
    time::Instant,
};

fn default_library_dir() -> PathBuf {
    if let Some(override_dir) = std::env::var_os("READUX_LIBRARY_DIR") {
        return PathBuf::from(override_dir);
    }
    if let Some(user_profile) = std::env::var_os("USERPROFILE") {
        return PathBuf::from(user_profile).join("Documents/ReadUX Library");
    }
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home).join("Documents/ReadUX Library");
    }
    PathBuf::from("ReadUX Library")
}

fn parse_policy(value: &str) -> Result<RegisterPolicy, String> {
    match value {
        "auto" => Ok(RegisterPolicy::Auto),
        "cwj" => Ok(RegisterPolicy::Cwj),
        "csj" => Ok(RegisterPolicy::Csj),
        other => Err(format!("不支持的语域策略：{other}（预期 auto|cwj|csj）")),
    }
}

fn next_arg(args: &[String], index: &mut usize, flag: &str) -> Result<String, String> {
    *index += 1;
    args.get(*index)
        .cloned()
        .ok_or_else(|| format!("参数 {flag} 缺少值"))
}

fn default_annotations_db() -> PathBuf {
    if let Some(data_dir) = std::env::var_os("READUX_DATA_DIR") {
        return PathBuf::from(data_dir).join("annotations.sqlite");
    }
    #[cfg(target_os = "windows")]
    if let Some(appdata) = std::env::var_os("APPDATA") {
        let p = PathBuf::from(appdata).join("com.readux.app/annotations.sqlite");
        if p.is_file() {
            return p;
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        if let Some(xdg) = std::env::var_os("XDG_DATA_HOME") {
            let p = PathBuf::from(xdg).join("com.readux.app/annotations.sqlite");
            if p.is_file() {
                return p;
            }
        }
        if let Some(home) = std::env::var_os("HOME") {
            let p = PathBuf::from(home).join(".local/share/com.readux.app/annotations.sqlite");
            if p.is_file() {
                return p;
            }
        }
    }
    PathBuf::from("data/annotations.sqlite")
}

struct CoreAnalyzer<'a>(&'a AnalysisService);

impl annotation::AnnotationAnalyzer for CoreAnalyzer<'_> {
    fn cancellation_generation(&self) -> u64 {
        self.0
            .cancellation()
            .load(std::sync::atomic::Ordering::Relaxed)
    }

    fn analyze_l9_for_annotation(
        &self,
        prepared: &readux_nlp::prepare::PreparedText,
        routing: &readux_nlp::model::RegisterRouting,
        generation: u64,
        bypass_layer_b1: bool,
    ) -> Result<annotation::AnnotationL9Output, String> {
        let out = self.0.engine().analyze_l9_for_annotation(
            prepared,
            routing,
            generation,
            bypass_layer_b1,
        )?;
        Ok(annotation::AnnotationL9Output {
            text: out.text,
            sentence_starts: out.sentence_starts,
            construction: out.construction,
            disambiguation: out.disambiguation,
            has_external_sources: out.has_external_sources,
            hit_layer_b1: out.hit_layer_b1,
        })
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("migrate-annotations") {
        let mut db_path: Option<PathBuf> = None;
        let mut book_filter: Option<String> = None;
        let mut idx = 1;
        while idx < args.len() {
            match args[idx].as_str() {
                "--db" => db_path = Some(PathBuf::from(next_arg(&args, &mut idx, "--db")?)),
                "--book" => book_filter = Some(next_arg(&args, &mut idx, "--book")?),
                other => {
                    return Err(format!(
                        "未知参数 {other}；用法：readux-nlp migrate-annotations [--db <path>] [--book <id>]"
                    )
                    .into());
                }
            }
            idx += 1;
        }
        let path = db_path.unwrap_or_else(default_annotations_db);
        if !path.is_file() {
            return Err(format!("找不到标注数据库：{}", path.display()).into());
        }
        let work = annotation::Workspace::new(path.clone());
        let mut report = work.migrate_current_catalog(book_filter.as_deref())?;
        report["db"] = json!(path.to_string_lossy());
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }
    if args.first().map(String::as_str) == Some("pack-kmeta") {
        let mut input_path: Option<PathBuf> = None;
        let mut output_path: Option<PathBuf> = None;
        let mut kmeta_out: Option<PathBuf> = None;
        let mut in_place = false;
        let mut idx = 1;
        while idx < args.len() {
            match args[idx].as_str() {
                "--in-place" => in_place = true,
                "--out" => output_path = Some(PathBuf::from(next_arg(&args, &mut idx, "--out")?)),
                "--kmeta-out" => {
                    kmeta_out = Some(PathBuf::from(next_arg(&args, &mut idx, "--kmeta-out")?))
                }
                other if !other.starts_with("--") && input_path.is_none() => {
                    input_path = Some(PathBuf::from(other));
                }
                other => {
                    return Err(format!(
                        "未知参数 {other}；用法：readux-nlp pack-kmeta <input.kdict> [--in-place | --out <output.kdict>] [--kmeta-out <path.kmeta.bin>]"
                    )
                    .into());
                }
            }
            idx += 1;
        }
        let input = input_path.ok_or("缺少输入 .kdict 文件路径")?;
        let target = if let Some(out) = output_path {
            out
        } else if in_place {
            input.clone()
        } else {
            return Err("须指定 --in-place 或 --out <output.kdict>".into());
        };
        let started = Instant::now();
        let tmp_path = target.with_extension(format!("kdict.{}.tmp", std::process::id()));
        let mut reader = io::BufReader::new(File::open(&input)?);
        let mut writer = BufWriter::new(File::create(&tmp_path)?);
        let meta = readux_core::dictionary::kdict::write_kdict_v2_with_kmeta(&mut reader, &mut writer)?;
        drop(writer);
        drop(reader);
        if target.exists() {
            fs::remove_file(&target)?;
        }
        fs::rename(&tmp_path, &target)?;
        if let Some(meta_path) = kmeta_out.as_deref() {
            meta.save_to_file(meta_path)?;
        }
        let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
        let out_size = fs::metadata(&target)?.len();
        println!(
            "{}",
            serde_json::to_string_pretty(&json!({
                "input": input.to_string_lossy(),
                "output": target.to_string_lossy(),
                "kmeta_out": kmeta_out.map(|p| p.to_string_lossy().to_string()),
                "bundle_id": meta.bundle_id,
                "key_count": meta.key_count(),
                "slot_count": meta.slot_count(),
                "estimated_bytes": meta.estimated_bytes(),
                "output_bytes": out_size,
                "elapsed_ms": (elapsed_ms * 10.0).round() / 10.0,
            }))?
        );
        return Ok(());
    }
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let service = AnalysisService::new(ResourcePaths::development(&root));
    match args.first().map(String::as_str) {
        Some("stdio") => {
            service.warmup_background();
            let mut output = io::BufWriter::new(io::stdout().lock());
            let cancellation = service.cancellation();
            let (sender, receiver) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                for line in io::stdin().lock().lines() {
                    let request = line.map_err(|e| e.to_string()).and_then(|line| {
                        serde_json::from_str::<Request>(&line).map_err(|e| e.to_string())
                    });
                    if matches!(request, Ok(Request::CancelExternal)) {
                        cancellation.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    }
                    let generation = cancellation.load(std::sync::atomic::Ordering::Relaxed);
                    if sender.send((request, generation)).is_err() {
                        break;
                    }
                }
            });
            for (request, generation) in receiver {
                let response = match request {
                    Ok(request) => service.dispatch_at(request, generation),
                    Err(error) => Response {
                        result: None,
                        error: Some(error.to_string()),
                    },
                };
                serde_json::to_writer(&mut output, &response)?;
                writeln!(output)?;
                output.flush()?;
            }
        }
        Some("decisions") => {
            let mut output = io::BufWriter::new(io::stdout().lock());
            for line in io::stdin().lock().lines() {
                let text = line?;
                if text.trim().is_empty() { continue; }
                let prepared = readux_nlp::prepare::prepare_text(&text);
                let routing = readux_nlp::routing::select_register(&prepared.text, Register::Cwj);
                let doc = if args.iter().any(|a| a == "--ginza") {
                    service.engine().analyze_complete(&prepared, routing, [0, prepared.text.chars().count()], 0)?.0
                } else {
                    service.engine().analyze(&prepared, routing, &[], None, None, vec![])?
                };
                serde_json::to_writer(&mut output, &doc.disambiguation)?;
                writeln!(output)?;
            }
        }
        Some("inspect") => {
            let register = if args.get(1).map(String::as_str) == Some("csj") {
                Register::Csj
            } else {
                Register::Cwj
            };
            let text = args
                .get(2)
                .ok_or("用法：readux-nlp inspect cwj|csj 文本")?
                .clone();
            let response = service.dispatch(Request::Analyze { text, register });
            if let Some(error) = response.error {
                return Err(error.into());
            }
            println!("{}", serde_json::to_string_pretty(&response.result)?);
        }
        Some("repl") => {
            eprintln!("输入日文正文，空行退出。");
            for line in io::stdin().lock().lines() {
                let text = line?;
                if text.is_empty() {
                    break;
                }
                println!(
                    "{}",
                    serde_json::to_string(&service.dispatch(Request::Analyze {
                        text,
                        register: Register::Cwj
                    }))?
                );
            }
        }
        Some("import-book") => {
            let mut path: Option<PathBuf> = None;
            let mut library_dir = default_library_dir();
            let mut title: Option<String> = None;
            let mut author: Option<String> = None;
            let mut tags: Vec<String> = Vec::new();
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--library" => library_dir = PathBuf::from(next_arg(&args, &mut i, "--library")?),
                    "--title" => title = Some(next_arg(&args, &mut i, "--title")?),
                    "--author" => author = Some(next_arg(&args, &mut i, "--author")?),
                    "--tag" => tags.push(next_arg(&args, &mut i, "--tag")?),
                    value if !value.starts_with('-') && path.is_none() => {
                        path = Some(PathBuf::from(value));
                    }
                    other => return Err(format!("未知参数：{other}").into()),
                }
                i += 1;
            }
            let path = path.ok_or("用法：readux-nlp import-book <path.epub|.mobi|.azw3|.azw|.prc|.fb2|.html|.md|.txt> [--library dir] [--title t] [--author a] [--tag tag]")?;
            let library = ReaderLibrary::open(&library_dir)?;
            let ext = path
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let book = if matches!(ext.as_str(), "md" | "markdown" | "txt")
                && (title.is_some() || author.is_some())
            {
                library.import_markdown(&path, title.as_deref(), author.as_deref(), &tags)?
            } else {
                let imported = library.import_book(&path)?;
                if !tags.is_empty() {
                    library.update_organization(
                        &imported.summary.id,
                        imported.summary.accent_color.as_deref(),
                        &tags,
                    )?;
                    library.open_book(&imported.summary.id)?
                } else {
                    imported
                }
            };
            println!("{}", serde_json::to_string_pretty(&book.summary)?);
        }
        Some("prepare-units") => {
            let mut output_path: Option<PathBuf> = None;
            let mut library_dir = default_library_dir();
            let mut book_ids: Vec<String> = Vec::new();
            let mut all_books = false;
            let mut input_files: Vec<PathBuf> = Vec::new();
            let mut policy = RegisterPolicy::Auto;
            let mut freeze_unidic = false;
            let mut skip_existing_external = false;
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--output" => output_path = Some(PathBuf::from(next_arg(&args, &mut i, "--output")?)),
                    "--library" => library_dir = PathBuf::from(next_arg(&args, &mut i, "--library")?),
                    "--book-id" => book_ids.push(next_arg(&args, &mut i, "--book-id")?),
                    "--all" => all_books = true,
                    "--input" => input_files.push(PathBuf::from(next_arg(&args, &mut i, "--input")?)),
                    "--policy" => policy = parse_policy(&next_arg(&args, &mut i, "--policy")?)?,
                    "--freeze-unidic" => freeze_unidic = true,
                    "--skip-existing-external" => skip_existing_external = true,
                    other => return Err(format!("未知参数：{other}").into()),
                }
                i += 1;
            }
            let output_path = output_path.ok_or("用法：readux-nlp prepare-units --output <units.jsonl.gz> [--library dir] [--book-id id | --all] [--input file] [--freeze-unidic] [--skip-existing-external]")?;
            if let Some(parent) = output_path.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut docs: Vec<(String, String, String)> = Vec::new();
            if all_books || !book_ids.is_empty() {
                let library = ReaderLibrary::open(&library_dir)?;
                let ids: Vec<String> = if all_books {
                    library.list_books()?.into_iter().map(|b| b.id).collect()
                } else {
                    book_ids
                };
                for bid in ids {
                    let book = library.open_book(&bid)?;
                    let analysis_text = compile_analysis_text(&book.markdown);
                    docs.push((book.summary.id, book.summary.title, analysis_text));
                }
            }
            for file in input_files {
                let raw = fs::read_to_string(&file)?;
                let analysis_text = compile_analysis_text(&raw);
                let stem = file
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("file")
                    .to_string();
                docs.push((format!("file:{stem}"), stem, analysis_text));
            }
            if docs.is_empty() {
                return Err("未指定任何书籍或输入文件（请使用 --all、--book-id 或 --input）".into());
            }

            let file = File::create(&output_path)?;
            let use_gzip = output_path.extension().and_then(|s| s.to_str()) == Some("gz");
            let mut writer: Box<dyn Write> = if use_gzip {
                Box::new(BufWriter::new(GzEncoder::new(file, Compression::default())))
            } else {
                Box::new(BufWriter::new(file))
            };
            let engine = service.engine();
            let preferred = engine
                .external
                .settings()
                .map(|s| s.preferred_models)
                .unwrap_or_default();

            let mut seen_hashes = HashSet::new();
            let mut total_units = 0usize;
            let mut exported_units = 0usize;
            let mut skipped_existing = 0usize;
            let mut unidic_frozen = 0usize;
            let mut unidic_hits = 0usize;

            for (book_id, title, analysis_text) in &docs {
                if analysis_text.trim().is_empty() {
                    continue;
                }
                let plan = DocumentPlan::new(Some(book_id.clone()), analysis_text, policy);
                let mut registered = Vec::with_capacity(plan.units.len());
                let mut pending_unidic = Vec::new();
                for (unit_index, unit) in plan.units.iter().enumerate() {
                    total_units += 1;
                    let (prepared, routing) = plan.unit_input(unit_index);
                    let r_digest = routing_digest(&routing)?;
                    let text_sha256 = prepared.mapping.text_sha256.clone();
                    registered.push((unit.id.clone(), unit_index, text_sha256.clone(), r_digest.clone()));

                    if freeze_unidic {
                        if engine
                            .frozen
                            .unidic_identity(&text_sha256, &r_digest)?
                            .is_some()
                        {
                            unidic_hits += 1;
                        } else {
                            let source = engine.analyze_unidic_raw(&prepared, &routing)?;
                            pending_unidic.push((prepared.clone(), routing.clone(), source));
                            unidic_frozen += 1;
                        }
                    }

                    if !seen_hashes.insert(text_sha256.clone()) {
                        continue;
                    }
                    if skip_existing_external
                        && engine
                            .frozen
                            .external_identity(&text_sha256, "ginza", &preferred)?
                            .is_some()
                    {
                        skipped_existing += 1;
                        continue;
                    }
                    let line = json!({
                        "kind": "unit",
                        "book_id": book_id,
                        "book_title": title,
                        "unit_id": unit.id,
                        "unit_index": unit_index,
                        "text_sha256": text_sha256,
                        "text_characters": prepared.text.chars().count(),
                        "text": prepared.text,
                    });
                    writeln!(writer, "{line}")?;
                    exported_units += 1;
                }
                if !pending_unidic.is_empty() {
                    let refs: Vec<_> = pending_unidic
                        .iter()
                        .map(|(p, r, s)| (p, r, s))
                        .collect();
                    engine.frozen.put_unidic_batch(&refs, None)?;
                }
                engine
                    .frozen
                    .register_book_units(book_id, &plan.text_version, &registered, None)?;
                let book_meta = json!({
                    "kind": "book_meta",
                    "book_id": book_id,
                    "title": title,
                    "text_version": plan.text_version,
                    "unit_count": plan.units.len(),
                });
                writeln!(writer, "{book_meta}")?;
            }
            writer.flush()?;
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "books": docs.len(),
                    "total_units": total_units,
                    "unique_texts_exported": exported_units,
                    "skipped_existing_external": skipped_existing,
                    "unidic_frozen_new": unidic_frozen,
                    "unidic_frozen_reused": unidic_hits,
                    "output": output_path,
                }))?
            );
        }
        Some("import-frozen") => {
            let mut path: Option<PathBuf> = None;
            let mut pack_name: Option<String> = None;
            let mut origin: Option<String> = None;
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--pack-name" => pack_name = Some(next_arg(&args, &mut i, "--pack-name")?),
                    "--origin" => origin = Some(next_arg(&args, &mut i, "--origin")?),
                    value if !value.starts_with('-') && path.is_none() => {
                        path = Some(PathBuf::from(value));
                    }
                    other => return Err(format!("未知参数：{other}").into()),
                }
                i += 1;
            }
            let path = path.ok_or("用法：readux-nlp import-frozen <bundle.jsonl[.gz]> [--pack-name name] [--origin origin]")?;
            let report = service.engine().frozen.import_jsonl_gz(
                &path,
                pack_name.as_deref(),
                origin.as_deref(),
            )?;
            println!("{}", serde_json::to_string_pretty(&report)?);
        }
        Some("export-frozen") => {
            let mut path: Option<PathBuf> = None;
            let mut book_id: Option<String> = None;
            let mut pack_id: Option<String> = None;
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--book-id" => book_id = Some(next_arg(&args, &mut i, "--book-id")?),
                    "--pack-id" => pack_id = Some(next_arg(&args, &mut i, "--pack-id")?),
                    value if !value.starts_with('-') && path.is_none() => {
                        path = Some(PathBuf::from(value));
                    }
                    other => return Err(format!("未知参数：{other}").into()),
                }
                i += 1;
            }
            let path = path.ok_or("用法：readux-nlp export-frozen <bundle.jsonl[.gz]> [--book-id id] [--pack-id id]")?;
            let report = service.engine().frozen.export_jsonl_gz(
                &path,
                book_id.as_deref(),
                pack_id.as_deref(),
            )?;
            println!("{}", serde_json::to_string_pretty(&report)?);
        }
        Some("frozen-status") => {
            let mut book_id: Option<String> = None;
            let mut library_dir = default_library_dir();
            let mut policy = RegisterPolicy::Auto;
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--book-id" => book_id = Some(next_arg(&args, &mut i, "--book-id")?),
                    "--library" => library_dir = PathBuf::from(next_arg(&args, &mut i, "--library")?),
                    "--policy" => policy = parse_policy(&next_arg(&args, &mut i, "--policy")?)?,
                    other => return Err(format!("未知参数：{other}").into()),
                }
                i += 1;
            }
            let stats = service.engine().frozen.stats()?;
            let packs = service.engine().frozen.list_packs()?;
            let coverage = if let Some(bid) = book_id.as_deref() {
                let library = ReaderLibrary::open(&library_dir)?;
                let book = library.open_book(bid)?;
                let analysis_text = compile_analysis_text(&book.markdown);
                let plan = DocumentPlan::new(Some(bid.to_string()), &analysis_text, policy);
                let preferred = service
                    .engine()
                    .external
                    .settings()
                    .map(|s| s.preferred_models)
                    .unwrap_or_default();
                Some(service.engine().frozen.coverage(Some(bid), &plan, &preferred)?)
            } else {
                None
            };
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "stats": stats,
                    "packs": packs,
                    "coverage": coverage,
                }))?
            );
        }
        Some("delete-pack") => {
            let pack_id = args.get(1).ok_or("用法：readux-nlp delete-pack <pack_id>")?;
            let deleted = service.engine().frozen.delete_pack(pack_id)?;
            println!("{}", serde_json::to_string_pretty(&json!({"deleted": deleted, "pack_id": pack_id}))?);
        }
        Some("analyze-book") => {
            let mut book_id: Option<String> = None;
            let mut library_dir = default_library_dir();
            let mut policy = RegisterPolicy::Auto;
            let mut frozen_only = false;
            let mut max_units: Option<usize> = None;
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--book-id" => book_id = Some(next_arg(&args, &mut i, "--book-id")?),
                    "--library" => library_dir = PathBuf::from(next_arg(&args, &mut i, "--library")?),
                    "--policy" => policy = parse_policy(&next_arg(&args, &mut i, "--policy")?)?,
                    "--frozen-only" => frozen_only = true,
                    "--max-units" => max_units = Some(next_arg(&args, &mut i, "--max-units")?.parse()?),
                    other => return Err(format!("未知参数：{other}").into()),
                }
                i += 1;
            }
            let book_id = book_id.ok_or("用法：readux-nlp analyze-book --book-id <id> [--library dir] [--frozen-only] [--max-units N]")?;
            let library = ReaderLibrary::open(&library_dir)?;
            let book = library.open_book(&book_id)?;
            let analysis_text = compile_analysis_text(&book.markdown);
            let plan = DocumentPlan::new(Some(book_id.clone()), &analysis_text, policy);
            let source_policy = if frozen_only {
                SourcePolicy::FrozenOnly
            } else {
                SourcePolicy::PreferFrozen
            };
            let engine = service.engine();
            let generation = service.cancellation().load(std::sync::atomic::Ordering::Relaxed);
            let started = Instant::now();
            let target_count = max_units.unwrap_or(plan.units.len()).min(plan.units.len());
            let mut cache_hits = 0usize;
            let mut computed = 0usize;
            let mut unidic_frozen_units = 0usize;
            let mut ginza_frozen_units = 0usize;
            let mut total_chars = 0usize;
            let mut stage_totals_ms: BTreeMap<String, f64> = BTreeMap::new();
            let mut unit_complete_ms: Vec<f64> = Vec::new();
            let worker_count = std::thread::available_parallelism()
                .map(|n| n.get().clamp(1, 4))
                .unwrap_or(2)
                .min(target_count.max(1));
            let next_index = std::sync::atomic::AtomicUsize::new(0);
            let mut results: Vec<Result<(usize, UnifiedDocument, Vec<serde_json::Value>, bool), String>> =
                Vec::with_capacity(target_count);
            if worker_count <= 1 {
                for (index, unit) in plan.units.iter().take(target_count).enumerate() {
                    let (prepared, routing) = plan.unit_input(index);
                    let chars = prepared.text.chars().count();
                    let range = [
                        unit.anchor.char_range[0] - unit.context_range[0],
                        unit.anchor.char_range[1] - unit.context_range[0],
                    ];
                    let res = engine
                        .analyze_complete_with_policy(&prepared, routing, range, generation, source_policy)
                        .map(|(doc, _lookup, providers, _timing, cache_hit)| {
                            (chars, (*doc).clone(), providers, cache_hit)
                        });
                    results.push(res);
                }
            } else {
                let collected = std::sync::Mutex::new(Vec::with_capacity(target_count));
                std::thread::scope(|scope| {
                    for _ in 0..worker_count {
                        scope.spawn(|| loop {
                            let index = next_index.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            if index >= target_count {
                                break;
                            }
                            let unit = &plan.units[index];
                            let (prepared, routing) = plan.unit_input(index);
                            let chars = prepared.text.chars().count();
                            let range = [
                                unit.anchor.char_range[0] - unit.context_range[0],
                                unit.anchor.char_range[1] - unit.context_range[0],
                            ];
                            let res = engine
                                .analyze_complete_with_policy(
                                    &prepared,
                                    routing,
                                    range,
                                    generation,
                                    source_policy,
                                )
                                .map(|(doc, _lookup, providers, _timing, cache_hit)| {
                                    (chars, (*doc).clone(), providers, cache_hit)
                                });
                            collected.lock().unwrap().push(res);
                        });
                    }
                });
                results = collected.into_inner().unwrap();
            }
            for item in results {
                let (chars, doc, providers, cache_hit) = item?;
                total_chars += chars;
                if cache_hit {
                    cache_hits += 1;
                } else {
                    computed += 1;
                    if doc.stage_timings.iter().any(|s| s.stage == "unidic.frozen") {
                        unidic_frozen_units += 1;
                    }
                    if providers.iter().any(|p| p["frozen"] == true) {
                        ginza_frozen_units += 1;
                    }
                    for s in &doc.stage_timings {
                        *stage_totals_ms.entry(s.stage.clone()).or_insert(0.0) += s.elapsed_ms;
                    }
                    unit_complete_ms.push(doc.elapsed_ms);
                }
            }
            unit_complete_ms.sort_by(|a, b| a.total_cmp(b));
            let p50_ms = unit_complete_ms.get(unit_complete_ms.len() / 2).copied().unwrap_or(0.0);
            let p95_ms = unit_complete_ms
                .get((unit_complete_ms.len() * 95) / 100)
                .copied()
                .unwrap_or(0.0);
            let wall_ms = started.elapsed().as_secs_f64() * 1000.0;
            let wall_sec = (wall_ms / 1000.0).max(1e-6);
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "book_id": book_id,
                    "title": book.summary.title,
                    "source_policy": source_policy,
                    "units_processed": target_count,
                    "total_units": plan.units.len(),
                    "total_chars": total_chars,
                    "complete_cache_hits": cache_hits,
                    "in_app_computed": computed,
                    "unidic_frozen_inherited": unidic_frozen_units,
                    "ginza_frozen_inherited": ginza_frozen_units,
                    "stage_totals_ms": stage_totals_ms,
                    "unit_p50_ms": p50_ms,
                    "unit_p95_ms": p95_ms,
                    "chars_per_second": (total_chars as f64 / wall_sec).round(),
                    "units_per_second": ((target_count as f64 / wall_sec) * 100.0).round() / 100.0,
                    "elapsed_ms": wall_ms,
                }))?
            );
        }
        Some("bench-stream") => {
            let mut url: Option<String> = None;
            let mut book_id: Option<String> = None;
            let mut library_dir = default_library_dir();
            let mut policy = RegisterPolicy::Auto;
            let mut max_units: Option<usize> = None;
            let mut channel_cap: usize = 16;
            let mut workers: usize = 4;
            let mut index = 1;
            while index < args.len() {
                match args[index].as_str() {
                    "--url" => url = Some(next_arg(&args, &mut index, "--url")?),
                    "--book-id" => book_id = Some(next_arg(&args, &mut index, "--book-id")?),
                    "--library-dir" => {
                        library_dir = PathBuf::from(next_arg(&args, &mut index, "--library-dir")?)
                    }
                    "--policy" => policy = parse_policy(&next_arg(&args, &mut index, "--policy")?)?,
                    "--max-units" => {
                        max_units = Some(
                            next_arg(&args, &mut index, "--max-units")?
                                .parse()
                                .map_err(|_| "--max-units 必须是非负整数")?,
                        );
                    }
                    "--channel-cap" => {
                        channel_cap = next_arg(&args, &mut index, "--channel-cap")?
                            .parse()
                            .map_err(|_| "--channel-cap 必须是正整数")?;
                    }
                    "--workers" => {
                        workers = next_arg(&args, &mut index, "--workers")?
                            .parse()
                            .map_err(|_| "--workers 必须是正整数")?;
                    }
                    other => return Err(format!("未知参数：{other}").into()),
                }
                index += 1;
            }
            let url = url.ok_or("用法：readux-nlp bench-stream --url <sse_url> --book-id <id>")?;
            let book_id = book_id.ok_or("缺少 --book-id")?;
            let library = ReaderLibrary::open(&library_dir)?;
            let book = library.open_book(&book_id)?;
            let analysis_text = compile_analysis_text(&book.markdown);
            let plan = DocumentPlan::new(Some(book_id.clone()), &analysis_text, policy);
            let target_count = max_units.map_or(plan.units.len(), |n| n.min(plan.units.len()));

            // 预热双 UniDic + 词典池，测量纯流式稳态后处理吞吐（模拟热态 L4 25,000 tok/s 接入）。
            let warmup_started = Instant::now();
            if target_count > 0 {
                let (p0, r0) = plan.unit_input(0);
                let _ = service.engine().analyze_unidic_raw(&p0, &r0)?;
            }
            let warmup_ms = warmup_started.elapsed().as_secs_f64() * 1000.0;

            let units_payload: Vec<readux_core::external_provider::UnitSourcePayload> = (0..target_count)
                .map(|i| {
                    let (prepared, _) = plan.unit_input(i);
                    readux_core::external_provider::UnitSourcePayload {
                        unit_index: i,
                        unit_id: plan.units[i].id.clone(),
                        text_sha256: prepared.mapping.text_sha256.clone(),
                        prepared_text: prepared.text,
                    }
                })
                .collect();
            let batch_req = readux_core::external_provider::BatchInferenceRequest {
                book_id: book_id.clone(),
                session_id: "bench-stream-session".into(),
                priority_epoch: 1,
                units: units_payload,
            };
            let client = readux_core::external_provider::CloudSseInferenceClient::new(url);
            // 顺带验证翻页重排控制帧通道可用
            let _ = client.send_reprioritize(
                &readux_core::external_provider::ReprioritizeControlFrame {
                    session_id: "bench-stream-session".into(),
                    priority_epoch: 2,
                    viewport_unit_ids: plan
                        .units
                        .iter()
                        .take(target_count.min(2))
                        .map(|u| u.id.clone())
                        .collect(),
                },
            );

            let (tx, rx) = std::sync::mpsc::sync_channel::<(
                usize,
                readux_core::external_provider::SourceResolution,
            )>(channel_cap.max(1));
            let shared_rx = std::sync::Mutex::new(rx);
            let engine = service.engine().clone();
            let cancel = service.cancellation();
            let expected_gen = cancel.load(std::sync::atomic::Ordering::Relaxed);
            let started = Instant::now();
            let worker_count = workers.max(1).min(target_count.max(1));

            let collected = std::sync::Mutex::new(Vec::with_capacity(target_count));
            let router_metrics = std::thread::scope(|scope| {
                let producer = scope.spawn(|| {
                    let m = readux_core::external_provider::route_multi_tier_stream(
                        None,
                        &[],
                        Some(&client),
                        &batch_req,
                        &cancel,
                        expected_gen,
                        &tx,
                        channel_cap,
                    );
                    drop(tx);
                    m
                });
                for _ in 0..worker_count {
                    scope.spawn(|| loop {
                        let item = {
                            let guard = shared_rx.lock().unwrap();
                            guard.recv().ok()
                        };
                        let Some((u_idx, res)) = item else {
                            break;
                        };
                        let unit = &plan.units[u_idx];
                        let (prepared, routing) = plan.unit_input(u_idx);
                        let chars = prepared.text.chars().count();
                        let range = [
                            unit.anchor.char_range[0] - unit.context_range[0],
                            unit.anchor.char_range[1] - unit.context_range[0],
                        ];
                        let out = engine
                            .analyze_with_streamed_artifact(
                                &prepared,
                                routing,
                                range,
                                res.artifact().clone(),
                            )
                            .map(|(doc, lookup)| {
                                (
                                    u_idx,
                                    chars,
                                    doc.morphemes.len(),
                                    lookup.group.outer_targets.len(),
                                    doc.elapsed_ms,
                                )
                            });
                        collected.lock().unwrap().push(out);
                    });
                }
                producer.join().unwrap()
            });
            let unit_results = collected.into_inner().unwrap();
            let router_metrics = router_metrics?;
            let mut total_chars = 0usize;
            let mut total_tokens = 0usize;
            let mut total_outer_targets = 0usize;
            let mut latencies = Vec::with_capacity(unit_results.len());
            for item in unit_results {
                let (_, chars, toks, targets, ms) = item?;
                total_chars += chars;
                total_tokens += toks;
                total_outer_targets += targets;
                latencies.push(ms);
            }
            latencies.sort_by(|a, b| a.total_cmp(b));
            let wall_ms = started.elapsed().as_secs_f64() * 1000.0;
            let wall_sec = (wall_ms / 1000.0).max(1e-6);
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "book_id": book_id,
                    "units_processed": latencies.len(),
                    "total_chars": total_chars,
                    "total_tokens": total_tokens,
                    "total_outer_targets": total_outer_targets,
                    "warmup_ms": warmup_ms,
                    "stream_wall_ms": wall_ms,
                    "chars_per_second": (total_chars as f64 / wall_sec).round(),
                    "tokens_per_second": (total_tokens as f64 / wall_sec).round(),
                    "unit_p50_ms": latencies.get(latencies.len() / 2).copied().unwrap_or(0.0),
                    "unit_p95_ms": latencies.get((latencies.len() * 95) / 100).copied().unwrap_or(0.0),
                    "router_metrics": router_metrics,
                }))?
            );
        }
        Some("refresh-annotations") => {
            let mut db_path: Option<PathBuf> = None;
            let mut book_id: Option<String> = None;
            let mut library_dir = default_library_dir();
            let mut sync_only = false;
            let mut stale_only = false;
            let mut allow_older = false;
            let mut filter_layer = String::new();
            let mut filter_category = String::new();
            let mut only_units: Option<Vec<usize>> = None;
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--db" => db_path = Some(PathBuf::from(next_arg(&args, &mut i, "--db")?)),
                    "--book" => book_id = Some(next_arg(&args, &mut i, "--book")?),
                    "--library" => library_dir = PathBuf::from(next_arg(&args, &mut i, "--library")?),
                    "--layer" => filter_layer = next_arg(&args, &mut i, "--layer")?,
                    "--category" | "--entry" => filter_category = next_arg(&args, &mut i, "--category")?,
                    "--sync-only" => sync_only = true,
                    "--stale" => stale_only = true,
                    "--allow-older-catalog" => allow_older = true,
                    "--units" => {
                        let raw = next_arg(&args, &mut i, "--units")?;
                        let parsed = raw
                            .split(',')
                            .filter(|s| !s.trim().is_empty())
                            .map(|s| s.trim().parse::<usize>())
                            .collect::<Result<Vec<_>, _>>()
                            .map_err(|_| "--units 须为逗号分隔的单元编号")?;
                        only_units = Some(parsed);
                    }
                    other => return Err(format!("未知参数：{other}").into()),
                }
                i += 1;
            }
            let book_id = book_id.ok_or("用法：readux-nlp refresh-annotations --book <id> [--db <path>] [--library <dir>] [--category <entry_id>] [--layer <layer>] [--sync-only] [--units 1,2,3]")?;
            let path = db_path.unwrap_or_else(default_annotations_db);
            if !path.is_file() {
                return Err(format!("找不到标注数据库：{}", path.display()).into());
            }
            let library = ReaderLibrary::open(&library_dir)?;
            let markdown = library.read_book_markdown(&book_id)?;
            let compiled = readux_core::reader_markdown::compile_analysis_document(&markdown);
            let work = annotation::Workspace::new(path.clone());
            if allow_older {
                work.set_allow_older_catalog(true);
            }
            let opened = work.open(&book_id, &compiled.analysis_text)?;
            let total_units = opened["total"].as_u64().unwrap_or(0) as usize;
            let matcher_path = root.join("configs/unidic-nlp/constructions/compiled/construction_matcher.json");
            let matcher_raw = fs::read_to_string(&matcher_path)?;
            let catalog_rev = construction::reload_catalog_from_str(&matcher_raw)?;
            let mut syntax_ok = 0usize;
            let mut units_refreshed = 0usize;
            let mut decisions = 0usize;
            if !sync_only {
                let analyzer = CoreAnalyzer(&service);
                let res = if stale_only && only_units.is_none() && filter_category.is_empty() {
                    work.refresh_stale_units_with_progress(
                        &analyzer,
                        Some(&book_id),
                        |_| Ok(compiled.analysis_text.clone()),
                        |done, total, dec| {
                            eprintln!("[refresh-annotations] {done}/{total} 段（{dec} 条裁决点）");
                        },
                    )?
                } else if only_units.is_some() || !filter_category.is_empty() || !filter_layer.is_empty() {
                    let targets_opt: Option<Vec<usize>> = only_units.map(|list| {
                        list.into_iter().filter(|&u| u < total_units).collect()
                    });
                    work.refresh_units_targeted(
                        &analyzer,
                        &book_id,
                        &filter_layer,
                        &filter_category,
                        targets_opt.as_deref(),
                        |done, total, dec| {
                            eprintln!("[refresh-annotations] {done}/{total} 段（{dec} 条裁决点）");
                        },
                    )?
                } else {
                    work.refresh_all_units(&analyzer, &book_id, |done, total, dec| {
                        eprintln!("[refresh-annotations] {done}/{total} 段（{dec} 条裁决点）");
                    })?
                };
                units_refreshed = res["refreshed_units"].as_u64().unwrap_or(0) as usize;
                syntax_ok = res["syntax_ok_units"].as_u64().unwrap_or(0) as usize;
                decisions = res["decisions"].as_u64().unwrap_or(0) as usize;
            }
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "db": path.to_string_lossy(),
                    "book_id": book_id,
                    "category": if filter_category.is_empty() { serde_json::Value::Null } else { json!(filter_category) },
                    "units_refreshed": units_refreshed,
                    "syntax_ok_units": syntax_ok,
                    "decisions": decisions,
                    "catalog_revision": catalog_rev,
                }))?
            );
        }
        Some("audit-entry") => {
            let mut db_path: Option<PathBuf> = None;
            let mut book_id: Option<String> = None;
            let mut entry_id: Option<String> = None;
            let mut library_dir = default_library_dir();
            let mut guard_entries: Vec<String> = Vec::new();
            let mut json_out: Option<PathBuf> = None;
            let mut bypass_b1 = false;
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--db" => db_path = Some(PathBuf::from(next_arg(&args, &mut i, "--db")?)),
                    "--book" => book_id = Some(next_arg(&args, &mut i, "--book")?),
                    "--entry" | "--category" => entry_id = Some(next_arg(&args, &mut i, "--entry")?),
                    "--library" => library_dir = PathBuf::from(next_arg(&args, &mut i, "--library")?),
                    "--guard" => {
                        let raw = next_arg(&args, &mut i, "--guard")?;
                        for item in raw.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                            guard_entries.push(item.to_owned());
                        }
                    }
                    "--json-out" => json_out = Some(PathBuf::from(next_arg(&args, &mut i, "--json-out")?)),
                    "--rebuild-b1" => bypass_b1 = true,
                    other => return Err(format!("未知参数：{other}").into()),
                }
                i += 1;
            }
            let book_id = book_id.ok_or("用法：readux-nlp audit-entry --entry <entry_id> --book <id> [--guard <e1,e2>] [--db <path>] [--library <dir>] [--json-out <file>]")?;
            let entry_id = entry_id.ok_or("缺少 --entry <entry_id>")?;
            let path = db_path.unwrap_or_else(default_annotations_db);
            if !path.is_file() {
                return Err(format!("找不到标注数据库：{}", path.display()).into());
            }
            let lexicon_path = root.join("configs/unidic-nlp/lexicons/compiled/shared_lexicon.json");
            if lexicon_path.is_file() {
                let lexicon_raw = fs::read_to_string(&lexicon_path)?;
                let _ = readux_nlp::lexicon::reload_lexicon_from_str(&lexicon_raw)?;
            }
            let matcher_path = root.join("configs/unidic-nlp/constructions/compiled/construction_matcher.json");
            let matcher_raw = fs::read_to_string(&matcher_path)?;
            let _ = construction::reload_catalog_from_str(&matcher_raw)?;
            let library = ReaderLibrary::open(&library_dir)?;
            let markdown = library.read_book_markdown(&book_id)?;
            let compiled = readux_core::reader_markdown::compile_analysis_document(&markdown);
            let work = annotation::Workspace::new(path);
            let _ = work.open(&book_id, &compiled.analysis_text)?;
            let report = work.audit_entry(&CoreAnalyzer(&service), &book_id, &entry_id, &guard_entries, bypass_b1)?;
            let pretty = serde_json::to_string_pretty(&report)?;
            if let Some(out_path) = json_out {
                fs::write(&out_path, &pretty)?;
            }
            println!("{pretty}");
            if report["guards_passed"] == json!(false) {
                return Err("跨词条回归检测未通过（guard_reports 存在样本增删）".into());
            }
        }
        _ => {
            return Err("用法：readux-nlp inspect cwj|csj 文本 | decisions [--ginza] | repl | stdio | import-book | prepare-units | import-frozen | export-frozen | frozen-status | delete-pack | analyze-book | bench-stream | migrate-annotations | refresh-annotations | audit-entry".into());
        }
    }
    Ok(())
}
