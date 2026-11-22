"""生成独立的 GiNZA 依存关系与结构可视化静态 HTML 检查器。

默认读取已采集的 23 条 UnifiedDocument 样本（9 条综合中长句 + 14 条惯用构式与逻辑连接句），
或使用 --live 通过本机 readux-nlp.exe 重新执行完整分析后打包为单文件静态 HTML。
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
SCRATCH_DIR = Path(r"C:\Users\WRH\.gemini\antigravity\brain\723e947d-bcf4-42b1-94aa-0b79c8346e11\scratch")
DEFAULT_9_PATH = SCRATCH_DIR / "ginza_9_samples.json"
DEFAULT_16_PATH = SCRATCH_DIR / "ginza_16_candidates.json"

# 第 1 组：9 条综合中等复杂中长句（覆盖 22 种 UD 标签、非连续小句与多对多对齐）
COMPLEX_SENTENCES = [
    ("s01", "complex", "小说·多重修饰与补助", "わたしなんかとは比べ物にならないほど貴重な彼女の時間を専有してしまっているという後ろめたさが、背筋をゾワゾワゾワと這い上がる。"),
    ("s02", "complex", "小说·逆接与受身缩约", "ラティメリアはきょろきょろと部屋を見渡すが、鏡の裏から覗かれてるとは気づかない。"),
    ("s03", "complex", "随笔·二重让步与复杂修饰", "超絶哲学者の猫が、軒端で日向ぼこりをしながら、どんな思索にふけっていようと、また新聞記者の雀が、路次裏で見た小さな出来事をどんなに大げさに吹聴していようと、彼はそんなことには一向頓着しない。"),
    ("s04", "complex", "新闻·时间地点复合与对齐", "気象庁は20日午後4時過ぎ、線状降水帯の半日前予測として、伊豆諸島と静岡県で21日昼前から夕方や夜のはじめにかけて、線状降水帯が発生する恐れがあると発表していた。"),
    ("s05", "complex", "对话引用·形式名词主语", "神戸市から訪れた会社員の女性は「温かい芋煮を食べたのは初めてだし、サトイモもとろとろでおいしい」と笑顔で話していた。"),
    ("s06", "complex", "日常叙述·判断词与并列", "私の友人である田中さんは、駅前の静かな喫茶店でコーヒーを飲みながら本を読んだり、時々ノートにメモを取ったりするのが毎朝の日課だ。"),
    ("s07", "complex", "论说·条件从句与引用补语", "新しい計画を推進することは重要だが、予算や人員が限られている以上、まず優先順位を明確にしなければならないと私は考えている。"),
    ("s08", "complex", "技术说明·复合名词与必然否定", "開発チームが最新の自動翻訳システムを導入しようとしていた矢先に、予期せぬ障害が発生してしまったため、公開日を延期せざるを得なくなった。"),
    ("s09", "complex", "叙事·指示词与并列连词", "この新しい試みは最初はうまくいかなかったが、しかし全員が最後まで諦めずに取り組んだ結果、ついに大きな成果を上げることができた。"),
]

# 第 2 组：14 条惯用复合构式与逻辑关系句（句子主干简洁，聚焦活用机制未覆盖的语法表达）
IDIOM_LOGIC_SENTENCES = [
    ("c01", "idiom_logic", "复合辞：にとって / を通じて", "彼にとっては、その経験を通じて視野が広がった。"),
    ("c02", "idiom_logic", "复合辞对比：について / に対して vs をもとに", "環境問題について、市民に対して調査を行い、その結果をもとに報告書をまとめた。"),
    ("c03", "idiom_logic", "复合否定对比：を問わず vs にかかわらず", "年齢や性別を問わず、経験の有無にかかわらず誰でも応募できる。"),
    ("c04", "idiom_logic", "递进并列：だけでなく〜も / うえに", "この店はおいしいだけでなく、値段も安いうえに店員の対応も丁寧だ。"),
    ("c05", "idiom_logic", "对比推进与让步：どころか / ものの", "計画は順調に進むどころか、予算不足のため中止に追い込まれたものの、チームは諦めなかった。"),
    ("c06", "idiom_logic", "因果落差与误挂对照：せいで / わりに", "昨日はよく眠れなかったせいで頭が重いが、準備期間が短かったわりに発表はうまくいった。"),
    ("c07", "idiom_logic", "时间继起与契机：た上で / にあたって", "資料を十分に検討した上で、新製品の発売にあたって安全基準を再確認した。"),
    ("c08", "idiom_logic", "句末形式名词与限定：わけにはいかない / とは限らない", "引き受けた以上、途中で投げ出すわけにはいかないが、必ず成功するとは限らない。"),
    ("c09", "idiom_logic", "负面推量与4词强调：かねない / にほかならない", "このまま放置すれば重大な事故につながりかねないので、早急な対策が必要にほかならない。"),
    ("c10", "idiom_logic", "部分否定呼应：必ずしも〜とは限らない", "高価な道具を使えば、必ずしも良い結果が出るとは限らない。"),
    ("c11", "idiom_logic", "选择让步并列：にせよ〜にせよ", "A案を選ぶにせよB案にするにせよ、今週末までには結論を出さなければならない。"),
    ("c12", "idiom_logic", "例示与同位引用：といった / という", "PythonやRustといった言語を使った開発という新しい試みが始まった。"),
    ("c13", "idiom_logic", "双句逆接连词：しかしながら", "実験は失敗に終わった。しかしながら、そこから貴重なデータが得られた。"),
    ("c14", "idiom_logic", "双句因果与补充连词：したがって / もっとも", "原料費が大幅に上昇した。したがって価格を改定するが、もっとも品質は維持する。"),
    ("c15", "idiom_logic", "伴随变化与跨文节劈裂：につれて", "季節が秋から冬へと移り変わるにつれて、朝晩の冷え込みが厳しくなってきた。"),
    ("c16", "idiom_logic", "条件与例外排除：ない限り / を除いて", "特別な事情がない限り、日曜日の定例会議を除いて全員が参加する。"),
]

# 默认选取的 14 条惯用/逻辑句编号（去除与 c08/c10 略微重合的 c10? 保留全部极具代表性的 14 条，或全部 16 条皆精简有力）
SELECTED_IDIOM_IDS = ["c01", "c02", "c03", "c04", "c05", "c06", "c07", "c08", "c09", "c11", "c12", "c13", "c14", "c15"]


def run_live_analysis(sentences: list[tuple[str, str, str, str]]) -> list[dict]:
    """调用本机 readux-nlp.exe stdio 模式实时生成完整的 UnifiedDocument 样本。"""
    exe = ROOT / "target/release/readux-nlp.exe"
    if not exe.is_file():
        exe = ROOT / "target/debug/readux-nlp.exe"
    if not exe.is_file():
        raise FileNotFoundError("未找到 target/release/readux-nlp.exe 或 target/debug/readux-nlp.exe")

    with tempfile.TemporaryDirectory(prefix="ginza-viewer-") as data_dir:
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
            line = q.get(timeout=120)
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
                upd = req("open_document", document_id=sid, text=text, policy="auto")["update"]
                units = {u["unit_id"]: u for u in upd["changes"]}
                while upd["progress"]["complete"] < upd["progress"]["total"]:
                    time.sleep(0.05)
                    upd = req(
                        "poll_document",
                        session_id=upd["session_id"],
                        text_version=upd["text_version"],
                        generation=upd["generation"],
                        after_revision=upd["revision"],
                    )
                    if upd["snapshot"]:
                        units.clear()
                    units.update((u["unit_id"], u) for u in upd["changes"])
                doc = next(iter(units.values()))["document"]
                results.append({"id": sid, "group": group, "title": title, "document": doc})
        finally:
            proc.terminate()
        return results


def compact_sample(item: dict) -> dict:
    """裁剪嵌入 HTML 的单句分析负载，保留全部结构与依存细节并去除冗余资源清单。"""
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
<title>ReadUX · GiNZA 依存关系与结构检查器</title>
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

  /* 顶部导航栏 */
  .topbar {
    position: sticky; top: 0; z-index: 40;
    display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 10px 16px;
    padding: 10px 18px; background: rgba(255,255,255,0.95); backdrop-filter: blur(8px);
    border-bottom: 1px solid var(--border);
  }
  .brand { display: flex; flex-wrap: wrap; align-items: center; gap: 10px; }
  .brand-title { font-size: 15px; font-weight: 700; letter-spacing: -0.01em; }
  .brand-badge {
    font-size: 11px; font-family: var(--font-mono); padding: 2px 7px; border-radius: 999px;
    background: var(--accent-soft); color: var(--accent); border: 1px solid var(--accent-border);
  }
  .meta-strip { display: flex; flex-wrap: wrap; gap: 6px; font-size: 11.5px; color: var(--text-secondary); }
  .meta-pill {
    padding: 2px 8px; border-radius: 6px; background: var(--bg-subtle); border: 1px solid var(--border);
    white-space: nowrap;
  }
  .tabs-nav { display: flex; flex-wrap: wrap; gap: 6px; }
  .tab-btn {
    padding: 6px 12px; border-radius: 7px; border: 1px solid var(--border); background: var(--bg-surface);
    color: var(--text-secondary); font-weight: 500; transition: all .15s; white-space: nowrap;
  }
  .tab-btn:hover { background: var(--bg-hover); color: var(--text-primary); }
  .tab-btn.active { background: var(--accent); color: #fff; border-color: var(--accent); }

  /* 主容器 */
  .container { max-width: 1680px; margin: 0 auto; padding: 14px 16px 28px; }
  .hidden { display: none !important; }

  /* 句子选择条与分组过滤 */
  .sentence-panel {
    background: var(--bg-surface); border: 1px solid var(--border); border-radius: var(--radius);
    box-shadow: var(--shadow-sm); margin-bottom: 12px; overflow: hidden;
  }
  .group-tabs {
    display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 8px;
    padding: 7px 12px; background: var(--bg-subtle); border-bottom: 1px solid var(--border);
  }
  .sentence-bar {
    display: flex; flex-wrap: wrap; gap: 6px; padding: 9px 12px;
  }
  .sent-chip {
    display: inline-flex; align-items: center; gap: 6px; padding: 5px 9px;
    border-radius: 6px; border: 1px solid var(--border); background: var(--bg-subtle);
    font-size: 12px; transition: all .15s; max-width: 100%;
  }
  .sent-chip:hover { border-color: var(--accent-border); background: var(--bg-hover); }
  .sent-chip.active { background: var(--accent-soft); border-color: var(--accent); color: #1d4ed8; font-weight: 600; }
  .sent-chip .sid { font-family: var(--font-mono); font-size: 11px; opacity: 0.78; }
  .sent-chip .gdot { width: 7px; height: 7px; border-radius: 50%; flex-shrink: 0; }
  .sent-chip .scnt { font-size: 10.5px; color: var(--text-muted); font-family: var(--font-mono); }

  /* 概览网格 */
  .workspace {
    display: grid; grid-template-columns: minmax(0, 1fr) 370px; gap: 12px; align-items: start;
  }
  @media (max-width: 1180px) {
    .workspace { grid-template-columns: minmax(0, 1fr); }
  }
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

  /* 标签过滤条 */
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

  /* 复合构式快速提示条 */
  .fixed-banner {
    display: flex; flex-wrap: wrap; align-items: center; gap: 6px;
    padding: 6px 12px; border-bottom: 1px solid var(--border); background: #fff8f8;
    font-size: 12px;
  }
  .fixed-pill {
    display: inline-flex; align-items: center; gap: 5px; padding: 2px 8px; border-radius: 5px;
    border: 1px solid #fecdd3; background: #fff1f2; color: #be123c; font-size: 11.5px;
    cursor: pointer; transition: all .12s;
  }
  .fixed-pill:hover { background: #ffe4e6; border-color: #fb7185; }

  /* 交互正文带 */
  .sentence-ribbon {
    padding: 10px 14px; border-bottom: 1px solid var(--border);
    font-family: var(--font-ja); font-size: 16px; line-height: 2.0;
    display: flex; flex-wrap: wrap; align-items: baseline; gap: 2px 0;
  }
  .rib-tok {
    display: inline-block; padding: 1px 3px; margin: 0 1px; border-radius: 4px;
    border-bottom: 2px solid transparent; cursor: pointer; transition: all .12s;
  }
  .rib-tok:hover { background: #e0ecff; }
  .rib-tok.selected { background: #dbeafe; border-bottom-color: #2563eb; font-weight: 600; }
  .rib-tok.head-rel { background: #fef3c7; border-bottom-color: #d97706; }
  .rib-tok.dep-rel { background: #dcfce7; border-bottom-color: #16a34a; }
  .rib-tok.ancestor { background: #f3e8ff; border-bottom-color: #9333ea; }
  .rib-summary {
    display: flex; flex-wrap: wrap; gap: 8px 14px; padding: 6px 14px; font-size: 11.5px;
    color: var(--text-secondary); background: #fafbfd; border-bottom: 1px solid var(--border);
  }
  .legend-dot { display: inline-block; width: 8px; height: 8px; border-radius: 2px; margin-right: 4px; vertical-align: middle; }

  /* SVG 画布 */
  .canvas-wrap {
    position: relative; overflow: auto; background: #ffffff;
    min-height: 260px; max-height: 680px; padding: 8px 10px;
  }
  svg.dep-svg { display: block; user-select: none; }
  .svg-edge { transition: opacity .15s; cursor: pointer; }
  .svg-edge.dim { opacity: 0.14; }
  .svg-edge.hi path { stroke-width: 2.4 !important; }
  .svg-node { cursor: pointer; transition: opacity .15s; }
  .svg-node.dim { opacity: 0.25; }
  .svg-node rect.card-bg { transition: stroke .12s, fill .12s; }
  .svg-node:hover rect.card-bg { stroke: #2563eb; stroke-width: 1.8; }

  /* 数据表区域 */
  .table-scroll { max-height: 380px; overflow: auto; }
  table.data-table { width: 100%; border-collapse: collapse; font-size: 12px; }
  table.data-table th {
    position: sticky; top: 0; z-index: 2; background: var(--bg-subtle);
    text-align: left; padding: 7px 10px; border-bottom: 1px solid var(--border-strong);
    color: var(--text-secondary); font-weight: 600; white-space: nowrap;
  }
  table.data-table td {
    padding: 6px 10px; border-bottom: 1px solid var(--border); vertical-align: top;
  }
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

  /* 右侧详情检查器 */
  .inspector-sticky { position: sticky; top: 64px; max-height: calc(100vh - 80px); display: flex; flex-direction: column; }
  .inspector-body { padding: 12px; overflow: auto; display: flex; flex-direction: column; gap: 12px; }
  .kv-grid { display: grid; grid-template-columns: 92px minmax(0, 1fr); gap: 5px 8px; font-size: 12px; }
  .kv-k { color: var(--text-muted); font-size: 11.5px; }
  .kv-v { word-break: break-word; }
  .sec-heading {
    font-size: 11.5px; font-weight: 700; color: var(--text-secondary);
    text-transform: uppercase; letter-spacing: 0.03em; margin: 0 0 6px;
    padding-bottom: 4px; border-bottom: 1px solid var(--border);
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

  /* 标签百科 & 观察视图 */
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
  .arch-flow {
    display: grid; grid-template-columns: repeat(auto-fit, minmax(220px, 1fr)); gap: 10px; margin-top: 10px;
  }
  .arch-box {
    padding: 10px 12px; border-radius: 7px; border: 1px solid var(--border); background: var(--bg-subtle);
  }
  .arch-box h4 { margin: 0 0 5px; font-size: 12.5px; font-family: var(--font-mono); color: var(--accent); }
  .pattern-table { width: 100%; border-collapse: collapse; margin-top: 8px; font-size: 12.5px; }
  .pattern-table th, .pattern-table td { padding: 7px 10px; border: 1px solid var(--border); text-align: left; }
  .pattern-table th { background: var(--bg-subtle); font-weight: 600; }
</style>
</head>
<body>
<header class="topbar">
  <div class="brand">
    <span class="brand-title">ReadUX · GiNZA 依存关系与结构检查器</span>
    <span class="brand-badge" id="hdr-provider">ja_ginza</span>
    <div class="meta-strip" id="hdr-meta"></div>
  </div>
  <nav class="tabs-nav" aria-label="主视图切换">
    <button class="tab-btn active" data-tab="inspector">句法依存视图</button>
    <button class="tab-btn" data-tab="catalog">UD 标签图鉴与统计</button>
    <button class="tab-btn" data-tab="synthesis">构式规律与工程观察</button>
  </nav>
</header>

<main class="container">
  <!-- 视图 1：单句检查器 -->
  <section id="view-inspector">
    <div class="sentence-panel">
      <div class="group-tabs">
        <div class="btn-group" id="group-filter"></div>
        <span class="mono" style="color:var(--text-muted)">点击句卡切换样本；Alt/Shift+标签芯片可单选该类边</span>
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
              <label class="toggle-label checked"><input type="checkbox" id="opt-bunsetsu" checked />文节托盘</label>
              <label class="toggle-label checked"><input type="checkbox" id="opt-clause" checked />小句区间</label>
              <label class="toggle-label checked"><input type="checkbox" id="opt-entity" checked />NER 实体</label>
              <label class="toggle-label checked"><input type="checkbox" id="opt-align" checked />UniDic 对齐</label>
              <label class="toggle-label"><input type="checkbox" id="opt-lemma" />词元/Tag</label>
            </div>
          </div>

          <div class="dep-filter-bar" id="dep-filter-bar"></div>
          <div class="fixed-banner hidden" id="fixed-banner"></div>
          <div class="sentence-ribbon" id="sentence-ribbon"></div>
          <div class="rib-summary">
            <span><span class="legend-dot" style="background:#2563eb"></span>当前选中</span>
            <span><span class="legend-dot" style="background:#d97706"></span>主辞 (Head)</span>
            <span><span class="legend-dot" style="background:#16a34a"></span>从属项 (Dependent)</span>
            <span><span class="legend-dot" style="background:#9333ea"></span>到 ROOT 祖先链</span>
            <span style="margin-left:auto;color:var(--text-muted)">双击画布空白可清除选择</span>
          </div>

          <div class="canvas-wrap" id="canvas-wrap">
            <svg class="dep-svg" id="dep-svg" xmlns="http://www.w3.org/2000/svg"></svg>
          </div>
        </div>

        <div class="card">
          <div class="card-header">
            <div class="btn-group" id="subtable-tabs">
              <button class="ctl-btn active" data-subtab="relations">依存边明细</button>
              <button class="ctl-btn" data-subtab="tokens">GiNZA 词元</button>
              <button class="ctl-btn" data-subtab="spans">文节与小句</button>
              <button class="ctl-btn" data-subtab="alignments">UniDic 对齐与构词/活用</button>
            </div>
            <span class="mono" style="color:var(--text-muted)" id="subtable-count"></span>
          </div>
          <div class="table-scroll" id="subtable-body"></div>
        </div>
      </div>

      <aside class="card inspector-sticky">
        <div class="card-header">
          <div class="card-title">对象检查器 <span class="mono" id="insp-id" style="color:var(--accent)"></span></div>
          <button class="ctl-btn" id="btn-copy-json">复制 JSON</button>
        </div>
        <div class="inspector-body" id="inspector-body"></div>
      </aside>
    </div>
  </section>

  <!-- 视图 2：标签图鉴与统计 -->
  <section id="view-catalog" class="hidden"></section>

  <!-- 视图 3：构式规律与工程观察 -->
  <section id="view-synthesis" class="hidden"></section>
</main>

<script>
const VIEWER_DATA = __VIEWER_DATA__;

const DEP_META = {
  ROOT:     { cat: "root",   name: "句根 (Root)",       color: "#dc2626", desc: "全句核心谓语，目标端点为 {kind:'root'}。", readux: "定位 sentence.root 及句子中心谓语" },
  nsubj:    { cat: "core",   name: "名词主语",           color: "#2563eb", desc: "名词/代词充当谓语主语（常伴随 が / は）。", readux: "L8 格关系主格核心；结构骨架" },
  csubj:    { cat: "core",   name: "小句主语",           color: "#1d4ed8", desc: "由动词/形容词小句（常配 の / こと）充当主语。", readux: "L7/L8 准体名词主语与谓语归属" },
  obj:      { cat: "core",   name: "直接宾语",           color: "#0284c7", desc: "他动词的直接受事对象（常伴随 を）。", readux: "L8 格关系対格核心" },
  ccomp:    { cat: "core",   name: "补语从句",           color: "#0369a1", desc: "作为思考/言说动词内容补足的完整小句（如 〜と考える）。", readux: "L7/L8 引用与补语从句边界" },
  obl:      { cat: "clause", name: "斜格/补足语",        color: "#0d9488", desc: "带格助词或复合辞的时间、地点、对象、视角、基准修饰谓语。", readux: "L8 各类格成分（に/で/から/にとって/について）" },
  advcl:    { cat: "clause", name: "状语从句/连用修饰",  color: "#059669", desc: "修饰谓语的从句或连用谓词（て形、条件、让步、对比推进、并列）。", readux: "L4 确认插入补助；L7/L9 复句逻辑关联" },
  advmod:   { cat: "clause", name: "副词修饰",           color: "#10b981", desc: "纯副词（如 きょろきょろ、必ずしも、ついに）修饰谓语。", readux: "副词接续与程度/呼应范围" },
  acl:      { cat: "nom",    name: "连体修饰从句",       color: "#7c3aed", desc: "动词、形容词或小句修饰后面的体言/形式名词（如 〜せいで、〜以上）。", readux: "L7 名词短语整体范围与嵌套定语" },
  nmod:     { cat: "nom",    name: "名词领属/连体修饰",  color: "#8b5cf6", desc: "名词通过「の」「といった」「という」等修饰另一名词。", readux: "L7 名词词组核心与同位/例示修饰" },
  amod:     { cat: "nom",    name: "形容词修饰",         color: "#a855f7", desc: "连体词（如 小さな、大きな）修饰名词。", readux: "L7 名词词组内部修饰" },
  det:      { cat: "nom",    name: "指示限定词",         color: "#c026d3", desc: "指示连体词（この、その）限定体言。", readux: "指示指代与名词边界" },
  nummod:   { cat: "nom",    name: "数量修饰",           color: "#db2777", desc: "数词或数量表达修饰体言（注：模型偶将复合词误标为 nummod）。", readux: "数量结构与模型误差识别" },
  case:     { cat: "func",   name: "格助词/复合辞起点",  color: "#d97706", desc: "标明体言或引用成分语法角色，并常作为「にとって」「について」等复合辞首节点。", readux: "L4 插入补助；L8 复合辞及格助词身份" },
  mark:     { cat: "func",   name: "从句连接/标记",      color: "#ea580c", desc: "连接从句或附加于谓词，并常作为「だけでなく」「ものの」「にかかわらず」首节点。", readux: "L4 连接器；L9 复杂逻辑连接构式起点" },
  aux:      { cat: "func",   name: "助动词",             color: "#f59e0b", desc: "附着于谓词核心的助动词（た/ない/れる/てる/ます/だ 等）。", readux: "L4 `auxiliary_relation` 直接证据" },
  cop:      { cat: "func",   name: "判断系词",           color: "#b45309", desc: "名词谓语或形容动词后的判断词（だ/である/です）。", readux: "L4 `auxiliary_relation` 谓语判断证据" },
  fixed:    { cat: "func",   name: "固定多词功能表达",   color: "#e11d48", desc: "绑定至前置功能词构成复合辞、复合接续词或句末惯用表达（如 にとって/ものの/にほかならない）。", readux: "L7/L9 未覆盖复合功能构式的核心识别信号" },
  compound: { cat: "struct", name: "复合词构词",         color: "#4f46e5", desc: "跨正式 token 组成复合名词或数字时间单位的边。", readux: "formation.rs 递归聚合 `dependency_compound`" },
  cc:       { cat: "struct", name: "并列/逻辑连接词",    color: "#0ea5e9", desc: "句首或句中连接话语的逻辑连词（しかし/したがって/しかしながら/もっとも）。", readux: "L7/L9 句间与句内逻辑关系标记" },
  punct:    { cat: "struct", name: "标点符号",           color: "#94a3b8", desc: "句号、顿号、引号等标点，默认挂在所属成分核心上。", readux: "标点与引号域边界校验" },
  dep:      { cat: "struct", name: "未定/兜底依存",      color: "#64748b", desc: "模型未能明确归入具体 UD 标签时的兜底边（如孤立连接词 また）。", readux: "边界异常/待规则补全监测" },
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
  groupFilter: "all",   // all | complex | idiom_logic
  sampleIdx: 0,
  mode: "arc",          // arc | bunsetsu | tree
  scope: "all",         // all | inter | intra
  dir: "dep2head",      // dep2head | head2dep
  showBunsetsu: true,
  showClause: true,
  showEntity: true,
  showAlign: true,
  showLemma: false,
  activeLabels: new Set(Object.keys(DEP_META)),
  selected: null,
  hoverTokenId: null,
  subtab: "relations",
  zoom: 1,
};

function currentSample() { return VIEWER_DATA.samples[state.sampleIdx]; }
function depMeta(label) { return DEP_META[label] || { cat: "struct", name: label, color: "#64748b", desc: "UD 依存关系", readux: "-" }; }
function esc(str) {
  return String(str ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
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
  const compounds = nodes.filter((n) => n.kind === "compound");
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

  // 聚合本句中的 fixed 扇形构式与 cc 逻辑连接词
  const fixedGroups = new Map();
  rels.filter((r) => r.label === "fixed" && r.target.kind === "node").forEach((r) => {
    const anchorId = r.target.id;
    if (!fixedGroups.has(anchorId)) fixedGroups.set(anchorId, []);
    fixedGroups.get(anchorId).push(r);
  });
  const complexConstructions = [];
  fixedGroups.forEach((fRels, anchorId) => {
    const anchor = byId.get(anchorId);
    const anchorOut = outRel.get(anchorId);
    const host = anchorOut && anchorOut.target.kind === "node" ? byId.get(anchorOut.target.id) : null;
    const members = [anchor, ...fRels.map((r) => byId.get(r.source.id))].sort((a, b) => a.text_ranges[0][0] - b.text_ranges[0][0]);
    complexConstructions.push({
      anchorId,
      surface: members.map((m) => m.surface).join(""),
      anchorLabel: anchorOut ? anchorOut.label : "-",
      hostSurface: host ? host.surface : "ROOT",
      detail: `${anchor.surface}(${anchorOut ? anchorOut.label : "-"}) + ${fRels.map((r) => `${byId.get(r.source.id).surface}(fixed)`).join(" + ")}`,
    });
  });

  return {
    nodes, rels, byId, tokens, tokOrder, bunsetsus, clauses, entities, compounds, sentences,
    tokToBunsetsu, tokToClauses, outRel, inRels, relMeta, nonExactTokens, complexConstructions,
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
  document.getElementById("hdr-provider").textContent = `${meta.model} ${meta.model_version} · split=${meta.split_mode}`;
  document.getElementById("hdr-meta").innerHTML = [
    `<span class="meta-pill">样本句: ${VIEWER_DATA.samples.length}</span>`,
    `<span class="meta-pill">总词元: ${meta.total_tokens}</span>`,
    `<span class="meta-pill">总文节: ${meta.total_bunsetsu}</span>`,
    `<span class="meta-pill">UD 边类: ${meta.unique_labels.length}</span>`,
  ].join("");
}

function renderSentenceBar() {
  const all = VIEWER_DATA.samples;
  const cCnt = all.filter((s) => s.group === "complex").length;
  const iCnt = all.filter((s) => s.group === "idiom_logic").length;

  const grpEl = document.getElementById("group-filter");
  grpEl.innerHTML = [
    ["all", `全部样本 (${all.length})`],
    ["idiom_logic", `惯用构式与逻辑关系 (${iCnt})`],
    ["complex", `综合中长句 (${cCnt})`],
  ].map(([k, lbl]) => `<button class="ctl-btn ${state.groupFilter === k ? "active" : ""}" data-grp="${k}">${lbl}</button>`).join("");

  grpEl.querySelectorAll("[data-grp]").forEach((btn) => {
    btn.onclick = () => {
      state.groupFilter = btn.dataset.grp;
      const firstVisible = all.findIndex((s) => state.groupFilter === "all" || s.group === state.groupFilter);
      if (firstVisible >= 0 && state.groupFilter !== "all" && currentSample().group !== state.groupFilter) {
        state.sampleIdx = firstVisible;
        state.selected = null;
        state.hoverTokenId = null;
      }
      renderAll();
    };
  });

  const bar = document.getElementById("sentence-bar");
  bar.innerHTML = all.map((s, i) => {
    if (state.groupFilter !== "all" && s.group !== state.groupFilter) return "";
    const tcnt = s.source.nodes.filter((n) => n.kind === "token").length;
    const bcnt = s.source.nodes.filter((n) => n.kind === "bunsetsu").length;
    const gColor = s.group === "idiom_logic" ? "#e11d48" : "#2563eb";
    return `<button class="sent-chip ${i === state.sampleIdx ? "active" : ""}" data-idx="${i}" title="${esc(s.text)}">
      <span class="gdot" style="background:${gColor}"></span>
      <span class="sid">${esc(s.id)}</span>
      <span>${esc(s.title)}</span>
      <span class="scnt">${tcnt}T/${bcnt}B</span>
    </button>`;
  }).join("");
  bar.querySelectorAll(".sent-chip").forEach((btn) => {
    btn.onclick = () => {
      state.sampleIdx = Number(btn.dataset.idx);
      state.selected = null;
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
  bar.innerHTML = `<span class="group-label">本句标签 (${labels.length}):</span>
    <button class="ctl-btn" id="btn-dep-all" style="padding:2px 7px;font-size:11px;">${allOn ? "全不选" : "全选"}</button>
    ${labels.map((l) => {
      const m = depMeta(l);
      const on = state.activeLabels.has(l);
      return `<button class="dep-chip ${on ? "active" : "dimmed"}" data-dep="${esc(l)}" title="${esc(m.name)}：${esc(m.desc)}">
        <span class="dot" style="background:${m.color}"></span>
        <span>${esc(l)}</span>
        <span style="opacity:.75">(${counts[l]})</span>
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
      if (e.shiftKey || e.altKey) {
        state.activeLabels = new Set([l]);
      } else {
        if (state.activeLabels.has(l)) state.activeLabels.delete(l);
        else state.activeLabels.add(l);
      }
      renderInspectorView();
    };
  });

  // 复合构式（fixed 扇形）快速定位条
  const banner = document.getElementById("fixed-banner");
  const ccs = idx.rels.filter((r) => r.label === "cc");
  if (idx.complexConstructions.length || ccs.length) {
    banner.classList.remove("hidden");
    banner.innerHTML = `<span style="color:#9f1239;font-weight:600;white-space:nowrap;">本句复合功能/逻辑构式:</span>` +
      idx.complexConstructions.map((c) => `<button class="fixed-pill ja" data-jump-tok="${c.anchorId}" title="${esc(c.detail)} → ${esc(c.hostSurface)}">
        <strong>${esc(c.surface)}</strong> <span class="mono">[${esc(c.anchorLabel)}+fixed → ${esc(c.hostSurface)}]</span>
      </button>`).join("") +
      ccs.map((r) => {
        const s = idx.byId.get(r.source.id);
        const t = r.target.kind === "node" ? idx.byId.get(r.target.id).surface : "ROOT";
        return `<button class="fixed-pill ja" style="background:#eff6ff;border-color:#bfdbfe;color:#1d4ed8;" data-jump-tok="${s.id}">
          <strong>${esc(s.surface)}</strong> <span class="mono">[cc → ${esc(t)}]</span>
        </button>`;
      }).join("");
    banner.querySelectorAll("[data-jump-tok]").forEach((btn) => {
      btn.onclick = () => selectItem("token", btn.dataset.jumpTok);
    });
  } else {
    banner.classList.add("hidden");
  }
}

function getFocusSets(idx) {
  let focusTokId = state.hoverTokenId;
  if (!focusTokId && state.selected?.type === "token") focusTokId = state.selected.id;

  const selectedRelId = state.selected?.type === "relation" ? state.selected.id : null;
  const headIds = new Set();
  const depIds = new Set();
  const ancIds = new Set();
  const relHiIds = new Set();

  if (focusTokId) {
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

  return { focusTokId, selectedRelId, headIds, depIds, ancIds, relHiIds };
}

function renderRibbon(sample, idx, focus) {
  const ribbon = document.getElementById("sentence-ribbon");
  ribbon.innerHTML = idx.tokens.map((t) => {
    const cls = ["rib-tok"];
    if (focus.focusTokId === t.id) cls.push("selected");
    else if (focus.headIds.has(t.id)) cls.push("head-rel");
    else if (focus.depIds.has(t.id)) cls.push("dep-rel");
    else if (focus.ancIds.has(t.id)) cls.push("ancestor");
    const out = idx.outRel.get(t.id);
    const tip = `${t.id} ${t.surface} (${t.features.pos}) → ${out ? out.label : ""}`;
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
  const hasFocus = Boolean(focus.focusTokId || focus.selectedRelId || state.selected?.type === "bunsetsu" || state.selected?.type === "clause");
  svg.querySelectorAll(".svg-edge").forEach((el) => {
    const rid = el.dataset.rid;
    const isHi = focus.relHiIds.has(rid);
    el.classList.toggle("hi", isHi);
    el.classList.toggle("dim", hasFocus && !isHi);
  });
  svg.querySelectorAll(".svg-node").forEach((el) => {
    const tid = el.dataset.tid;
    if (!tid) return;
    const active = focus.focusTokId === tid || focus.headIds.has(tid) || focus.depIds.has(tid) || focus.ancIds.has(tid);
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
  for (const ch of String(str || "")) {
    w += ch.charCodeAt(0) > 0x2ff ? fontSize * 1.02 : fontSize * 0.58;
  }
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

// 模式 1：Token 级弧线依存图 + 多层对齐轨道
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
      const clash = list.some((it) => !(sp.hi <= it.lo || sp.lo >= it.hi));
      if (!clash) {
        if (!layerEnds[lv]) layerEnds[lv] = [];
        layerEnds[lv].push({ lo: sp.lo, hi: sp.hi });
        arcLevel.set(sp.r.id, lv);
        break;
      }
      lv++;
    }
  });
  const maxLevel = Math.max(1, layerEnds.length);
  const levelStep = 26;
  const arcAreaTop = 36;
  const baseLineY = arcAreaTop + maxLevel * levelStep + 22;

  const hasFocus = Boolean(focus.focusTokId || focus.selectedRelId || state.selected?.type === "bunsetsu" || state.selected?.type === "clause");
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
    const pill = svgEl("rect", { x: b.cx - rw / 2, y: yTop - 6, width: rw, height: 18, rx: 9, fill: "#dc2626" });
    const txt = svgEl("text", { x: b.cx, y: yTop + 6, "text-anchor": "middle", fill: "#fff", "font-size": 10.5, "font-family": "var(--font-mono)", "font-weight": 700 }, rootLbl);
    g.append(pill, txt);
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
    const isHead = focus.headIds.has(t.id);
    const isDep = focus.depIds.has(t.id);
    const isAnc = focus.ancIds.has(t.id);
    const active = isSel || isHead || isDep || isAnc;
    const g = svgEl("g", { class: `svg-node ${hasFocus && !active ? "dim" : ""}`, "data-tid": t.id });

    const posColor = POS_COLOR[t.features.pos] || "#475569";
    let fill = "#ffffff", stroke = "#cbd5e1", sw = 1.2;
    if (isSel) { fill = "#eff6ff"; stroke = "#2563eb"; sw = 2.2; }
    else if (isHead) { fill = "#fffbeb"; stroke = "#d97706"; sw = 2; }
    else if (isDep) { fill = "#f0fdf4"; stroke = "#16a34a"; sw = 2; }
    else if (isAnc) { fill = "#faf5ff"; stroke = "#9333ea"; sw = 1.6; }

    g.appendChild(svgEl("rect", {
      class: "card-bg", x: b.x, y: baseLineY, width: b.w, height: cardH, rx: 6,
      fill, stroke, "stroke-width": sw,
    }));
    g.appendChild(svgEl("rect", {
      x: b.x + 1, y: baseLineY + 1, width: b.w - 2, height: 3.5, rx: 2, fill: posColor,
    }));
    g.appendChild(svgEl("text", {
      x: b.x + 4, y: baseLineY + 14, fill: "#94a3b8", "font-size": 9, "font-family": "var(--font-mono)",
    }, t.id));
    const hasSub = t.features.sub_tokens && t.features.sub_tokens[0] && t.features.sub_tokens[0].length > 1;
    const alnGrp = idx.nonExactTokens.get(t.id);
    if (hasSub || alnGrp) {
      const badgeTxt = alnGrp ? alnGrp.cardinality : "SUB";
      const badgeColor = alnGrp ? "#dc2626" : "#4f46e5";
      g.appendChild(svgEl("rect", { x: b.x + b.w - 24, y: baseLineY + 6, width: 21, height: 11, rx: 3, fill: badgeColor }));
      g.appendChild(svgEl("text", {
        x: b.x + b.w - 13.5, y: baseLineY + 14.5, "text-anchor": "middle", fill: "#fff", "font-size": 8, "font-family": "var(--font-mono)",
      }, badgeTxt));
    }

    g.appendChild(svgEl("text", {
      x: b.cx, y: baseLineY + 29, "text-anchor": "middle", fill: "#0f172a",
      "font-size": 14.5, "font-weight": 600, "font-family": "var(--font-ja)",
    }, t.surface));
    const bp = (t.features.bunsetu_position || "").replace("SEM_HEAD", "SEM").replace("SYN_HEAD", "SYN");
    g.appendChild(svgEl("text", {
      x: b.cx, y: baseLineY + 43, "text-anchor": "middle", fill: posColor,
      "font-size": 10, "font-family": "var(--font-mono)",
    }, `${t.features.pos}${bp ? "·" + bp : ""}`));
    if (state.showLemma) {
      g.appendChild(svgEl("text", {
        x: b.cx, y: baseLineY + 58, "text-anchor": "middle", fill: "#64748b",
        "font-size": 10, "font-family": "var(--font-ja)",
      }, t.features.lemma || ""));
    }

    g.onclick = () => selectItem("token", t.id);
    g.onmouseenter = () => { state.hoverTokenId = t.id; updateHighlightsOnly(idx); };
    g.onmouseleave = () => { state.hoverTokenId = null; updateHighlightsOnly(idx); };
    nodeLayer.appendChild(g);
  });
  svg.appendChild(nodeLayer);

  let trackY = baseLineY + cardH + 10;

  if (state.showBunsetsu) {
    idx.bunsetsus.forEach((bun) => {
      const mBoxes = bun.members.map((tid) => box.get(tid)).filter(Boolean);
      if (!mBoxes.length) return;
      const x1 = Math.min(...mBoxes.map((b) => b.x));
      const x2 = Math.max(...mBoxes.map((b) => b.x + b.w));
      const isSel = state.selected?.type === "bunsetsu" && state.selected.id === bun.id;
      const bg = svgEl("g", { style: "cursor:pointer" });
      bg.appendChild(svgEl("rect", {
        x: x1, y: trackY, width: x2 - x1, height: 22, rx: 5,
        fill: isSel ? "#dbeafe" : "#f1f5f9", stroke: isSel ? "#2563eb" : "#94a3b8", "stroke-width": isSel ? 1.8 : 1,
      }));
      const headSurf = bun.head ? idx.byId.get(bun.head)?.surface : "";
      const label = `${bun.id} [H:${headSurf}]`;
      bg.appendChild(svgEl("text", {
        x: (x1 + x2) / 2, y: trackY + 14.5, "text-anchor": "middle",
        fill: "#334155", "font-size": 10.5, "font-family": "var(--font-ja)",
      }, measureTextPx(label, 10.5) < (x2 - x1 - 6) ? label : bun.id));
      bg.onclick = () => selectItem("bunsetsu", bun.id);
      svg.appendChild(bg);
    });
    trackY += 30;
  }

  if (state.showClause && idx.clauses.length) {
    const clRows = [];
    idx.clauses.forEach((cl) => {
      const segs = cl.text_ranges.map(([s, e]) => {
        const covered = tokens.filter((t) => t.text_ranges[0][0] >= s && t.text_ranges[0][1] <= e);
        if (!covered.length) return null;
        return {
          x1: box.get(covered[0].id).x,
          x2: box.get(covered[covered.length - 1].id).x + box.get(covered[covered.length - 1].id).w,
        };
      }).filter(Boolean);
      if (!segs.length) return;
      const spanLo = segs[0].x1, spanHi = segs[segs.length - 1].x2;
      let row = 0;
      while (clRows[row] && clRows[row].some((it) => !(spanHi <= it.lo || spanLo >= it.hi))) row++;
      if (!clRows[row]) clRows[row] = [];
      clRows[row].push({ lo: spanLo, hi: spanHi, cl, segs });
    });

    clRows.forEach((rowItems, ri) => {
      const y = trackY + ri * 24;
      rowItems.forEach(({ cl, segs }) => {
        const isSel = state.selected?.type === "clause" && state.selected.id === cl.id;
        const g = svgEl("g", { style: "cursor:pointer" });
        for (let k = 0; k < segs.length - 1; k++) {
          g.appendChild(svgEl("line", {
            x1: segs[k].x2, y1: y + 9, x2: segs[k + 1].x1, y2: y + 9,
            stroke: "#0d9488", "stroke-width": 1.6, "stroke-dasharray": "4,3",
          }));
        }
        segs.forEach((seg, si) => {
          g.appendChild(svgEl("rect", {
            x: seg.x1, y, width: seg.x2 - seg.x1, height: 18, rx: 4,
            fill: isSel ? "#ccfbf1" : "#f0fdfa", stroke: "#0d9488", "stroke-width": isSel ? 1.8 : 1,
          }));
          if (si === 0) {
            const hSurf = cl.head ? idx.byId.get(cl.head)?.surface : "";
            const txt = `${cl.id}${segs.length > 1 ? "(非连续)" : ""} · head:${hSurf}`;
            g.appendChild(svgEl("text", {
              x: seg.x1 + 6, y: y + 12.5, fill: "#0f766e", "font-size": 10, "font-family": "var(--font-ja)",
            }, measureTextPx(txt, 10) < (seg.x2 - seg.x1 - 8) ? txt : cl.id));
          }
        });
        g.onclick = () => selectItem("clause", cl.id);
        svg.appendChild(g);
      });
    });
    trackY += clRows.length * 24 + 6;
  }

  if (state.showEntity && idx.entities.length) {
    idx.entities.forEach((ent) => {
      const mBoxes = ent.members.map((tid) => box.get(tid)).filter(Boolean);
      if (!mBoxes.length) return;
      const x1 = Math.min(...mBoxes.map((b) => b.x));
      const x2 = Math.max(...mBoxes.map((b) => b.x + b.w));
      const g = svgEl("g", { style: "cursor:pointer" });
      g.appendChild(svgEl("rect", {
        x: x1, y: trackY, width: x2 - x1, height: 18, rx: 4,
        fill: "#fef3c7", stroke: "#d97706", "stroke-width": 1,
      }));
      const txt = `NER:${ent.features.label}`;
      g.appendChild(svgEl("text", {
        x: (x1 + x2) / 2, y: trackY + 12.5, "text-anchor": "middle",
        fill: "#92400e", "font-size": 9.5, "font-family": "var(--font-mono)",
      }, measureTextPx(txt, 9.5) < (x2 - x1 - 4) ? txt : ent.features.label.slice(0, 6)));
      g.onclick = () => selectItem("entity", ent.id);
      svg.appendChild(g);
    });
    trackY += 24;
  }

  if (state.showAlign) {
    svg.appendChild(svgEl("text", {
      x: padX, y: trackY + 11, fill: "#64748b", "font-size": 10.5, "font-weight": 600,
    }, "UniDic (Vibrato) 语素对齐对照:"));
    trackY += 16;
    const morphs = sample.morphemes;
    (sample.alignment_groups || []).forEach((grp) => {
      const pBoxes = grp.provider_tokens.map((pt) => box.get(pt.id)).filter(Boolean);
      if (!pBoxes.length) return;
      const gx1 = Math.min(...pBoxes.map((b) => b.x));
      const gx2 = Math.max(...pBoxes.map((b) => b.x + b.w));
      const gw = gx2 - gx1;
      const mObjs = grp.morpheme_ids.map((mid) => morphs.find((m) => m.id === mid)).filter(Boolean);
      const isDiff = grp.cardinality !== "1:1" || grp.status !== "complete";
      const subW = (gw - (mObjs.length - 1) * 3) / Math.max(1, mObjs.length);
      mObjs.forEach((m, mi) => {
        const mx = gx1 + mi * (subW + 3);
        svg.appendChild(svgEl("rect", {
          x: mx, y: trackY, width: Math.max(14, subW), height: 22, rx: 4,
          fill: isDiff ? "#fef2f2" : "#f8fafc", stroke: isDiff ? "#ef4444" : "#cbd5e1", "stroke-width": isDiff ? 1.4 : 1,
        }));
        svg.appendChild(svgEl("text", {
          x: mx + subW / 2, y: trackY + 14.5, "text-anchor": "middle",
          fill: isDiff ? "#b91c1c" : "#334155", "font-size": 10.5, "font-family": "var(--font-ja)",
        }, m.surface));
      });
    });
    trackY += 30;
  }

  const totalH = Math.max(240, trackY + 14);
  svg.setAttribute("viewBox", `0 0 ${totalW} ${totalH}`);
  svg.setAttribute("width", Math.round(totalW * state.zoom));
  svg.setAttribute("height", Math.round(totalH * state.zoom));
}

// 模式 2：文节係り受け（Bunsetsu-level）视图
function renderBunsetsuSvg(svg, sample, idx, focus) {
  const bunsetsus = idx.bunsetsus;
  const padX = 24;
  const gapX = 16;
  const bBox = new Map();
  let curX = padX;

  const bunMeta = bunsetsus.map((bun) => {
    const headTok = bun.head ? idx.byId.get(bun.head) : null;
    const members = bun.members.map((tid) => idx.byId.get(tid)).filter(Boolean);
    const intraRels = idx.rels.filter((r) => idx.relMeta.get(r.id).scope === "intra" && idx.tokToBunsetsu.get(r.source.id)?.id === bun.id);
    const interOut = idx.rels.filter((r) => idx.relMeta.get(r.id).scope !== "intra" && idx.tokToBunsetsu.get(r.source.id)?.id === bun.id);
    const line1 = bun.surface;
    const line2 = headTok ? `主辞:${headTok.surface}(${headTok.features.pos})` : "-";
    const line3 = intraRels.map((r) => `${idx.byId.get(r.source.id).surface}:${r.label}`).join(" ");
    const w = Math.max(92, Math.ceil(Math.max(measureTextPx(line1, 14), measureTextPx(line2, 10.5), measureTextPx(line3, 10)) + 20));
    const item = { bun, headTok, members, intraRels, interOut, line1, line2, line3, x: curX, w, cx: curX + w / 2 };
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
    if (r.target.kind === "root") {
      interEdges.push({ r, srcB: rm.srcBunsetsu, tgtB: null, dist: 0 });
    } else if (rm.srcBunsetsu && rm.tgtBunsetsu) {
      const a = bunsetsus.indexOf(rm.srcBunsetsu);
      const b = bunsetsus.indexOf(rm.tgtBunsetsu);
      interEdges.push({ r, srcB: rm.srcBunsetsu, tgtB: rm.tgtBunsetsu, lo: Math.min(a, b), hi: Math.max(a, b), dist: Math.abs(a - b) });
    }
  });

  const arcEdges = interEdges.filter((e) => e.tgtB).sort((x, y) => x.dist - y.dist || x.lo - y.lo);
  const layers = [];
  const edgeLv = new Map();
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

  const baseLineY = 44 + Math.max(1, layers.length) * 30;
  const cardH = 68;
  const hasFocus = Boolean(focus.focusTokId || focus.selectedRelId || state.selected?.type === "bunsetsu");

  const rootEdges = interEdges.filter((e) => !e.tgtB);
  rootEdges.forEach(({ r, srcB }, ri) => {
    const b = bBox.get(srcB.id);
    const g = svgEl("g", { class: "svg-edge", "data-rid": r.id });
    g.appendChild(svgEl("line", { x1: b.cx, y1: 24, x2: b.cx, y2: baseLineY, stroke: "#dc2626", "stroke-width": 2, "stroke-dasharray": "4,3" }));
    const lbl = rootEdges.length > 1 ? `S${ri}·ROOT` : "ROOT";
    const rw = measureTextPx(lbl, 10.5) + 14;
    g.appendChild(svgEl("rect", { x: b.cx - rw / 2, y: 8, width: rw, height: 18, rx: 9, fill: "#dc2626" }));
    g.appendChild(svgEl("text", { x: b.cx, y: 20, "text-anchor": "middle", fill: "#fff", "font-size": 10.5, "font-family": "var(--font-mono)", "font-weight": 700 }, lbl));
    g.onclick = () => selectItem("relation", r.id);
    svg.appendChild(g);
  });

  arcEdges.forEach(({ r, srcB, tgtB }) => {
    const lv = edgeLv.get(r.id);
    const h = (lv + 1) * 30;
    const fromB = state.dir === "dep2head" ? bBox.get(srcB.id) : bBox.get(tgtB.id);
    const toB = state.dir === "dep2head" ? bBox.get(tgtB.id) : bBox.get(srcB.id);
    const fwd = toB.cx >= fromB.cx;
    const x1 = fromB.cx + (fwd ? 6 : -6);
    const x2 = toB.cx + (fwd ? -6 : 6);
    const yPeak = baseLineY - h;
    const rc = Math.min(12, Math.abs(x2 - x1) / 3, h * 0.45);
    const sx = fwd ? 1 : -1;
    const d = `M ${x1} ${baseLineY} L ${x1} ${yPeak + rc} Q ${x1} ${yPeak} ${x1 + sx * rc} ${yPeak} L ${x2 - sx * rc} ${yPeak} Q ${x2} ${yPeak} ${x2} ${yPeak + rc} L ${x2} ${baseLineY - 3}`;
    const m = depMeta(r.label);
    const isHi = focus.relHiIds.has(r.id);
    const g = svgEl("g", { class: `svg-edge ${isHi ? "hi" : ""} ${hasFocus && !isHi ? "dim" : ""}`, "data-rid": r.id });
    g.appendChild(svgEl("path", { d, fill: "none", stroke: m.color, "stroke-width": 2, "marker-end": `url(#arr-${m.color.replace("#", "")})` }));
    g.appendChild(svgEl("path", { d, fill: "none", stroke: "transparent", "stroke-width": 11 }));
    const srcTok = idx.byId.get(r.source.id).surface;
    const tag = `${r.label} (${srcTok})`;
    const tw = measureTextPx(tag, 10) + 12;
    g.appendChild(svgEl("rect", { x: (x1 + x2) / 2 - tw / 2, y: yPeak - 9, width: tw, height: 18, rx: 4, fill: "#fff", stroke: m.color, "stroke-width": 1.2 }));
    g.appendChild(svgEl("text", { x: (x1 + x2) / 2, y: yPeak + 3.5, "text-anchor": "middle", fill: m.color, "font-size": 10, "font-family": "var(--font-ja)", "font-weight": 600 }, tag));
    g.onclick = () => selectItem("relation", r.id);
    svg.appendChild(g);
  });

  bunMeta.forEach((bm) => {
    const isSel = state.selected?.type === "bunsetsu" && state.selected.id === bm.bun.id;
    const g = svgEl("g", { class: "svg-node", style: "cursor:pointer" });
    g.appendChild(svgEl("rect", {
      class: "card-bg", x: bm.x, y: baseLineY, width: bm.w, height: cardH, rx: 7,
      fill: isSel ? "#eff6ff" : "#ffffff", stroke: isSel ? "#2563eb" : "#94a3b8", "stroke-width": isSel ? 2.2 : 1.3,
    }));
    g.appendChild(svgEl("text", { x: bm.x + 6, y: baseLineY + 13, fill: "#64748b", "font-size": 9.5, "font-family": "var(--font-mono)" }, bm.bun.id));
    g.appendChild(svgEl("text", { x: bm.cx, y: baseLineY + 30, "text-anchor": "middle", fill: "#0f172a", "font-size": 14, "font-weight": 700, "font-family": "var(--font-ja)" }, bm.line1));
    g.appendChild(svgEl("text", { x: bm.cx, y: baseLineY + 46, "text-anchor": "middle", fill: "#2563eb", "font-size": 10.5, "font-family": "var(--font-ja)" }, bm.line2));
    g.appendChild(svgEl("text", { x: bm.cx, y: baseLineY + 60, "text-anchor": "middle", fill: "#64748b", "font-size": 9.5, "font-family": "var(--font-ja)" }, bm.line3 || "无文节内部边"));
    g.onclick = () => selectItem("bunsetsu", bm.bun.id);
    svg.appendChild(g);
  });

  let stepY = baseLineY + cardH + 24;
  svg.appendChild(svgEl("text", { x: padX, y: stepY, fill: "#334155", "font-size": 12, "font-weight": 700 }, "文节係り受け阶梯树 (日语左修饰右结构投影):"));
  stepY += 16;

  const bunParent = new Map();
  bunMeta.forEach((bm) => {
    const out = bm.interOut.find((r) => r.label !== "punct") || bm.interOut[0];
    if (out) {
      const targetBun = out.target.kind === "node" ? idx.tokToBunsetsu.get(out.target.id) : null;
      bunParent.set(bm.bun.id, { targetId: targetBun ? targetBun.id : "ROOT", rel: out });
    }
  });

  const colW = 24;
  const rowH = 26;
  const labelW = 240;
  const treeRight = padX + labelW + bunMeta.length * colW + 40;
  bunMeta.forEach((bm, i) => {
    const ry = stepY + i * rowH;
    const isSel = state.selected?.type === "bunsetsu" && state.selected.id === bm.bun.id;
    svg.appendChild(svgEl("rect", {
      x: padX, y: ry, width: labelW - 8, height: 21, rx: 4,
      fill: isSel ? "#dbeafe" : "#f8fafc", stroke: isSel ? "#2563eb" : "#e2e8f0",
    }));
    const lblText = `${bm.bun.id}  ${bm.bun.surface}`;
    svg.appendChild(svgEl("text", {
      x: padX + 8, y: ry + 14.5, fill: "#0f172a", "font-size": 12, "font-family": "var(--font-ja)",
    }, lblText.length > 18 ? lblText.slice(0, 18) + "…" : lblText));

    const pInfo = bunParent.get(bm.bun.id);
    if (pInfo) {
      const ti = pInfo.targetId === "ROOT" ? i : bunsetsus.findIndex((b) => b.id === pInfo.targetId);
      const xStart = padX + labelW + i * colW;
      const xTarget = padX + labelW + ti * colW;
      const yTarget = stepY + ti * rowH + 10.5;
      const m = depMeta(pInfo.rel.label);
      if (pInfo.targetId === "ROOT") {
        svg.appendChild(svgEl("text", { x: padX + labelW + 4, y: ry + 14, fill: "#dc2626", "font-size": 11, "font-weight": 700, "font-family": "var(--font-mono)" }, "★ ROOT"));
      } else {
        const d = `M ${padX + labelW - 6} ${ry + 10.5} L ${xTarget} ${ry + 10.5} L ${xTarget} ${yTarget}`;
        svg.appendChild(svgEl("path", { d, fill: "none", stroke: m.color, "stroke-width": 1.6, "marker-end": `url(#arr-${m.color.replace("#", "")})` }));
        svg.appendChild(svgEl("text", { x: Math.max(padX + labelW + 4, (padX + labelW + xTarget) / 2), y: ry + 7.5, fill: m.color, "font-size": 9.5, "font-family": "var(--font-mono)" }, pInfo.rel.label));
      }
    }
  });

  const finalW = Math.max(totalW, treeRight);
  const finalH = stepY + bunMeta.length * rowH + 20;
  svg.setAttribute("viewBox", `0 0 ${finalW} ${finalH}`);
  svg.setAttribute("width", Math.round(finalW * state.zoom));
  svg.setAttribute("height", Math.round(finalH * state.zoom));
}

// 模式 3：自顶向下层级依存树（支持多句多 ROOT 并排树）
function renderTreeSvg(svg, sample, idx, focus) {
  const roots = idx.rels.filter((r) => r.target.kind === "root").map((r) => idx.byId.get(r.source.id));
  if (!roots.length) return;

  const childrenMap = new Map();
  idx.tokens.forEach((t) => childrenMap.set(t.id, []));
  idx.rels.forEach((r) => {
    if (r.target.kind === "node") {
      childrenMap.get(r.target.id).push({ node: idx.byId.get(r.source.id), rel: r });
    }
  });
  childrenMap.forEach((arr) => arr.sort((a, b) => a.node.text_ranges[0][0] - b.node.text_ranges[0][0]));

  const nodeW = 92;
  const nodeH = 44;
  const gapX = 14;
  const gapY = 66;
  const posMap = new Map();
  let leafX = 24;

  function layoutSubtree(token, depth, incomingRel) {
    const kids = (childrenMap.get(token.id) || []).filter((c) => relationPassesFilter(idx, c.rel));
    let x;
    if (!kids.length) {
      x = leafX;
      leafX += nodeW + gapX;
    } else {
      const kidXs = kids.map((k) => layoutSubtree(k.node, depth + 1, k.rel));
      x = (kidXs[0] + kidXs[kidXs.length - 1]) / 2;
    }
    posMap.set(token.id, { x, y: 36 + depth * (nodeH + gapY), token, incomingRel, kids });
    return x;
  }

  roots.forEach((rt, ri) => {
    const rx = layoutSubtree(rt, 0, idx.outRel.get(rt.id));
    if (roots.length > 1) {
      svg.appendChild(svgEl("text", {
        x: rx + nodeW / 2, y: 20, "text-anchor": "middle",
        fill: "#dc2626", "font-size": 11, "font-family": "var(--font-mono)", "font-weight": 700,
      }, `Sentence ${ri} ROOT`));
    }
    leafX += 24;
  });

  const maxDepth = Math.max(0, ...Array.from(posMap.values()).map((p) => p.y));
  const totalW = Math.max(640, leafX + 24);
  const totalH = maxDepth + nodeH + 30;
  const hasFocus = Boolean(focus.focusTokId || focus.selectedRelId);

  posMap.forEach((p) => {
    p.kids.forEach((k) => {
      const cp = posMap.get(k.node.id);
      if (!cp) return;
      const m = depMeta(k.rel.label);
      const isHi = focus.relHiIds.has(k.rel.id);
      const from = state.dir === "head2dep" ? p : cp;
      const to = state.dir === "head2dep" ? cp : p;
      const x1 = from.x + nodeW / 2, y1 = from === p ? p.y + nodeH : cp.y;
      const x2 = to.x + nodeW / 2, y2 = to === cp ? cp.y - 3 : p.y + nodeH + 3;
      const midY = (y1 + y2) / 2;
      const d = `M ${x1} ${y1} C ${x1} ${midY}, ${x2} ${midY}, ${x2} ${y2}`;
      const g = svgEl("g", { class: `svg-edge ${isHi ? "hi" : ""} ${hasFocus && !isHi ? "dim" : ""}`, "data-rid": k.rel.id });
      g.appendChild(svgEl("path", { d, fill: "none", stroke: m.color, "stroke-width": 1.7, "marker-end": `url(#arr-${m.color.replace("#", "")})` }));
      const lx = (x1 + x2) / 2, ly = midY;
      const lw = measureTextPx(k.rel.label, 10) + 10;
      g.appendChild(svgEl("rect", { x: lx - lw / 2, y: ly - 8, width: lw, height: 16, rx: 4, fill: "#fff", stroke: m.color, "stroke-width": 1 }));
      g.appendChild(svgEl("text", { x: lx, y: ly + 3.5, "text-anchor": "middle", fill: m.color, "font-size": 10, "font-family": "var(--font-mono)", "font-weight": 600 }, k.rel.label));
      g.onclick = () => selectItem("relation", k.rel.id);
      svg.appendChild(g);
    });
  });

  posMap.forEach((p) => {
    const t = p.token;
    const isSel = focus.focusTokId === t.id;
    const active = isSel || focus.headIds.has(t.id) || focus.depIds.has(t.id) || focus.ancIds.has(t.id);
    const posColor = POS_COLOR[t.features.pos] || "#475569";
    const g = svgEl("g", { class: `svg-node ${hasFocus && !active ? "dim" : ""}`, "data-tid": t.id });
    g.appendChild(svgEl("rect", {
      class: "card-bg", x: p.x, y: p.y, width: nodeW, height: nodeH, rx: 6,
      fill: isSel ? "#eff6ff" : "#fff", stroke: isSel ? "#2563eb" : "#cbd5e1", "stroke-width": isSel ? 2.2 : 1.2,
    }));
    g.appendChild(svgEl("rect", { x: p.x + 1, y: p.y + 1, width: nodeW - 2, height: 3.5, rx: 2, fill: posColor }));
    g.appendChild(svgEl("text", { x: p.x + nodeW / 2, y: p.y + 23, "text-anchor": "middle", fill: "#0f172a", "font-size": 13.5, "font-weight": 600, "font-family": "var(--font-ja)" },
      t.surface.length > 6 ? t.surface.slice(0, 6) + "…" : t.surface));
    g.appendChild(svgEl("text", { x: p.x + nodeW / 2, y: p.y + 37, "text-anchor": "middle", fill: posColor, "font-size": 10, "font-family": "var(--font-mono)" },
      `${t.id} · ${t.features.pos}`));
    g.onclick = () => selectItem("token", t.id);
    g.onmouseenter = () => { state.hoverTokenId = t.id; updateHighlightsOnly(idx); };
    g.onmouseleave = () => { state.hoverTokenId = null; updateHighlightsOnly(idx); };
    svg.appendChild(g);
  });

  svg.setAttribute("viewBox", `0 0 ${totalW} ${totalH}`);
  svg.setAttribute("width", Math.round(totalW * state.zoom));
  svg.setAttribute("height", Math.round(totalH * state.zoom));
}

function renderSubTable(sample, idx) {
  const body = document.getElementById("subtable-body");
  const cntEl = document.getElementById("subtable-count");

  if (state.subtab === "relations") {
    const rows = idx.rels.filter((r) => relationPassesFilter(idx, r));
    cntEl.textContent = `显示 ${rows.length} / ${idx.rels.length} 条边`;
    body.innerHTML = `<table class="data-table"><thead><tr>
      <th>ID</th><th>从属项 (Source)</th><th>关系标签 (Label)</th><th>主辞 (Target)</th><th>层级</th><th>跨度</th><th>中文含义</th>
    </tr></thead><tbody>${rows.map((r) => {
      const sNode = idx.byId.get(r.source.id);
      const tNode = r.target.kind === "node" ? idx.byId.get(r.target.id) : null;
      const m = depMeta(r.label);
      const scope = idx.relMeta.get(r.id).scope;
      const scopeBadge = scope === "root" ? '<span class="badge badge-scope-root">句根</span>' :
                         scope === "intra" ? '<span class="badge badge-scope-intra">文节内</span>' :
                         '<span class="badge badge-scope-inter">跨文节</span>';
      const dist = tNode ? Math.abs(idx.tokOrder.get(tNode.id) - idx.tokOrder.get(sNode.id)) : "-";
      const sel = state.selected?.type === "relation" && state.selected.id === r.id ? "selected" : "";
      return `<tr class="${sel}" data-type="relation" data-id="${r.id}">
        <td class="mono">${r.id}</td>
        <td class="ja"><strong>${esc(sNode.surface)}</strong> <span class="mono" style="color:var(--text-muted)">${sNode.id}</span></td>
        <td><span class="badge" style="color:${m.color};border-color:${m.color};background:#fff">${esc(r.label)}</span></td>
        <td class="ja">${tNode ? `<strong>${esc(tNode.surface)}</strong> <span class="mono" style="color:var(--text-muted)">${tNode.id}</span>` : '<span class="mono" style="color:#dc2626">ROOT</span>'}</td>
        <td>${scopeBadge}</td>
        <td class="mono">${dist}</td>
        <td>${esc(m.name)}</td>
      </tr>`;
    }).join("")}</tbody></table>`;
  } else if (state.subtab === "tokens") {
    cntEl.textContent = `${idx.tokens.length} 个正式词元`;
    body.innerHTML = `<table class="data-table"><thead><tr>
      <th>ID</th><th>表面</th><th>范围</th><th>词元 (Lemma)</th><th>UPOS</th><th>UniDic/Sudachi Tag</th><th>文节位置</th><th>依存出边</th><th>形态/子词</th>
    </tr></thead><tbody>${idx.tokens.map((t) => {
      const r = idx.outRel.get(t.id);
      const f = t.features;
      const sub = f.sub_tokens && f.sub_tokens[0] && f.sub_tokens[0].length > 1 ? f.sub_tokens[0].map((x) => x.surface).join("+") : "";
      const inf = f.morph?.Inflection || "";
      const sel = state.selected?.type === "token" && state.selected.id === t.id ? "selected" : "";
      return `<tr class="${sel}" data-type="token" data-id="${t.id}">
        <td class="mono">${t.id}</td>
        <td class="ja"><strong>${esc(t.surface)}</strong></td>
        <td class="mono">${JSON.stringify(t.text_ranges[0])}</td>
        <td class="ja">${esc(f.lemma)}</td>
        <td class="mono" style="color:${POS_COLOR[f.pos] || "#333"}">${esc(f.pos)}</td>
        <td class="ja">${esc(f.tag)}</td>
        <td class="mono">${esc(f.bunsetu_position)}</td>
        <td class="mono">${r ? `${esc(r.label)} → ${r.target.kind === "root" ? "ROOT" : r.target.id}` : "-"}</td>
        <td class="ja">${esc([inf, sub].filter(Boolean).join(" | "))}</td>
      </tr>`;
    }).join("")}</tbody></table>`;
  } else if (state.subtab === "spans") {
    cntEl.textContent = `${idx.bunsetsus.length} 文节 · ${idx.clauses.length} GiNZA小句`;
    const bunRows = idx.bunsetsus.map((b) => {
      const h = b.head ? idx.byId.get(b.head) : null;
      const sel = state.selected?.type === "bunsetsu" && state.selected.id === b.id ? "selected" : "";
      return `<tr class="${sel}" data-type="bunsetsu" data-id="${b.id}">
        <td class="mono">bunsetsu</td><td class="mono">${b.id}</td>
        <td class="ja"><strong>${esc(b.surface)}</strong></td>
        <td class="mono">${JSON.stringify(b.text_ranges)}</td>
        <td class="ja">${h ? `${esc(h.surface)} (${h.id})` : "-"}</td>
        <td class="mono">${b.members.join(", ")}</td>
      </tr>`;
    }).join("");
    const clRows = idx.clauses.map((c) => {
      const h = c.head ? idx.byId.get(c.head) : null;
      const sel = state.selected?.type === "clause" && state.selected.id === c.id ? "selected" : "";
      const multi = c.text_ranges.length > 1 ? '<span class="badge badge-warn">非连续多段</span> ' : "";
      return `<tr class="${sel}" data-type="clause" data-id="${c.id}">
        <td class="mono">clause</td><td class="mono">${c.id}</td>
        <td class="ja">${multi}<strong>${esc(c.surface)}</strong></td>
        <td class="mono">${JSON.stringify(c.text_ranges)}</td>
        <td class="ja">${h ? `${esc(h.surface)} (${h.id})` : "-"}</td>
        <td class="mono">${c.members.length} tokens</td>
      </tr>`;
    }).join("");
    body.innerHTML = `<table class="data-table"><thead><tr>
      <th>类型</th><th>ID</th><th>表面文本</th><th>字符区间</th><th>主辞 (Head)</th><th>成员</th>
    </tr></thead><tbody>${bunRows}${clRows}</tbody></table>`;
  } else {
    const groups = sample.alignment_groups || [];
    const nonExact = groups.filter((g) => g.cardinality !== "1:1" || g.status !== "complete");
    cntEl.textContent = `${groups.length} 对齐组 (${nonExact.length} 非1:1) · ${sample.formation_nodes.length} 构词 · ${sample.morphology_chains.length} 活用链`;
    const alnRows = groups.map((g) => {
      const pTxt = g.provider_tokens.map((p) => `${p.id}(${idx.byId.get(p.id)?.surface || ""})`).join(" + ");
      const mTxt = g.morpheme_ids.map((mid) => {
        const m = sample.morphemes.find((x) => x.id === mid);
        return m ? `${m.id}(${m.surface})` : mid;
      }).join(" + ");
      const isDiff = g.cardinality !== "1:1" || g.status !== "complete";
      return `<tr>
        <td class="mono">${esc(g.cardinality)}</td>
        <td><span class="badge ${isDiff ? "badge-warn" : "badge-ok"}">${esc(g.status)}</span></td>
        <td class="ja">${esc(pTxt)}</td>
        <td class="ja">${esc(mTxt)}</td>
        <td class="mono">${JSON.stringify(g.char_range)}</td>
        <td class="mono">${esc(g.reason)}</td>
      </tr>`;
    }).join("");
    const evRows = sample.morphology_chains.filter((c) => c.source_evidence.some((e) => e.relation_id)).map((c) => {
      const relEvs = c.source_evidence.filter((e) => e.relation_id).map((e) => `${e.relation_id}:${e.reason}`).join(", ");
      const ops = (c.operators || []).map((o) => `${o.operator_id}(${o.label})`).join(" -> ");
      return `<tr>
        <td class="mono">morphology</td>
        <td class="ja"><strong>${esc(c.surface_form)}</strong> (${esc(c.base_lexeme)})</td>
        <td class="mono">${esc(ops || c.chain_id)}</td>
        <td class="mono">关系证据: ${esc(relEvs)}</td>
      </tr>`;
    }).join("");
    body.innerHTML = `<table class="data-table"><thead><tr>
      <th>基数</th><th>状态</th><th>GiNZA 正式词元</th><th>UniDic 语素</th><th>区间</th><th>原因</th>
    </tr></thead><tbody>${alnRows}</tbody></table>
    ${evRows ? `<div style="padding:8px 10px;font-weight:600;background:var(--bg-subtle);border-top:1px solid var(--border);border-bottom:1px solid var(--border)">ReadUX 活用状态机已消费的链与 GiNZA 边证据（未出现在此处的复合辞/句末表达即为活用尚未覆盖）</div>
    <table class="data-table"><tbody>${evRows}</tbody></table>` : ""}`;
  }

  body.querySelectorAll("tr[data-id]").forEach((tr) => {
    tr.onclick = () => selectItem(tr.dataset.type, tr.dataset.id);
  });
}

function renderInspectorPanel(sample, idx) {
  const body = document.getElementById("inspector-body");
  const idEl = document.getElementById("insp-id");
  const sel = state.selected;

  if (!sel) {
    idEl.textContent = sample.id;
    const clUni = sample.clauses_unified || [];
    const discont = idx.clauses.filter((c) => c.text_ranges.length > 1);
    body.innerHTML = `
      <div>
        <div class="sec-heading">当前样本摘要</div>
        <div class="kv-grid">
          <div class="kv-k">文档 ID</div><div class="kv-v mono">${esc(sample.id)} (${esc(sample.group)})</div>
          <div class="kv-k">文本长度</div><div class="kv-v mono">${sample.characters} chars (${sample.elapsed_ms} ms)</div>
          <div class="kv-k">GiNZA 节点</div><div class="kv-v mono">sent:${idx.sentences.length} / token:${idx.tokens.length} / bunsetsu:${idx.bunsetsus.length} / clause:${idx.clauses.length}</div>
          <div class="kv-k">UniDic 词元</div><div class="kv-v mono">${sample.morphemes.length} morphemes</div>
          <div class="kv-k">Fixed 复合</div><div class="kv-v mono">${idx.complexConstructions.length} 组</div>
          <div class="kv-k">活用链</div><div class="kv-v mono">${sample.morphology_chains.length} chains</div>
        </div>
      </div>
      ${discont.length ? `<div>
        <div class="sec-heading">非连续小句监测</div>
        <div style="font-size:12px;color:#92400e;background:#fffbeb;border:1px solid #fde68a;padding:8px;border-radius:6px;">
          本句存在 ${discont.length} 个非连续小句（<code>${esc(discont[0].id)}</code> 跨度 <code>${JSON.stringify(discont[0].text_ranges)}</code>）。因 <code>syntax_artifact</code> 仅收单段跨度，统一层 <code>clause.clauses</code> (${clUni.length}条) 未直接投影该多段小句，必须通过 <code>external_sources</code> 或 <code>structure_graph</code> 读取。
        </div>
      </div>` : ""}
      <div>
        <div class="sec-heading">当前句结构原始 JSON (概览)</div>
        <pre class="json-box" id="insp-json">${esc(JSON.stringify({
          provider: sample.provider,
          routing: sample.routing,
          fixed_constructions: idx.complexConstructions,
          structure_graph_schema: sample.structure_graph.schema,
        }, null, 2))}</pre>
      </div>
    `;
    return;
  }

  if (sel.type === "token") {
    const t = idx.byId.get(sel.id);
    if (!t) return;
    idEl.textContent = `${t.id} · ${t.surface}`;
    const out = idx.outRel.get(t.id);
    const ins = idx.inRels.get(t.id) || [];
    const bun = idx.tokToBunsetsu.get(t.id);
    const cls = idx.tokToClauses.get(t.id) || [];
    const ancestors = getAncestors(idx, t.id);
    const sgEnt = sample.structure_graph.entities_by_source[t.id];
    const f = t.features;

    const outHtml = out ? (() => {
      const m = depMeta(out.label);
      const tgt = out.target.kind === "node" ? idx.byId.get(out.target.id) : null;
      return `<button class="link-item" data-jump-type="${tgt ? "token" : "relation"}" data-jump-id="${tgt ? tgt.id : out.id}">
        <span><span class="badge" style="color:${m.color};border-color:${m.color}">${esc(out.label)}</span> → <strong class="ja">${tgt ? esc(tgt.surface) : "ROOT"}</strong></span>
        <span class="mono" style="color:var(--text-muted)">${tgt ? tgt.id : out.id}</span>
      </button>`;
    })() : `<span style="color:var(--text-muted)">无出边</span>`;

    const inHtml = ins.length ? ins.map((r) => {
      const m = depMeta(r.label);
      const s = idx.byId.get(r.source.id);
      return `<button class="link-item" data-jump-type="token" data-jump-id="${s.id}">
        <span><strong class="ja">${esc(s.surface)}</strong> <span class="badge" style="color:${m.color};border-color:${m.color}">${esc(r.label)}</span> → 本词</span>
        <span class="mono" style="color:var(--text-muted)">${s.id}</span>
      </button>`;
    }).join("") : `<span style="color:var(--text-muted)">无入边（叶节点）</span>`;

    const crumbHtml = ancestors.map((st) => {
      const tk = idx.byId.get(st.tokenId);
      const m = depMeta(st.rel.label);
      return `<button class="crumb-btn" data-jump-type="token" data-jump-id="${tk.id}">${esc(tk.surface)}</button>
        <span class="mono" style="color:${m.color};font-size:10.5px;">-[${esc(st.rel.label)}]→</span>` +
        (st.rel.target.kind === "root" ? `<span class="badge badge-scope-root">ROOT</span>` : "");
    }).join("");

    body.innerHTML = `
      <div>
        <div class="sec-heading">GiNZA 正式词元 (SourceNode)</div>
        <div class="kv-grid">
          <div class="kv-k">表面 / 规范</div><div class="kv-v ja"><strong>${esc(t.surface)}</strong> / ${esc(f.norm)}</div>
          <div class="kv-k">词元 (Lemma)</div><div class="kv-v ja">${esc(f.lemma)}</div>
          <div class="kv-k">UPOS / Tag</div><div class="kv-v"><span class="mono">${esc(f.pos)}</span> · <span class="ja">${esc(f.tag)}</span></div>
          <div class="kv-k">文节位置</div><div class="kv-v mono">${esc(f.bunsetu_position)} ${bun ? `(${bun.id}: ${esc(bun.surface)})` : ""}</div>
          <div class="kv-k">字符区间</div><div class="kv-v mono">${JSON.stringify(t.text_ranges)}</div>
          <div class="kv-k">Morph</div><div class="kv-v mono">${esc(JSON.stringify(f.morph))}</div>
          <div class="kv-k">所属小句</div><div class="kv-v mono">${cls.map((c) => c.id).join(", ") || "-"}</div>
          <div class="kv-k">UniDic 映射</div><div class="kv-v mono">${sgEnt ? `${sgEnt.morpheme_ids.join(", ")} (complete=${sgEnt.complete})` : "-"}</div>
        </div>
      </div>
      <div>
        <div class="sec-heading">到句根的依存祖先链</div>
        <div class="chain-crumbs">${crumbHtml}</div>
      </div>
      <div>
        <div class="sec-heading">依存出边 (它指向谁)</div>
        <div class="link-list">${outHtml}</div>
      </div>
      <div>
        <div class="sec-heading">依存入边 (${ins.length} 项指向它)</div>
        <div class="link-list">${inHtml}</div>
      </div>
      <div>
        <div class="sec-heading">原始 SourceNode JSON</div>
        <pre class="json-box" id="insp-json">${esc(JSON.stringify(t, null, 2))}</pre>
      </div>
    `;
  } else if (sel.type === "relation") {
    const r = idx.rels.find((x) => x.id === sel.id);
    if (!r) return;
    idEl.textContent = `${r.id} · ${r.label}`;
    const sNode = idx.byId.get(r.source.id);
    const tNode = r.target.kind === "node" ? idx.byId.get(r.target.id) : null;
    const m = depMeta(r.label);
    const rm = idx.relMeta.get(r.id);
    const sgRel = sample.structure_graph.relations_by_source[r.id];

    body.innerHTML = `
      <div>
        <div class="sec-heading">依存关系 (SourceRelation)</div>
        <div class="kv-grid">
          <div class="kv-k">关系类型</div><div class="kv-v"><span class="badge" style="color:${m.color};border-color:${m.color}">${esc(r.label)}</span> ${esc(m.name)}</div>
          <div class="kv-k">从属项</div><div class="kv-v"><button class="crumb-btn" data-jump-type="token" data-jump-id="${sNode.id}">${esc(sNode.surface)} (${sNode.id})</button></div>
          <div class="kv-k">主辞</div><div class="kv-v">${tNode ? `<button class="crumb-btn" data-jump-type="token" data-jump-id="${tNode.id}">${esc(tNode.surface)} (${tNode.id})</button>` : '<span class="badge badge-scope-root">ROOT</span>'}</div>
          <div class="kv-k">文节作用域</div><div class="kv-v">${rm.scope === "intra" ? `文节内部 (${rm.srcBunsetsu?.id})` : rm.scope === "root" ? "句根" : `跨文节 (${rm.srcBunsetsu?.id} → ${rm.tgtBunsetsu?.id})`}</div>
          <div class="kv-k">语言学说明</div><div class="kv-v">${esc(m.desc)}</div>
          <div class="kv-k">ReadUX 用途</div><div class="kv-v">${esc(m.readux)}</div>
          <div class="kv-k">统一图状态</div><div class="kv-v mono">${sgRel ? `complete=${sgRel.complete} diag=${JSON.stringify(sgRel.diagnostics)}` : "-"}</div>
        </div>
      </div>
      <div>
        <div class="sec-heading">原始 SourceRelation & StructureGraph JSON</div>
        <pre class="json-box" id="insp-json">${esc(JSON.stringify({ source_relation: r, structure_graph_relation: sgRel }, null, 2))}</pre>
      </div>
    `;
  } else {
    const node = idx.byId.get(sel.id);
    if (!node) return;
    idEl.textContent = `${node.id} · ${node.kind}`;
    const sgEnt = sample.structure_graph.entities_by_source[node.id];
    body.innerHTML = `
      <div>
        <div class="sec-heading">${esc(node.kind.toUpperCase())} 节点</div>
        <div class="kv-grid">
          <div class="kv-k">表面文本</div><div class="kv-v ja"><strong>${esc(node.surface)}</strong></div>
          <div class="kv-k">正文范围</div><div class="kv-v mono">${JSON.stringify(node.text_ranges)}</div>
          <div class="kv-k">主辞 (Head)</div><div class="kv-v">${node.head ? `<button class="crumb-btn" data-jump-type="token" data-jump-id="${node.head}">${esc(idx.byId.get(node.head)?.surface)} (${node.head})</button>` : "-"}</div>
          <div class="kv-k">成员 Tokens</div><div class="kv-v">${node.members.map((tid) => `<button class="crumb-btn" data-jump-type="token" data-jump-id="${tid}">${esc(idx.byId.get(tid)?.surface)}</button>`).join(" ")}</div>
          <div class="kv-k">UniDic 对齐</div><div class="kv-v mono">${sgEnt ? `morphemes=${sgEnt.morpheme_ids.length}, complete=${sgEnt.complete}` : "-"}</div>
        </div>
      </div>
      <div>
        <div class="sec-heading">原始节点 JSON</div>
        <pre class="json-box" id="insp-json">${esc(JSON.stringify(node, null, 2))}</pre>
      </div>
    `;
  }

  body.querySelectorAll("[data-jump-id]").forEach((btn) => {
    btn.onclick = () => selectItem(btn.dataset.jumpType, btn.dataset.jumpId);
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
  document.getElementById("sent-stats").textContent = `${idx.tokens.length} tokens · ${idx.rels.length} edges · ${idx.bunsetsus.length} bunsetsu`;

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

function renderCatalogView() {
  const container = document.getElementById("view-catalog");
  const stats = {};
  VIEWER_DATA.samples.forEach((s, si) => {
    const idx = buildIndex(s);
    idx.rels.forEach((r) => {
      if (!stats[r.label]) stats[r.label] = { total: 0, intra: 0, inter: 0, root: 0, examples: [] };
      const st = stats[r.label];
      st.total++;
      const scope = idx.relMeta.get(r.id).scope;
      st[scope]++;
      if (st.examples.length < 5) {
        const src = idx.byId.get(r.source.id);
        const tgt = r.target.kind === "node" ? idx.byId.get(r.target.id) : null;
        st.examples.push({
          si, sid: s.id, rid: r.id,
          label: `${s.id}: ${src.surface} → ${tgt ? tgt.surface : "ROOT"}`,
        });
      }
    });
  });
  const maxCnt = Math.max(1, ...Object.values(stats).map((x) => x.total));

  container.innerHTML = CAT_INFO.map((cat) => {
    const keys = Object.keys(stats).filter((k) => depMeta(k).cat === cat.key).sort((a, b) => stats[b].total - stats[a].total);
    if (!keys.length) return "";
    return `<div class="cat-section">
      <div class="cat-header">
        <h3 style="margin:0;font-size:15px;">${esc(cat.title)}</h3>
        <span class="mono" style="color:var(--text-muted)">${keys.length} 种标签</span>
      </div>
      <div class="grid-cards">
        ${keys.map((k) => {
          const m = depMeta(k);
          const st = stats[k];
          const pct = Math.round((st.total / maxCnt) * 100);
          return `<div class="card" style="padding:12px 14px;">
            <div style="display:flex;justify-content:space-between;align-items:center;gap:8px;">
              <div>
                <span class="badge" style="color:${m.color};border-color:${m.color};font-weight:700;font-size:12px;">${esc(k)}</span>
                <strong style="margin-left:6px;">${esc(m.name)}</strong>
              </div>
              <span class="mono" style="color:var(--text-secondary)">${st.total} 次</span>
            </div>
            <div class="stat-bar-bg"><div class="stat-bar-fill" style="width:${pct}%;background:${m.color}"></div></div>
            <div class="mono" style="margin-top:6px;color:var(--text-muted)">跨文节: ${st.inter} · 文节内: ${st.intra}${st.root ? ` · 句根: ${st.root}` : ""}</div>
            <p style="margin:7px 0;font-size:12.5px;color:var(--text-secondary)">${esc(m.desc)}</p>
            <div style="font-size:11.5px;color:#1e40af;background:#eff6ff;padding:5px 8px;border-radius:5px;margin-bottom:8px;">ReadUX 关联：${esc(m.readux)}</div>
            <div>${st.examples.map((ex) => `<button class="ex-chip ja" data-jump-si="${ex.si}" data-jump-rid="${ex.rid}">${esc(ex.label)}</button>`).join("")}</div>
          </div>`;
        }).join("")}
      </div>
    </div>`;
  }).join("");

  container.querySelectorAll(".ex-chip").forEach((btn) => {
    btn.onclick = () => {
      state.sampleIdx = Number(btn.dataset.jumpSi);
      state.selected = { type: "relation", id: btn.dataset.jumpRid };
      state.tab = "inspector";
      state.groupFilter = "all";
      const r = buildIndex(currentSample()).rels.find((x) => x.id === btn.dataset.jumpRid);
      if (r) state.activeLabels.add(r.label);
      renderAll();
    };
  });
}

function renderSynthesisView() {
  const container = document.getElementById("view-synthesis");
  let totalRels = 0, intraCnt = 0, interCnt = 0, rootCnt = 0;
  const labelCnt = {};
  VIEWER_DATA.samples.forEach((s) => {
    const idx = buildIndex(s);
    idx.rels.forEach((r) => {
      totalRels++;
      labelCnt[r.label] = (labelCnt[r.label] || 0) + 1;
      const scope = idx.relMeta.get(r.id).scope;
      if (scope === "intra") intraCnt++;
      else if (scope === "inter") interCnt++;
      else rootCnt++;
    });
  });
  const funcKeys = ["case", "aux", "mark", "fixed", "cop"];
  const funcSum = funcKeys.reduce((acc, k) => acc + (labelCnt[k] || 0), 0);
  const funcPct = totalRels ? ((funcSum / totalRels) * 100).toFixed(1) : "0.0";
  const intraPct = totalRels ? ((intraCnt / totalRels) * 100).toFixed(1) : "0.0";
  const funcDetail = funcKeys.map((k) => `${k}=${labelCnt[k] || 0}`).join(", ");

  container.innerHTML = `
    <div class="card prose-card" style="margin-bottom:12px;">
      <h3>一、GiNZA 对“活用机制未覆盖”惯用构式与逻辑连词的 5 类表征规律</h3>
      <p style="color:var(--text-secondary);margin:4px 0 8px;">
        基于本集新增的 14 条惯用构式与逻辑关系句，可清晰归纳出 GiNZA 在小句内部与文节边界上对待复杂语法表达的五种典型拓扑模式（直接决定 L7–L9 规则提取策略）：
      </p>
      <table class="pattern-table">
        <thead><tr><th>语法类型</th><th>典型例句表现</th><th>GiNZA 依存拓扑</th><th>文节收拢情况</th></tr></thead>
        <tbody>
          <tr>
            <td><strong>1. 语法化复合辞（格助词型）</strong></td>
            <td class="ja">彼<strong>にとって</strong>、経験を<strong>通じて</strong>、問題<strong>について</strong>、発売<strong>にあたって</strong></td>
            <td class="mono">首助词 -[case]→ 名词主辞；后续动词/て均以 [fixed] 指回首助词</td>
            <td>收拢在同一文节内（语义主辞仍为前置名词）</td>
          </tr>
          <tr>
            <td><strong>2. 语法化复合连接（从句型）</strong></td>
            <td class="ja">有無<strong>にかかわらず</strong>、安い<strong>うえに</strong>、追い込まれた<strong>ものの</strong>、選ぶ<strong>にせよ</strong></td>
            <td class="mono">首标记 -[mark]→ 谓词/体言；后续成分均以 [fixed] 指回首标记</td>
            <td>收拢在同一文节内，跨文节由主辞 -[advcl]→ 后项谓词</td>
          </tr>
          <tr>
            <td><strong>3. 句末多词固定化（4词扇形）</strong></td>
            <td class="ja">必要<strong>にほかならない</strong></td>
            <td class="mono">に -[case]→ 必要；ほか/なら/ない 全部 [fixed] → に</td>
            <td>整串收进同一文节「必要にほかならない」</td>
          </tr>
          <tr>
            <td><strong>4. 仍按实词/形式名词保留</strong></td>
            <td class="ja">結果を<strong>もとに</strong>、眠れなかった<strong>せいで</strong>、投げ出す<strong>わけにはいかない</strong></td>
            <td class="mono">前项以 [obj] 或 [acl] 指向「もと/せい/わけ」名词本身</td>
            <td>切分为多个文节，未产生 fixed 聚合</td>
          </tr>
          <tr>
            <td><strong>5. 逻辑接续词（句首/句中）</strong></td>
            <td class="ja"><strong>しかしながら</strong>、<strong>したがって</strong>、<strong>もっとも</strong></td>
            <td class="mono">首词(CCONJ) -[cc]→ 所属分句/句子 ROOT；ながら/て以 [fixed] 指回首词</td>
            <td>独立成文节，精准挂载到所支配分句谓词</td>
          </tr>
        </tbody>
      </table>
    </div>

    <div class="card prose-card" style="margin-bottom:12px;">
      <h3>二、ReadUX 数据结构流转与统计总览</h3>
      <div class="arch-flow">
        <div class="arch-box">
          <h4>1. SourceArtifact (external_sources[0])</h4>
          <div style="font-size:12px;color:var(--text-secondary)">
            保留 6 类节点（<code>token</code>, <code>compound</code>, <code>bunsetsu</code>, <code>clause</code>, <code>sentence</code>, <code>entity</code>）与全量有向 <code>dependency</code> 边（<strong>source → target</strong>）。
          </div>
        </div>
        <div class="arch-box">
          <h4>2. AlignmentGroup (provider_token_alignments)</h4>
          <div style="font-size:12px;color:var(--text-secondary)">
            字符交集二部图对齐，显式捕捉 Sudachi Mode C 与 UniDic 的切分差异（如 <code>線状降水帯</code> 1:3、<code>安全基準</code> 1:2）。
          </div>
        </div>
        <div class="arch-box">
          <h4>3. StructureGraph (structure_graph)</h4>
          <div style="font-size:12px;color:var(--text-secondary)">
            映射为稳定实体与关系 ID，补充 <code>morpheme_ids</code>、<code>head_morpheme_ids</code> 及边界诊断。
          </div>
        </div>
        <div class="arch-box">
          <h4>4. 现有 vs 后续消费边界</h4>
          <div style="font-size:12px;color:var(--text-secondary)">
            L4 状态机仅消费局部 <code>aux/cop/mark/advcl</code>（如插入补助）；上述大量 <code>case+fixed</code> / <code>mark+fixed</code> / <code>cc</code> / 形式名词构式正属于 L7–L9 的核心识别目标。
          </div>
        </div>
      </div>
    </div>

    <div class="card prose-card">
      <h3>三、跨 23 句实测的关键观察 (Synthesis)</h3>
      <ul>
        <li><strong>分布密度特征：</strong> 在全部 ${VIEWER_DATA.samples.length} 句共 ${totalRels} 条依存边中，文节内部边 ${intraCnt} 条（${intraPct}%），跨文节边 ${interCnt} 条、ROOT ${rootCnt} 条；纯功能词边（${funcDetail}）合计 ${funcSum} 条（${funcPct}%）。惯用构式几乎全部体现为文节内的扇形聚合（<code>case+fixed</code> 或 <code>mark+fixed</code>）。</li>
        <li><strong>同义构式切分不对称性：</strong> <code>c03</code> 中「年齢や性別を問わず」与「経験の有無にかかわらず」并列，前者保持独立动词文节 <code>問わ(advcl)</code>，后者被压平为 <code>有無</code> 文节内的 <code>に(mark)+かかわら(fixed)+ず(fixed)</code>；<code>c05</code> 中「どころか」为双 <code>mark</code>（<code>どころ+か</code>），而「ものの」为 <code>mark+fixed</code>。L9 登记语法模式需同时容忍这两种结构模式。</li>
        <li><strong>跨文节挂接偏差与边界劈裂：</strong> <code>c06</code> 中前分句时间主题「昨日は」越过「眠れなかったせいで頭が重い」直接挂向全句末尾 <code>ROOT</code>「いった」；<code>c15</code> 中「移り変わるに／つれて」将 <code>に</code> 留在了前文节并把「移り変わる」标为 <code>ADJ</code>。这印证了“GiNZA 对小句内部与文节内身份极稳健，但长距离跨分句挂接仍需 L7/L8 结合语境约束”。</li>
        <li><strong>非连续小句裁剪：</strong> <code>s04</code> 主句小句 <code>clause44</code> 跨度 <code>[[0,14],[58,81]]</code> 被 <code>syntax_artifact()</code> 过滤，未进入 <code>clause.clauses</code>。</li>
      </ul>
    </div>
  `;
}

function renderAll() {
  document.querySelectorAll(".tab-btn").forEach((btn) => {
    btn.classList.toggle("active", btn.dataset.tab === state.tab);
  });
  document.getElementById("view-inspector").classList.toggle("hidden", state.tab !== "inspector");
  document.getElementById("view-catalog").classList.toggle("hidden", state.tab !== "catalog");
  document.getElementById("view-synthesis").classList.toggle("hidden", state.tab !== "synthesis");

  renderHeader();
  renderSentenceBar();
  if (state.tab === "inspector") renderInspectorView();
  else if (state.tab === "catalog") renderCatalogView();
  else renderSynthesisView();
}

document.querySelectorAll(".tab-btn").forEach((btn) => {
  btn.onclick = () => { state.tab = btn.dataset.tab; renderAll(); };
});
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

[["opt-bunsetsu", "showBunsetsu"], ["opt-clause", "showClause"], ["opt-entity", "showEntity"], ["opt-align", "showAlign"], ["opt-lemma", "showLemma"]].forEach(([id, key]) => {
  const el = document.getElementById(id);
  el.onchange = () => {
    state[key] = el.checked;
    el.parentElement.classList.toggle("checked", el.checked);
    renderInspectorView();
  };
});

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

renderAll();
</script>
</body>
</html>
"""


