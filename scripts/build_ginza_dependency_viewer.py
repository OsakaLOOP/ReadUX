"""生成独立的 GiNZA 依存关系与 L9 构式识别检查器静态 HTML。

整合既有 23 条基准样本（14+2 条惯用构式与逻辑句 + 9 条综合中长句）、6 条扩充构式靶向句
与 4 条反例对照句（共 35 句），展示 UniDic / GiNZA UD / L4 活用 / L7 句法 / L9 3-Pass 构式对象，
并提供模拟正式应用的动态教育语法词条预览（Panel / Modal 态）及内部对象与匹配轨迹审计。
"""
from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import queue
import subprocess
import tempfile
import threading
import time

ROOT = Path(__file__).resolve().parents[1]
DEFAULT_OUTPUT = ROOT / "experiments" / "ginza-dependency-viewer.html"
DEFAULT_MATCHER_PATH = ROOT / "configs" / "unidic-nlp" / "constructions" / "compiled" / "construction_matcher.json"
DEFAULT_ENTRIES_PATH = ROOT / "configs" / "unidic-nlp" / "constructions" / "compiled" / "construction_entries.json"


def load_rules_catalog(
    matcher_path: Path = DEFAULT_MATCHER_PATH,
    entries_path: Path = DEFAULT_ENTRIES_PATH,
) -> dict:
    """从正式编译产物读取 L9 构式匹配规则与词条，组装为工作台兼容视图。"""
    if not matcher_path.is_file() or not entries_path.is_file():
        return {"schema": "readux.construction-matcher.v2", "version": "2.0.0", "rules": []}
    matcher_doc = json.loads(matcher_path.read_text(encoding="utf-8"))
    entries_doc = json.loads(entries_path.read_text(encoding="utf-8"))
    entries_map = entries_doc.get("entries", {})
    merged_rules = []
    for r in matcher_doc.get("rules", []):
        entry = entries_map.get(r["entry_id"], {})
        merged_rules.append({
            **r,
            "rule_id": r["id"],
            "concept_id": r["entry_id"],
            "entry": entry,
        })
    return {
        "schema": matcher_doc.get("schema", "readux.construction-matcher.v2"),
        "version": matcher_doc.get("catalog_revision", "2.0.0"),
        "rules": merged_rules,
    }


def extract_viewer_payload_from_html(html_path: Path) -> dict:
    """从已有静态检查器 HTML 中无损提取 VIEWER_DATA 负载。"""
    text = html_path.read_text(encoding="utf-8")
    marker = "const VIEWER_DATA = "
    start = text.find(marker)
    if start < 0:
        raise ValueError(f"未在 {html_path} 中找到 VIEWER_DATA 定义")
    json_start = start + len(marker)
    decoder = json.JSONDecoder()
    payload, _ = decoder.raw_decode(text, json_start)
    return payload

# 16 条惯用构式与逻辑关系句（含原 14 条及 c10 / c16）
IDIOM_LOGIC_SENTENCES = [
    ("c01", "idiom_logic", "复合格助词：にとって / を通じて", "彼にとっては、その経験を通じて視野が広がった。"),
    ("c02", "idiom_logic", "复合辞异标归一：について / に対して / をもとに", "環境問題について、市民に対して調査を行い、その結果をもとに報告書をまとめた。"),
    ("c03", "idiom_logic", "复合否定对比：を問わず / にかかわらず", "年齢や性別を問わず、経験の有無にかかわらず誰でも応募できる。"),
    ("c04", "idiom_logic", "递进并列呼应：だけでなく〜も / うえに", "この店はおいしいだけでなく、値段も安いうえに店員の対応も丁寧だ。"),
    ("c05", "idiom_logic", "对比、因果与让步：どころか / ため / ものの", "計画は順調に進むどころか、予算不足のため中止に追い込まれたものの、チームは諦めなかった。"),
    ("c06", "idiom_logic", "因果落差：せいで / わりに", "昨日はよく眠れなかったせいで頭が重いが、準備期間が短かったわりに発表はうまくいった。"),
    ("c07", "idiom_logic", "先决继起与契机：た上で / にあたって", "資料を十分に検討した上で、新製品の発売にあたって安全基準を再確認した。"),
    ("c08", "idiom_logic", "零 fixed 三构式：以上 / わけにはいかない / 必ず〜とは限らない", "引き受けた以上、途中で投げ出すわけにはいかないが、必ず成功するとは限らない。"),
    ("c09", "idiom_logic", "负面推量与四词强调：かねない / にほかならない", "このまま放置すれば重大な事故につながりかねないので、早急な対策が必要にほかならない。"),
    ("c10", "idiom_logic", "部分否定呼应：必ずしも〜とは限らない", "高価な道具を使えば、必ずしも良い結果が出るとは限らない。"),
    ("c11", "idiom_logic", "选择让步并列：にせよ〜にせよ", "A案を選ぶにせよB案にするにせよ、今週末までには結論を出さなければならない。"),
    ("c12", "idiom_logic", "例示与同位引用：といった / という", "PythonやRustといった言語を使った開発という新しい試みが始まった。"),
    ("c13", "idiom_logic", "话语逆接连词：しかしながら", "実験は失敗に終わった。しかしながら、そこから貴重なデータが得られた。"),
    ("c14", "idiom_logic", "话语因果与补充连词：したがって / もっとも", "原料費が大幅に上昇した。したがって価格を改定するが、もっとも品質は維持する。"),
    ("c15", "idiom_logic", "推移框架与伴随变化：から〜へと / につれて", "季節が秋から冬へと移り変わるにつれて、朝晩の冷え込みが厳しくなってきた。"),
    ("c16", "idiom_logic", "否定条件与例外排除：ない限り / を除いて", "特別な事情がない限り、日曜日の定例会議を除いて全員が参加する。"),
]

# 9 条综合中长句
COMPLEX_SENTENCES = [
    ("s01", "complex", "小说·惯用搭配、程度与内容同位", "わたしなんかとは比べ物にならないほど貴重な彼女の時間を専有してしまっているという後ろめたさが、背筋をゾワゾワゾワと這い上がる。"),
    ("s02", "complex", "小说·逆接与受身缩约", "ラティメリアはきょろきょろと部屋を見渡すが、鏡の裏から覗かれてるとは気づかない。"),
    ("s03", "complex", "随笔·二重疑问让步与否定呼应", "超絶哲学者の猫が、軒端で日向ぼこりをしながら、どんな思索にふけっていようと、また新聞記者の雀が、路次裏で見た小さな出来事をどんなに大げさに吹聴していようと、彼はそんなことには一向頓着しない。"),
    ("s04", "complex", "新闻·资格、时空区间与风险预警", "気象庁は20日午後4時過ぎ、線状降水帯の半日前予測として、伊豆諸島と静岡県で21日昼前から夕方や夜のはじめにかけて、線状降水帯が発生する恐れがあると発表していた。"),
    ("s05", "complex", "对话引用·形式名词主语", "神戸市から訪れた会社員の女性は「温かい芋煮を食べたのは初めてだし、サトイモもとろとろでおいしい」と笑顔で話していた。"),
    ("s06", "complex", "日常叙述·判断词与并列", "私の友人である田中さんは、駅前の静かな喫茶店でコーヒーを飲みながら本を読んだり、時々ノートにメモを取ったりするのが毎朝の日課だ。"),
    ("s07", "complex", "论说·既成前提与引用补语", "新しい計画を推進することは重要だが、予算や人員が限られている以上、まず優先順位を明確にしなければならないと私は考えている。"),
    ("s08", "complex", "技术说明·ようとする + 矢先に + ため + ざるを得なくなった", "開発チームが最新の自動翻訳システムを導入しようとしていた矢先に、予期せぬ障害が発生してしまったため、公開日を延期せざるを得なくなった。"),
    ("s09", "complex", "叙事·た結果 + ことができた", "この新しい試みは最初はうまくいかなかったが、しかし全員が最後まで諦めずに取り組んだ結果、ついに大きな成果を上げることができた。"),
]

# 6 条定向扩充构式靶向句（覆盖 わけではない / ろうとする双分支 / 框式敬语 / 同动词重复 / しか〜ない + 格搭配 / 同形区分）
EXPANDED_SENTENCES = [
    ("e01", "expanded_target", "わけではない全变体与尾活用 + 決して〜ない", "彼は決して嘘をつくわけではないが、全部話したわけでもなかったし、悪意があるわけじゃない。"),
    ("e02", "expanded_target", "〜(よ)うとする双分支（意志尝试 vs 非意志即将）", "子供が必死に登ろうとしているうちに、太陽が山の向こうに沈もうとしていた。"),
    ("e03", "expanded_target", "框式敬语 G3：お〜になる / ご〜する / ご〜ください", "先生がお読みになった資料を確認し、ただいま会場までご案内いたします。ご不明な点はいつでもご連絡ください。"),
    ("e04", "expanded_target", "同动词重复框架 same_lemma：〜ば〜ほど / 〜には〜が", "この小説は読めば読むほど面白くなるが、会場へ行くには行ったが人が多すぎた。"),
    ("e05", "expanded_target", "限定否定与格框架搭配：しか〜ない / 耳を傾ける / 目を合わせる", "会議には三人しか出席しなかったが、彼は市民の意見に耳だけは静かに傾け、決して目を合わせないようにしていた。"),
    ("e06", "expanded_target", "同形区分对照：G1 に従って vs G6 句首 したがって", "指示に従って行動した。したがって、予定どおりに計画を進めることができた。"),
]

# 4 条反例对照组（验证排除条件零误报）
COUNTER_SENTENCES = [
    ("n01", "counter_example", "反例：字面动词 席についた / 本を手に取った", "彼は静かに席についたあと、古い本を手に取った。"),
    ("n02", "counter_example", "反例：数量基准 5人以上 / 空间位置 机の上で", "昨日は5人以上が集まり、大きな机の上で本を読んだ。"),
    ("n03", "counter_example", "反例：程度副词 最も / 实词主语 その結果が", "最も重要な点が確認され、その結果が翌日に公表された。"),
    ("n04", "counter_example", "反例：句末判断 せいだ / ためだ（不误报 G2 接续）", "頭が重いのはよく眠れなかったせいだ。中止になったのは予算不足のためだ。"),
]

ALL_SENTENCES = IDIOM_LOGIC_SENTENCES + COMPLEX_SENTENCES + EXPANDED_SENTENCES + COUNTER_SENTENCES


def resolve_service_exe(explicit_exe: Path | None) -> Path:
    if explicit_exe and explicit_exe.is_file():
        return explicit_exe
    for cand in [
        ROOT / "target/debug/readux-nlp-exp.exe",
        ROOT / "target/release/readux-nlp.exe",
        ROOT / "target/debug/readux-nlp.exe",
    ]:
        if cand.is_file():
            return cand
    raise FileNotFoundError("未找到可用的 readux-nlp 可执行文件")


def run_live_analysis(sentences: list[tuple[str, str, str, str]], exe: Path) -> list[dict]:
    """调用本机 readux-nlp stdio 模式实时生成包含 L7 与 L9 构式的 UnifiedDocument。"""
    with tempfile.TemporaryDirectory(prefix="ginza-viewer-", ignore_cleanup_errors=True) as data_dir:
        proc = subprocess.Popen(
            [str(exe), "stdio"],
            cwd=ROOT,
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            encoding="utf-8",
            env={**os.environ, "READUX_DATA_DIR": data_dir},
        )
        q: queue.Queue[str | None] = queue.Queue()

        def reader() -> None:
            assert proc.stdout is not None
            for line in proc.stdout:
                q.put(line)
            q.put(None)

        threading.Thread(target=reader, daemon=True).start()

        def req(cmd: str, **kw: object) -> dict:
            assert proc.stdin is not None
            proc.stdin.write(json.dumps({"command": cmd, **kw}, ensure_ascii=False) + "\n")
            proc.stdin.flush()
            line = q.get(timeout=180)
            if line is None:
                assert proc.stderr is not None
                raise RuntimeError(proc.stderr.read())
            resp = json.loads(line)
            if resp.get("error"):
                raise RuntimeError(resp["error"])
            return resp["result"]

        results = []
        try:
            for sid, group, title, text in sentences:
                base = req("analyze_routed", text=text, policy="auto")
                analysis_id = base["document"]["id"] if "document" in base else base["id"]
                enriched = req("enrich", analysis_id=analysis_id)
                doc = enriched["document"]
                results.append({"id": sid, "group": group, "title": title, "document": doc})
        finally:
            proc.terminate()
            try:
                proc.wait(timeout=5)
            except Exception:
                proc.kill()
        return results


def hydrate_viewer_construction(artifact: dict) -> dict:
    """将 v2 轻量 ConstructionArtifact 结合 compiled/construction_entries.json 补全为检查器展示字段。"""
    if not DEFAULT_ENTRIES_PATH.is_file():
        return artifact
    entries_doc = json.loads(DEFAULT_ENTRIES_PATH.read_text(encoding="utf-8"))
    entries_map = entries_doc.get("entries", {})
    variant_labels = entries_doc.get("variant_labels", {})
    hydrated_occs = []
    for occ in artifact.get("occurrences", []):
        if "contextual" in occ:
            hydrated_occs.append(occ)
            continue
        entry = entries_map.get(occ.get("entry_id", ""), {})
        vars_map = {"skeleton": occ.get("actual_surface", "")}
        for s in occ.get("slots", []):
            vars_map[s["name"]] = s.get("surface", "")
        def interp(tpl: str) -> str:
            out = tpl or ""
            for k, v in vars_map.items():
                out = out.replace("{" + k + "}", v)
            return out
        senses = entry.get("senses", [])
        resolved_sem = None
        cand_sems = []
        if senses and occ.get("resolved_sense_id"):
            for s in senses:
                view = {"id": s["id"], "label": s["title"], "description": interp(s.get("contextual_template", s.get("generic", "")))}
                if s["id"] == occ["resolved_sense_id"]:
                    resolved_sem = view
                elif s["id"] in occ.get("candidate_sense_ids", []):
                    cand_sems.append(view)
        summary_text = (
            resolved_sem["description"]
            if resolved_sem
            else interp((entry.get("summary") or {}).get("contextual_template", ""))
        )
        hydrated_occs.append({
            **occ,
            "concept_id": occ.get("entry_id", ""),
            "canonical_form": entry.get("canonical_form", occ.get("actual_surface", "")),
            "title": entry.get("function_title", ""),
            "register": entry.get("register", ""),
            "jlpt_level": entry.get("jlpt", ""),
            "variant_tags": [variant_labels.get(v, v) for v in occ.get("variant_ids", [])],
            "refined_role_label": occ.get("refined_role"),
            "contextual": {
                "actual_surface": occ.get("actual_surface", ""),
                "instantiated_formula": interp(entry.get("composition_pattern", "{skeleton}")),
                "rendered_summary": summary_text,
                "matched_connection_branch_id": occ.get("matched_connection_id"),
                "connection_branches": [
                    {"id": c["id"], "label": c["text"], "matched": c["id"] == occ.get("matched_connection_id")}
                    for c in entry.get("connections", [])
                ],
                "resolved_semantic_branch": resolved_sem,
                "candidate_semantic_branches": cand_sems,
                "usage_notes": entry.get("usage_notes", []),
                "contrast_notes": entry.get("contrast_notes", []),
                "examples": entry.get("examples", []),
            },
        })
    return {**artifact, "occurrences": hydrated_occs}


def compact_sample(item: dict) -> dict:
    """裁剪单句负载，保留完整 GiNZA、UniDic、L4、L7 摘要与 L9 构式产物。"""
    doc = item["document"]
    ext = next((s for s in doc.get("external_sources", []) if s["provider"]["id"] == "ginza"), doc["external_sources"][0])
    provider_meta = {
        "id": ext["provider"]["id"],
        "version": ext["provider"]["version"],
        "model": ext["provider"]["model"],
        "model_version": ext["provider"]["model_version"],
        "versions": ext["provider"].get("versions", {}),
        "tasks": ext["provider"].get("tasks", []),
        "capabilities": ext["provider"].get("capabilities", []),
        "execution": ext["provider"].get("execution", {}),
        "coordinate_system": ext["provider"].get("coordinate_system", ""),
    }

    sg = doc["structure_graph"]
    sg_entities_by_source = {e["source_id"]: e for e in sg.get("entities", [])}
    sg_relations_by_source = {r["source_id"]: r for r in sg.get("relations", [])}

    alignments = []
    for aln in doc.get("provider_token_alignments", []):
        if aln.get("external_provider") == "ginza":
            alignments = aln.get("groups", [])
            break

    morph_chains = [
        {
            "chain_id": c["chain_id"],
            "role": c["role"],
            "base_lexeme": c["base_lexeme"],
            "surface_form": c["surface_form"],
            "dictionary_form": c["dictionary_form"],
            "char_range": c["char_range"],
            "parent_chain_id": c["parent_chain_id"],
            "morpheme_indices": c["morpheme_indices"],
            "source_evidence": c["source_evidence"],
            "operators": [
                {
                    "operator_id": op["operator_id"],
                    "kind": op["kind"],
                    "label": op["label"],
                    "char_range": op["char_range"],
                    "concept_id": op["concept_id"],
                }
                for op in c.get("operators", [])
            ],
        }
        for c in doc.get("morphology", {}).get("chains", [])
    ]

    formation_nodes = [
        {
            "id": f["id"],
            "kind": f["kind"],
            "char_range": f["char_range"],
            "morpheme_indices": f["morpheme_indices"],
            "status": f["status"],
            "evidence": f["evidence"],
            "word": {
                "surface": f["word"]["surface"],
                "reason": f["word"]["reason"],
                "source_token_ids": f["word"]["source_token_ids"],
                "source_relation_ids": f["word"]["source_relation_ids"],
            }
            if f.get("word")
            else None,
        }
        for f in doc.get("formation", {}).get("nodes", [])
    ]

    phrase = doc.get("phrase", {})
    phrase_summary = {
        "schema": phrase.get("schema"),
        "bunsetsu_count": len(phrase.get("bunsetsu", [])),
        "clause_count": len(phrase.get("clauses", [])),
        "phrase_count": len(phrase.get("phrases", [])),
        "quote_scope_count": len(phrase.get("quote_scopes", [])),
    }

    return {
        "id": item["id"],
        "group": item.get("group", "complex"),
        "title": item["title"],
        "text": doc["text"],
        "characters": doc["characters"],
        "routing": doc.get("routing", {}),
        "provider": provider_meta,
        "elapsed_ms": round(ext.get("elapsed_ms", 0.0), 2),
        "source": {
            "schema": ext["schema"],
            "nodes": ext["nodes"],
            "relations": ext["relations"],
            "diagnostics": ext.get("diagnostics", []),
        },
        "morphemes": [
            {
                "id": m["id"],
                "source_index": m["source_index"],
                "surface": m["surface"],
                "char_range": m["char_range"],
                "pos": m["pos"],
                "lemma": m["lemma"],
                "reading": m["reading"],
            }
            for m in doc.get("morphemes", [])
        ],
        "alignment_groups": alignments,
        "bunsetsu_unified": doc.get("bunsetsu", {}).get("nodes", []),
        "clauses_unified": doc.get("clause", {}).get("clauses", []),
        "formation_nodes": formation_nodes,
        "morphology_chains": morph_chains,
        "phrase_summary": phrase_summary,
        "construction": hydrate_viewer_construction(doc.get("construction", {
            "schema": "readux.construction-artifact.v2",
            "occurrences": [],
            "morpheme_index": {},
            "category_index": {},
            "shadowed_l4_operator_ids": [],
            "diagnostics": [],
        })),
        "structure_graph": {
            "schema": sg.get("schema"),
            "selection_version": sg.get("selection_version"),
            "entities_by_source": sg_entities_by_source,
            "relations_by_source": sg_relations_by_source,
            "candidates": sg.get("candidates", []),
        },
    }


