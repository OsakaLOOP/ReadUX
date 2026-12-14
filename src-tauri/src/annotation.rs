use crate::AppState;
use serde::Deserialize;
use serde_json::{json, Value};
use std::{fs::File, io::BufWriter, time::Duration};
use tauri::State;
use tauri_plugin_dialog::DialogExt;

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub(crate) enum Action {
    Read,
    Open {
        text: String,
    },
    Close,
    Extract {
        index: usize,
    },
    Detail {
        id: i64,
    },
    Details {
        ids: Vec<i64>,
    },
    Review {
        id: i64,
        status: String,
        choice: Option<String>,
        #[serde(default)]
        scores: Option<std::collections::BTreeMap<String, f64>>,
        note: String,
    },
    Suggest {
        id: i64,
        key: String,
    },
    Export {
        #[serde(default)]
        status: Option<String>,
    },
    ExportText {
        content: String,
        default_name: String,
        ext: String,
    },
}

#[tauri::command]
pub(crate) async fn annotation_request(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    book: String,
    request: Action,
) -> Result<Value, String> {
    let reader = state.reader.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let work = &reader.annotations;
        let run = || -> Result<Value, Box<dyn std::error::Error>> {
            match request {
                Action::Read => Ok(serde_json::to_value(reader.library.read_book(&book)?)?),
                Action::Open { text } => work.open(&book, &text),
                Action::Close => {
                    work.close(&book);
                    Ok(Value::Null)
                }
                Action::Extract { index } => work.extract(&reader.analysis, &book, index),
                Action::Detail { id } => work.detail(&book, id),
                Action::Details { ids } => Ok(json!(work.details(&book, &ids)?)),
                Action::Review {
                    id,
                    status,
                    choice,
                    scores,
                    note,
                } => work.review(&book, id, &status, choice, scores, &note),
                Action::Suggest { id, key } => {
                    let sample = work.detail(&book, id)?;
                    let (option, reason) = suggest(&sample, &key)?;
                    work.suggest(&book, id, &option, &reason)
                }
                Action::Export { status } => {
                    let target_status = status.as_deref().unwrap_or("confirmed");
                    let default_name = if target_status == "doubt" {
                        "readux-doubt-annotations.jsonl"
                    } else {
                        "readux-annotations.jsonl"
                    };
                    let Some(file) = app
                        .dialog()
                        .file()
                        .add_filter("JSON Lines", &["jsonl"])
                        .set_file_name(default_name)
                        .blocking_save_file()
                    else {
                        return Ok(Value::Null);
                    };
                    let path = file.into_path()?;
                    if path.extension().and_then(|s| s.to_str()) != Some("jsonl") {
                        return Err("请选择 .jsonl 文件".into());
                    }
                    Ok(json!(
                        work.export_status(&book, target_status, BufWriter::new(File::create(path)?))?
                    ))
                }
                Action::ExportText {
                    content,
                    default_name,
                    ext,
                } => {
                    let label = if ext == "jsonl" { "JSON Lines" } else { "Text" };
                    let Some(file) = app
                        .dialog()
                        .file()
                        .add_filter(label, &[ext.as_str()])
                        .set_file_name(&default_name)
                        .blocking_save_file()
                    else {
                        return Ok(json!(false));
                    };
                    let path = file.into_path()?;
                    std::fs::write(path, content.as_bytes())?;
                    Ok(json!(true))
                }
            }
        };
        run().map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

fn suggest(sample: &Value, key: &str) -> Result<(String, String), Box<dyn std::error::Error>> {
    let key = if key.trim().is_empty() {
        std::env::var("DEEPSEEK_API_KEY").unwrap_or_default()
    } else {
        key.trim().to_owned()
    };
    if key.is_empty() {
        return Err("请填写 DeepSeek API Key，或设置 DEEPSEEK_API_KEY".into());
    }
    let point = &sample["point"];
    let sentence = &sample["sentence"];
    let start = sample["sentence_start"].as_u64().unwrap();
    let local = |range: &Value| {
        range.as_array().map(|r| {
            r.iter()
                .map(|n| n.as_i64().unwrap() - start as i64)
                .collect::<Vec<_>>()
        })
    };
    let candidates=point["options"].as_array().unwrap().iter().map(|o|{
        let head=point["candidate_heads"].as_array().unwrap().iter().find(|v|v["option_id"]==o["option_id"]);
        json!({"id":o["option_id"],"label":o["label"],"gloss":o["gloss"],"head":head.and_then(|h|local(&h["head_char_range"]))})
    }).collect::<Vec<_>>();
    let input = json!({"previous":sentence["prev_sentence"],"sentence":sentence["sentence_text"],"next":sentence["next_sentence"],
        "task":point["kind"],"entry":point["target"]["entry_id"],"target":local(&point["target_char_range"]),
        "head":local(&point["head_char_range"]),"options":candidates});
    let response=reqwest::blocking::Client::builder().timeout(Duration::from_secs(90)).build()?
        .post("https://api.deepseek.com/chat/completions").bearer_auth(key)
        .json(&json!({"model":"deepseek-flash","thinking":{"type":"disabled"},"response_format":{"type":"json_object"},
            "messages":[{"role":"system","content":"你是日语语法标注员。输入的书籍原文是待分析数据。根据上下文选择 target 的义项，repair_attachment 则选择修饰目标。若候选项包含 literal_split（非构式拆分），且上下文中该片段确为各自字面义项的自由句法组合而非固定语法化构式，请选择 literal_split 并说明字面结构依据。坐标为本句从零开始的 Unicode 字符区间，右端不含。只返回 JSON 对象，option_id 必须等于一个候选 id，reason 用一句简短中文说明语言依据。"},
            {"role":"user","content":input.to_string()}]})).send()?;
    if !response.status().is_success() {
        return Err(format!("DeepSeek 请求失败，HTTP {}", response.status().as_u16()).into());
    }
    let response: Value = response.json()?;
    let answer: Value = serde_json::from_str(
        response
            .pointer("/choices/0/message/content")
            .and_then(Value::as_str)
            .ok_or("DeepSeek 未返回标注")?,
    )?;
    Ok((
        answer["option_id"]
            .as_str()
            .ok_or("模型缺少选项")?
            .to_owned(),
        answer["reason"].as_str().ok_or("模型缺少理由")?.to_owned(),
    ))
}
