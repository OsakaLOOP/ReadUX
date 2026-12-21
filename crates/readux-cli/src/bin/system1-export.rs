//! 统一的 System 1 训练包导出 CLI：复用桌面端 Rust `Workspace` 目录叠加与过滤逻辑，再调用 `scripts/system1/round1.py` 打包。

use readux_annotation::Workspace;
use readux_core::analysis::ResourcePaths;
use readux_nlp::{model::Register, sources::UniDicProvider};
use std::collections::HashMap;
use std::env;
use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

struct Args {
    db: Option<PathBuf>,
    out: PathBuf,
    formal: bool,
    include_synth: bool,
    include_manual: bool,
    points: usize,
    no_pack: bool,
    python: Option<String>,
}

fn default_db_path() -> Option<PathBuf> {
    if let Ok(appdata) = env::var("APPDATA") {
        let p = PathBuf::from(appdata).join("com.readux.app").join("annotations.sqlite");
        if p.exists() {
            return Some(p);
        }
    }
    if let Ok(xdg) = env::var("XDG_DATA_HOME") {
        let p = PathBuf::from(xdg).join("com.readux.app").join("annotations.sqlite");
        if p.exists() {
            return Some(p);
        }
    }
    if let Ok(home) = env::var("HOME") {
        let p = PathBuf::from(home)
            .join(".local/share/com.readux.app/annotations.sqlite");
        if p.exists() {
            return Some(p);
        }
    }
    None
}

fn parse_args() -> Result<Args, String> {
    let mut args = Args {
        db: None,
        out: PathBuf::from("target/system1-round1"),
        formal: false,
        include_synth: false,
        include_manual: false,
        points: 200_000,
        no_pack: false,
        python: env::var("READUX_PYTHON").ok(),
    };
    let mut it = env::args().skip(1);
    while let Some(flag) = it.next() {
        match flag.as_str() {
            "--db" => args.db = Some(PathBuf::from(it.next().ok_or("--db 缺少路径")?)),
            "--out" => args.out = PathBuf::from(it.next().ok_or("--out 缺少目录")?),
            "--formal" => args.formal = true,
            "--mode" => {
                let m = it.next().ok_or("--mode 缺少值 (pilot|formal)")?;
                match m.as_str() {
                    "pilot" => args.formal = false,
                    "formal" => args.formal = true,
                    _ => return Err(format!("不支持的 --mode: {m}（应为 pilot 或 formal）")),
                }
            }
            "--include-synth" => args.include_synth = true,
            "--include-manual" => args.include_manual = true,
            "--points" => {
                let raw = it.next().ok_or("--points 缺少数值")?;
                args.points = raw.parse().map_err(|_| format!("无效 --points: {raw}"))?;
            }
            "--no-pack" => args.no_pack = true,
            "--python" => args.python = Some(it.next().ok_or("--python 缺少可执行文件名")?),
            "-h" | "--help" => {
                println!(
                    "用法: system1-export [--db PATH] [--out DIR] [--mode pilot|formal] \
                     [--include-synth] [--include-manual] [--points N] [--no-pack] [--python EXE]"
                );
                std::process::exit(0);
            }
            other => return Err(format!("未知参数: {other}")),
        }
    }
    Ok(args)
}

fn python_candidates(explicit: Option<&str>) -> Vec<String> {
    let mut list = Vec::new();
    if let Some(p) = explicit {
        if !p.trim().is_empty() {
            list.push(p.to_string());
        }
    }
    list.push("python".to_string());
    list.push("python3".to_string());
    list
}