HTML_TEMPLATE = r"""<!DOCTYPE html>
<html lang="zh-CN">
<head>
<meta charset="UTF-8" />
<meta name="viewport" content="width=device-width, initial-scale=1.0" />
<title>ReadUX · UD 依存关系与 L9 构式识别检查器</title>
<style>
  :root {
    --bg-page: #f4f6f9;
    --bg-surface: #ffffff;
    --bg-subtle: #f8fafc;
    --bg-hover: #eef4fb;
    --border: #dce3ec;
    --border-strong: #bcc8d8;
    --text-primary: #1a2330;
    --text-secondary: #516073;
    --text-muted: #7a8899;
    --accent: #2563eb;
    --accent-soft: #eff6ff;
    --accent-border: #93c5fd;
    --font-ui: -apple-system, BlinkMacSystemFont, "Segoe UI", "PingFang SC", "Microsoft YaHei", sans-serif;
    --font-ja: "Hiragino Kaku Gothic ProN", "Yu Gothic UI", "Meiryo", "Noto Sans JP", sans-serif;
    --font-mono: ui-monospace, SFMono-Regular, Menlo, Consolas, "Liberation Mono", monospace;
    --radius: 8px;
    --shadow-sm: 0 1px 3px rgba(15, 23, 42, 0.06);
  }
  * { box-sizing: border-box; }
  html, body { margin: 0; padding: 0; background: var(--bg-page); color: var(--text-primary); font: 13px/1.55 var(--font-ui); }
  button, select, input { font: inherit; color: inherit; }
  button { cursor: pointer; }

  .topbar {
    position: sticky; top: 0; z-index: 40;
    display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 10px 16px;
    padding: 10px 18px; background: rgba(255,255,255,0.96); backdrop-filter: blur(8px);
    border-bottom: 1px solid var(--border);
  }
  .brand { display: flex; flex-wrap: wrap; align-items: center; gap: 10px; }
  .brand-title { font-size: 15px; font-weight: 700; letter-spacing: -0.01em; }
  .brand-badge {
    font-size: 11px; font-family: var(--font-mono); padding: 2px 7px; border-radius: 999px;
    background: var(--accent-soft); color: var(--accent); border: 1px solid var(--accent-border);
  }
  .meta-strip { display: flex; flex-wrap: wrap; gap: 6px; font-size: 11.5px; color: var(--text-secondary); }
  .meta-pill { padding: 2px 8px; border-radius: 6px; background: var(--bg-subtle); border: 1px solid var(--border); white-space: nowrap; }
  .tabs-nav { display: flex; flex-wrap: wrap; gap: 6px; }
  .tab-btn {
    padding: 6px 12px; border-radius: 7px; border: 1px solid var(--border); background: var(--bg-surface);
    color: var(--text-secondary); font-weight: 500; transition: all .15s; white-space: nowrap;
  }
  .tab-btn:hover { background: var(--bg-hover); color: var(--text-primary); }
  .tab-btn.active { background: var(--accent); color: #fff; border-color: var(--accent); }

  .container { max-width: 1740px; margin: 0 auto; padding: 14px 16px 28px; }
  .hidden { display: none !important; }

  .sentence-panel {
    background: var(--bg-surface); border: 1px solid var(--border); border-radius: var(--radius);
    box-shadow: var(--shadow-sm); margin-bottom: 12px; overflow: hidden;
  }
  .group-tabs {
    display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 8px;
    padding: 7px 12px; background: var(--bg-subtle); border-bottom: 1px solid var(--border);
  }
  .sentence-bar { display: flex; flex-wrap: wrap; gap: 6px; padding: 9px 12px; max-height: 150px; overflow: auto; }
  .sent-chip {
    display: inline-flex; align-items: center; gap: 5px; padding: 4px 8px;
    border-radius: 6px; border: 1px solid var(--border); background: var(--bg-subtle);
    font-size: 12px; transition: all .15s; max-width: 100%;
  }
  .sent-chip:hover { border-color: var(--accent-border); background: var(--bg-hover); }
  .sent-chip.active { background: var(--accent-soft); border-color: var(--accent); color: #1d4ed8; font-weight: 600; }
  .sent-chip .sid { font-family: var(--font-mono); font-size: 11px; opacity: 0.78; }
  .sent-chip .gdot { width: 7px; height: 7px; border-radius: 50%; flex-shrink: 0; }
  .sent-chip .scnt { font-size: 10.5px; color: var(--text-muted); font-family: var(--font-mono); }

  .workspace { display: grid; grid-template-columns: minmax(0, 1fr) 430px; gap: 12px; align-items: start; }
  @media (max-width: 1240px) { .workspace { grid-template-columns: minmax(0, 1fr); } }
  .main-col { display: flex; flex-direction: column; gap: 12px; min-width: 0; }
  .card {
    background: var(--bg-surface); border: 1px solid var(--border); border-radius: var(--radius);
    box-shadow: var(--shadow-sm); overflow: hidden; min-width: 0;
  }
  .card-header {
    display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 8px 12px;
    padding: 9px 12px; background: var(--bg-subtle); border-bottom: 1px solid var(--border);
  }
  .card-title { font-weight: 600; font-size: 13px; display: flex; flex-wrap: wrap; align-items: center; gap: 8px; }
  .toolbar { display: flex; flex-wrap: wrap; align-items: center; gap: 6px 10px; padding: 8px 12px; border-bottom: 1px solid var(--border); background: #fcfdff; }
  .btn-group { display: inline-flex; flex-wrap: wrap; gap: 4px; align-items: center; }
  .group-label { font-size: 11px; color: var(--text-muted); margin-right: 2px; white-space: nowrap; }
  .ctl-btn {
    padding: 4px 9px; border-radius: 5px; border: 1px solid var(--border); background: var(--bg-surface);
    font-size: 11.5px; color: var(--text-secondary); white-space: nowrap; transition: all .12s;
  }
  .ctl-btn:hover { background: var(--bg-hover); color: var(--text-primary); }
  .ctl-btn.active { background: var(--accent-soft); border-color: var(--accent); color: #1d4ed8; font-weight: 600; }
  .toggle-label {
    display: inline-flex; align-items: center; gap: 4px; padding: 3px 8px; border-radius: 5px;
    border: 1px solid var(--border); background: var(--bg-surface); font-size: 11.5px;
    color: var(--text-secondary); cursor: pointer; user-select: none; white-space: nowrap;
  }
  .toggle-label input { margin: 0; accent-color: var(--accent); }
  .toggle-label.checked { border-color: var(--accent-border); background: var(--accent-soft); color: #1e40af; }

  .dep-filter-bar {
    display: flex; flex-wrap: wrap; align-items: center; gap: 5px;
    padding: 7px 12px; border-bottom: 1px solid var(--border); background: var(--bg-subtle);
  }
  .dep-chip {
    display: inline-flex; align-items: center; gap: 5px; padding: 2px 8px; border-radius: 999px;
    border: 1px solid var(--border); background: var(--bg-surface); font-size: 11px;
    font-family: var(--font-mono); transition: all .12s; white-space: nowrap;
  }
  .dep-chip .dot { width: 7px; height: 7px; border-radius: 50%; flex-shrink: 0; }
  .dep-chip.active { border-color: #1e293b; background: #1e293b; color: #fff; }
  .dep-chip.dimmed { opacity: 0.42; }

  /* L9 构式胶囊条 */
  .construction-banner {
    display: flex; flex-wrap: wrap; align-items: center; gap: 6px;
    padding: 8px 12px; border-bottom: 1px solid var(--border); background: #f8faff;
    font-size: 12px;
  }
  .const-pill {
    display: inline-flex; align-items: center; gap: 6px; padding: 4px 9px; border-radius: 6px;
    border: 1.2px solid #cbd5e1; background: #fff; font-size: 12px;
    cursor: pointer; transition: all .14s; max-width: 100%;
  }
  .const-pill:hover { transform: translateY(-1px); box-shadow: 0 2px 6px rgba(15,23,42,0.08); }
  .const-pill.active { box-shadow: 0 0 0 2px rgba(37,99,235,0.28); font-weight: 600; }
  .const-pill.superseded { opacity: 0.58; border-style: dashed; }
  .cat-tag {
    display: inline-block; padding: 1px 5px; border-radius: 4px; font-size: 10px;
    font-family: var(--font-mono); font-weight: 700; color: #fff; white-space: nowrap;
  }
  .pass-tag {
    display: inline-block; padding: 1px 5px; border-radius: 4px; font-size: 10px;
    font-family: var(--font-mono); background: #f1f5f9; color: #475569; border: 1px solid #cbd5e1;
    white-space: nowrap;
  }

  /* 交互正文带 */
  .sentence-ribbon {
    padding: 11px 14px; border-bottom: 1px solid var(--border);
    font-family: var(--font-ja); font-size: 16.5px; line-height: 2.1;
    display: flex; flex-wrap: wrap; align-items: baseline; gap: 1px 0;
  }
  .rib-tok {
    display: inline-block; padding: 1px 3px; margin: 0 1px; border-radius: 4px;
    border-bottom: 2.5px solid transparent; cursor: pointer; transition: all .12s;
  }
  .rib-tok:hover { background: #e0ecff; }
  .rib-tok.selected { background: #dbeafe; border-bottom-color: #2563eb; font-weight: 600; }
  .rib-tok.head-rel { background: #fef3c7; border-bottom-color: #d97706; }
  .rib-tok.dep-rel { background: #dcfce7; border-bottom-color: #16a34a; }
  .rib-tok.ancestor { background: #f3e8ff; border-bottom-color: #9333ea; }
  /* 构式三段联动高亮 */
  .rib-tok.const-skel { background: #ffe4e6; border-bottom-color: #e11d48; font-weight: 700; color: #881337; }
  .rib-tok.const-arg { background: #fef9c3; border-bottom: 2px dashed #ca8a04; }
  .rib-tok.const-tail { background: #dcfce7; border-bottom-color: #15803d; font-weight: 600; color: #14532d; }
  .rib-tok.const-cons { background: #ede9fe; border-bottom-color: #7c3aed; }

  .rib-summary {
    display: flex; flex-wrap: wrap; gap: 8px 14px; padding: 6px 14px; font-size: 11.5px;
    color: var(--text-secondary); background: #fafbfd; border-bottom: 1px solid var(--border);
  }
  .legend-dot { display: inline-block; width: 8px; height: 8px; border-radius: 2px; margin-right: 4px; vertical-align: middle; }

  .canvas-wrap { position: relative; overflow: auto; background: #ffffff; min-height: 260px; max-height: 680px; padding: 8px 10px; }
  svg.dep-svg { display: block; user-select: none; }
  .svg-edge { transition: opacity .15s; cursor: pointer; }
  .svg-edge.dim { opacity: 0.14; }
  .svg-edge.hi path { stroke-width: 2.4 !important; }
  .svg-node { cursor: pointer; transition: opacity .15s; }
  .svg-node.dim { opacity: 0.25; }
  .svg-node rect.card-bg { transition: stroke .12s, fill .12s; }
  .svg-node:hover rect.card-bg { stroke: #2563eb; stroke-width: 1.8; }

  .table-scroll { max-height: 360px; overflow: auto; }
  table.data-table { width: 100%; border-collapse: collapse; font-size: 12px; }
  table.data-table th {
    position: sticky; top: 0; z-index: 2; background: var(--bg-subtle);
    text-align: left; padding: 7px 10px; border-bottom: 1px solid var(--border-strong);
    color: var(--text-secondary); font-weight: 600; white-space: nowrap;
  }
  table.data-table td { padding: 6px 10px; border-bottom: 1px solid var(--border); vertical-align: top; }
  table.data-table tr { cursor: pointer; }
  table.data-table tbody tr:hover { background: var(--bg-hover); }
  table.data-table tbody tr.selected { background: var(--accent-soft); }
  .ja { font-family: var(--font-ja); }
  .mono { font-family: var(--font-mono); font-size: 11px; }
  .badge {
    display: inline-block; padding: 1px 6px; border-radius: 4px; font-size: 11px;
    font-family: var(--font-mono); border: 1px solid transparent; white-space: nowrap;
  }
  .badge-scope-intra { background: #f1f5f9; color: #475569; border-color: #cbd5e1; }
  .badge-scope-inter { background: #eff6ff; color: #1d4ed8; border-color: #bfdbfe; }
  .badge-scope-root { background: #fef2f2; color: #b91c1c; border-color: #fecaca; }
  .badge-warn { background: #fffbeb; color: #b45309; border-color: #fde68a; }
  .badge-ok { background: #f0fdf4; color: #15803d; border-color: #bbf7d0; }
  .badge-excl { background: #fef2f2; color: #991b1b; border-color: #fecaca; }

  /* 右侧检查器 */
  .inspector-sticky { position: sticky; top: 64px; max-height: calc(100vh - 80px); display: flex; flex-direction: column; }
  .inspector-body { padding: 12px; overflow: auto; display: flex; flex-direction: column; gap: 12px; }
  .kv-grid { display: grid; grid-template-columns: 88px minmax(0, 1fr); gap: 5px 8px; font-size: 12px; }
  .kv-k { color: var(--text-muted); font-size: 11.5px; }
  .kv-v { word-break: break-word; }
  .sec-heading {
    font-size: 11.5px; font-weight: 700; color: var(--text-secondary);
    letter-spacing: 0.02em; margin: 0 0 6px;
    padding-bottom: 4px; border-bottom: 1px solid var(--border);
    display: flex; align-items: center; justify-content: space-between; gap: 6px;
  }
  .link-list { display: flex; flex-direction: column; gap: 4px; }
  .link-item {
    display: flex; align-items: center; justify-content: space-between; gap: 6px;
    padding: 5px 8px; border-radius: 6px; border: 1px solid var(--border); background: var(--bg-subtle);
    font-size: 12px; text-align: left; width: 100%;
  }
  .link-item:hover { border-color: var(--accent-border); background: var(--bg-hover); }
  .chain-crumbs { display: flex; flex-wrap: wrap; align-items: center; gap: 4px; }
  .crumb-btn {
    padding: 2px 6px; border-radius: 4px; border: 1px solid var(--border); background: var(--bg-subtle);
    font-family: var(--font-ja); font-size: 11.5px;
  }
  .crumb-btn:hover { border-color: var(--accent); color: var(--accent); }
  pre.json-box {
    margin: 0; padding: 9px; border-radius: 6px; background: #0f172a; color: #e2e8f0;
    font: 11px/1.45 var(--font-mono); overflow: auto; max-height: 240px; white-space: pre-wrap; word-break: break-all;
  }

  /* 模拟教育语法动态词条预览卡片 */
  .entry-preview {
    border: 1.5px solid #bfdbfe; border-radius: 9px; background: #ffffff;
    box-shadow: 0 3px 10px rgba(37, 99, 235, 0.07); overflow: hidden;
  }
  .entry-preview.modal-sim {
    border-color: #93c5fd; box-shadow: 0 8px 22px rgba(15, 23, 42, 0.14); max-width: 380px;
  }
  .entry-head {
    padding: 10px 12px; background: linear-gradient(180deg, #f8fbff 0%, #eff6ff 100%);
    border-bottom: 1px solid #dbeafe;
  }
  .entry-title-row { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 6px; }
  .entry-canonical { font-family: var(--font-ja); font-size: 16px; font-weight: 700; color: #0f172a; }
  .entry-sub { font-size: 12px; color: #1e40af; font-weight: 600; margin-top: 2px; }
  .entry-body { padding: 10px 12px; display: flex; flex-direction: column; gap: 9px; font-size: 12.5px; }
  .formula-box {
    padding: 7px 10px; border-radius: 6px; background: #f8fafc; border: 1px solid #e2e8f0;
    font-family: var(--font-ja); font-size: 13px; color: #0f172a; word-break: break-word;
  }
  .tail-chip {
    display: inline-flex; align-items: center; gap: 5px; padding: 3px 8px; border-radius: 5px;
    background: #f0fdf4; border: 1px solid #bbf7d0; color: #166534; font-size: 11.5px;
  }
  .constituent-strip { display: flex; flex-wrap: wrap; gap: 5px; }
  .const-cell {
    display: inline-flex; flex-direction: column; align-items: center;
    padding: 4px 8px; border-radius: 6px; border: 1px solid #e2e8f0; background: #fff; min-width: 54px;
  }
  .const-cell .c-lbl { font-size: 10px; color: var(--text-muted); }
  .const-cell .c-surf { font-family: var(--font-ja); font-size: 13px; font-weight: 700; color: #0f172a; }
  .const-cell .c-var { font-size: 9.5px; color: #be123c; }
  .conn-list { display: flex; flex-direction: column; gap: 4px; }
  .conn-item {
    padding: 4px 8px; border-radius: 5px; font-size: 11.5px; border: 1px solid #e2e8f0; background: #f8fafc; color: var(--text-secondary);
  }
  .conn-item.matched {
    border-color: #86efac; background: #f0fdf4; color: #14532d; font-weight: 600;
  }
  .note-box {
    padding: 6px 9px; border-radius: 6px; background: #fffbeb; border: 1px solid #fde68a;
    font-size: 11.5px; color: #78350f;
  }

  /* KPI 与审计总览 */
  .kpi-grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(170px, 1fr)); gap: 10px; margin-bottom: 14px; }
  .kpi-card {
    background: var(--bg-surface); border: 1px solid var(--border); border-radius: var(--radius);
    padding: 12px 14px; box-shadow: var(--shadow-sm);
  }
  .kpi-val { font-size: 22px; font-weight: 700; font-family: var(--font-mono); color: #0f172a; }
  .kpi-lbl { font-size: 11.5px; color: var(--text-secondary); margin-top: 2px; }
  .grid-cards { display: grid; grid-template-columns: repeat(auto-fill, minmax(340px, 1fr)); gap: 12px; }
  .cat-section { margin-bottom: 18px; }
  .cat-header {
    display: flex; align-items: center; justify-content: space-between; gap: 10px;
    margin: 0 0 10px; padding-bottom: 6px; border-bottom: 2px solid var(--border);
  }
  .stat-bar-bg { height: 6px; background: #e2e8f0; border-radius: 999px; overflow: hidden; margin-top: 4px; }
  .stat-bar-fill { height: 100%; border-radius: 999px; }
  .ex-chip {
    display: inline-block; padding: 2px 7px; margin: 2px 4px 2px 0; border-radius: 5px;
    border: 1px solid var(--border); background: var(--bg-subtle); font-size: 11.5px;
    cursor: pointer; transition: all .12s;
  }
  .ex-chip:hover { border-color: var(--accent); background: var(--accent-soft); color: #1d4ed8; }
  .prose-card { padding: 16px 18px; line-height: 1.7; }
  .prose-card h3 { margin: 0 0 8px; font-size: 14.5px; color: var(--text-primary); }
  .prose-card ul { margin: 6px 0 12px; padding-left: 20px; }
  .prose-card li { margin-bottom: 6px; }
  .arch-flow { display: grid; grid-template-columns: repeat(auto-fit, minmax(220px, 1fr)); gap: 10px; margin-top: 10px; }
  .arch-box { padding: 10px 12px; border-radius: 7px; border: 1px solid var(--border); background: var(--bg-subtle); }
  .arch-box h4 { margin: 0 0 5px; font-size: 12.5px; font-family: var(--font-mono); color: var(--accent); }
  .pattern-table { width: 100%; border-collapse: collapse; margin-top: 8px; font-size: 12.5px; }
  .pattern-table th, .pattern-table td { padding: 7px 10px; border: 1px solid var(--border); text-align: left; }
  .pattern-table th { background: var(--bg-subtle); font-weight: 600; }

__RULES_WORKBENCH_CSS__
</style>
</head>
<body>
<header class="topbar">
  <div class="brand">
    <span class="brand-title">ReadUX · UD 依存与 L9 构式识别检查器</span>
    <span class="brand-badge" id="hdr-provider">ja_ginza</span>
    <div class="meta-strip" id="hdr-meta"></div>
  </div>
  <nav class="tabs-nav" aria-label="主视图切换">
    <button class="tab-btn active" data-tab="inspector">单句检查</button>
    <button class="tab-btn" data-tab="rules">规则管理</button>
    <button class="tab-btn" data-tab="audit">审计与反例</button>
    <button class="tab-btn" data-tab="catalog">UD 图鉴</button>
    <button class="tab-btn" data-tab="synthesis">架构报告</button>
  </nav>
</header>

<main class="container">
  <!-- 视图 1：单句构式与依存检查 -->
  <section id="view-inspector">
    <div class="sentence-panel">
      <div class="group-tabs">
        <div class="btn-group" id="group-filter"></div>
        <span class="mono" style="color:var(--text-muted)">点击构式胶囊或正文词元即可联动高亮骨架、引数槽与尾部 L4 活用</span>
      </div>
      <div class="sentence-bar" id="sentence-bar"></div>
    </div>

    <div class="workspace">
      <div class="main-col">
        <div class="card">
          <div class="card-header">
            <div class="card-title">
              <span id="sent-title"></span>
              <span class="mono" style="color:var(--text-muted)" id="sent-stats"></span>
            </div>
            <div class="btn-group">
              <button class="ctl-btn" id="btn-zoom-out" title="缩小">-</button>
              <span class="mono" id="zoom-label" style="min-width:42px;text-align:center;">100%</span>
              <button class="ctl-btn" id="btn-zoom-in" title="放大">+</button>
              <button class="ctl-btn" id="btn-zoom-reset">重置</button>
              <button class="ctl-btn" id="btn-export-svg">导出 SVG</button>
            </div>
          </div>

          <div class="toolbar">
            <div class="btn-group">
              <span class="group-label">视角:</span>
              <button class="ctl-btn active" data-mode="arc">Token 弧线图</button>
              <button class="ctl-btn" data-mode="bunsetsu">文节係り受け</button>
              <button class="ctl-btn" data-mode="tree">层级依存树</button>
            </div>
            <div class="btn-group">
              <span class="group-label">边范围:</span>
              <button class="ctl-btn active" data-scope="all">全部</button>
              <button class="ctl-btn" data-scope="inter">仅跨文节骨架</button>
              <button class="ctl-btn" data-scope="intra">仅文节内部</button>
            </div>
            <div class="btn-group">
              <span class="group-label">箭头方向:</span>
              <button class="ctl-btn active" data-dir="dep2head">从属 → 主辞</button>
              <button class="ctl-btn" data-dir="head2dep">主辞 → 从属</button>
            </div>
            <div class="btn-group">
              <label class="toggle-label checked"><input type="checkbox" id="opt-const" checked />构式托盘</label>
              <label class="toggle-label checked"><input type="checkbox" id="opt-bunsetsu" checked />文节托盘</label>
              <label class="toggle-label checked"><input type="checkbox" id="opt-clause" checked />小句区间</label>
              <label class="toggle-label"><input type="checkbox" id="opt-entity" />NER 实体</label>
              <label class="toggle-label checked"><input type="checkbox" id="opt-align" checked />UniDic 对齐</label>
              <label class="toggle-label"><input type="checkbox" id="opt-lemma" />词元/Tag</label>
            </div>
          </div>

          <div class="dep-filter-bar" id="dep-filter-bar"></div>
          <div class="construction-banner" id="construction-banner"></div>
          <div class="sentence-ribbon" id="sentence-ribbon"></div>
          <div class="rib-summary">
            <span><span class="legend-dot" style="background:#e11d48"></span>构式骨架 (Skeleton)</span>
            <span><span class="legend-dot" style="background:#ca8a04"></span>语境引数槽 (Argument)</span>
            <span><span class="legend-dot" style="background:#15803d"></span>尾部 L4 活用 (Tail)</span>
            <span><span class="legend-dot" style="background:#7c3aed"></span>被修饰后项</span>
            <span><span class="legend-dot" style="background:#2563eb"></span>当前词元</span>
            <span style="margin-left:auto;color:var(--text-muted)">双击画布空白清除选择</span>
          </div>

          <div class="canvas-wrap" id="canvas-wrap">
            <svg class="dep-svg" id="dep-svg" xmlns="http://www.w3.org/2000/svg"></svg>
          </div>
        </div>

        <div class="card">
          <div class="card-header">
            <div class="btn-group" id="subtable-tabs">
              <button class="ctl-btn active" data-subtab="constructions">构式对象明细</button>
              <button class="ctl-btn" data-subtab="diagnostics">匹配与反例轨迹</button>
              <button class="ctl-btn" data-subtab="relations">依存边明细</button>
              <button class="ctl-btn" data-subtab="tokens">GiNZA 词元</button>
              <button class="ctl-btn" data-subtab="spans">文节与小句</button>
              <button class="ctl-btn" data-subtab="alignments">UniDic 对齐与 L4/阴影</button>
            </div>
            <span class="mono" style="color:var(--text-muted)" id="subtable-count"></span>
          </div>
          <div class="table-scroll" id="subtable-body"></div>
        </div>
      </div>

      <aside class="card inspector-sticky">
        <div class="card-header">
          <div class="card-title">检查器 <span class="mono" id="insp-id" style="color:var(--accent)"></span></div>
          <div class="btn-group">
            <button class="ctl-btn active" id="btn-preview-panel" title="模拟右侧固定栏完整词条">Panel 态</button>
            <button class="ctl-btn" id="btn-preview-modal" title="模拟正文悬浮气泡紧凑词条">Modal 态</button>
            <button class="ctl-btn" id="btn-copy-json">复制 JSON</button>
          </div>
        </div>
        <div class="inspector-body" id="inspector-body"></div>
      </aside>
    </div>
  </section>

  <!-- 视图 2：L9 构式规则查看与编辑（设计原型） -->
  <section id="view-rules" class="hidden"></section>

  <!-- 视图 3：构式审计总览与反例 -->
  <section id="view-audit" class="hidden"></section>

  <!-- 视图 3：UD 标签图鉴与统计 -->
  <section id="view-catalog" class="hidden"></section>

  <!-- 视图 4：3-Pass 架构与实测报告 -->
  <section id="view-synthesis" class="hidden"></section>
</main>

<script>
const VIEWER_DATA = __VIEWER_DATA__;

const CONST_CAT_META = {
  compound_postposition: { code: "G1", name: "复合格助词", color: "#e11d48", soft: "#fff1f2" },
  clausal_connective:    { code: "G2", name: "复合接续与形式名词", color: "#d97706", soft: "#fffbeb" },
  functional_predicate:  { code: "G3", name: "功能谓语与敬语", color: "#2563eb", soft: "#eff6ff" },
  correlative_frame:     { code: "G4", name: "非连续呼应框架", color: "#7c3aed", soft: "#f5f3ff" },
  adnominal_quotation:   { code: "G5", name: "连体同位引用", color: "#0891b2", soft: "#ecfeff" },
  discourse_connective:  { code: "G6", name: "话语逻辑接续", color: "#0284c7", soft: "#f0f9ff" },
  idiomatic_collocation: { code: "G7", name: "格框架惯用搭配", color: "#059669", soft: "#ecfdf5" },
};

const PASS_META = {
  pass1_local_core:        { code: "P1", label: "Pass 1 · 局部紧邻核心" },
  pass2_cross_bunsetsu:    { code: "P2", label: "Pass 2 · 跨文节接续与搭配" },
  pass3_correlative_frame: { code: "P3", label: "Pass 3 · 非连续呼应框架" },
};

const DEP_META = {
  ROOT:     { cat: "root",   name: "句根 (Root)",       color: "#dc2626", desc: "全句核心谓语，目标端点为 {kind:'root'}。", readux: "定位 sentence.root 及句子中心谓语" },
  nsubj:    { cat: "core",   name: "名词主语",           color: "#2563eb", desc: "名词/代词充当谓语主语（常伴随 が / は）。", readux: "L8 主格核心；结构骨架" },
  csubj:    { cat: "core",   name: "小句主语",           color: "#1d4ed8", desc: "由动词/形容词小句（常配 の / こと）充当主语。", readux: "L7/L8 准体名词主语" },
  obj:      { cat: "core",   name: "直接宾语",           color: "#0284c7", desc: "他动词的直接受事对象（常伴随 を）。", readux: "L8 対格核心；G7 搭配论元边" },
  ccomp:    { cat: "core",   name: "补语从句",           color: "#0369a1", desc: "作为思考/言说动词内容补足的完整小句。", readux: "L7/L8 引用与补语从句边界" },
  obl:      { cat: "clause", name: "斜格/补足语",        color: "#0d9488", desc: "带格助词或复合辞的时间、地点、对象、视角修饰谓语。", readux: "L8 各类格成分；G1/G2 外挂边" },
  advcl:    { cat: "clause", name: "状语从句/连用修饰",  color: "#059669", desc: "修饰谓语的从句或连用谓词。", readux: "L4 补助；L9 复句与功能谓语连接" },
  advmod:   { cat: "clause", name: "副词修饰",           color: "#10b981", desc: "副词修饰谓语（如 必ずしも、決して、一向）。", readux: "Pass 3 陈述副词呼应定位锚点" },
  acl:      { cat: "nom",    name: "连体修饰从句",       color: "#7c3aed", desc: "用言小句修饰后面的体言或形式名词（如 せいで、以上、わけ）。", readux: "L9 G2/G3 前接小句容错边类" },
  nmod:     { cat: "nom",    name: "名词领属/连体修饰",  color: "#8b5cf6", desc: "名词通过「の」「といった」「という」等修饰另一名词。", readux: "L7 名词短语核心与 G5 同位修饰" },
  amod:     { cat: "nom",    name: "形容词修饰",         color: "#a855f7", desc: "连体词修饰名词。", readux: "L7 名词词组内部修饰" },
  det:      { cat: "nom",    name: "指示限定词",         color: "#c026d3", desc: "指示连体词（この、その）限定体言。", readux: "指示指代与名词边界" },
  nummod:   { cat: "nom",    name: "数量修饰",           color: "#db2777", desc: "数词或数量表达修饰体言。", readux: "数量结构与反例排除（如 5人以上）" },
  case:     { cat: "func",   name: "格助词/复合辞起点",  color: "#d97706", desc: "标明体言格角色或作为复合辞首节点。", readux: "L8 格助词；G1 复合格助词起点" },
  mark:     { cat: "func",   name: "从句连接/标记",      color: "#ea580c", desc: "连接从句或作为复合接续首节点。", readux: "L4 连接器；G2 复合接续起点" },
  aux:      { cat: "func",   name: "助动词",             color: "#f59e0b", desc: "附着于谓词核心的助动词。", readux: "L4 活用链与 L9 尾活用复用" },
  cop:      { cat: "func",   name: "判断系词",           color: "#b45309", desc: "名词或形容动词后的判断词。", readux: "L4 谓语判断证据" },
  fixed:    { cat: "func",   name: "固定多词功能表达",   color: "#e11d48", desc: "绑定至前置功能词的语法化聚合边。", readux: "L9 Pass 1 快速唤醒锚点之一" },
  compound: { cat: "struct", name: "复合词构词",         color: "#4f46e5", desc: "跨 token 构词或 GiNZA 对形式名词的紧邻挂接。", readux: "L7.1 构词；L9 容错边类兼容" },
  cc:       { cat: "struct", name: "并列/逻辑连接词",    color: "#0ea5e9", desc: "句首或句中连接话语的逻辑连词。", readux: "G6 话语逻辑接续核心特征" },
  punct:    { cat: "struct", name: "标点符号",           color: "#94a3b8", desc: "句读点与引号。", readux: "QuoteScope 与句界约束" },
  dep:      { cat: "struct", name: "未定/兜底依存",      color: "#64748b", desc: "兜底依存边。", readux: "边界异常监测" },
};

const CAT_INFO = [
  { key: "root",   title: "句根 (Root)" },
  { key: "core",   title: "核心论元与补语 (Core Arguments)" },
  { key: "clause", title: "从句与非核心修饰 (Clausal & Adverbial)" },
  { key: "nom",    title: "体言与名词短语修饰 (Nominal Modifiers)" },
  { key: "func",   title: "功能词与固定构式 (Function Words & Fixed)" },
  { key: "struct", title: "构词、并列与标点 (Compound, Conj & Struct)" },
];

const POS_COLOR = {
  NOUN: "#2563eb", PROPN: "#1d4ed8", PRON: "#0284c7",
  VERB: "#059669", ADJ: "#7c3aed", ADV: "#0d9488",
  ADP: "#d97706", AUX: "#ea580c", SCONJ: "#e11d48", CCONJ: "#0ea5e9",
  DET: "#c026d3", NUM: "#db2777", PUNCT: "#94a3b8", PART: "#f59e0b",
};

const state = {
  tab: "inspector",
  groupFilter: "all",
  sampleIdx: 0,
  mode: "arc",
  scope: "all",
  dir: "dep2head",
  showConst: true,
  showBunsetsu: true,
  showClause: true,
  showEntity: false,
  showAlign: true,
  showLemma: false,
  activeLabels: new Set(Object.keys(DEP_META)),
  selected: null,
  hoverTokenId: null,
  subtab: "constructions",
  previewStyle: "panel", // panel | modal
  zoom: 1,
};

function currentSample() { return VIEWER_DATA.samples[state.sampleIdx]; }
function depMeta(label) { return DEP_META[label] || { cat: "struct", name: label, color: "#64748b", desc: "UD 依存关系", readux: "-" }; }
function catMeta(cat) { return CONST_CAT_META[cat] || { code: "G?", name: cat, color: "#475569", soft: "#f8fafc" }; }
function passMeta(p) { return PASS_META[p] || { code: "P?", label: p }; }
function esc(str) {
  return String(str ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
}

function rangeOverlaps(a, b) { return a[0] < b[1] && b[0] < a[1]; }

function autoSelectPrimaryConstruction(sample) {
  const occs = sample.construction?.occurrences || [];
  if (!occs.length) return null;
  const primary = occs.find((o) => !o.superseded_by_occurrence_id) || occs[0];
  return { type: "construction", id: primary.id };
}

function buildIndex(sample) {
  const nodes = sample.source.nodes;
  const rels = sample.source.relations;
  const byId = new Map(nodes.map((n) => [n.id, n]));
  const tokens = nodes.filter((n) => n.kind === "token").sort((a, b) => a.text_ranges[0][0] - b.text_ranges[0][0]);
  const tokOrder = new Map(tokens.map((t, i) => [t.id, i]));
  const bunsetsus = nodes.filter((n) => n.kind === "bunsetsu").sort((a, b) => a.text_ranges[0][0] - b.text_ranges[0][0]);
  const clauses = nodes.filter((n) => n.kind === "clause").sort((a, b) => a.text_ranges[0][0] - b.text_ranges[0][0]);
  const entities = nodes.filter((n) => n.kind === "entity");
  const sentences = nodes.filter((n) => n.kind === "sentence");

  const tokToBunsetsu = new Map();
  bunsetsus.forEach((b) => b.members.forEach((tid) => tokToBunsetsu.set(tid, b)));
  const tokToClauses = new Map();
  clauses.forEach((c) => c.members.forEach((tid) => {
    if (!tokToClauses.has(tid)) tokToClauses.set(tid, []);
    tokToClauses.get(tid).push(c);
  }));

  const outRel = new Map();
  const inRels = new Map();
  tokens.forEach((t) => inRels.set(t.id, []));
  rels.forEach((r) => {
    outRel.set(r.source.id, r);
    if (r.target.kind === "node") {
      if (!inRels.has(r.target.id)) inRels.set(r.target.id, []);
      inRels.get(r.target.id).push(r);
    }
  });

  const relMeta = new Map();
  rels.forEach((r) => {
    const sb = tokToBunsetsu.get(r.source.id);
    const tb = r.target.kind === "node" ? tokToBunsetsu.get(r.target.id) : null;
    const scope = r.target.kind === "root" ? "root" : (sb && tb && sb.id === tb.id ? "intra" : "inter");
    relMeta.set(r.id, { scope, srcBunsetsu: sb, tgtBunsetsu: tb });
  });

  const nonExactTokens = new Map();
  (sample.alignment_groups || []).forEach((g) => {
    if (g.cardinality !== "1:1" || g.status !== "complete") {
      g.provider_tokens.forEach((pt) => nonExactTokens.set(pt.id, g));
    }
  });

  const occs = sample.construction?.occurrences || [];
  const occById = new Map(occs.map((o) => [o.id, o]));
  const shadowedSet = new Set(sample.construction?.shadowed_l4_operator_ids || []);

  // 建立 token -> 命中构式反查（通过字符区间交集映射到 morpheme_index）
  const tokToConstRefs = new Map();
  const mIndex = sample.construction?.morpheme_index || {};
  tokens.forEach((t) => {
    const tr = t.text_ranges[0];
    const refs = [];
    const seen = new Set();
    sample.morphemes.forEach((m, mi) => {
      if (rangeOverlaps(tr, m.char_range)) {
        (mIndex[String(mi)] || []).forEach((ref) => {
          const key = `${ref.occurrence_id}:${ref.hit_role}`;
          if (!seen.has(key)) { seen.add(key); refs.push(ref); }
        });
      }
    });
    tokToConstRefs.set(t.id, refs);
  });

  return {
    nodes, rels, byId, tokens, tokOrder, bunsetsus, clauses, entities, sentences,
    tokToBunsetsu, tokToClauses, outRel, inRels, relMeta, nonExactTokens,
    occs, occById, shadowedSet, tokToConstRefs,
  };
}

function getAncestors(idx, tokenId) {
  const path = [];
  const seen = new Set();
  let cur = tokenId;
  while (cur && !seen.has(cur)) {
    seen.add(cur);
    const r = idx.outRel.get(cur);
    if (!r) break;
    path.push({ tokenId: cur, rel: r });
    cur = r.target.kind === "node" ? r.target.id : null;
  }
  return path;
}

function relationPassesFilter(idx, r) {
  if (!state.activeLabels.has(r.label)) return false;
  const scope = idx.relMeta.get(r.id).scope;
  if (state.scope === "inter" && scope === "intra") return false;
  if (state.scope === "intra" && scope !== "intra") return false;
  return true;
}

function renderHeader() {
  const meta = VIEWER_DATA.meta;
  const rulesCount = (VIEWER_DATA.rules_catalog?.rules || []).length;
  document.getElementById("hdr-provider").textContent = `${meta.model} ${meta.model_version}`;
  document.getElementById("hdr-meta").innerHTML = [
    `<span class="meta-pill">规则库: ${rulesCount}</span>`,
    `<span class="meta-pill">样本句: ${VIEWER_DATA.samples.length}</span>`,
    `<span class="meta-pill">构式命中: ${meta.total_constructions}</span>`,
    `<span class="meta-pill">覆盖大类: ${meta.covered_categories}/7</span>`,
    `<span class="meta-pill">反例误报: ${meta.counter_false_positives}</span>`,
  ].join("");
}

function renderSentenceBar() {
  const all = VIEWER_DATA.samples;
  const counts = {
    idiom_logic: all.filter((s) => s.group === "idiom_logic").length,
    complex: all.filter((s) => s.group === "complex").length,
    expanded_target: all.filter((s) => s.group === "expanded_target").length,
    counter_example: all.filter((s) => s.group === "counter_example").length,
  };

  const grpEl = document.getElementById("group-filter");
  grpEl.innerHTML = [
    ["all", `全部 (${all.length})`],
    ["idiom_logic", `既有惯用/逻辑 (${counts.idiom_logic})`],
    ["complex", `既有中长句 (${counts.complex})`],
    ["expanded_target", `扩充靶向 (${counts.expanded_target})`],
    ["counter_example", `反例对照 (${counts.counter_example})`],
  ].map(([k, lbl]) => `<button class="ctl-btn ${state.groupFilter === k ? "active" : ""}" data-grp="${k}">${lbl}</button>`).join("");

  grpEl.querySelectorAll("[data-grp]").forEach((btn) => {
    btn.onclick = () => {
      state.groupFilter = btn.dataset.grp;
      const firstVisible = all.findIndex((s) => state.groupFilter === "all" || s.group === state.groupFilter);
      if (firstVisible >= 0 && state.groupFilter !== "all" && currentSample().group !== state.groupFilter) {
        state.sampleIdx = firstVisible;
        state.selected = autoSelectPrimaryConstruction(currentSample());
        state.hoverTokenId = null;
      }
      renderAll();
    };
  });

  const gColors = { idiom_logic: "#e11d48", complex: "#2563eb", expanded_target: "#7c3aed", counter_example: "#059669" };
  const bar = document.getElementById("sentence-bar");
  bar.innerHTML = all.map((s, i) => {
    if (state.groupFilter !== "all" && s.group !== state.groupFilter) return "";
    const ocnt = (s.construction?.occurrences || []).filter((o) => !o.superseded_by_occurrence_id).length;
    const excl = (s.construction?.diagnostics || []).filter((d) => d.outcome === "excluded").length;
    const badgeTxt = s.group === "counter_example" ? `${ocnt}误/${excl}拦` : `${ocnt}构`;
    return `<button class="sent-chip ${i === state.sampleIdx ? "active" : ""}" data-idx="${i}" title="${esc(s.text)}">
      <span class="gdot" style="background:${gColors[s.group] || "#64748b"}"></span>
      <span class="sid">${esc(s.id)}</span>
      <span>${esc(s.title)}</span>
      <span class="scnt">${badgeTxt}</span>
    </button>`;
  }).join("");
  bar.querySelectorAll(".sent-chip").forEach((btn) => {
    btn.onclick = () => {
      state.sampleIdx = Number(btn.dataset.idx);
      state.selected = autoSelectPrimaryConstruction(currentSample());
      state.hoverTokenId = null;
      renderAll();
    };
  });
}

function renderDepFilterBar(sample, idx) {
  const counts = {};
  sample.source.relations.forEach((r) => { counts[r.label] = (counts[r.label] || 0) + 1; });
  const labels = Object.keys(counts).sort((a, b) => counts[b] - counts[a] || a.localeCompare(b));
  const bar = document.getElementById("dep-filter-bar");
  const allOn = labels.every((l) => state.activeLabels.has(l));
  bar.innerHTML = `<span class="group-label">UD 边过滤 (${labels.length}):</span>
    <button class="ctl-btn" id="btn-dep-all" style="padding:2px 7px;font-size:11px;">${allOn ? "全不选" : "全选"}</button>
    ${labels.map((l) => {
      const m = depMeta(l);
      const on = state.activeLabels.has(l);
      return `<button class="dep-chip ${on ? "active" : "dimmed"}" data-dep="${esc(l)}" title="${esc(m.name)}：${esc(m.desc)}">
        <span class="dot" style="background:${m.color}"></span>
        <span>${esc(l)}</span><span style="opacity:.75">(${counts[l]})</span>
      </button>`;
    }).join("")}`;

  bar.querySelector("#btn-dep-all").onclick = () => {
    if (allOn) labels.forEach((l) => state.activeLabels.delete(l));
    else labels.forEach((l) => state.activeLabels.add(l));
    renderInspectorView();
  };
  bar.querySelectorAll(".dep-chip").forEach((btn) => {
    btn.onclick = (e) => {
      const l = btn.dataset.dep;
      if (e.shiftKey || e.altKey) state.activeLabels = new Set([l]);
      else if (state.activeLabels.has(l)) state.activeLabels.delete(l);
      else state.activeLabels.add(l);
      renderInspectorView();
    };
  });

  // L9 构式快速胶囊带
  const banner = document.getElementById("construction-banner");
  const occs = idx.occs;
  const excls = (sample.construction?.diagnostics || []).filter((d) => d.outcome === "excluded");
  if (!occs.length) {
    banner.innerHTML = `<span style="color:var(--text-secondary);font-weight:600;">L9 构式识别:</span>
      <span class="badge badge-ok">0 项命中${sample.group === "counter_example" ? "（反例零误报通过）" : ""}</span>
      ${excls.length ? `<span class="mono" style="color:#991b1b;">已触发 ${excls.length} 条反例排除拦截（见底部“匹配与反例轨迹”）</span>` : ""}`;
  } else {
    banner.innerHTML = `<span style="color:#1e3a8a;font-weight:700;white-space:nowrap;">L9 识别构式 (${occs.length}):</span>` +
      occs.map((o) => {
        const cm = catMeta(o.category);
        const pm = passMeta(o.pass);
        const isSel = state.selected?.type === "construction" && state.selected.id === o.id;
        const isSup = Boolean(o.superseded_by_occurrence_id);
        return `<button class="const-pill ja ${isSel ? "active" : ""} ${isSup ? "superseded" : ""}" data-cid="${esc(o.id)}"
          style="border-color:${cm.color};background:${isSel ? cm.soft : "#fff"}"
          title="${esc(o.title)} · ${esc(o.contextual.instantiated_formula)}">
          <span class="cat-tag" style="background:${cm.color}">${cm.code}</span>
          <span class="pass-tag">${pm.code}</span>
          <strong>${esc(o.canonical_form)}</strong>
          <span class="mono" style="color:var(--text-secondary)">${esc(o.contextual.actual_surface)}</span>
          ${o.tail_inflection ? `<span class="badge badge-ok" style="font-size:10px;">+尾活用</span>` : ""}
          ${isSup ? `<span class="badge badge-warn" style="font-size:10px;">已被P3升级</span>` : ""}
        </button>`;
      }).join("");
    banner.querySelectorAll("[data-cid]").forEach((btn) => {
      btn.onclick = () => selectItem("construction", btn.dataset.cid);
    });
  }
}

function getFocusSets(idx) {
  let focusTokId = state.hoverTokenId;
  if (!focusTokId && state.selected?.type === "token") focusTokId = state.selected.id;

  const selectedRelId = state.selected?.type === "relation" ? state.selected.id : null;
  const selectedConst = state.selected?.type === "construction" ? idx.occById.get(state.selected.id) : null;
  const headIds = new Set();
  const depIds = new Set();
  const ancIds = new Set();
  const relHiIds = new Set();
  const constSkelTokIds = new Set();
  const constArgTokIds = new Set();
  const constTailTokIds = new Set();
  const constConsTokIds = new Set();

  if (selectedConst && !state.hoverTokenId) {
    idx.tokens.forEach((t) => {
      const tr = t.text_ranges[0];
      if (selectedConst.skeleton_ranges.some((sr) => rangeOverlaps(tr, sr))) {
        constSkelTokIds.add(t.id);
      } else if (selectedConst.tail_inflection && rangeOverlaps(tr, selectedConst.tail_inflection.char_range)) {
        constTailTokIds.add(t.id);
      } else if (selectedConst.slots.some((s) => s.role === "consequent" && rangeOverlaps(tr, s.char_range))) {
        constConsTokIds.add(t.id);
      } else if (selectedConst.slots.some((s) => s.role === "argument" && rangeOverlaps(tr, s.char_range))) {
        constArgTokIds.add(t.id);
      }
    });
    // 高亮连接构式内部及引数到骨架的依存边
    const allInvolved = new Set([...constSkelTokIds, ...constArgTokIds, ...constTailTokIds, ...constConsTokIds]);
    idx.rels.forEach((r) => {
      if (allInvolved.has(r.source.id) && (r.target.kind === "root" || allInvolved.has(r.target.id))) {
        relHiIds.add(r.id);
      }
    });
  } else if (focusTokId) {
    const out = idx.outRel.get(focusTokId);
    if (out) {
      relHiIds.add(out.id);
      if (out.target.kind === "node") headIds.add(out.target.id);
    }
    (idx.inRels.get(focusTokId) || []).forEach((r) => {
      relHiIds.add(r.id);
      depIds.add(r.source.id);
    });
    getAncestors(idx, focusTokId).forEach((step) => {
      ancIds.add(step.tokenId);
      if (step.rel.target.kind === "node") ancIds.add(step.rel.target.id);
    });
  } else if (selectedRelId) {
    const r = idx.rels.find((x) => x.id === selectedRelId);
    if (r) {
      relHiIds.add(r.id);
      depIds.add(r.source.id);
      if (r.target.kind === "node") headIds.add(r.target.id);
    }
  } else if (state.selected?.type === "bunsetsu") {
    const b = idx.byId.get(state.selected.id);
    if (b) b.members.forEach((tid) => depIds.add(tid));
  } else if (state.selected?.type === "clause") {
    const c = idx.byId.get(state.selected.id);
    if (c) c.members.forEach((tid) => depIds.add(tid));
  }

  return {
    focusTokId, selectedRelId, selectedConst, headIds, depIds, ancIds, relHiIds,
    constSkelTokIds, constArgTokIds, constTailTokIds, constConsTokIds,
  };
}

function renderRibbon(sample, idx, focus) {
  const ribbon = document.getElementById("sentence-ribbon");
  ribbon.innerHTML = idx.tokens.map((t) => {
    const cls = ["rib-tok"];
    if (focus.constSkelTokIds.has(t.id)) cls.push("const-skel");
    else if (focus.constTailTokIds.has(t.id)) cls.push("const-tail");
    else if (focus.constConsTokIds.has(t.id)) cls.push("const-cons");
    else if (focus.constArgTokIds.has(t.id)) cls.push("const-arg");
    else if (focus.focusTokId === t.id) cls.push("selected");
    else if (focus.headIds.has(t.id)) cls.push("head-rel");
    else if (focus.depIds.has(t.id)) cls.push("dep-rel");
    else if (focus.ancIds.has(t.id)) cls.push("ancestor");

    const refs = idx.tokToConstRefs.get(t.id) || [];
    const refHint = refs.length ? ` | 构式: ${refs.map((r) => `${r.rule_id}(${r.hit_role})`).join(", ")}` : "";
    const out = idx.outRel.get(t.id);
    const tip = `${t.id} ${t.surface} (${t.features.pos}) → ${out ? out.label : ""}${refHint}`;
    return `<span class="${cls.join(" ")}" data-tid="${t.id}" title="${esc(tip)}">${esc(t.surface)}</span>`;
  }).join("");
  ribbon.querySelectorAll(".rib-tok").forEach((el) => {
    el.onclick = () => selectItem("token", el.dataset.tid);
    el.onmouseenter = () => { state.hoverTokenId = el.dataset.tid; updateHighlightsOnly(idx); };
    el.onmouseleave = () => { state.hoverTokenId = null; updateHighlightsOnly(idx); };
  });
}

function updateHighlightsOnly(idx) {
  const sample = currentSample();
  const focus = getFocusSets(idx);
  renderRibbon(sample, idx, focus);

  const svg = document.getElementById("dep-svg");
  const hasFocus = Boolean(
    focus.focusTokId || focus.selectedRelId || focus.selectedConst ||
    state.selected?.type === "bunsetsu" || state.selected?.type === "clause"
  );
  svg.querySelectorAll(".svg-edge").forEach((el) => {
    const isHi = focus.relHiIds.has(el.dataset.rid);
    el.classList.toggle("hi", isHi);
    el.classList.toggle("dim", hasFocus && !isHi);
  });
  svg.querySelectorAll(".svg-node").forEach((el) => {
    const tid = el.dataset.tid;
    if (!tid) return;
    const active = focus.focusTokId === tid || focus.headIds.has(tid) || focus.depIds.has(tid) || focus.ancIds.has(tid)
      || focus.constSkelTokIds.has(tid) || focus.constArgTokIds.has(tid) || focus.constTailTokIds.has(tid) || focus.constConsTokIds.has(tid);
    el.classList.toggle("dim", hasFocus && !active);
  });
}

function svgEl(tag, attrs = {}, text = null) {
  const el = document.createElementNS("http://www.w3.org/2000/svg", tag);
  for (const [k, v] of Object.entries(attrs)) {
    if (v !== null && v !== undefined) el.setAttribute(k, String(v));
  }
  if (text !== null) el.textContent = text;
  return el;
}

function measureTextPx(str, fontSize = 13) {
  let w = 0;
  for (const ch of String(str || "")) w += ch.charCodeAt(0) > 0x2ff ? fontSize * 1.02 : fontSize * 0.58;
  return w;
}

function buildArrowMarkers(svg) {
  const defs = svgEl("defs");
  const colors = new Set(Object.values(DEP_META).map((m) => m.color));
  colors.add("#64748b");
  colors.add("#dc2626");
  colors.forEach((c) => {
    const id = "arr-" + c.replace("#", "");
    const marker = svgEl("marker", {
      id, viewBox: "0 0 10 10", refX: "8.5", refY: "5",
      markerWidth: "6", markerHeight: "6", orient: "auto-start-reverse",
    });
    marker.appendChild(svgEl("path", { d: "M 0 1.5 L 9 5 L 0 8.5 z", fill: c }));
    defs.appendChild(marker);
  });
  svg.appendChild(defs);
}

function spanToXBounds(tokens, box, charRange) {
  const covered = tokens.filter((t) => rangeOverlaps(t.text_ranges[0], charRange));
  if (!covered.length) return null;
  const first = box.get(covered[0].id);
  const last = box.get(covered[covered.length - 1].id);
  return { x1: first.x, x2: last.x + last.w };
}

// 模式 1：Token 弧线图 + L9 构式托盘 + 文节/小句/对齐轨道
function renderArcSvg(svg, sample, idx, focus) {
  const tokens = idx.tokens;
  const padX = 24;
  const gapX = 12;
  const cardH = state.showLemma ? 66 : 48;

  const box = new Map();
  let curX = padX;
  tokens.forEach((t) => {
    const wMain = measureTextPx(t.surface, 15) + 18;
    const wSub = measureTextPx(`${t.features.pos} ${(t.features.bunsetu_position || "").slice(0, 3)}`, 10) + 16;
    const wLem = state.showLemma ? measureTextPx(t.features.lemma || "", 10.5) + 14 : 0;
    const w = Math.max(46, Math.ceil(Math.max(wMain, wSub, wLem)));
    box.set(t.id, { x: curX, w, cx: curX + w / 2, t });
    curX += w + gapX;
  });
  const totalW = Math.max(600, curX + padX - gapX);

  const visibleRels = idx.rels.filter((r) => relationPassesFilter(idx, r));
  const arcRels = visibleRels.filter((r) => r.target.kind === "node");
  const rootRels = visibleRels.filter((r) => r.target.kind === "root");

  const spans = arcRels.map((r) => {
    const a = idx.tokOrder.get(r.source.id);
    const b = idx.tokOrder.get(r.target.id);
    return { r, lo: Math.min(a, b), hi: Math.max(a, b), dist: Math.abs(a - b) };
  }).sort((x, y) => x.dist - y.dist || x.lo - y.lo);

  const layerEnds = [];
  const arcLevel = new Map();
  spans.forEach((sp) => {
    let lv = 0;
    while (true) {
      const list = layerEnds[lv] || [];
      if (!list.some((it) => !(sp.hi <= it.lo || sp.lo >= it.hi))) {
        if (!layerEnds[lv]) layerEnds[lv] = [];
        layerEnds[lv].push({ lo: sp.lo, hi: sp.hi });
        arcLevel.set(sp.r.id, lv);
        break;
      }
      lv++;
    }
  });
  const maxLevel = Math.max(1, layerEnds.length);
  const levelStep = 25;
  const arcAreaTop = 34;
  const baseLineY = arcAreaTop + maxLevel * levelStep + 20;
  const hasFocus = Boolean(
    focus.focusTokId || focus.selectedRelId || focus.selectedConst ||
    state.selected?.type === "bunsetsu" || state.selected?.type === "clause"
  );

  const edgeLayer = svgEl("g");
  rootRels.forEach((r, ri) => {
    const b = box.get(r.source.id);
    const isHi = focus.relHiIds.has(r.id);
    const g = svgEl("g", { class: `svg-edge ${isHi ? "hi" : ""} ${hasFocus && !isHi ? "dim" : ""}`, "data-rid": r.id });
    const yTop = 14;
    g.appendChild(svgEl("line", {
      x1: b.cx, y1: yTop + 14, x2: b.cx, y2: baseLineY - 2,
      stroke: "#dc2626", "stroke-width": 2, "stroke-dasharray": "4,3",
      "marker-end": state.dir === "head2dep" ? "url(#arr-dc2626)" : undefined,
      "marker-start": state.dir === "dep2head" ? "url(#arr-dc2626)" : undefined,
    }));
    const rootLbl = rootRels.length > 1 ? `S${ri}·ROOT` : "ROOT";
    const rw = measureTextPx(rootLbl, 10.5) + 14;
    g.appendChild(svgEl("rect", { x: b.cx - rw / 2, y: yTop - 6, width: rw, height: 18, rx: 9, fill: "#dc2626" }));
    g.appendChild(svgEl("text", { x: b.cx, y: yTop + 6, "text-anchor": "middle", fill: "#fff", "font-size": 10.5, "font-family": "var(--font-mono)", "font-weight": 700 }, rootLbl));
    g.onclick = () => selectItem("relation", r.id);
    edgeLayer.appendChild(g);
  });

  spans.forEach(({ r }) => {
    const lv = arcLevel.get(r.id);
    const h = (lv + 1) * levelStep;
    const srcBox = box.get(r.source.id);
    const tgtBox = box.get(r.target.id);
    const fromBox = state.dir === "dep2head" ? srcBox : tgtBox;
    const toBox = state.dir === "dep2head" ? tgtBox : srcBox;
    const forward = toBox.cx >= fromBox.cx;
    const x1 = fromBox.cx + (forward ? 4 : -4);
    const x2 = toBox.cx + (forward ? -5 : 5);
    const yPeak = baseLineY - h;
    const rCorner = Math.min(12, Math.abs(x2 - x1) / 3, h * 0.45);
    const sx = forward ? 1 : -1;
    const d = `M ${x1} ${baseLineY} L ${x1} ${yPeak + rCorner} Q ${x1} ${yPeak} ${x1 + sx * rCorner} ${yPeak} L ${x2 - sx * rCorner} ${yPeak} Q ${x2} ${yPeak} ${x2} ${yPeak + rCorner} L ${x2} ${baseLineY - 3}`;

    const m = depMeta(r.label);
    const isHi = focus.relHiIds.has(r.id);
    const scope = idx.relMeta.get(r.id).scope;
    const g = svgEl("g", { class: `svg-edge ${isHi ? "hi" : ""} ${hasFocus && !isHi ? "dim" : ""}`, "data-rid": r.id });
    g.appendChild(svgEl("path", {
      d, fill: "none", stroke: m.color,
      "stroke-width": scope === "intra" ? 1.4 : 1.85,
      "stroke-dasharray": scope === "intra" ? "3,2" : null,
      "marker-end": `url(#arr-${m.color.replace("#", "")})`,
    }));
    g.appendChild(svgEl("path", { d, fill: "none", stroke: "transparent", "stroke-width": 11 }));
    const midX = (x1 + x2) / 2;
    const lw = measureTextPx(r.label, 10.5) + 12;
    g.appendChild(svgEl("rect", {
      x: midX - lw / 2, y: yPeak - 9, width: lw, height: 17, rx: 4,
      fill: isHi ? m.color : "#ffffff", stroke: m.color, "stroke-width": 1.1,
    }));
    g.appendChild(svgEl("text", {
      x: midX, y: yPeak + 3, "text-anchor": "middle",
      fill: isHi ? "#ffffff" : m.color, "font-size": 10.5, "font-family": "var(--font-mono)", "font-weight": 600,
    }, r.label));
    g.onclick = () => selectItem("relation", r.id);
    edgeLayer.appendChild(g);
  });
  svg.appendChild(edgeLayer);

  const nodeLayer = svgEl("g");
  tokens.forEach((t) => {
    const b = box.get(t.id);
    const isSel = focus.focusTokId === t.id;
    const isSkel = focus.constSkelTokIds.has(t.id);
    const isArg = focus.constArgTokIds.has(t.id);
    const isTail = focus.constTailTokIds.has(t.id);
    const isCons = focus.constConsTokIds.has(t.id);
    const active = isSel || focus.headIds.has(t.id) || focus.depIds.has(t.id) || focus.ancIds.has(t.id)
      || isSkel || isArg || isTail || isCons;
    const g = svgEl("g", { class: `svg-node ${hasFocus && !active ? "dim" : ""}`, "data-tid": t.id });

    const posColor = POS_COLOR[t.features.pos] || "#475569";
    let fill = "#ffffff", stroke = "#cbd5e1", sw = 1.2;
    if (isSkel) { fill = "#fff1f2"; stroke = "#e11d48"; sw = 2.3; }
    else if (isTail) { fill = "#f0fdf4"; stroke = "#15803d"; sw = 2.1; }
    else if (isCons) { fill = "#f5f3ff"; stroke = "#7c3aed"; sw = 2; }
    else if (isArg) { fill = "#fefce8"; stroke = "#ca8a04"; sw = 1.8; }
    else if (isSel) { fill = "#eff6ff"; stroke = "#2563eb"; sw = 2.2; }
    else if (focus.headIds.has(t.id)) { fill = "#fffbeb"; stroke = "#d97706"; sw = 2; }
    else if (focus.depIds.has(t.id)) { fill = "#f0fdf4"; stroke = "#16a34a"; sw = 2; }
    else if (focus.ancIds.has(t.id)) { fill = "#faf5ff"; stroke = "#9333ea"; sw = 1.6; }

    g.appendChild(svgEl("rect", { class: "card-bg", x: b.x, y: baseLineY, width: b.w, height: cardH, rx: 6, fill, stroke, "stroke-width": sw }));
    g.appendChild(svgEl("rect", { x: b.x + 1, y: baseLineY + 1, width: b.w - 2, height: 3.5, rx: 2, fill: posColor }));
    g.appendChild(svgEl("text", { x: b.x + 4, y: baseLineY + 14, fill: "#94a3b8", "font-size": 9, "font-family": "var(--font-mono)" }, t.id));
    g.appendChild(svgEl("text", { x: b.cx, y: baseLineY + 29, "text-anchor": "middle", fill: "#0f172a", "font-size": 14.5, "font-weight": 600, "font-family": "var(--font-ja)" }, t.surface));
    const bp = (t.features.bunsetu_position || "").replace("SEM_HEAD", "SEM").replace("SYN_HEAD", "SYN");
    g.appendChild(svgEl("text", { x: b.cx, y: baseLineY + 43, "text-anchor": "middle", fill: posColor, "font-size": 10, "font-family": "var(--font-mono)" }, `${t.features.pos}${bp ? "·" + bp : ""}`));
    if (state.showLemma) {
      g.appendChild(svgEl("text", { x: b.cx, y: baseLineY + 58, "text-anchor": "middle", fill: "#64748b", "font-size": 10, "font-family": "var(--font-ja)" }, t.features.lemma || ""));
    }
    g.onclick = () => selectItem("token", t.id);
    g.onmouseenter = () => { state.hoverTokenId = t.id; updateHighlightsOnly(idx); };
    g.onmouseleave = () => { state.hoverTokenId = null; updateHighlightsOnly(idx); };
    nodeLayer.appendChild(g);
  });
  svg.appendChild(nodeLayer);

  let trackY = baseLineY + cardH + 10;

  // 新增：L9 构式识别托盘（按 Pass/跨度分层防重叠，支持非连续虚线桥接）
  if (state.showConst && idx.occs.length) {
    svg.appendChild(svgEl("text", { x: padX, y: trackY + 11, fill: "#1e3a8a", "font-size": 10.5, "font-weight": 700 }, "L9 识别构式托盘（实线块=骨架，虚线外框=完整引数跨度，点击检查）:"));
    trackY += 16;
    const rows = [];
    idx.occs.forEach((occ) => {
      const fullB = spanToXBounds(tokens, box, occ.full_span_range);
      if (!fullB) return;
      let r = 0;
      while (rows[r] && rows[r].some((it) => !(fullB.x2 + 6 <= it.lo || fullB.x1 - 6 >= it.hi))) r++;
      if (!rows[r]) rows[r] = [];
      rows[r].push({ lo: fullB.x1, hi: fullB.x2, occ, fullB });
    });
    rows.forEach((items, ri) => {
      const y = trackY + ri * 26;
      items.forEach(({ occ, fullB }) => {
        const cm = catMeta(occ.category);
        const pm = passMeta(occ.pass);
        const isSel = state.selected?.type === "construction" && state.selected.id === occ.id;
        const g = svgEl("g", { style: "cursor:pointer", opacity: occ.superseded_by_occurrence_id && !isSel ? "0.55" : "1" });
        // 完整作用范围淡色外框
        g.appendChild(svgEl("rect", {
          x: fullB.x1, y, width: Math.max(24, fullB.x2 - fullB.x1), height: 21, rx: 5,
          fill: isSel ? cm.soft : "#fafcff", stroke: cm.color, "stroke-width": isSel ? 2 : 1,
          "stroke-dasharray": "4,2",
        }));
        // 骨架段实心块（支持 G4 非连续多段 + 中间虚线桥）
        const skelBounds = occ.skeleton_ranges.map((sr) => spanToXBounds(tokens, box, sr)).filter(Boolean);
        for (let k = 0; k < skelBounds.length - 1; k++) {
          g.appendChild(svgEl("line", {
            x1: skelBounds[k].x2, y1: y + 10.5, x2: skelBounds[k + 1].x1, y2: y + 10.5,
            stroke: cm.color, "stroke-width": 1.8, "stroke-dasharray": "5,3",
          }));
        }
        skelBounds.forEach((sb) => {
          g.appendChild(svgEl("rect", {
            x: sb.x1, y: y + 1.5, width: Math.max(16, sb.x2 - sb.x1), height: 18, rx: 4,
            fill: isSel ? cm.color : cm.soft, stroke: cm.color, "stroke-width": 1.3,
          }));
        });
        const label = `${cm.code}·${pm.code} ${occ.canonical_form}${occ.clause_folding_hint ? " [折]" : ""}`;
        const lx = fullB.x1 + 6;
        g.appendChild(svgEl("text", {
          x: lx, y: y + 14, fill: isSel && skelBounds.length === 1 && skelBounds[0].x1 === fullB.x1 ? "#fff" : "#0f172a",
          "font-size": 10.5, "font-family": "var(--font-ja)", "font-weight": 600,
        }, measureTextPx(label, 10.5) < (fullB.x2 - fullB.x1 - 10) ? label : `${cm.code} ${occ.canonical_form.slice(0, 8)}`));
        g.onclick = () => selectItem("construction", occ.id);
        svg.appendChild(g);
      });
    });
    trackY += rows.length * 26 + 8;
  }

  if (state.showBunsetsu) {
    idx.bunsetsus.forEach((bun) => {
      const mBoxes = bun.members.map((tid) => box.get(tid)).filter(Boolean);
      if (!mBoxes.length) return;
      const x1 = Math.min(...mBoxes.map((b) => b.x));
      const x2 = Math.max(...mBoxes.map((b) => b.x + b.w));
      const isSel = state.selected?.type === "bunsetsu" && state.selected.id === bun.id;
      const bg = svgEl("g", { style: "cursor:pointer" });
      bg.appendChild(svgEl("rect", {
        x: x1, y: trackY, width: x2 - x1, height: 21, rx: 5,
        fill: isSel ? "#dbeafe" : "#f1f5f9", stroke: isSel ? "#2563eb" : "#94a3b8", "stroke-width": isSel ? 1.8 : 1,
      }));
      const headSurf = bun.head ? idx.byId.get(bun.head)?.surface : "";
      const label = `${bun.id} [H:${headSurf}]`;
      bg.appendChild(svgEl("text", {
        x: (x1 + x2) / 2, y: trackY + 14, "text-anchor": "middle",
        fill: "#334155", "font-size": 10, "font-family": "var(--font-ja)",
      }, measureTextPx(label, 10) < (x2 - x1 - 6) ? label : bun.id));
      bg.onclick = () => selectItem("bunsetsu", bun.id);
      svg.appendChild(bg);
    });
    trackY += 28;
  }

  if (state.showClause && idx.clauses.length) {
    const clRows = [];
    idx.clauses.forEach((cl) => {
      const segs = cl.text_ranges.map((r) => spanToXBounds(tokens, box, r)).filter(Boolean);
      if (!segs.length) return;
      const spanLo = segs[0].x1, spanHi = segs[segs.length - 1].x2;
      let row = 0;
      while (clRows[row] && clRows[row].some((it) => !(spanHi <= it.lo || spanLo >= it.hi))) row++;
      if (!clRows[row]) clRows[row] = [];
      clRows[row].push({ lo: spanLo, hi: spanHi, cl, segs });
    });
    clRows.forEach((rowItems, ri) => {
      const y = trackY + ri * 22;
      rowItems.forEach(({ cl, segs }) => {
        const isSel = state.selected?.type === "clause" && state.selected.id === cl.id;
        const g = svgEl("g", { style: "cursor:pointer" });
        for (let k = 0; k < segs.length - 1; k++) {
          g.appendChild(svgEl("line", { x1: segs[k].x2, y1: y + 9, x2: segs[k + 1].x1, y2: y + 9, stroke: "#0d9488", "stroke-width": 1.6, "stroke-dasharray": "4,3" }));
        }
        segs.forEach((seg, si) => {
          g.appendChild(svgEl("rect", { x: seg.x1, y, width: seg.x2 - seg.x1, height: 18, rx: 4, fill: isSel ? "#ccfbf1" : "#f0fdfa", stroke: "#0d9488", "stroke-width": isSel ? 1.8 : 1 }));
          if (si === 0) {
            const hSurf = cl.head ? idx.byId.get(cl.head)?.surface : "";
            const txt = `${cl.id}${segs.length > 1 ? "(非连续)" : ""} · ${hSurf}`;
            g.appendChild(svgEl("text", { x: seg.x1 + 6, y: y + 12.5, fill: "#0f766e", "font-size": 10, "font-family": "var(--font-ja)" }, measureTextPx(txt, 10) < (seg.x2 - seg.x1 - 8) ? txt : cl.id));
          }
        });
        g.onclick = () => selectItem("clause", cl.id);
        svg.appendChild(g);
      });
    });
    trackY += clRows.length * 22 + 6;
  }

  if (state.showEntity && idx.entities.length) {
    idx.entities.forEach((ent) => {
      const mBoxes = ent.members.map((tid) => box.get(tid)).filter(Boolean);
      if (!mBoxes.length) return;
      const x1 = Math.min(...mBoxes.map((b) => b.x)), x2 = Math.max(...mBoxes.map((b) => b.x + b.w));
      const g = svgEl("g", { style: "cursor:pointer" });
      g.appendChild(svgEl("rect", { x: x1, y: trackY, width: x2 - x1, height: 18, rx: 4, fill: "#fef3c7", stroke: "#d97706", "stroke-width": 1 }));
      const txt = `NER:${ent.features.label}`;
      g.appendChild(svgEl("text", { x: (x1 + x2) / 2, y: trackY + 12.5, "text-anchor": "middle", fill: "#92400e", "font-size": 9.5, "font-family": "var(--font-mono)" }, measureTextPx(txt, 9.5) < (x2 - x1 - 4) ? txt : ent.features.label.slice(0, 6)));
      g.onclick = () => selectItem("entity", ent.id);
      svg.appendChild(g);
    });
    trackY += 24;
  }

  if (state.showAlign) {
    svg.appendChild(svgEl("text", { x: padX, y: trackY + 11, fill: "#64748b", "font-size": 10.5, "font-weight": 600 }, "UniDic (Vibrato) 语素对齐:"));
    trackY += 16;
    const morphs = sample.morphemes;
    (sample.alignment_groups || []).forEach((grp) => {
      const pBoxes = grp.provider_tokens.map((pt) => box.get(pt.id)).filter(Boolean);
      if (!pBoxes.length) return;
      const gx1 = Math.min(...pBoxes.map((b) => b.x)), gx2 = Math.max(...pBoxes.map((b) => b.x + b.w));
      const mObjs = grp.morpheme_ids.map((mid) => morphs.find((m) => m.id === mid)).filter(Boolean);
      const isDiff = grp.cardinality !== "1:1" || grp.status !== "complete";
      const subW = (gx2 - gx1 - (mObjs.length - 1) * 3) / Math.max(1, mObjs.length);
      mObjs.forEach((m, mi) => {
        const mx = gx1 + mi * (subW + 3);
        svg.appendChild(svgEl("rect", { x: mx, y: trackY, width: Math.max(14, subW), height: 21, rx: 4, fill: isDiff ? "#fef2f2" : "#f8fafc", stroke: isDiff ? "#ef4444" : "#cbd5e1", "stroke-width": isDiff ? 1.4 : 1 }));
        svg.appendChild(svgEl("text", { x: mx + subW / 2, y: trackY + 14, "text-anchor": "middle", fill: isDiff ? "#b91c1c" : "#334155", "font-size": 10, "font-family": "var(--font-ja)" }, m.surface));
      });
    });
    trackY += 28;
  }

  const totalH = Math.max(240, trackY + 14);
  svg.setAttribute("viewBox", `0 0 ${totalW} ${totalH}`);
  svg.setAttribute("width", Math.round(totalW * state.zoom));
  svg.setAttribute("height", Math.round(totalH * state.zoom));
}

// 模式 2：文节係り受け视图
function renderBunsetsuSvg(svg, sample, idx, focus) {
  const bunsetsus = idx.bunsetsus;
  const padX = 24, gapX = 16, bBox = new Map();
  let curX = padX;
  const bunMeta = bunsetsus.map((bun) => {
    const headTok = bun.head ? idx.byId.get(bun.head) : null;
    const intraRels = idx.rels.filter((r) => idx.relMeta.get(r.id).scope === "intra" && idx.tokToBunsetsu.get(r.source.id)?.id === bun.id);
    const interOut = idx.rels.filter((r) => idx.relMeta.get(r.id).scope !== "intra" && idx.tokToBunsetsu.get(r.source.id)?.id === bun.id);
    const line1 = bun.surface;
    const line2 = headTok ? `主辞:${headTok.surface}(${headTok.features.pos})` : "-";
    const line3 = intraRels.map((r) => `${idx.byId.get(r.source.id).surface}:${r.label}`).join(" ");
    const w = Math.max(92, Math.ceil(Math.max(measureTextPx(line1, 14), measureTextPx(line2, 10.5), measureTextPx(line3, 10)) + 20));
    const item = { bun, line1, line2, line3, interOut, x: curX, w, cx: curX + w / 2 };
    bBox.set(bun.id, item);
    curX += w + gapX;
    return item;
  });
  const totalW = Math.max(640, curX + padX);
  const interEdges = [];
  idx.rels.forEach((r) => {
    if (!relationPassesFilter(idx, r)) return;
    const rm = idx.relMeta.get(r.id);
    if (rm.scope === "intra") return;
    if (r.target.kind === "root") interEdges.push({ r, srcB: rm.srcBunsetsu, tgtB: null, dist: 0 });
    else if (rm.srcBunsetsu && rm.tgtBunsetsu) {
      const a = bunsetsus.indexOf(rm.srcBunsetsu), b = bunsetsus.indexOf(rm.tgtBunsetsu);
      interEdges.push({ r, srcB: rm.srcBunsetsu, tgtB: rm.tgtBunsetsu, lo: Math.min(a, b), hi: Math.max(a, b), dist: Math.abs(a - b) });
    }
  });
  const arcEdges = interEdges.filter((e) => e.tgtB).sort((x, y) => x.dist - y.dist || x.lo - y.lo);
  const layers = [], edgeLv = new Map();
  arcEdges.forEach((sp) => {
    let lv = 0;
    while (true) {
      const list = layers[lv] || [];
      if (!list.some((it) => !(sp.hi <= it.lo || sp.lo >= it.hi))) {
        if (!layers[lv]) layers[lv] = [];
        layers[lv].push({ lo: sp.lo, hi: sp.hi });
        edgeLv.set(sp.r.id, lv);
        break;
      }
      lv++;
    }
  });
  const baseLineY = 44 + Math.max(1, layers.length) * 30, cardH = 68;
  interEdges.filter((e) => !e.tgtB).forEach(({ r, srcB }, ri) => {
    const b = bBox.get(srcB.id);
    const g = svgEl("g", { class: "svg-edge", "data-rid": r.id });
    g.appendChild(svgEl("line", { x1: b.cx, y1: 24, x2: b.cx, y2: baseLineY, stroke: "#dc2626", "stroke-width": 2, "stroke-dasharray": "4,3" }));
    const lbl = "ROOT", rw = measureTextPx(lbl, 10.5) + 14;
    g.appendChild(svgEl("rect", { x: b.cx - rw / 2, y: 8, width: rw, height: 18, rx: 9, fill: "#dc2626" }));
    g.appendChild(svgEl("text", { x: b.cx, y: 20, "text-anchor": "middle", fill: "#fff", "font-size": 10.5, "font-family": "var(--font-mono)", "font-weight": 700 }, lbl));
    g.onclick = () => selectItem("relation", r.id);
    svg.appendChild(g);
  });
  arcEdges.forEach(({ r, srcB, tgtB }) => {
    const h = (edgeLv.get(r.id) + 1) * 30;
    const fromB = state.dir === "dep2head" ? bBox.get(srcB.id) : bBox.get(tgtB.id);
    const toB = state.dir === "dep2head" ? bBox.get(tgtB.id) : bBox.get(srcB.id);
    const fwd = toB.cx >= fromB.cx, sx = fwd ? 1 : -1;
    const x1 = fromB.cx + sx * 6, x2 = toB.cx - sx * 6, yPeak = baseLineY - h;
    const rc = Math.min(12, Math.abs(x2 - x1) / 3, h * 0.45);
    const d = `M ${x1} ${baseLineY} L ${x1} ${yPeak + rc} Q ${x1} ${yPeak} ${x1 + sx * rc} ${yPeak} L ${x2 - sx * rc} ${yPeak} Q ${x2} ${yPeak} ${x2} ${yPeak + rc} L ${x2} ${baseLineY - 3}`;
    const m = depMeta(r.label);
    const g = svgEl("g", { class: "svg-edge", "data-rid": r.id });
    g.appendChild(svgEl("path", { d, fill: "none", stroke: m.color, "stroke-width": 2, "marker-end": `url(#arr-${m.color.replace("#", "")})` }));
    const tag = `${r.label} (${idx.byId.get(r.source.id).surface})`, tw = measureTextPx(tag, 10) + 12;
    g.appendChild(svgEl("rect", { x: (x1 + x2) / 2 - tw / 2, y: yPeak - 9, width: tw, height: 18, rx: 4, fill: "#fff", stroke: m.color, "stroke-width": 1.2 }));
    g.appendChild(svgEl("text", { x: (x1 + x2) / 2, y: yPeak + 3.5, "text-anchor": "middle", fill: m.color, "font-size": 10, "font-family": "var(--font-ja)", "font-weight": 600 }, tag));
    g.onclick = () => selectItem("relation", r.id);
    svg.appendChild(g);
  });
  bunMeta.forEach((bm) => {
    const isSel = state.selected?.type === "bunsetsu" && state.selected.id === bm.bun.id;
    const g = svgEl("g", { class: "svg-node", style: "cursor:pointer" });
    g.appendChild(svgEl("rect", { class: "card-bg", x: bm.x, y: baseLineY, width: bm.w, height: cardH, rx: 7, fill: isSel ? "#eff6ff" : "#ffffff", stroke: isSel ? "#2563eb" : "#94a3b8", "stroke-width": isSel ? 2.2 : 1.3 }));
    g.appendChild(svgEl("text", { x: bm.x + 6, y: baseLineY + 13, fill: "#64748b", "font-size": 9.5, "font-family": "var(--font-mono)" }, bm.bun.id));
    g.appendChild(svgEl("text", { x: bm.cx, y: baseLineY + 30, "text-anchor": "middle", fill: "#0f172a", "font-size": 14, "font-weight": 700, "font-family": "var(--font-ja)" }, bm.line1));
    g.appendChild(svgEl("text", { x: bm.cx, y: baseLineY + 46, "text-anchor": "middle", fill: "#2563eb", "font-size": 10.5, "font-family": "var(--font-ja)" }, bm.line2));
    g.appendChild(svgEl("text", { x: bm.cx, y: baseLineY + 60, "text-anchor": "middle", fill: "#64748b", "font-size": 9.5, "font-family": "var(--font-ja)" }, bm.line3 || "无文节内部边"));
    g.onclick = () => selectItem("bunsetsu", bm.bun.id);
    svg.appendChild(g);
  });
  svg.setAttribute("viewBox", `0 0 ${totalW} ${baseLineY + cardH + 24}`);
  svg.setAttribute("width", Math.round(totalW * state.zoom));
  svg.setAttribute("height", Math.round((baseLineY + cardH + 24) * state.zoom));
}

// 模式 3：层级依存树
function renderTreeSvg(svg, sample, idx, focus) {
  const roots = idx.rels.filter((r) => r.target.kind === "root").map((r) => idx.byId.get(r.source.id));
  if (!roots.length) return;
  const childrenMap = new Map(idx.tokens.map((t) => [t.id, []]));
  idx.rels.forEach((r) => { if (r.target.kind === "node") childrenMap.get(r.target.id).push({ node: idx.byId.get(r.source.id), rel: r }); });
  childrenMap.forEach((arr) => arr.sort((a, b) => a.node.text_ranges[0][0] - b.node.text_ranges[0][0]));
  const nodeW = 92, nodeH = 44, gapX = 14, gapY = 64, posMap = new Map();
  let leafX = 24;
  function layoutSubtree(token, depth) {
    const kids = (childrenMap.get(token.id) || []).filter((c) => relationPassesFilter(idx, c.rel));
    let x;
    if (!kids.length) { x = leafX; leafX += nodeW + gapX; }
    else { const xs = kids.map((k) => layoutSubtree(k.node, depth + 1)); x = (xs[0] + xs[xs.length - 1]) / 2; }
    posMap.set(token.id, { x, y: 34 + depth * (nodeH + gapY), token, kids });
    return x;
  }
  roots.forEach((rt) => { layoutSubtree(rt, 0); leafX += 20; });
  const maxY = Math.max(0, ...Array.from(posMap.values()).map((p) => p.y));
  const totalW = Math.max(640, leafX + 24), totalH = maxY + nodeH + 30;
  posMap.forEach((p) => {
    p.kids.forEach((k) => {
      const cp = posMap.get(k.node.id);
      if (!cp) return;
      const m = depMeta(k.rel.label);
      const x1 = p.x + nodeW / 2, y1 = p.y + nodeH, x2 = cp.x + nodeW / 2, y2 = cp.y - 3, midY = (y1 + y2) / 2;
      const d = `M ${x1} ${y1} C ${x1} ${midY}, ${x2} ${midY}, ${x2} ${y2}`;
      const g = svgEl("g", { class: "svg-edge", "data-rid": k.rel.id });
      g.appendChild(svgEl("path", { d, fill: "none", stroke: m.color, "stroke-width": 1.6 }));
      const lw = measureTextPx(k.rel.label, 10) + 10;
      g.appendChild(svgEl("rect", { x: (x1 + x2) / 2 - lw / 2, y: midY - 8, width: lw, height: 16, rx: 4, fill: "#fff", stroke: m.color, "stroke-width": 1 }));
      g.appendChild(svgEl("text", { x: (x1 + x2) / 2, y: midY + 3.5, "text-anchor": "middle", fill: m.color, "font-size": 10, "font-family": "var(--font-mono)", "font-weight": 600 }, k.rel.label));
      g.onclick = () => selectItem("relation", k.rel.id);
      svg.appendChild(g);
    });
  });
  posMap.forEach((p) => {
    const t = p.token, posColor = POS_COLOR[t.features.pos] || "#475569";
    const g = svgEl("g", { class: "svg-node", "data-tid": t.id });
    g.appendChild(svgEl("rect", { class: "card-bg", x: p.x, y: p.y, width: nodeW, height: nodeH, rx: 6, fill: "#fff", stroke: "#cbd5e1", "stroke-width": 1.2 }));
    g.appendChild(svgEl("rect", { x: p.x + 1, y: p.y + 1, width: nodeW - 2, height: 3.5, rx: 2, fill: posColor }));
    g.appendChild(svgEl("text", { x: p.x + nodeW / 2, y: p.y + 23, "text-anchor": "middle", fill: "#0f172a", "font-size": 13.5, "font-weight": 600, "font-family": "var(--font-ja)" }, t.surface.length > 6 ? t.surface.slice(0, 6) + "…" : t.surface));
    g.appendChild(svgEl("text", { x: p.x + nodeW / 2, y: p.y + 37, "text-anchor": "middle", fill: posColor, "font-size": 10, "font-family": "var(--font-mono)" }, `${t.id} · ${t.features.pos}`));
    g.onclick = () => selectItem("token", t.id);
    svg.appendChild(g);
  });
  svg.setAttribute("viewBox", `0 0 ${totalW} ${totalH}`);
  svg.setAttribute("width", Math.round(totalW * state.zoom));
  svg.setAttribute("height", Math.round(totalH * state.zoom));
}

function renderSubTable(sample, idx) {
  const body = document.getElementById("subtable-body");
  const cntEl = document.getElementById("subtable-count");

  if (state.subtab === "constructions") {
    const occs = idx.occs;
    cntEl.textContent = `${occs.length} 个构式对象 · ${idx.shadowedSet.size} 项 L4 阴影屏蔽`;
    if (!occs.length) {
      body.innerHTML = `<div style="padding:18px;color:var(--text-secondary);text-align:center;">本句无构式命中${sample.group === "counter_example" ? "（符合反例预期，可切换“匹配与反例轨迹”查看拦截明细）" : ""}。</div>`;
      return;
    }
    body.innerHTML = `<table class="data-table"><thead><tr>
      <th>分层</th><th>类别</th><th>规范构式</th><th>本句代入公式</th><th>变体 / 尾部 L4 活用</th><th>状态 / 协同</th>
    </tr></thead><tbody>${occs.map((o) => {
      const cm = catMeta(o.category);
      const pm = passMeta(o.pass);
      const sel = state.selected?.type === "construction" && state.selected.id === o.id ? "selected" : "";
      const syn = [];
      if (o.superseded_by_occurrence_id) syn.push('<span class="badge badge-warn">已被P3升级</span>');
      if (o.supersedes_occurrence_ids?.length) syn.push(`<span class="badge badge-scope-inter">升级 ${o.supersedes_occurrence_ids.length} 项</span>`);
      if (o.clause_folding_hint) syn.push('<span class="badge badge-ok">从句折叠</span>');
      if (o.shadowed_l4_operator_ids?.length) syn.push(`<span class="badge badge-scope-intra">屏蔽L4×${o.shadowed_l4_operator_ids.length}</span>`);
      return `<tr class="${sel}" data-type="construction" data-id="${esc(o.id)}">
        <td><span class="pass-tag">${pm.code}</span></td>
        <td><span class="cat-tag" style="background:${cm.color}">${cm.code}</span> ${esc(cm.name)}</td>
        <td class="ja"><strong>${esc(o.canonical_form)}</strong><div class="mono" style="color:var(--text-muted)">${esc(o.rule_id)}</div></td>
        <td class="ja">${esc(o.contextual.instantiated_formula)}</td>
        <td class="ja">${o.variant_tags.length ? `<div style="color:#be123c">${esc(o.variant_tags.join("、"))}</div>` : ""}${o.tail_inflection ? `<div style="color:#166534">${esc(o.tail_inflection.summary_label)}</div>` : (o.variant_tags.length ? "" : "-")}</td>
        <td><span class="badge ${o.status === "observed" ? "badge-ok" : "badge-warn"}">${esc(o.status)}</span> ${syn.join(" ")}</td>
      </tr>`;
    }).join("")}</tbody></table>`;
  } else if (state.subtab === "diagnostics") {
    const diags = sample.construction?.diagnostics || [];
    cntEl.textContent = `${diags.length} 条匹配与排除轨迹`;
    body.innerHTML = `<table class="data-table"><thead><tr>
      <th>结果</th><th>Pass</th><th>规则 ID</th><th>表层片段</th><th>字符区间</th><th>判定依据 / 拦截原因</th>
    </tr></thead><tbody>${diags.map((d) => {
      const pm = passMeta(d.pass);
      const bCls = d.outcome === "matched" ? "badge-ok" : d.outcome === "excluded" ? "badge-excl" : "badge-warn";
      const lbl = d.outcome === "matched" ? "命中" : d.outcome === "excluded" ? "排除拦截" : "冲突消解";
      return `<tr>
        <td><span class="badge ${bCls}">${lbl}</span></td>
        <td><span class="pass-tag">${pm.code}</span></td>
        <td class="mono">${esc(d.rule_id)}</td>
        <td class="ja"><strong>${esc(d.surface)}</strong></td>
        <td class="mono">${JSON.stringify(d.char_range)}</td>
        <td>${esc(d.reason)}</td>
      </tr>`;
    }).join("")}</tbody></table>`;
  } else if (state.subtab === "relations") {
    const rows = idx.rels.filter((r) => relationPassesFilter(idx, r));
    cntEl.textContent = `显示 ${rows.length} / ${idx.rels.length} 条边`;
    body.innerHTML = `<table class="data-table"><thead><tr>
      <th>ID</th><th>从属项</th><th>标签</th><th>主辞</th><th>层级</th><th>中文含义</th>
    </tr></thead><tbody>${rows.map((r) => {
      const sNode = idx.byId.get(r.source.id);
      const tNode = r.target.kind === "node" ? idx.byId.get(r.target.id) : null;
      const m = depMeta(r.label);
      const scope = idx.relMeta.get(r.id).scope;
      const scopeBadge = scope === "root" ? '<span class="badge badge-scope-root">句根</span>' : scope === "intra" ? '<span class="badge badge-scope-intra">文节内</span>' : '<span class="badge badge-scope-inter">跨文节</span>';
      const sel = state.selected?.type === "relation" && state.selected.id === r.id ? "selected" : "";
      return `<tr class="${sel}" data-type="relation" data-id="${r.id}">
        <td class="mono">${r.id}</td>
        <td class="ja"><strong>${esc(sNode.surface)}</strong> <span class="mono" style="color:var(--text-muted)">${sNode.id}</span></td>
        <td><span class="badge" style="color:${m.color};border-color:${m.color};background:#fff">${esc(r.label)}</span></td>
        <td class="ja">${tNode ? `<strong>${esc(tNode.surface)}</strong> <span class="mono" style="color:var(--text-muted)">${tNode.id}</span>` : '<span class="mono" style="color:#dc2626">ROOT</span>'}</td>
        <td>${scopeBadge}</td>
        <td>${esc(m.name)}</td>
      </tr>`;
    }).join("")}</tbody></table>`;
  } else if (state.subtab === "tokens") {
    cntEl.textContent = `${idx.tokens.length} 个 GiNZA 词元`;
    body.innerHTML = `<table class="data-table"><thead><tr>
      <th>ID</th><th>表面</th><th>区间</th><th>Lemma</th><th>UPOS</th><th>Tag</th><th>依存出边</th><th>L9 构式命中</th>
    </tr></thead><tbody>${idx.tokens.map((t) => {
      const r = idx.outRel.get(t.id), f = t.features;
      const refs = idx.tokToConstRefs.get(t.id) || [];
      const sel = state.selected?.type === "token" && state.selected.id === t.id ? "selected" : "";
      return `<tr class="${sel}" data-type="token" data-id="${t.id}">
        <td class="mono">${t.id}</td>
        <td class="ja"><strong>${esc(t.surface)}</strong></td>
        <td class="mono">${JSON.stringify(t.text_ranges[0])}</td>
        <td class="ja">${esc(f.lemma)}</td>
        <td class="mono" style="color:${POS_COLOR[f.pos] || "#333"}">${esc(f.pos)}</td>
        <td class="ja">${esc(f.tag)}</td>
        <td class="mono">${r ? `${esc(r.label)} → ${r.target.kind === "root" ? "ROOT" : r.target.id}` : "-"}</td>
        <td class="mono">${refs.length ? refs.map((x) => `${x.rule_id}[${x.hit_role}]`).join(", ") : "-"}</td>
      </tr>`;
    }).join("")}</tbody></table>`;
  } else if (state.subtab === "spans") {
    cntEl.textContent = `${idx.bunsetsus.length} 文节 · ${idx.clauses.length} 小句`;
    const bunRows = idx.bunsetsus.map((b) => `<tr data-type="bunsetsu" data-id="${b.id}">
      <td class="mono">bunsetsu</td><td class="mono">${b.id}</td><td class="ja"><strong>${esc(b.surface)}</strong></td>
      <td class="mono">${JSON.stringify(b.text_ranges)}</td><td class="mono">${b.members.join(", ")}</td>
    </tr>`).join("");
    const clRows = idx.clauses.map((c) => `<tr data-type="clause" data-id="${c.id}">
      <td class="mono">clause</td><td class="mono">${c.id}</td><td class="ja"><strong>${esc(c.surface)}</strong></td>
      <td class="mono">${JSON.stringify(c.text_ranges)}</td><td class="mono">${c.members.length} tokens</td>
    </tr>`).join("");
    body.innerHTML = `<table class="data-table"><thead><tr><th>类型</th><th>ID</th><th>表面文本</th><th>字符区间</th><th>成员</th></tr></thead><tbody>${bunRows}${clRows}</tbody></table>`;
  } else {
    const chains = sample.morphology_chains || [];
    cntEl.textContent = `${chains.length} L4 活用链 · ${idx.shadowedSet.size} 算子已由构式屏蔽`;
    body.innerHTML = `<table class="data-table"><thead><tr>
      <th>Chain</th><th>词面 / 词元</th><th>范围</th><th>L4 算子与构式阴影屏蔽状态</th>
    </tr></thead><tbody>${chains.map((c) => {
      const opsHtml = (c.operators || []).map((o) => {
        const sh = idx.shadowedSet.has(o.operator_id);
        return `<span class="badge ${sh ? "badge-excl" : "badge-scope-intra"}" style="margin:1px 3px 1px 0;${sh ? "text-decoration:line-through;" : ""}" title="${esc(o.operator_id)}">${esc(o.kind)}(${esc(o.label)})${sh ? " [L9屏蔽]" : ""}</span>`;
      }).join("");
      return `<tr>
        <td class="mono">${esc(c.chain_id)}</td>
        <td class="ja"><strong>${esc(c.surface_form)}</strong> (${esc(c.base_lexeme)})</td>
        <td class="mono">${JSON.stringify(c.char_range)}</td>
        <td>${opsHtml || "-"}</td>
      </tr>`;
    }).join("")}</tbody></table>`;
  }

  body.querySelectorAll("tr[data-id]").forEach((tr) => {
    tr.onclick = () => selectItem(tr.dataset.type, tr.dataset.id);
  });
}

function renderPedagogicalCard(occ) {
  const cm = catMeta(occ.category);
  const ctx = occ.contextual;
  const isModal = state.previewStyle === "modal";

  if (isModal) {
    return `
      <div class="entry-preview modal-sim">
        <div class="entry-head">
          <div class="entry-title-row">
            <span class="entry-canonical">${esc(occ.canonical_form)}</span>
            <span>
              <span class="cat-tag" style="background:${cm.color}">${cm.code} ${esc(cm.name)}</span>
              ${occ.jlpt_level ? `<span class="badge badge-scope-intra">${esc(occ.jlpt_level)}</span>` : ""}
            </span>
          </div>
          <div class="entry-sub">${esc(occ.title)}</div>
        </div>
        <div class="entry-body">
          <div class="formula-box">${esc(ctx.instantiated_formula)}</div>
          ${occ.tail_inflection ? `<div><span class="tail-chip"><strong>尾部活用:</strong> ${esc(occ.tail_inflection.summary_label)}</span></div>` : ""}
          ${occ.variant_tags.length ? `<div style="font-size:11.5px;color:#be123c;">当前变体：${esc(occ.variant_tags.join("、"))}</div>` : ""}
          <div style="color:var(--text-primary);line-height:1.55;">${esc(ctx.rendered_summary)}</div>
        </div>
      </div>`;
  }

  const semHtml = ctx.resolved_semantic_branch ? `
    <div>
      <div class="sec-heading">语义分支判定 <span class="badge ${occ.status === "observed" ? "badge-ok" : "badge-warn"}">${esc(occ.status)}</span></div>
      <div class="conn-list">
        <div class="conn-item matched">✓ 主选：${esc(ctx.resolved_semantic_branch.label)}</div>
        ${(ctx.candidate_semantic_branches || []).map((b) => `<div class="conn-item">候选：${esc(b.label)}</div>`).join("")}
      </div>
    </div>` : "";

  return `
    <div class="entry-preview">
      <div class="entry-head">
        <div class="entry-title-row">
          <span class="entry-canonical">${esc(occ.canonical_form)}</span>
          <span style="display:inline-flex;gap:4px;align-items:center;">
            <span class="cat-tag" style="background:${cm.color}">${cm.code} ${esc(cm.name)}</span>
            ${occ.jlpt_level ? `<span class="badge badge-scope-inter">${esc(occ.jlpt_level)}</span>` : ""}
            ${occ.register ? `<span class="badge badge-scope-intra">${esc(occ.register)}</span>` : ""}
          </span>
        </div>
        <div class="entry-sub">${esc(occ.title)}</div>
      </div>
      <div class="entry-body">
        <div>
          <div class="sec-heading">本句动态代入结构</div>
          <div class="formula-box">${esc(ctx.instantiated_formula)}</div>
        </div>
        ${occ.tail_inflection || occ.variant_tags.length ? `
        <div style="display:flex;flex-wrap:wrap;gap:6px;align-items:center;">
          ${occ.variant_tags.map((v) => `<span class="badge badge-excl">${esc(v)}</span>`).join("")}
          ${occ.tail_inflection ? `<span class="tail-chip"><strong>尾活用:</strong> ${esc(occ.tail_inflection.summary_label)}</span>` : ""}
        </div>` : ""}
        <div>
          <div class="sec-heading">动态语境解说</div>
          <div style="line-height:1.6;">${esc(ctx.rendered_summary)}</div>
        </div>
        ${semHtml}
        <div>
          <div class="sec-heading">骨架组成元素（内部扁平 · 非递归）</div>
          <div class="constituent-strip">
            ${occ.constituents.map((c) => `
              <div class="const-cell">
                <span class="c-lbl">${esc(c.label)}</span>
                <span class="c-surf">${esc(c.surface)}</span>
                ${c.variant_tag ? `<span class="c-var">${esc(c.variant_tag)}</span>` : `<span class="c-lbl mono">${esc(c.lemma)}</span>`}
              </div>`).join("")}
          </div>
        </div>
        ${ctx.connection_branches.length ? `
        <div>
          <div class="sec-heading">学校语法接续条件（高亮当前命中）</div>
          <div class="conn-list">
            ${ctx.connection_branches.map((b) => `<div class="conn-item ${b.matched ? "matched" : ""}">${b.matched ? "✓ " : "· "}${esc(b.label)}</div>`).join("")}
          </div>
        </div>` : ""}
        ${ctx.usage_notes.length ? `
        <div>
          <div class="sec-heading">用法要点</div>
          <ul style="margin:0;padding-left:16px;font-size:12px;color:var(--text-secondary);">
            ${ctx.usage_notes.map((n) => `<li>${esc(n)}</li>`).join("")}
          </ul>
        </div>` : ""}
        ${ctx.contrast_notes.length ? `<div class="note-box"><strong>近义辨析：</strong>${esc(ctx.contrast_notes.join(" "))}</div>` : ""}
        ${ctx.examples.length ? `
        <div>
          <div class="sec-heading">典型例句</div>
          ${ctx.examples.map((ex) => `<div style="margin-bottom:4px;"><div class="ja" style="font-weight:500;">${esc(ex.ja)}</div><div style="font-size:11.5px;color:var(--text-secondary);">${esc(ex.zh)}</div></div>`).join("")}
        </div>` : ""}
      </div>
    </div>`;
}

function renderInspectorPanel(sample, idx) {
  const body = document.getElementById("inspector-body");
  const idEl = document.getElementById("insp-id");
  const sel = state.selected;

  if (sel?.type === "construction") {
    const occ = idx.occById.get(sel.id);
    if (!occ) return;
    const pm = passMeta(occ.pass);
    idEl.textContent = `${occ.rule_id}`;

    const relLinks = [
      ...(occ.superseded_by_occurrence_id ? [{ id: occ.superseded_by_occurrence_id, tag: "已被 Pass 3 升级为" }] : []),
      ...(occ.supersedes_occurrence_ids || []).map((id) => ({ id, tag: "升级覆盖前层" })),
      ...(occ.related_occurrence_ids || []).filter((id) => !(occ.supersedes_occurrence_ids || []).includes(id)).map((id) => ({ id, tag: "平级关联构式" })),
    ];

    body.innerHTML = `
      ${renderPedagogicalCard(occ)}
      <div>
        <div class="sec-heading">
          <span>内部对象与工程索引审计</span>
          <span style="display:inline-flex;align-items:center;gap:5px;">
            <span class="pass-tag">${pm.label}</span>
            <button class="ctl-btn" data-open-rule="${esc(occ.rule_id)}" style="padding:2px 7px;font-size:11px;">查看规则 →</button>
          </span>
        </div>
        <div class="kv-grid">
          <div class="kv-k">对象 ID</div><div class="kv-v mono">${esc(occ.id)}</div>
          <div class="kv-k">Concept</div><div class="kv-v mono">${esc(occ.concept_id)}</div>
          <div class="kv-k">骨架区间</div><div class="kv-v mono">${JSON.stringify(occ.skeleton_ranges)}</div>
          <div class="kv-k">完整作用域</div><div class="kv-v mono">${JSON.stringify(occ.full_span_range)}</div>
          <div class="kv-k">精化角色</div><div class="kv-v">${esc(occ.refined_role_label || "-")}</div>
          <div class="kv-k">从句折叠</div><div class="kv-v mono">${occ.clause_folding_hint ? `${esc(occ.clause_folding_hint.inner_clause_id)} → ${esc(occ.clause_folding_hint.outer_clause_id)}` : "无"}</div>
          <div class="kv-k">屏蔽 L4 算子</div><div class="kv-v mono">${occ.shadowed_l4_operator_ids.length ? esc(occ.shadowed_l4_operator_ids.join(", ")) : "无"}</div>
        </div>
      </div>
      <div>
        <div class="sec-heading">具名槽位绑定 (${occ.slots.length})</div>
        <div class="link-list">
          ${occ.slots.map((s) => `<div class="link-item" style="cursor:default;">
            <span><span class="badge badge-scope-intra">${esc(s.role)}</span> <strong>${esc(s.name)}</strong>：<span class="ja">${esc(s.surface)}</span></span>
            <span class="mono" style="color:var(--text-muted)">${JSON.stringify(s.char_range)}</span>
          </div>`).join("")}
        </div>
      </div>
      ${relLinks.length ? `
      <div>
        <div class="sec-heading">跨 Pass 关联对象（平级非递归）</div>
        <div class="link-list">
          ${relLinks.map((rl) => {
            const target = idx.occById.get(rl.id);
            return `<button class="link-item" data-jump-type="construction" data-jump-id="${esc(rl.id)}">
              <span><span class="badge badge-scope-inter">${esc(rl.tag)}</span> <strong class="ja">${esc(target ? target.canonical_form : rl.id)}</strong></span>
              <span class="mono" style="color:var(--text-muted)">${esc(target ? target.rule_id : "")}</span>
            </button>`;
          }).join("")}
        </div>
      </div>` : ""}
      <div>
        <div class="sec-heading">匹配证据与触发路径</div>
        <div class="mono" style="font-size:11px;color:var(--text-secondary);background:var(--bg-subtle);padding:7px 9px;border-radius:6px;border:1px solid var(--border);">
          ${occ.evidence.map((e) => `<div>• ${esc(e)}</div>`).join("")}
        </div>
      </div>
      <div>
        <div class="sec-heading">原始 ConstructionOccurrence JSON</div>
        <pre class="json-box" id="insp-json">${esc(JSON.stringify(occ, null, 2))}</pre>
      </div>`;
  } else if (sel?.type === "token") {
    const t = idx.byId.get(sel.id);
    if (!t) return;
    idEl.textContent = `${t.id} · ${t.surface}`;
    const refs = idx.tokToConstRefs.get(t.id) || [];
    const out = idx.outRel.get(t.id);
    const ins = idx.inRels.get(t.id) || [];
    const f = t.features;

    body.innerHTML = `
      ${refs.length ? `
      <div>
        <div class="sec-heading">词元构式反查索引 (morpheme_index)</div>
        <div class="link-list">
          ${refs.map((r) => {
            const occ = idx.occById.get(r.occurrence_id);
            const cm = catMeta(r.category);
            return `<button class="link-item" data-jump-type="construction" data-jump-id="${esc(r.occurrence_id)}">
              <span><span class="cat-tag" style="background:${cm.color}">${cm.code}</span> <strong class="ja">${esc(occ ? occ.canonical_form : r.rule_id)}</strong></span>
              <span class="badge ${r.hit_role === "skeleton" ? "badge-excl" : r.hit_role === "tail_inflection" ? "badge-ok" : "badge-warn"}">${esc(r.hit_role)}</span>
            </button>`;
          }).join("")}
        </div>
      </div>` : ""}
      <div>
        <div class="sec-heading">GiNZA 正式词元</div>
        <div class="kv-grid">
          <div class="kv-k">表面 / 词元</div><div class="kv-v ja"><strong>${esc(t.surface)}</strong> / ${esc(f.lemma)}</div>
          <div class="kv-k">UPOS / Tag</div><div class="kv-v"><span class="mono">${esc(f.pos)}</span> · <span class="ja">${esc(f.tag)}</span></div>
          <div class="kv-k">区间 / 位置</div><div class="kv-v mono">${JSON.stringify(t.text_ranges)} · ${esc(f.bunsetu_position)}</div>
          <div class="kv-k">出边</div><div class="kv-v mono">${out ? `${esc(out.label)} → ${out.target.kind === "root" ? "ROOT" : out.target.id}` : "-"}</div>
          <div class="kv-k">入边数</div><div class="kv-v mono">${ins.length}</div>
        </div>
      </div>
      <div>
        <div class="sec-heading">原始 SourceNode JSON</div>
        <pre class="json-box" id="insp-json">${esc(JSON.stringify(t, null, 2))}</pre>
      </div>`;
  } else if (sel?.type === "relation") {
    const r = idx.rels.find((x) => x.id === sel.id);
    if (!r) return;
    idEl.textContent = `${r.id} · ${r.label}`;
    const sNode = idx.byId.get(r.source.id);
    const tNode = r.target.kind === "node" ? idx.byId.get(r.target.id) : null;
    const m = depMeta(r.label);
    body.innerHTML = `
      <div>
        <div class="sec-heading">UD 依存关系</div>
        <div class="kv-grid">
          <div class="kv-k">标签</div><div class="kv-v"><span class="badge" style="color:${m.color};border-color:${m.color}">${esc(r.label)}</span> ${esc(m.name)}</div>
          <div class="kv-k">从属 → 主辞</div><div class="kv-v ja"><strong>${esc(sNode.surface)}</strong> → <strong>${tNode ? esc(tNode.surface) : "ROOT"}</strong></div>
          <div class="kv-k">说明</div><div class="kv-v">${esc(m.desc)}</div>
          <div class="kv-k">ReadUX 关联</div><div class="kv-v">${esc(m.readux)}</div>
        </div>
      </div>
      <div>
        <div class="sec-heading">原始 Relation JSON</div>
        <pre class="json-box" id="insp-json">${esc(JSON.stringify(r, null, 2))}</pre>
      </div>`;
  } else {
    idEl.textContent = sample.id;
    const excls = (sample.construction?.diagnostics || []).filter((d) => d.outcome === "excluded");
    body.innerHTML = `
      <div>
        <div class="sec-heading">当前样本摘要</div>
        <div class="kv-grid">
          <div class="kv-k">文档 ID</div><div class="kv-v mono">${esc(sample.id)} (${esc(sample.group)})</div>
          <div class="kv-k">长度 / 耗时</div><div class="kv-v mono">${sample.characters} chars (${sample.elapsed_ms} ms)</div>
          <div class="kv-k">L7 结构</div><div class="kv-v mono">文节:${sample.phrase_summary?.bunsetsu_count ?? 0} / 小句:${sample.phrase_summary?.clause_count ?? 0} / 词组:${sample.phrase_summary?.phrase_count ?? 0}</div>
          <div class="kv-k">L9 构式</div><div class="kv-v mono">${idx.occs.length} 项命中 / ${excls.length} 项排除拦截</div>
        </div>
      </div>
      <div>
        <div class="sec-heading">整句 ConstructionArtifact JSON</div>
        <pre class="json-box" id="insp-json">${esc(JSON.stringify(sample.construction, null, 2))}</pre>
      </div>`;
  }

  body.querySelectorAll("[data-jump-id]").forEach((btn) => {
    btn.onclick = () => selectItem(btn.dataset.jumpType, btn.dataset.jumpId);
  });
  body.querySelectorAll("[data-open-rule]").forEach((btn) => {
    btn.onclick = () => openRuleInWorkbench(btn.dataset.openRule);
  });
}

function selectItem(type, id) {
  state.selected = { type, id };
  renderInspectorView();
}

function renderInspectorView() {
  const sample = currentSample();
  const idx = buildIndex(sample);
  document.getElementById("sent-title").textContent = `${sample.id} · ${sample.title}`;
  document.getElementById("sent-stats").textContent = `${idx.tokens.length} tokens · ${idx.bunsetsus.length} bunsetsu · ${idx.occs.length} constructions`;

  renderDepFilterBar(sample, idx);
  const focus = getFocusSets(idx);
  renderRibbon(sample, idx, focus);

  const svg = document.getElementById("dep-svg");
  svg.innerHTML = "";
  buildArrowMarkers(svg);
  if (state.mode === "arc") renderArcSvg(svg, sample, idx, focus);
  else if (state.mode === "bunsetsu") renderBunsetsuSvg(svg, sample, idx, focus);
  else renderTreeSvg(svg, sample, idx, focus);

  renderSubTable(sample, idx);
  renderInspectorPanel(sample, idx);
}

function renderAuditView() {
  const container = document.getElementById("view-audit");
  const samples = VIEWER_DATA.samples;
  let totalOccs = 0, p1 = 0, p2 = 0, p3 = 0, shadowed = 0, folded = 0, counterHits = 0, counterExcls = 0;
  const catCounts = {};

  samples.forEach((s) => {
    const occs = s.construction?.occurrences || [];
    const excls = (s.construction?.diagnostics || []).filter((d) => d.outcome === "excluded");
    totalOccs += occs.length;
    shadowed += (s.construction?.shadowed_l4_operator_ids || []).length;
    if (s.group === "counter_example") { counterHits += occs.length; counterExcls += excls.length; }
    occs.forEach((o) => {
      if (o.pass === "pass1_local_core") p1++;
      else if (o.pass === "pass2_cross_bunsetsu") p2++;
      else p3++;
      if (o.clause_folding_hint) folded++;
      catCounts[o.category] = (catCounts[o.category] || 0) + 1;
    });
  });

  const catSummary = Object.keys(CONST_CAT_META).map((k) => {
    const m = CONST_CAT_META[k];
    return `<span class="badge" style="background:${m.soft};color:${m.color};border-color:${m.color};margin-right:5px;">${m.code} ${m.name}: ${catCounts[k] || 0}</span>`;
  }).join("");

  container.innerHTML = `
    <div class="kpi-grid">
      <div class="kpi-card"><div class="kpi-val">${samples.length}</div><div class="kpi-lbl">验证样本总句数</div></div>
      <div class="kpi-card"><div class="kpi-val" style="color:#2563eb">${totalOccs}</div><div class="kpi-lbl">L9 构式总命中（P1:${p1} / P2:${p2} / P3:${p3}）</div></div>
      <div class="kpi-card"><div class="kpi-val" style="color:${counterHits === 0 ? "#15803d" : "#dc2626"}">${counterHits} 误报</div><div class="kpi-lbl">反例对照验证（4 句 · ${counterExcls} 次规则拦截）</div></div>
      <div class="kpi-card"><div class="kpi-val" style="color:#be123c">${shadowed}</div><div class="kpi-lbl">已屏蔽 L4 伪活用算子</div></div>
      <div class="kpi-card"><div class="kpi-val" style="color:#0d9488">${folded}</div><div class="kpi-lbl">已产出 L7 从句折叠提示</div></div>
    </div>

    <div class="card" style="padding:10px 14px;margin-bottom:12px;">
      <div style="font-weight:600;margin-bottom:6px;">G1–G7 构式类别命中分布</div>
      <div>${catSummary}</div>
    </div>

    <div class="card">
      <div class="card-header">
        <div class="card-title">全量 35 句构式命中矩阵与反例拦截审计（点击任意构式胶囊跳转检查）</div>
      </div>
      <table class="data-table">
        <thead><tr>
          <th style="width:52px;">ID</th><th style="width:90px;">分组</th><th style="width:34%;">原文</th><th>命中构式（Pass · G类 · 代入公式） / 反例拦截轨迹</th>
        </tr></thead>
        <tbody>
          ${samples.map((s, si) => {
            const occs = s.construction?.occurrences || [];
            const excls = (s.construction?.diagnostics || []).filter((d) => d.outcome === "excluded");
            const pills = occs.map((o) => {
              const cm = catMeta(o.category);
              const pm = passMeta(o.pass);
              return `<button class="ex-chip ja" data-jump-si="${si}" data-jump-cid="${esc(o.id)}"
                style="border-color:${cm.color};background:${cm.soft};${o.superseded_by_occurrence_id ? "opacity:0.55;border-style:dashed;" : ""}">
                <span class="cat-tag" style="background:${cm.color}">${cm.code}·${pm.code}</span>
                <strong>${esc(o.canonical_form)}</strong> · ${esc(o.contextual.instantiated_formula)}
              </button>`;
            }).join("");
            const exclHtml = s.group === "counter_example"
              ? (occs.length === 0 ? `<span class="badge badge-ok">0 误报通过</span> ` : `<span class="badge badge-excl">存在误报!</span> `)
                + excls.map((e) => `<div style="font-size:11.5px;color:#991b1b;margin-top:3px;">× 拦截 <code>${esc(e.rule_id)}</code>（${esc(e.surface)}）：${esc(e.reason)}</div>`).join("")
              : (!occs.length ? `<span style="color:var(--text-muted)">（常规句法句，无固定构式）</span>` : "");
            return `<tr>
              <td class="mono"><strong>${esc(s.id)}</strong></td>
              <td><span class="badge badge-scope-intra">${esc(s.group)}</span></td>
              <td class="ja">${esc(s.text)}</td>
              <td>${pills}${exclHtml}</td>
            </tr>`;
          }).join("")}
        </tbody>
      </table>
    </div>`;

  container.querySelectorAll("[data-jump-cid]").forEach((btn) => {
    btn.onclick = () => {
      state.sampleIdx = Number(btn.dataset.jumpSi);
      state.selected = { type: "construction", id: btn.dataset.jumpCid };
      state.tab = "inspector";
      state.groupFilter = "all";
      renderAll();
    };
  });
}

function renderCatalogView() {
  const container = document.getElementById("view-catalog");
  const stats = {};
  VIEWER_DATA.samples.forEach((s, si) => {
    const idx = buildIndex(s);
    idx.rels.forEach((r) => {
      if (!stats[r.label]) stats[r.label] = { total: 0, intra: 0, inter: 0, root: 0, examples: [] };
      const st = stats[r.label];
      st.total++;
      st[idx.relMeta.get(r.id).scope]++;
      if (st.examples.length < 4) {
        const src = idx.byId.get(r.source.id);
        const tgt = r.target.kind === "node" ? idx.byId.get(r.target.id) : null;
        st.examples.push({ si, rid: r.id, label: `${s.id}: ${src.surface} → ${tgt ? tgt.surface : "ROOT"}` });
      }
    });
  });
  const maxCnt = Math.max(1, ...Object.values(stats).map((x) => x.total));
  container.innerHTML = CAT_INFO.map((cat) => {
    const keys = Object.keys(stats).filter((k) => depMeta(k).cat === cat.key).sort((a, b) => stats[b].total - stats[a].total);
    if (!keys.length) return "";
    return `<div class="cat-section">
      <div class="cat-header"><h3 style="margin:0;font-size:15px;">${esc(cat.title)}</h3><span class="mono" style="color:var(--text-muted)">${keys.length} 种标签</span></div>
      <div class="grid-cards">
        ${keys.map((k) => {
          const m = depMeta(k), st = stats[k];
          return `<div class="card" style="padding:12px 14px;">
            <div style="display:flex;justify-content:space-between;align-items:center;">
              <div><span class="badge" style="color:${m.color};border-color:${m.color};font-weight:700;">${esc(k)}</span> <strong style="margin-left:5px;">${esc(m.name)}</strong></div>
              <span class="mono">${st.total} 次</span>
            </div>
            <div class="stat-bar-bg"><div class="stat-bar-fill" style="width:${Math.round((st.total / maxCnt) * 100)}%;background:${m.color}"></div></div>
            <p style="margin:7px 0;font-size:12px;color:var(--text-secondary)">${esc(m.desc)}</p>
            <div>${st.examples.map((ex) => `<button class="ex-chip ja" data-jump-si="${ex.si}" data-jump-rid="${ex.rid}">${esc(ex.label)}</button>`).join("")}</div>
          </div>`;
        }).join("")}
      </div>
    </div>`;
  }).join("");
  container.querySelectorAll("[data-jump-rid]").forEach((btn) => {
    btn.onclick = () => {
      state.sampleIdx = Number(btn.dataset.jumpSi);
      state.selected = { type: "relation", id: btn.dataset.jumpRid };
      state.tab = "inspector";
      renderAll();
    };
  });
}

function renderSynthesisView() {
  const container = document.getElementById("view-synthesis");
  container.innerHTML = `
    <div class="card prose-card" style="margin-bottom:12px;">
      <h3>一、3-Pass 拓扑分层无环管线（Pass 1 → Pass 2 → Pass 3）</h3>
      <div class="arch-flow">
        <div class="arch-box">
          <h4>Pass 1 · 局部紧邻与核心谓语</h4>
          <div style="font-size:12px;color:var(--text-secondary)">
            通过编译期锚点倒排索引 O(N) 唤醒，提取 G1 复合格助词、G3 功能谓语与框式敬语、G5 连体同位、G6 话语接续及紧邻 G2。骨架内部以词素邻接 + 局部连通为准，不硬编码单向 UD 边方向；外部按容错 <code>DepClass</code> 验证。
          </div>
        </div>
        <div class="arch-box">
          <h4>Pass 2 · 跨文节接续与格框架搭配</h4>
          <div style="font-size:12px;color:var(--text-secondary)">
            消费 Pass 1 输出标记：形式名词接续 G2（<code>せいで</code>、<code>矢先に</code>、<code>た上で</code>、<code>以上</code>）平级引用前接 Pass 1 谓语（如 <code>導入しようとしていた + 矢先に</code>）；G7 格框架搭配自动跳过已被 G1 吸收的伪动宾文节并允许中间插词。
          </div>
        </div>
        <div class="arch-box">
          <h4>Pass 3 · 非连续呼应与对称框架</h4>
          <div style="font-size:12px;color:var(--text-secondary)">
            限定在同一 <code>QuoteScope</code> 与 1–2 跳小句邻域内，沿 <code>advmod</code> 依存目标消费 Pass 1/2 锚点（<code>必ずしも〜とは限らない</code>、<code>にせよ〜にせよ</code>、<code>から〜にかけて</code>）或 <code>same_lemma</code>（<code>読めば読むほど</code>、<code>行くには行ったが</code>）。
          </div>
        </div>
        <div class="arch-box">
          <h4>非递归扁平化与 L4/L7 协同</h4>
          <div style="font-size:12px;color:var(--text-secondary)">
            构式内部仅保存扁平 <code>constituents</code> 组成元素；尾部 1 层外延活用直接复用 L4（<code>tail_inflection</code>）；内部误拆的 L4 伪活用写入 <code>shadowed_l4_operator_ids</code>；机械双层从句产出 <code>clause_folding_hint</code>。
          </div>
        </div>
      </div>
    </div>
    <div class="card prose-card">
      <h3>二、实测验证核心结论（35 句基准与反例集）</h3>
      <ul>
        <li><strong>同构异标全面归一：</strong> <code>c02</code> 中带 <code>fixed</code> 的 <code>について/に対して</code> 与无 <code>fixed</code> 的 <code>をもとに</code>、<code>c08</code> 零 <code>fixed</code> 下的 <code>以上 / わけにはいかない / 必ず〜とは限らない</code> 均由统一规则模型稳定提取。</li>
        <li><strong>内联变体与尾活用正交解耦：</strong> <code>e01</code> 单条 <code>g3.wake_dewa_nai</code> 规则一次命中 <code>わけではないが</code>、<code>わけでもなかった</code>、<code>わけじゃない</code> 并分别正确投影变体标签与 L4 尾活用；<code>s08</code> <code>ざるを得なくなった</code> 正确剥离尾部 <code>状态变化(なる) → 过去(た)</code>。</li>
        <li><strong>语义分支与框式敬语覆盖：</strong> <code>e02</code> 精准区分 <code>登ろうとしている</code>（意志尝试）与 <code>沈もうとしていた</code>（非意志即将）；<code>e03</code> 完整覆盖 <code>お〜になる / ご〜いたします / ご〜ください</code> 三类框式敬语；<code>e04</code> 通过 <code>same_lemma</code> 命中 <code>読めば読むほど</code> 与 <code>行くには行ったが</code>。</li>
        <li><strong>反例零误报验证：</strong> <code>n01–n04</code> 对 <code>席についた</code>、<code>本を手に取った</code>、<code>5人以上</code>、<code>机の上で</code>、<code>最も重要な</code>、<code>その結果が</code>、<code>せいだ/ためだ</code> 均实现 0 误报，并在诊断轨迹中输出明确拦截原因。</li>
      </ul>
    </div>`;
}

__RULES_WORKBENCH_JS__

function renderAll() {
  document.querySelectorAll(".tab-btn").forEach((btn) => btn.classList.toggle("active", btn.dataset.tab === state.tab));
  document.getElementById("view-inspector").classList.toggle("hidden", state.tab !== "inspector");
  document.getElementById("view-rules").classList.toggle("hidden", state.tab !== "rules");
  document.getElementById("view-audit").classList.toggle("hidden", state.tab !== "audit");
  document.getElementById("view-catalog").classList.toggle("hidden", state.tab !== "catalog");
  document.getElementById("view-synthesis").classList.toggle("hidden", state.tab !== "synthesis");

  renderHeader();
  if (state.tab === "inspector") {
    renderSentenceBar();
    renderInspectorView();
  } else if (state.tab === "rules") {
    renderRulesView();
  } else if (state.tab === "audit") {
    renderAuditView();
  } else if (state.tab === "catalog") {
    renderCatalogView();
  } else {
    renderSynthesisView();
  }
}

document.querySelectorAll(".tab-btn").forEach((btn) => { btn.onclick = () => { state.tab = btn.dataset.tab; renderAll(); }; });
document.querySelectorAll("[data-mode]").forEach((btn) => {
  btn.onclick = () => {
    state.mode = btn.dataset.mode;
    document.querySelectorAll("[data-mode]").forEach((b) => b.classList.toggle("active", b === btn));
    renderInspectorView();
  };
});
document.querySelectorAll("[data-scope]").forEach((btn) => {
  btn.onclick = () => {
    state.scope = btn.dataset.scope;
    document.querySelectorAll("[data-scope]").forEach((b) => b.classList.toggle("active", b === btn));
    renderInspectorView();
  };
});
document.querySelectorAll("[data-dir]").forEach((btn) => {
  btn.onclick = () => {
    state.dir = btn.dataset.dir;
    document.querySelectorAll("[data-dir]").forEach((b) => b.classList.toggle("active", b === btn));
    renderInspectorView();
  };
});
document.querySelectorAll("#subtable-tabs [data-subtab]").forEach((btn) => {
  btn.onclick = () => {
    state.subtab = btn.dataset.subtab;
    document.querySelectorAll("#subtable-tabs [data-subtab]").forEach((b) => b.classList.toggle("active", b === btn));
    renderSubTable(currentSample(), buildIndex(currentSample()));
  };
});
[["opt-const", "showConst"], ["opt-bunsetsu", "showBunsetsu"], ["opt-clause", "showClause"], ["opt-entity", "showEntity"], ["opt-align", "showAlign"], ["opt-lemma", "showLemma"]].forEach(([id, key]) => {
  const el = document.getElementById(id);
  el.onchange = () => {
    state[key] = el.checked;
    el.parentElement.classList.toggle("checked", el.checked);
    renderInspectorView();
  };
});
document.getElementById("btn-preview-panel").onclick = () => {
  state.previewStyle = "panel";
  document.getElementById("btn-preview-panel").classList.add("active");
  document.getElementById("btn-preview-modal").classList.remove("active");
  renderInspectorPanel(currentSample(), buildIndex(currentSample()));
};
document.getElementById("btn-preview-modal").onclick = () => {
  state.previewStyle = "modal";
  document.getElementById("btn-preview-modal").classList.add("active");
  document.getElementById("btn-preview-panel").classList.remove("active");
  renderInspectorPanel(currentSample(), buildIndex(currentSample()));
};
document.getElementById("btn-zoom-in").onclick = () => { state.zoom = Math.min(2, +(state.zoom + 0.15).toFixed(2)); updateZoom(); };
document.getElementById("btn-zoom-out").onclick = () => { state.zoom = Math.max(0.5, +(state.zoom - 0.15).toFixed(2)); updateZoom(); };
document.getElementById("btn-zoom-reset").onclick = () => { state.zoom = 1; updateZoom(); };
function updateZoom() {
  document.getElementById("zoom-label").textContent = Math.round(state.zoom * 100) + "%";
  renderInspectorView();
}
document.getElementById("dep-svg").ondblclick = (e) => {
  if (e.target.id === "dep-svg") { state.selected = null; renderInspectorView(); }
};
document.getElementById("btn-copy-json").onclick = () => {
  const txt = document.getElementById("insp-json")?.textContent || "";
  navigator.clipboard?.writeText(txt);
};
document.getElementById("btn-export-svg").onclick = () => {
  const svg = document.getElementById("dep-svg");
  const blob = new Blob([svg.outerHTML], { type: "image/svg+xml;charset=utf-8" });
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = `${currentSample().id}-${state.mode}.svg`;
  a.click();
  URL.revokeObjectURL(url);
};

state.selected = autoSelectPrimaryConstruction(currentSample());
renderAll();
</script>
</body>
</html>
"""