def build_html(raw_samples: list[dict], output_path: Path) -> None:
    """将分析后的样本打包为单文件静态 HTML。"""
    samples = [compact_sample(item) for item in raw_samples]
    all_labels = sorted({r["label"] for s in samples for r in s["source"]["relations"]})
    first_p = samples[0]["provider"]
    payload = {
        "meta": {
            "model": first_p["model"],
            "model_version": first_p["model_version"],
            "split_mode": first_p.get("execution", {}).get("split_mode", "C"),
            "total_tokens": sum(len([n for n in s["source"]["nodes"] if n["kind"] == "token"]) for s in samples),
            "total_bunsetsu": sum(len([n for n in s["source"]["nodes"] if n["kind"] == "bunsetsu"]) for s in samples),
            "unique_labels": all_labels,
        },
        "samples": samples,
    }
    html = HTML_TEMPLATE.replace("__VIEWER_DATA__", json.dumps(payload, ensure_ascii=False))
    output_path.parent.mkdir(parents=True, exist_ok=True)
    output_path.write_text(html, encoding="utf-8")
    print(f"已生成独立静态 HTML: {output_path} ({output_path.stat().st_size / 1024:.1f} KB, samples={len(samples)})")


def load_or_analyze(live: bool) -> list[dict]:
    """加载已采集的两组样本，或在 --live 模式下重新实时运行。"""
    all_specs = COMPLEX_SENTENCES + [row for row in IDIOM_LOGIC_SENTENCES if row[0] in SELECTED_IDIOM_IDS]
    if live or not (DEFAULT_9_PATH.is_file() and DEFAULT_16_PATH.is_file()):
        return run_live_analysis(all_specs)

    raw_9 = json.loads(DEFAULT_9_PATH.read_text(encoding="utf-8"))
    for item in raw_9:
        item["group"] = "complex"

    raw_16 = json.loads(DEFAULT_16_PATH.read_text(encoding="utf-8"))
    by_id_16 = {item["id"]: item for item in raw_16}
    selected_idioms = []
    for cid in SELECTED_IDIOM_IDS:
        item = by_id_16[cid]
        item["group"] = "idiom_logic"
        selected_idioms.append(item)

    # 将惯用构式与逻辑关系句放在前面，方便优先查看
    return selected_idioms + raw_9


def main() -> None:
    parser = argparse.ArgumentParser(description="生成 GiNZA 依存关系与结构检查器静态 HTML")
    parser.add_argument("--output", type=Path, default=DEFAULT_OUTPUT, help="输出静态 HTML 路径")
    parser.add_argument("--live", action="store_true", help="通过 readux-nlp 实时重新分析内置全部句子")
    args = parser.parse_args()

    raw_samples = load_or_analyze(args.live)
    build_html(raw_samples, args.output)


if __name__ == "__main__":
    main()
