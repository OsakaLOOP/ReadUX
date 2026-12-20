//! 统一的 System 1 训练包导出 CLI：复用桌面端 Rust `Workspace` 目录叠加与过滤逻辑，再调用 `scripts/system1/round1.py` 打包。

use readux_annotation::Workspace;
use std::env;
use std::path::PathBuf;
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