RULES_WORKBENCH_CSS_PATH = Path(__file__).resolve().parent / "construction_rules_workbench.css"
RULES_WORKBENCH_JS_PATH = Path(__file__).resolve().parent / "construction_rules_workbench.js"


def write_viewer_html(payload: dict, output_path: Path, rules_path: Path = DEFAULT_RULES_PATH) -> None:
    """将完整 VIEWER_DATA（含 rules_catalog）与工作台资源渲染为独立静态 HTML。"""
    rules_catalog = load_rules_catalog(rules_path)
    payload["rules_catalog"] = rules_catalog
    payload.setdefault("meta", {})["total_rules"] = len(rules_catalog.get("rules", []))

    wb_css = RULES_WORKBENCH_CSS_PATH.read_text(encoding="utf-8") if RULES_WORKBENCH_CSS_PATH.is_file() else ""
    wb_js = RULES_WORKBENCH_JS_PATH.read_text(encoding="utf-8") if RULES_WORKBENCH_JS_PATH.is_file() else ""
    safe_json = json.dumps(payload, ensure_ascii=False).replace("</", "<\\/")

    html = (
        HTML_TEMPLATE
        .replace("__RULES_WORKBENCH_CSS__", wb_css)
        .replace("__RULES_WORKBENCH_JS__", wb_js)
        .replace("__VIEWER_DATA__", safe_json)
    )
    output_path.parent.mkdir(parents=True, exist_ok=True)
    output_path.write_text(html, encoding="utf-8")
    meta = payload["meta"]
    print(
        f"已生成独立静态 HTML: {output_path} "
        f"({output_path.stat().st_size / 1024:.1f} KB, samples={len(payload['samples'])}, "
        f"rules={meta['total_rules']}, constructions={meta['total_constructions']}, "
        f"cats={meta['covered_categories']}/7, counter_fp={meta['counter_false_positives']})"
    )