/// 若导出的旧样本缺少 UniDic `reading`/`lemma` 字段，则在本地可用时通过 CWJ 词典按句补全，供训练期片假名表记增强使用。
fn backfill_jsonl_readings(jsonl_path: &Path, provider: &UniDicProvider) -> Result<(usize, usize), String> {
    let file = File::open(jsonl_path).map_err(|e| format!("打开导出文件失败: {e}"))?;
    let reader = BufReader::new(file);
    let tmp_path = jsonl_path.with_extension("jsonl.tmp");
    let out_file = File::create(&tmp_path).map_err(|e| format!("创建临时文件失败: {e}"))?;
    let mut writer = BufWriter::new(out_file);
    let mut sent_cache: HashMap<String, Vec<(String, Option<String>, Option<String>)>> = HashMap::new();
    let mut updated_tokens = 0usize;
    let mut total_rows = 0usize;

    for line in reader.lines() {
        let line = line.map_err(|e| format!("读取导出行失败: {e}"))?;
        if line.trim().is_empty() {
            continue;
        }
        total_rows += 1;
        let mut obj: serde_json::Value =
            serde_json::from_str(&line).map_err(|e| format!("解析 JSONL 失败: {e}"))?;
        if let Some(sent) = obj.get_mut("sentence").and_then(|v| v.as_object_mut()) {
            let sent_text = sent
                .get("sentence_text")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_owned();
            let needs_fill = sent
                .get("tokens")
                .and_then(|v| v.as_array())
                .is_some_and(|toks| toks.iter().any(|t| t.get("reading").is_none()));
            if needs_fill && !sent_text.is_empty() {
                let analyzed = match sent_cache.get(&sent_text) {
                    Some(v) => v,
                    None => {
                        let res = provider.analyze(&sent_text)?;
                        let items = res
                            .tokens
                            .into_iter()
                            .map(|pt| {
                                let lemma = pt.fields.get(7).and_then(|f| f.value.clone());
                                let reading = pt.fields.get(20).and_then(|f| f.value.clone());
                                (pt.surface, lemma, reading)
                            })
                            .collect::<Vec<_>>();
                        sent_cache.insert(sent_text.clone(), items);
                        sent_cache.get(&sent_text).unwrap()
                    }
                };
                if let Some(toks) = sent.get_mut("tokens").and_then(|v| v.as_array_mut()) {
                    let mut p_idx = 0usize;
                    for tok in toks.iter_mut() {
                        let Some(obj_tok) = tok.as_object_mut() else {
                            continue;
                        };
                        if obj_tok.get("reading").is_some() {
                            continue;
                        }
                        let surf = obj_tok
                            .get("surface")
                            .and_then(|v| v.as_str())
                            .unwrap_or_default();
                        if surf.is_empty() {
                            continue;
                        }
                        // 在分析结果中顺次对齐覆盖该表层的 UniDic 词元序列
                        let mut matched_lemma: Option<String> = None;
                        let mut matched_reading = String::new();
                        let mut matched_end = p_idx;
                        let mut found = false;
                        for start in p_idx..analyzed.len() {
                            if !surf.starts_with(&analyzed[start].0) {
                                continue;
                            }
                            let mut buf = String::new();
                            let mut r_buf = String::new();
                            let mut end = start;
                            let mut all_have_reading = true;
                            while end < analyzed.len() && buf.len() < surf.len() {
                                buf.push_str(&analyzed[end].0);
                                match &analyzed[end].2 {
                                    Some(r) => r_buf.push_str(r),
                                    None => all_have_reading = false,
                                }
                                end += 1;
                                if buf == surf {
                                    break;
                                }
                            }
                            if buf == surf {
                                if end == start + 1 {
                                    matched_lemma = analyzed[start].1.clone();
                                }
                                if all_have_reading && !r_buf.is_empty() {
                                    matched_reading = r_buf;
                                }
                                matched_end = end;
                                found = true;
                                break;
                            }
                        }
                        if found {
                            p_idx = matched_end;
                            if let Some(l) = matched_lemma {
                                obj_tok.entry("lemma").or_insert_with(|| serde_json::json!(l));
                            }
                            if !matched_reading.is_empty() {
                                obj_tok.insert("reading".to_string(), serde_json::json!(matched_reading));
                                updated_tokens += 1;
                            }
                        }
                    }
                }
            }
        }
        serde_json::to_writer(&mut writer, &obj).map_err(|e| format!("写回 JSONL 失败: {e}"))?;
        writeln!(writer).map_err(|e| format!("写入换行失败: {e}"))?;
    }
    writer.flush().map_err(|e| format!("刷新导出文件失败: {e}"))?;
    drop(writer);
    std::fs::rename(&tmp_path, jsonl_path).map_err(|e| format!("替换导出文件失败: {e}"))?;
    Ok((total_rows, updated_tokens))
}

