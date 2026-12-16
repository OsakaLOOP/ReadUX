"""低噪音单句 L4 / L7 / L9 诊断摘要工具。

替代直接打印 `readux-nlp inspect` 的 200+ KB 原始 JSON，仅输出定位误判所需的关键字段：
morphemes、L4 morphology、L7 bunsetsu/case_relations/modifications、L9 occurrences/relation_explanations/morphology_groups。

用法：
  python -X utf8 scripts/inspect_l9_sentence.py "例句"
  python -X utf8 scripts/inspect_l9_sentence.py --ginza "例句"
  python -X utf8 scripts/inspect_l9_sentence.py --mode csj --ginza "例句"
  python -X utf8 scripts/inspect_l9_sentence.py --build "例句"
  python -X utf8 scripts/inspect_l9_sentence.py --json path/to/unified.json
"""
from __future__ import annotations

import argparse
import json
from pathlib import Path
import subprocess
import sys
from typing import Any

from cargo_target import resolve_cargo_target_dir

ROOT = Path(__file__).resolve().parents[1]
TARGET_DIR = resolve_cargo_target_dir(ROOT)
DEBUG_BIN = TARGET_DIR / "debug" / ("readux-nlp.exe" if sys.platform == "win32" else "readux-nlp")


def _resolve_cmd(subargs: list[str], force_build: bool) -> list[str]:
    if not force_build and DEBUG_BIN.is_file():
        return [str(DEBUG_BIN), *subargs]
    return ["cargo", "run", "-q", "-p", "readux-cli", "--bin", "readux-nlp", "--", *subargs]


def run_inspect(text: str, mode: str, force_build: bool, use_ginza: bool) -> dict[str, Any]:
    if not use_ginza:
        cmd = _resolve_cmd(["inspect", mode, text], force_build)
        proc = subprocess.run(
            cmd,
            cwd=ROOT,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
        )
        if proc.returncode != 0:
            raise RuntimeError(f"readux-nlp 执行失败 (code={proc.returncode}):\n{proc.stderr.strip()}")
        raw = proc.stdout
        idx = raw.find("{")
        if idx == -1:
            raise RuntimeError(f"输出中未找到 JSON：\n{raw[:400]}")
        return json.loads(raw[idx:])

    cmd = _resolve_cmd(["stdio"], force_build)
    proc = subprocess.Popen(
        cmd,
        cwd=ROOT,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        encoding="utf-8",
        errors="replace",
    )
    assert proc.stdin is not None and proc.stdout is not None
    try:
        proc.stdin.write(json.dumps({"command": "analyze", "text": text, "register": mode}, ensure_ascii=False) + "\n")
        proc.stdin.flush()
        line1 = proc.stdout.readline()
        if not line1:
            raise RuntimeError(f"readux-nlp stdio analyze 无输出：{proc.stderr.read().strip()}")
        r1 = json.loads(line1)
        if r1.get("error") or not r1.get("result"):
            raise RuntimeError(f"readux-nlp analyze 失败：{r1.get('error') or r1}")
        aid = r1["result"]["id"]

        proc.stdin.write(json.dumps({"command": "enrich", "analysis_id": aid}, ensure_ascii=False) + "\n")
        proc.stdin.flush()
        line2 = proc.stdout.readline()
        if not line2:
            raise RuntimeError(f"readux-nlp stdio enrich 无输出：{proc.stderr.read().strip()}")
        r2 = json.loads(line2)
        if r2.get("error") or not r2.get("result"):
            raise RuntimeError(f"readux-nlp enrich 失败：{r2.get('error') or r2}")
        providers = r2["result"].get("providers") or []
        failed_providers = [p for p in providers if p.get("status") not in ("ready", "cached")]
        if not providers or failed_providers:
            print(
                f"[WARN] GiNZA 富化状态异常: {providers or '无 provider 返回'}（请检查 experiments/ginza311 环境）",
                file=sys.stderr,
            )
        return r2["result"]["document"]
    finally:
        proc.terminate()
        try:
            proc.wait(timeout=3)
        except subprocess.TimeoutExpired:
            proc.kill()