def build_html(raw_samples: list[dict], output_path: Path, rules_path: Path = DEFAULT_RULES_PATH) -> None:
    """将分析后的样本与规则库打包为单文件静态 HTML。"""
    samples = [compact_sample(item) for item in raw_samples]
    all_labels = sorted({r["label"] for s in samples for r in s["source"]["relations"]})
    all_cats = {o["category"] for s in samples for o in s["construction"].get("occurrences", [])}
    total_constructions = sum(len(s["construction"].get("occurrences", [])) for s in samples)
    counter_fp = sum(
        len(s["construction"].get("occurrences", []))
        for s in samples
        if s["group"] == "counter_example"
    )
    first_p = samples[0]["provider"]
    payload = {
        "meta": {
            "model": first_p["model"],
            "model_version": first_p["model_version"],
            "split_mode": first_p.get("execution", {}).get("split_mode", "C"),
            "total_tokens": sum(len([n for n in s["source"]["nodes"] if n["kind"] == "token"]) for s in samples),
            "total_bunsetsu": sum(len([n for n in s["source"]["nodes"] if n["kind"] == "bunsetsu"]) for s in samples),
            "unique_labels": all_labels,
            "total_constructions": total_constructions,
            "covered_categories": len(all_cats),
            "counter_false_positives": counter_fp,
        },
        "samples": samples,
    }
    write_viewer_html(payload, output_path, rules_path)