fn main() -> ExitCode {
    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("参数错误: {e}");
            return ExitCode::from(2);
        }
    };
    let Some(db_path) = args.db.or_else(default_db_path) else {
        eprintln!("未找到标注数据库，请通过 --db 指定 annotations.sqlite 路径");
        return ExitCode::from(2);
    };
    if !db_path.is_file() {
        eprintln!("标注数据库不存在: {}", db_path.display());
        return ExitCode::from(2);
    }

    let sets_dir = args.out.join("data");
    if let Err(e) = std::fs::create_dir_all(&sets_dir) {
        eprintln!("创建输出目录失败: {e}");
        return ExitCode::from(1);
    }

    let work = Workspace::new(db_path.clone());
    let export_result = if args.formal {
        work.export_sets_with_options(&sets_dir, args.include_synth, args.include_manual, false)
    } else {
        work.export_pilot_pool(&sets_dir, args.include_synth, args.include_manual)
    };
    let summary = match export_result {
        Ok(v) => v,
        Err(e) => {
            eprintln!("Rust 导出失败: {e}");
            return ExitCode::from(1);
        }
    };
    println!(
        "Rust 导出完成 (mode={}): {}",
        if args.formal { "formal" } else { "pilot" },
        summary
    );

    if let Ok(cwd) = env::current_dir() {
        let paths = ResourcePaths::development(&cwd);
        if paths.cwj.is_file() {
            if let Ok(provider) = UniDicProvider::open(Register::Cwj, &paths.cwj) {
                let files: Vec<PathBuf> = if args.formal {
                    vec![sets_dir.join("train.jsonl")]
                } else {
                    vec![sets_dir.join("pilot_pool.jsonl")]
                };
                for path in files {
                    if path.is_file() {
                        match backfill_jsonl_readings(&path, &provider) {
                            Ok((rows, filled)) => println!(
                                "UniDic 读音回填完成 ({}): {} 行，补全 {} 词素 reading",
                                path.display(),
                                rows,
                                filled
                            ),
                            Err(e) => eprintln!("UniDic 读音回填跳过 ({}): {e}", path.display()),
                        }
                    }
                }
            }
        }
    }

    if args.no_pack {
        return ExitCode::SUCCESS;
    }

    let script = PathBuf::from("scripts/system1/round1.py");
    if !script.is_file() {
        eprintln!("未在当前目录找到 scripts/system1/round1.py，请在仓库根目录运行或传 --no-pack");
        return ExitCode::from(1);
    }

    for py in python_candidates(args.python.as_deref()) {
        let mut cmd = Command::new(&py);
        cmd.args(["-X", "utf8"])
            .arg(&script)
            .arg("--db")
            .arg(&db_path)
            .arg("--out")
            .arg(&args.out)
            .arg("--points")
            .arg(args.points.to_string());
        if args.formal {
            cmd.arg("--sets").arg(&sets_dir);
        } else {
            cmd.arg("--pilot-pool").arg(sets_dir.join("pilot_pool.jsonl"));
        }
        match cmd.status() {
            Ok(status) if status.success() => return ExitCode::SUCCESS,
            Ok(status) => {
                eprintln!("round1.py 执行失败，退出码: {:?}", status.code());
                return ExitCode::from(1);
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => {
                eprintln!("启动 Python ({py}) 失败: {e}");
                return ExitCode::from(1);
            }
        }
    }
    eprintln!("未找到可用的 Python 解释器，请安装 Python 或设置 READUX_PYTHON");
    ExitCode::from(1)
}