def print_summary(data: dict[str, Any], sections: set[str]) -> None:
    text = data.get("text", "")
    print(f"TEXT ({len(text)} chars): {text}")

    morphemes = data.get("morphemes") or []
    source_tokens = (data.get("source") or {}).get("tokens") or []
    cform_by_source: dict[int, str] = {}
    for st in source_tokens:
        idx = st.get("index")
        for f in st.get("fields") or []:
            if f.get("name") == "cForm" and f.get("value"):
                cform_by_source[idx] = f["value"]
                break

    if "all" in sections or "morph" in sections:
        print("\n[Morphemes]")
        for i, m in enumerate(morphemes):
            pos = "/".join(p for p in (m.get("pos") or []) if p)
            cf = cform_by_source.get(m.get("source_index"), "")
            cf_str = f" cForm={cf}" if cf and cf != "*" else ""
            print(f"  [{i}] {m.get('surface')} {m.get('char_range')} pos={pos} lemma={m.get('lemma')}{cf_str}")

    if "all" in sections or "l4" in sections:
        chains = (data.get("morphology") or {}).get("chains") or []
        print(f"\n[L4 Chains ({len(chains)})]")
        for ch in chains:
            ops = [
                f"{op.get('kind')}({''.join(m.get('surface','') for m in morphemes[op['source_morpheme_range'][0]:op['source_morpheme_range'][1]])})"
                for op in (ch.get("operators") or [])
            ]
            print(f"  {ch.get('chain_id')} '{ch.get('surface_form')}' {ch.get('char_range')} dict={ch.get('dictionary_form')} ops={ops}")

    phrase = data.get("phrase") or {}
    if "all" in sections or "l7" in sections:
        bunsetsu = phrase.get("bunsetsu") or []
        print(f"\n[L7 Bunsetsu ({len(bunsetsu)})]")
        for b in bunsetsu:
            s, e = b.get("char_range", [0, 0])
            hs, he = b.get("head_morpheme_range", [0, 0])
            att = b.get("attachments") or {}
            att_parts = []
            for key, tag in (
                ("case_morpheme_indices", "case"),
                ("connective_morpheme_indices", "conn"),
                ("auxiliary_morpheme_indices", "aux"),
                ("final_particle_indices", "final"),
            ):
                idxs = att.get(key) or []
                if idxs:
                    surfs = "+".join(morphemes[i]["surface"] for i in idxs if i < len(morphemes))
                    att_parts.append(f"{tag}=[{surfs}]")
            adj = [lbl for lbl in (b.get("labels") or []) if lbl.startswith("adjustment:")]
            adj_str = f" adj={adj}" if adj else ""
            print(
                f"  {b.get('id')} '{text[s:e]}'{[s, e]} head='{text[hs:he]}' "
                f"dep={b.get('dep_label')}->{b.get('dep_target_bunsetsu_id')} {' '.join(att_parts)}{adj_str}"
            )

        crs = phrase.get("case_relations") or []
        print(f"\n[L7 CaseRelations ({len(crs)})]")
        for cr in crs:
            cs, ce = cr.get("argument_char_range", [0, 0])
            print(
                f"  {cr.get('id')} {cr.get('argument_bunsetsu_id')}('{text[cs:ce]}'{[cs, ce]}) "
                f"marker='{cr.get('marker_surface')}'({cr.get('marker_kind')}) "
                f"role={cr.get('role')} -> {cr.get('predicate_bunsetsu_id')}"
            )

        mods = phrase.get("modifications") or []
        print(f"\n[L7 Modifications ({len(mods)})]")
        for mr in mods:
            ms, me = mr.get("modifier_range", [0, 0])
            hs, he = mr.get("head_range", [0, 0])
            print(
                f"  {mr.get('id')} {mr.get('modifier_id')}('{text[ms:me]}'{[ms, me]}) "
                f"method={mr.get('method')} marker={mr.get('marker_surface')!r} "
                f"-> {mr.get('head_id')}('{text[hs:he]}')"
            )

    construction = data.get("construction") or {}
    if "all" in sections or "l9" in sections:
        occs = construction.get("occurrences") or []
        print(f"\n[L9 Occurrences ({len(occs)})]")
        for o in occs:
            sup = f" superseded_by={o.get('superseded_by_occurrence_id')}" if o.get("superseded_by_occurrence_id") else ""
            print(
                f"  {o.get('id')} rule={o.get('rule_id')} entry={o.get('entry_id')} "
                f"surface='{o.get('actual_surface')}' span={o.get('full_span_range')} skel={o.get('skeleton_ranges')}{sup}"
            )

        rels = construction.get("relation_explanations") or []
        print(f"\n[L9 RelationExplanations ({len(rels)})]")
        for r in rels:
            stack = [(l.get("surface"), l.get("role"), l.get("role_label")) for l in (r.get("particle_stack") or [])]
            stack_str = f" stack={stack}" if stack else ""
            print(
                f"  {r.get('id')} [{r.get('target_kind')}] entry={r.get('entry_id')} "
                f"short='{r.get('short_label')}' title='{r.get('refined_role_title')}' "
                f"'{r.get('source_surface')}'{r.get('source_range')} + '{r.get('representative_surface')}'{r.get('representative_range')} "
                f"-> '{r.get('target_surface')}'{r.get('target_range')}{stack_str} ev={r.get('evidence')}"
            )

        mgs = construction.get("morphology_groups") or []
        print(f"\n[L9 MorphologyGroups ({len(mgs)})]")
        for mg in mgs:
            print(
                f"  {mg.get('id')} rule={mg.get('rule_id')} entry={mg.get('entry_id')} "
                f"label='{mg.get('row_label')}' surface='{mg.get('surface')}'{mg.get('char_range')} ops={mg.get('encloses_operator_ids')}"
            )

        crels = construction.get("clause_relations") or []
        print(f"\n[L9 ClauseRelations ({len(crels)})]")
        for cr in crels:
            print(
                f"  {cr.get('id')} src={cr.get('source')} kind={cr.get('kind')} "
                f"role='{cr.get('role_label')}' marker='{cr.get('marker_surface')}'{cr.get('marker_range')} "
                f"sub={cr.get('sub_range')} host={cr.get('host_range')}"
            )

        sups = construction.get("suppressed_relations") or []
        if sups:
            print(f"\n[L9 SuppressedRelations ({len(sups)})]")
            for sp in sups:
                divert = f" divert_to={sp.get('divert_to')}" if sp.get("divert_to") else ""
                print(
                    f"  {sp.get('l7_ref_id')} entry={sp.get('entry_id')} rule={sp.get('rule_id')} "
                    f"suppressed_by={sp.get('suppressed_by')} '{sp.get('representative_surface')}'{sp.get('representative_range')}{divert}"
                )