def main() -> None:
    parser = argparse.ArgumentParser(description="生成 GiNZA 依存关系与 L9 构式识别检查器静态 HTML")
    parser.add_argument("--output", type=Path, default=DEFAULT_OUTPUT, help="输出静态 HTML 路径")
    parser.add_argument("--rules", type=Path, default=DEFAULT_RULES_PATH, help="L9 构式规则 JSON 路径")
    parser.add_argument("--input", type=Path, default=None, help="可选：直接读取已采集的 JSON 样本")
    parser.add_argument("--reuse-html", type=Path, default=None, help="可选：从已有静态 HTML 无损复用已分析样本")
    parser.add_argument("--save-json", type=Path, default=None, help="可选：将实时采集样本缓存为 JSON")
    parser.add_argument("--service", type=Path, default=None, help="指定 readux-nlp 可执行文件路径")
    parser.add_argument("--live", action="store_true", help="通过 readux-nlp 实时重新分析内置全部 35 句")
    args = parser.parse_args()

    if args.reuse_html and args.reuse_html.is_file() and not args.live:
        payload = extract_viewer_payload_from_html(args.reuse_html)
        write_viewer_html(payload, args.output, args.rules)
        return

    if args.input and args.input.is_file() and not args.live:
        raw_samples = json.loads(args.input.read_text(encoding="utf-8"))
    else:
        exe = resolve_service_exe(args.service)
        raw_samples = run_live_analysis(ALL_SENTENCES, exe)
        if args.save_json:
            args.save_json.parent.mkdir(parents=True, exist_ok=True)
            args.save_json.write_text(json.dumps(raw_samples, ensure_ascii=False), encoding="utf-8")

    build_html(raw_samples, args.output, args.rules)


if __name__ == "__main__":
    main()