def main() -> int:
    parser = argparse.ArgumentParser(description="低噪音单句 L4/L7/L9 诊断摘要工具")
    parser.add_argument("text", nargs="?", help="待分析日文句子")
    parser.add_argument("--mode", choices=["cwj", "csj"], default="cwj", help="UniDic 语域（默认 cwj）")
    parser.add_argument("--ginza", action="store_true", help="启用本地 GiNZA 依存富化（通过 stdio analyze+enrich）")
    parser.add_argument("--build", action="store_true", help="强制通过 cargo run 重新编译执行（源码修改后使用）")
    parser.add_argument("--json", dest="json_path", help="直接读取已保存的 UnifiedDocument JSON 文件")
    parser.add_argument("--section", default="all", help="过滤输出层：all 或逗号分隔 morph,l4,l7,l9")
    args = parser.parse_args()

    if args.json_path:
        raw = Path(args.json_path).read_text(encoding="utf-8-sig")
        data = json.loads(raw[raw.index("{"):])
    elif args.text:
        data = run_inspect(args.text, args.mode, args.build, args.ginza)
    else:
        parser.print_help()
        return 1

    sections = {s.strip().lower() for s in args.section.split(",") if s.strip()}
    print_summary(data, sections or {"all"})
    return 0


if __name__ == "__main__":
    sys.exit(main())
