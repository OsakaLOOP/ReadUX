#!/usr/bin/env python3
"""L9 语料覆盖率与盲区统计脚本（基于 cache-v2.sqlite 中的完整分析单元）。

统计维度：
1. L7 句法关系边（修饰、格关系、并列、文节级兜底依存）在现有 L9 精化前后的标签分布；
2. 粗粒度标签桶（状修、连用、斜格、对象、复合格等）内部按标记词排序的高频长尾；
3. 格助词、接续助词、话语连接词及助词叠加栈的覆盖与盲区（对比旧 particles.json 与 L9 G6）；
4. 高频连续活用算子序列（用于接续图按范围分行与整行解释词表构建）；
5. 未被现有 L9 命中的高频「形式名词/感知名词 + 助词 + 轻动词/判断词」候选及指定典型例项诊断；
6. 单句语法对象密度与同位置重叠分布（用于 UI 密度、提示条上限与简化装饰阈值设计）。
"""

from __future__ import annotations

import argparse
import collections
import compression.zstd as zstd
import json
import os
import re
import sqlite3
import struct
from pathlib import Path
from typing import Any


ROOT = Path(__file__).resolve().parent.parent


def unpack_msgpack(buf: bytes, keep_top_keys: set[str] | None = None) -> Any:
    mv = memoryview(buf)
    pos = 0

    def skip() -> None:
        nonlocal pos
        b = buf[pos]
        pos += 1
        if b <= 0x7F or b >= 0xE0 or b in (0xC0, 0xC2, 0xC3):
            return
        if 0xA0 <= b <= 0xBF:
            pos += b & 0x1F
            return
        if 0x90 <= b <= 0x9F:
            for _ in range(b & 0x0F):
                skip()
            return
        if 0x80 <= b <= 0x8F:
            for _ in range((b & 0x0F) * 2):
                skip()
            return
        if b in (0xCC, 0xD0):
            pos += 1
            return
        if b in (0xCD, 0xD1):
            pos += 2
            return
        if b in (0xCA, 0xCE, 0xD2):
            pos += 4
            return
        if b in (0xCB, 0xCF, 0xD3):
            pos += 8
            return
        if b in (0xC4, 0xD9):
            l = buf[pos]
            pos += 1 + l
            return
        if b in (0xC5, 0xDA):
            (l,) = struct.unpack_from(">H", mv, pos)
            pos += 2 + l
            return
        if b in (0xC6, 0xDB):
            (l,) = struct.unpack_from(">I", mv, pos)
            pos += 4 + l
            return
        if b == 0xDC:
            (l,) = struct.unpack_from(">H", mv, pos)
            pos += 2
            for _ in range(l):
                skip()
            return
        if b == 0xDD:
            (l,) = struct.unpack_from(">I", mv, pos)
            pos += 4
            for _ in range(l):
                skip()
            return
        if b == 0xDE:
            (l,) = struct.unpack_from(">H", mv, pos)
            pos += 2
            for _ in range(l * 2):
                skip()
            return
        if b == 0xDF:
            (l,) = struct.unpack_from(">I", mv, pos)
            pos += 4
            for _ in range(l * 2):
                skip()
            return
        raise ValueError(f"Unsupported msgpack byte 0x{b:02x} at {pos - 1}")

    def read(top_level: bool = False) -> Any:
        nonlocal pos
        b = buf[pos]
        pos += 1
        if b <= 0x7F:
            return b
        if b >= 0xE0:
            return b - 256
        if 0xA0 <= b <= 0xBF:
            length = b & 0x1F
            s = buf[pos : pos + length].decode("utf-8")
            pos += length
            return s
        if 0x90 <= b <= 0x9F:
            length = b & 0x0F
            return [read() for _ in range(length)]
        if 0x80 <= b <= 0x8F:
            length = b & 0x0F
            d = {}
            for _ in range(length):
                k = read()
                if top_level and keep_top_keys is not None and k not in keep_top_keys:
                    skip()
                else:
                    d[k] = read()
            return d
        if b == 0xC0:
            return None
        if b == 0xC2:
            return False
        if b == 0xC3:
            return True
        if b == 0xC4:
            length = buf[pos]
            pos += 1
            r = buf[pos : pos + length]
            pos += length
            return r
        if b == 0xC5:
            (length,) = struct.unpack_from(">H", mv, pos)
            pos += 2
            r = buf[pos : pos + length]
            pos += length
            return r
        if b == 0xC6:
            (length,) = struct.unpack_from(">I", mv, pos)
            pos += 4
            r = buf[pos : pos + length]
            pos += length
            return r
        if b == 0xCA:
            (v,) = struct.unpack_from(">f", mv, pos)
            pos += 4
            return v
        if b == 0xCB:
            (v,) = struct.unpack_from(">d", mv, pos)
            pos += 8
            return v
        if b == 0xCC:
            v = buf[pos]
            pos += 1
            return v
        if b == 0xCD:
            (v,) = struct.unpack_from(">H", mv, pos)
            pos += 2
            return v
        if b == 0xCE:
            (v,) = struct.unpack_from(">I", mv, pos)
            pos += 4
            return v
        if b == 0xCF:
            (v,) = struct.unpack_from(">Q", mv, pos)
            pos += 8
            return v
        if b == 0xD0:
            (v,) = struct.unpack_from(">b", mv, pos)
            pos += 1
            return v
        if b == 0xD1:
            (v,) = struct.unpack_from(">h", mv, pos)
            pos += 2
            return v
        if b == 0xD2:
            (v,) = struct.unpack_from(">i", mv, pos)
            pos += 4
            return v
        if b == 0xD3:
            (v,) = struct.unpack_from(">q", mv, pos)
            pos += 8
            return v
        if b == 0xD9:
            length = buf[pos]
            pos += 1
            s = buf[pos : pos + length].decode("utf-8")
            pos += length
            return s
        if b == 0xDA:
            (length,) = struct.unpack_from(">H", mv, pos)
            pos += 2
            s = buf[pos : pos + length].decode("utf-8")
            pos += length
            return s
        if b == 0xDB:
            (length,) = struct.unpack_from(">I", mv, pos)
            pos += 4
            s = buf[pos : pos + length].decode("utf-8")
            pos += length
            return s
        if b == 0xDC:
            (length,) = struct.unpack_from(">H", mv, pos)
            pos += 2
            return [read() for _ in range(length)]
        if b == 0xDD:
            (length,) = struct.unpack_from(">I", mv, pos)
            pos += 4
            return [read() for _ in range(length)]
        if b == 0xDE:
            (length,) = struct.unpack_from(">H", mv, pos)
            pos += 2
            d = {}
            for _ in range(length):
                k = read()
                if top_level and keep_top_keys is not None and k not in keep_top_keys:
                    skip()
                else:
                    d[k] = read()
            return d
        if b == 0xDF:
            (length,) = struct.unpack_from(">I", mv, pos)
            pos += 4
            d = {}
            for _ in range(length):
                k = read()
                if top_level and keep_top_keys is not None and k not in keep_top_keys:
                    skip()
                else:
                    d[k] = read()
            return d
        raise ValueError(f"Unsupported msgpack byte 0x{b:02x} at {pos - 1}")

    return read(top_level=True)


def ranges_overlap(a: list[int], b: list[int]) -> bool:
    return a[0] < b[1] and b[0] < a[1]


def slice_chars(text: str, r: list[int]) -> str:
    return text[r[0] : r[1]]


def load_particles_set() -> set[str]:
    p = ROOT / "configs" / "grammar" / "particles.json"
    data = json.loads(p.read_text(encoding="utf-8"))
    surfaces = set()
    for e in data.get("entries", []):
        if e.get("headword"):
            surfaces.add(e["headword"])
        for v in e.get("variants", []):
            if v.get("surface"):
                surfaces.add(v["surface"])
    return surfaces


def clean_attachment_tokens(morphemes: list[dict], indices: list[int]) -> list[dict]:
    out = []
    for idx in indices:
        m = morphemes[idx]
        pos0 = (m.get("pos") or [""])[0]
        if pos0 in ("補助記号", "記号", "空白"):
            continue
        out.append(m)
    return out


def audit_cache(
    db_path: Path,
    max_units: int = 500,
    require_v3: bool = False,
) -> dict[str, Any]:
    known_particles = load_particles_set()
    con = sqlite3.connect(str(db_path))
    rows = con.execute(
        "SELECT key, payload, last_accessed_at FROM linguistic_units ORDER BY last_accessed_at DESC"
    ).fetchall()

    allowed_schemas = (
        ("readux.construction-artifact.v3",)
        if require_v3
        else ("readux.construction-artifact.v3", "readux.construction-artifact.v2")
    )

    docs = []
    seen_texts = set()
    schema_freq = collections.Counter()
    keep_keys = {"text", "morphemes", "morphology", "phrase", "construction"}
    for _k, payload, _ts in rows:
        try:
            raw = zstd.decompress(payload)
            has_v3 = b"readux.construction-artifact.v3" in raw
            has_v2 = b"readux.construction-artifact.v2" in raw
            if require_v3 and not has_v3:
                continue
            if (not has_v3 and not has_v2) or b"ginza" not in raw:
                continue
            doc = unpack_msgpack(raw, keep_top_keys=keep_keys)
        except Exception:
            continue
        c = doc.get("construction")
        if not isinstance(c, dict) or c.get("schema") not in allowed_schemas:
            continue
        text = doc.get("text") or ""
        if text in seen_texts:
            continue
        seen_texts.add(text)
        schema_freq[c["schema"]] += 1
        docs.append(doc)
        if len(docs) >= max_units:
            break

    # Counters
    totals = collections.Counter()
    mod_method_raw = collections.Counter()
    mod_method_after_l9 = collections.Counter()
    case_role_raw = collections.Counter()
    case_role_after_l9 = collections.Counter()
    fallback_dep_raw = collections.Counter()

    # Coarse bucket breakdowns
    advcl_uncovered_markers = collections.Counter()
    advcl_uncovered_examples: dict[str, list[str]] = collections.defaultdict(list)
    advcl_l9_refined = collections.Counter()
    adj_cont_markers = collections.Counter()
    adj_cont_examples: dict[str, list[str]] = collections.defaultdict(list)
    oblique_markers = collections.Counter()
    indirect_target_markers = collections.Counter()
    compound_oblique_uncovered = collections.Counter()
    nmod_no_examples = 0

    # Particles & stacks
    single_particle_freq = collections.Counter()
    particle_stack_freq = collections.Counter()
    particle_stack_examples: dict[str, list[str]] = collections.defaultdict(list)
    uncovered_func_tokens = collections.Counter()
    discourse_uncovered = collections.Counter()
    discourse_uncovered_examples: dict[str, list[str]] = collections.defaultdict(list)

    # Continuous morphology chains (L4 operator sequences)
    morph_seq_freq = collections.Counter()
    morph_seq_examples: dict[str, list[str]] = collections.defaultdict(list)
    morph_step_len_dist = collections.Counter()

    # Missing semi-fixed construction candidates (formal/perception nouns + particles + light verbs)
    target_nouns = {
        "気", "感じ", "思い", "ところ", "所", "こと", "事", "もの", "物", "よう", "様",
        "わけ", "訳", "はず", "筈", "つもり", "せい", "おかげ", "ため", "為", "ほう", "方",
        "まま", "たび", "度", "うち", "内", "か",
    }
    light_verbs = {"する", "為る", "なる", "成る", "ある", "有る", "いる", "居る", "思う", "言う", "見える", "感じる", "だ", "です"}
    missing_semi_fixed = collections.Counter()
    missing_semi_fixed_examples: dict[str, list[str]] = collections.defaultdict(list)

    # Specific probe patterns (v2 + M4/R1/R2 extensions)
    probes = {
        "気がした/気がする": re.compile(r"気[がもは]?(し|す)"),
        "もいいところだ": re.compile(r"もいいところ(だ|で)"),
        "ようにする/ようにして": re.compile(r"ように[はも]?し(て|た|な|ま|よ|う|る)|ようにする"),
        "かと思う/かと思った": re.compile(r"かと思(う|っ|え|わ)"),
        "だけど/だったけど": re.compile(r"(だっ?た)?けど"),
        "させられ(ている)": re.compile(r"させられ"),
        "だった": re.compile(r"だった"),
        "かと思えば": re.compile(r"かと思え(ば)?"),
        "かもだ/そうかも": re.compile(r"(かもだ|そうかも|かも[。！？」])"),
        "思い通りになる": re.compile(r"思い[通ど]お?りに(な|い|進|す)"),
        "後ろ手に": re.compile(r"後ろ手に"),
        "ように言う/見える": re.compile(r"ように(言|いっ|伝え|頼|見え|感じ|思え)"),
        "助词叠加栈": re.compile(r"(とだけは|なんかとは|までには|からこそ|だけで[はも]?|にしか|よりも|までも)"),
    }
    probe_stats: dict[str, dict[str, Any]] = {
        name: {
            "total": 0,
            "l9_hit": 0,
            "l9_v3_all_hit": 0,
            "l9_rules": collections.Counter(),
            "l9_v3_all_entries": collections.Counter(),
            "missed_samples": [],
        }
        for name in probes
    }

    # L9 v3 metrics: relation_explanations, morphology_groups, grammar_index
    rel_target_kind_freq = collections.Counter()
    rel_entry_freq = collections.Counter()
    rel_short_label_freq = collections.Counter()
    rel_status_freq = collections.Counter()
    rel_sense_present = 0
    rel_sense_missing = 0
    rel_preserves_l7 = 0
    rel_l4_bridged = 0
    rel_occ_governed = 0
    stack_entry_freq = collections.Counter()
    stack_sense_present = 0
    stack_sense_missing = 0
    stack_layer_len_freq = collections.Counter()

    mgroup_rule_freq = collections.Counter()
    mgroup_kind_freq = collections.Counter()
    mgroup_enclosed_ops_total = 0
    mgroup_shadowed_conflicts = 0

    grammar_index_content_total = 0
    grammar_index_content_covered = 0
    grammar_index_role_freq = collections.Counter()

    v3_edge_buckets = collections.Counter()

    # Sentence-level density & overlap
    sent_const_counts = []
    sent_crel_counts = []
    sent_rel_counts = []
    sent_mgroup_counts = []
    sent_multi_morph_counts = []
    morpheme_overlap_dist = collections.Counter()
    morpheme_overlap_v3_dist = collections.Counter()

    l9_rule_freq = collections.Counter()
    l9_cat_freq = collections.Counter()
    crel_source_freq = collections.Counter()
    crel_role_freq = collections.Counter()

    for doc in docs:
        text = doc.get("text") or ""
        morphemes = doc.get("morphemes") or []
        phrase = doc.get("phrase") or {}
        morphology = doc.get("morphology") or {}
        construction = doc.get("construction") or {}

        bunsetsu_list = phrase.get("bunsetsu") or []
        bunsetsu_by_id = {b["id"]: b for b in bunsetsu_list}
        modifications = phrase.get("modifications") or []
        case_relations = phrase.get("case_relations") or []
        coordinations = phrase.get("coordinations") or []
        logical_sentences = phrase.get("logical_sentences") or []
        token_identities = phrase.get("token_identities") or []
        ti_by_m = {ti["morpheme_index"]: ti for ti in token_identities}

        occurrences = construction.get("occurrences") or []
        active_occs = [o for o in occurrences if not o.get("superseded_by_occurrence_id")]
        clause_relations = construction.get("clause_relations") or []
        relation_explanations = construction.get("relation_explanations") or []
        morphology_groups = construction.get("morphology_groups") or []
        grammar_index = construction.get("grammar_index") or {}
        shadowed_l4_ids = set(construction.get("shadowed_l4_operator_ids") or [])

        totals["units"] += 1
        totals["chars"] += len(text)
        totals["morphemes"] += len(morphemes)
        totals["logical_sentences"] += len(logical_sentences)
        totals["bunsetsu"] += len(bunsetsu_list)
        totals["modifications"] += len(modifications)
        totals["case_relations"] += len(case_relations)
        totals["coordinations"] += len(coordinations)
        totals["l9_occurrences_active"] += len(active_occs)
        totals["l9_clause_relations"] += len(clause_relations)
        totals["l9_relation_explanations"] += len(relation_explanations)
        totals["l9_morphology_groups"] += len(morphology_groups)

        rel_by_l7_id = {rel.get("l7_ref_id"): rel for rel in relation_explanations if rel.get("l7_ref_id")}
        for rel in relation_explanations:
            tk = rel.get("target_kind") or ""
            eid = rel.get("entry_id") or ""
            rel_target_kind_freq[tk] += 1
            rel_entry_freq[eid] += 1
            rel_short_label_freq[rel.get("short_label") or ""] += 1
            rel_status_freq[rel.get("status") or ""] += 1
            if rel.get("resolved_sense_id"):
                rel_sense_present += 1
            else:
                rel_sense_missing += 1
            if rel.get("preserves_l7_label"):
                rel_preserves_l7 += 1
            if rel.get("related_l4_operator_ids"):
                rel_l4_bridged += 1
            if rel.get("related_occurrence_id"):
                rel_occ_governed += 1
            stack = rel.get("particle_stack") or []
            if len(stack) >= 2:
                stack_entry_freq[eid] += 1
                stack_layer_len_freq[len(stack)] += 1
                if rel.get("resolved_sense_id"):
                    stack_sense_present += 1
                else:
                    stack_sense_missing += 1

        for mg in morphology_groups:
            mgroup_rule_freq[mg.get("rule_id") or ""] += 1
            mgroup_kind_freq[mg.get("group_kind") or ""] += 1
            enclosed = mg.get("encloses_operator_ids") or []
            mgroup_enclosed_ops_total += len(enclosed)
            if any(op_id in shadowed_l4_ids for op_id in enclosed):
                mgroup_shadowed_conflicts += 1

        for mi, m in enumerate(morphemes):
            pos0 = (m.get("pos") or [""])[0]
            if pos0 in ("補助記号", "記号", "空白"):
                continue
            grammar_index_content_total += 1
            refs = grammar_index.get(mi)
            if refs is None:
                refs = grammar_index.get(str(mi))
            if refs:
                grammar_index_content_covered += 1
                for ref in refs:
                    grammar_index_role_freq[f"{ref.get('target_kind')}:{ref.get('hit_role')}"] += 1

        for occ in active_occs:
            l9_rule_freq[occ["rule_id"]] += 1
            l9_cat_freq[occ["category"]] += 1
        for cr in clause_relations:
            crel_source_freq[cr["source"]] += 1
            crel_role_freq[f"{cr['source']}:{cr['role_label']}"] += 1

        # Build skeleton spans for L9
        skel_spans = []
        for occ in active_occs:
            for sr in occ.get("skeleton_ranges") or []:
                skel_spans.append((sr, occ))

        def find_l9_on_range(r: list[int]) -> list[dict]:
            return [occ for sr, occ in skel_spans if ranges_overlap(sr, r)]

        def find_crel_on_range(r: list[int]) -> dict | None:
            for cr in clause_relations:
                mr = cr.get("marker_range")
                if mr and ranges_overlap(mr, r):
                    return cr
            return None

        # Track bunsetsu pairs covered by mod/case/coord
        covered_dep_src = set()

        def bunsetsu_head_char_range(b: dict) -> list[int]:
            h_idxs = b.get("head_morpheme_indices") or []
            if h_idxs:
                return [morphemes[h_idxs[0]]["char_range"][0], morphemes[h_idxs[-1]]["char_range"][1]]
            return b["char_range"]

        def record_v3_edge(l7_id: str, fallback_const_hit: bool) -> None:
            rel = rel_by_l7_id.get(l7_id)
            if rel:
                eid = rel.get("entry_id") or ""
                if rel.get("related_occurrence_id"):
                    v3_edge_buckets["refined_by_construction_a"] += 1
                elif eid in ("relation.mod.general_dep", "relation.stack.general") and not rel.get("resolved_sense_id"):
                    v3_edge_buckets["fallback_general"] += 1
                elif eid in ("relation.mod.general_dep", "relation.stack.general"):
                    v3_edge_buckets["fallback_with_sense"] += 1
                else:
                    v3_edge_buckets["refined_by_relation_b"] += 1
            elif fallback_const_hit:
                v3_edge_buckets["refined_by_construction_a"] += 1
            else:
                v3_edge_buckets["unexplained"] += 1

        # 1. Modifications
        for m in modifications:
            method = m["method"]
            mod_method_raw[method] += 1
            src_b = bunsetsu_by_id.get(m["modifier_id"])
            tgt_b = bunsetsu_by_id.get(m["head_id"])
            if not src_b or not tgt_b:
                continue
            covered_dep_src.add(src_b["id"])
            src_r = src_b["char_range"]
            src_hr = bunsetsu_head_char_range(src_b)
            tgt_hr = bunsetsu_head_char_range(tgt_b)

            # Check internal skeleton removal
            inside_skel = any(
                sr[0] <= src_hr[0]
                and src_hr[1] <= sr[1]
                and sr[0] <= tgt_hr[0]
                and tgt_hr[1] <= sr[1]
                for sr, occ in skel_spans
                if occ.get("category") != "idiomatic_collocation"
            )
            l9_hits_all = find_l9_on_range(src_r)
            record_v3_edge(m["id"], inside_skel or bool(l9_hits_all))
            if inside_skel:
                mod_method_after_l9["[L9屏蔽骨架内边]"] += 1
                continue

            l9_hits = [
                occ for occ in find_l9_on_range(src_r)
                if occ.get("refined_role") and not ranges_overlap(tgt_hr, occ["full_span_range"])
            ]
            crel = find_crel_on_range(src_r)

            if l9_hits:
                mod_method_after_l9[f"L9构式精化:{method}"] += 1
                if method == "clausal_adverbial":
                    advcl_l9_refined[f"const:{l9_hits[0]['refined_role']}"] += 1
            elif crel and method == "clausal_adverbial":
                mod_method_after_l9["L9复句标签精化:clausal_adverbial"] += 1
                advcl_l9_refined[f"{crel['source']}:{crel['role_label']}"] += 1
            else:
                mod_method_after_l9[method] += 1
                if method == "clausal_adverbial":
                    att_ms = clean_attachment_tokens(morphemes, src_b["morpheme_indices"])
                    # Determine marker
                    marker = (m.get("marker_surface") or "").strip()
                    if not marker and att_ms:
                        last_m = att_ms[-1]
                        pos0 = (last_m.get("pos") or [""])[0]
                        if pos0 in ("助詞", "助動詞"):
                            marker = last_m["surface"]
                        else:
                            marker = f"[无标:{pos0}]"
                    if not marker:
                        marker = "[无标]"
                    # Check trailing 2 functional tokens if ending in けど/て/で/し etc.
                    if len(att_ms) >= 2 and (att_ms[-2].get("pos") or [""])[0] in ("助詞", "助動詞") and (att_ms[-1].get("pos") or [""])[0] in ("助詞", "助動詞"):
                        combo = att_ms[-2]["surface"] + att_ms[-1]["surface"]
                        if combo in ("ても", "でも", "けど", "だけど", "ので", "のに", "ては", "では", "たり", "つつ", "ながら", "から", "んで", "って", "けども", "けれど", "けれども", "なく", "ずに", "ないで"):
                            marker = combo
                    advcl_uncovered_markers[marker] += 1
                    if len(advcl_uncovered_examples[marker]) < 3:
                        snippet = f"{slice_chars(text, src_r)} → {slice_chars(text, tgt_b['char_range'])}"
                        advcl_uncovered_examples[marker].append(snippet)
                elif method == "adjectival_continuative":
                    src_surf = slice_chars(text, src_r)
                    att_ms = clean_attachment_tokens(morphemes, src_b["morpheme_indices"])
                    last_surf = att_ms[-1]["surface"] if att_ms else ""
                    pos0 = (att_ms[0].get("pos") or [""])[0] if att_ms else ""
                    key = f"{pos0}:{last_surf}" if last_surf in ("に", "で", "く", "くて", "じゃ") else f"{pos0}:连用"
                    adj_cont_markers[key] += 1
                    if len(adj_cont_examples[key]) < 3:
                        adj_cont_examples[key].append(f"{src_surf} → {slice_chars(text, tgt_b['char_range'])}")

        # 2. Case relations
        for cr in case_relations:
            role = cr["role"]
            case_role_raw[role] += 1
            src_b = bunsetsu_by_id.get(cr["argument_bunsetsu_id"])
            tgt_b = bunsetsu_by_id.get(cr.get("predicate_bunsetsu_id") or "")
            if src_b:
                covered_dep_src.add(src_b["id"])
            src_r = src_b["char_range"] if src_b else cr["argument_char_range"]
            src_hr = bunsetsu_head_char_range(src_b) if src_b else src_r
            tgt_hr = bunsetsu_head_char_range(tgt_b) if tgt_b else None

            inside_skel = False
            if src_b and tgt_hr:
                inside_skel = any(
                    sr[0] <= src_hr[0]
                    and src_hr[1] <= sr[1]
                    and sr[0] <= tgt_hr[0]
                    and tgt_hr[1] <= sr[1]
                    for sr, occ in skel_spans
                    if occ.get("category") != "idiomatic_collocation"
                )
            record_v3_edge(cr["id"], inside_skel or bool(find_l9_on_range(src_r)))
            if inside_skel:
                case_role_after_l9["[L9屏蔽骨架内边]"] += 1
                continue

            l9_hits = [occ for occ in find_l9_on_range(src_r) if occ.get("refined_role")]
            if l9_hits:
                case_role_after_l9[f"L9构式精化:{role}"] += 1
            else:
                case_role_after_l9[role] += 1
                marker = (cr.get("marker_surface") or "").strip() or f"[{cr.get('marker_kind', 'zero')}]"
                if role == "oblique":
                    oblique_markers[marker] += 1
                elif role == "indirect_target":
                    indirect_target_markers[marker] += 1
                elif role == "compound_oblique":
                    compound_oblique_uncovered[marker] += 1

        # 3. Coordinations & fallback bunsetsu deps
        for co in coordinations:
            covered_dep_src.add(co["left_bunsetsu_id"])
            record_v3_edge(co["id"], False)
        for b in bunsetsu_list:
            dep = b.get("dep_label")
            tgt_id = b.get("dep_target_bunsetsu_id")
            if not dep or not tgt_id or dep in ("ROOT", "root", "punct", "fixed", "aux", "case", "mark") or b["id"] in covered_dep_src:
                continue
            head_pos = ((b.get("head_identity") or {}).get("ud_pos") or "").upper()
            if head_pos in ("PUNCT", "INTJ", "SYM"):
                continue
            fallback_dep_raw[dep] += 1
            record_v3_edge(f"bdep:{b['id']}->{tgt_id}", bool(find_l9_on_range(b["char_range"])))

        # 4. Particles, particle stacks, discourse connectives
        for b in bunsetsu_list:
            att = b.get("attachments") or {}
            # Particle stack = contiguous ADP/SCONJ/PART tokens after head
            head_set = set(b.get("head_morpheme_indices") or [])
            p_seq = []
            for m_idx in b.get("morpheme_indices") or []:
                if m_idx in head_set:
                    continue
                m = morphemes[m_idx]
                pos0 = (m.get("pos") or [""])[0]
                if pos0 == "助詞":
                    p_seq.append(m)
                elif p_seq:
                    break
            if len(p_seq) == 1:
                surf = p_seq[0]["surface"]
                single_particle_freq[surf] += 1
                if surf not in known_particles:
                    uncovered_func_tokens[f"助詞:{surf}"] += 1
            elif len(p_seq) >= 2:
                stack_str = "".join(m["surface"] for m in p_seq)
                stack_r = [p_seq[0]["char_range"][0], p_seq[-1]["char_range"][1]]
                if not find_l9_on_range(stack_r):
                    particle_stack_freq[stack_str] += 1
                    if len(particle_stack_examples[stack_str]) < 2:
                        particle_stack_examples[stack_str].append(slice_chars(text, b["char_range"]))

            # Discourse connectives (CCONJ or 接続詞) not covered by L9
            h_idxs = b.get("head_morpheme_indices") or []
            if h_idxs:
                hm = morphemes[h_idxs[0]]
                hti = ti_by_m.get(h_idxs[0])
                ud_pos = (hti.get("identity") or {}).get("ud_pos") if hti else ""
                if (hm.get("pos") or [""])[0] == "接続詞" or ud_pos == "CCONJ":
                    surf = slice_chars(text, bunsetsu_head_char_range(b))
                    if not find_l9_on_range(b["char_range"]):
                        discourse_uncovered[surf] += 1
                        if len(discourse_uncovered_examples[surf]) < 2:
                            discourse_uncovered_examples[surf].append(slice_chars(text, b["char_range"]))

        # 5. L4 continuous morphology sequences (2+ non-trivial operators)
        chains = morphology.get("chains") or []
        totals["l4_chains"] += len(chains)
        for ch in chains:
            ops = [
                op for op in (ch.get("operators") or [])
                if op.get("kind") not in ("conjugation", "initial_alternation", "final_alternation")
            ]
            morph_step_len_dist[len(ops)] += 1
            if len(ops) >= 2:
                kinds = tuple(op["kind"] for op in ops)
                seq_key = " + ".join(kinds)
                morph_seq_freq[seq_key] += 1
                if len(morph_seq_examples[seq_key]) < 3:
                    morph_seq_examples[seq_key].append(ch.get("surface_form") or "")
            # Also count contiguous pairs/triples inside longer chains
            if len(ops) >= 3:
                for i in range(len(ops) - 1):
                    pair_key = f"[子串] {ops[i]['kind']} + {ops[i+1]['kind']}"
                    morph_seq_freq[pair_key] += 1
                    if len(morph_seq_examples[pair_key]) < 2:
                        morph_seq_examples[pair_key].append(ch.get("surface_form") or "")

        # 6. Missing semi-fixed predicates / formal noun + particle + light verb
        for i, m in enumerate(morphemes):
            lemma = m.get("lemma") or m.get("surface") or ""
            surf = m.get("surface") or ""
            pos0 = (m.get("pos") or [""])[0]
            if surf not in target_nouns and lemma not in target_nouns:
                continue
            if pos0 not in ("名詞", "形状詞", "助詞"):
                continue
            # Scan next 1..4 non-punct tokens for light verb / copula
            window = []
            for j in range(i + 1, min(len(morphemes), i + 5)):
                mj = morphemes[j]
                p0 = (mj.get("pos") or [""])[0]
                if p0 in ("補助記号", "記号", "空白"):
                    break
                window.append((j, mj))
                j_lemma = mj.get("lemma") or mj.get("surface") or ""
                if j_lemma in light_verbs or mj.get("surface") in ("だ", "です", "だっ", "でし", "し", "する", "なる", "なっ", "思う", "思っ", "ある", "あっ", "ない"):
                    span_r = [m["char_range"][0], mj["char_range"][1]]
                    if not find_l9_on_range(span_r):
                        pat = surf + "".join(x["surface"] for _, x in window[:-1]) + (j_lemma if j_lemma in light_verbs else mj["surface"])
                        if len(pat) >= 2 and pat not in ("のだ", "んだ", "ことだ", "ものだ"):
                            missing_semi_fixed[pat] += 1
                            if len(missing_semi_fixed_examples[pat]) < 2:
                                ctx_s = max(0, m["char_range"][0] - 8)
                                ctx_e = min(len(text), mj["char_range"][1] + 6)
                                missing_semi_fixed_examples[pat].append(text[ctx_s:ctx_e].replace("\n", " "))
                    break

        # 7. Probe specific user examples across entire book (subdomain A + B + C)
        rel_spans = []
        for rel in relation_explanations:
            rr = rel.get("representative_range")
            if rr and rr[1] > rr[0]:
                rel_spans.append((rr, rel))
        mgroup_spans = []
        for mg in morphology_groups:
            mr_g = mg.get("char_range")
            if mr_g and mr_g[1] > mr_g[0]:
                mgroup_spans.append((mr_g, mg))

        for pname, regex in probes.items():
            for match in regex.finditer(text):
                mr = [match.start(), match.end()]
                probe_stats[pname]["total"] += 1
                hits_a = find_l9_on_range(mr)
                hits_b = [rel for sr, rel in rel_spans if ranges_overlap(sr, mr)]
                hits_c = [mg for sr, mg in mgroup_spans if ranges_overlap(sr, mr)]
                if hits_a:
                    probe_stats[pname]["l9_hit"] += 1
                    for h in hits_a:
                        probe_stats[pname]["l9_rules"][h["rule_id"]] += 1
                if hits_a or hits_b or hits_c:
                    probe_stats[pname]["l9_v3_all_hit"] += 1
                    for h in hits_a:
                        probe_stats[pname]["l9_v3_all_entries"][f"A:{h['rule_id']}"] += 1
                    for h in hits_b:
                        probe_stats[pname]["l9_v3_all_entries"][f"B:{h['entry_id']}"] += 1
                    for h in hits_c:
                        probe_stats[pname]["l9_v3_all_entries"][f"C:{h['rule_id']}"] += 1
                elif len(probe_stats[pname]["missed_samples"]) < 4:
                    cs = max(0, mr[0] - 12)
                    ce = min(len(text), mr[1] + 10)
                    probe_stats[pname]["missed_samples"].append(text[cs:ce].replace("\n", " "))

        # 8. Sentence density & per-morpheme overlap
        # Compute how many L9-level objects touch each morpheme
        m_layers = [set() for _ in range(len(morphemes))]
        m_layers_v3 = [set() for _ in range(len(morphemes))]
        for occ in active_occs:
            for mi in occ.get("morpheme_indices") or []:
                if 0 <= mi < len(morphemes):
                    m_layers[mi].add(f"const:{occ['id']}")
                    m_layers_v3[mi].add(f"const:{occ['id']}")
        for rel in relation_explanations:
            for mi in (rel.get("representative_morpheme_indices") or []) + (rel.get("source_morpheme_indices") or []):
                if 0 <= mi < len(morphemes):
                    m_layers_v3[mi].add(f"rel:{rel['id']}")
        for mg in morphology_groups:
            for mi in mg.get("morpheme_indices") or []:
                if 0 <= mi < len(morphemes):
                    m_layers_v3[mi].add(f"mgroup:{mg['id']}")
        for ch in chains:
            ops = [op for op in (ch.get("operators") or []) if op.get("kind") not in ("conjugation", "initial_alternation", "final_alternation")]
            if len(ops) >= 2:
                cr = ch.get("char_range")
                if cr:
                    for mi, m in enumerate(morphemes):
                        if ranges_overlap(m["char_range"], cr):
                            m_layers[mi].add(f"morph:{ch['chain_id']}")
        for mi in range(len(morphemes)):
            pos0 = (morphemes[mi].get("pos") or [""])[0]
            if pos0 not in ("補助記号", "記号", "空白"):
                morpheme_overlap_dist[len(m_layers[mi])] += 1
                morpheme_overlap_v3_dist[len(m_layers_v3[mi])] += 1

        for sent in logical_sentences:
            sr = sent["char_range"]
            sc = sum(1 for o in active_occs if ranges_overlap(o["full_span_range"], sr))
            scr = sum(1 for cr in clause_relations if ranges_overlap(cr["marker_range"], sr))
            srel = sum(1 for r in relation_explanations if r.get("representative_range") and ranges_overlap(r["representative_range"], sr))
            smg = sum(1 for mg in morphology_groups if mg.get("char_range") and ranges_overlap(mg["char_range"], sr))
            sm = sum(
                1 for ch in chains
                if ch.get("char_range") and ranges_overlap(ch["char_range"], sr)
                and sum(1 for op in (ch.get("operators") or []) if op.get("kind") not in ("conjugation", "initial_alternation", "final_alternation")) >= 2
            )
            sent_const_counts.append(sc)
            sent_crel_counts.append(scr)
            sent_rel_counts.append(srel)
            sent_mgroup_counts.append(smg)
            sent_multi_morph_counts.append(sm)

    def avg(xs: list[int]) -> float:
        return round(sum(xs) / len(xs), 3) if xs else 0.0

    # Summary of concise vs coarse L7 labels
    concise_mods = {"no_attributive", "adnominal_clause", "copula_attributive", "appositive_toiu", "determiner", "adverbial_direct", "case_attributive"}
    coarse_mods = {"clausal_adverbial", "adjectival_continuative"}
    concise_cases = {"subject", "topic", "direct_object", "quote_complement"}
    coarse_cases = {"oblique", "indirect_target", "compound_oblique"}

    total_edges_raw = sum(mod_method_raw.values()) + sum(case_role_raw.values()) + totals["coordinations"] + sum(fallback_dep_raw.values())
    concise_edges_raw = (
        sum(v for k, v in mod_method_raw.items() if k in concise_mods)
        + sum(v for k, v in case_role_raw.items() if k in concise_cases)
        + totals["coordinations"]
    )
    coarse_edges_raw = (
        sum(v for k, v in mod_method_raw.items() if k in coarse_mods)
        + sum(v for k, v in case_role_raw.items() if k in coarse_cases)
        + sum(fallback_dep_raw.values())
    )
    coarse_still_uncovered = (
        sum(v for k, v in mod_method_after_l9.items() if k in coarse_mods)
        + sum(v for k, v in case_role_after_l9.items() if k in coarse_cases)
        + sum(fallback_dep_raw.values())
    )

    v3_total_edges = sum(v3_edge_buckets.values())
    v3_refined_edges = (
        v3_edge_buckets["refined_by_construction_a"]
        + v3_edge_buckets["refined_by_relation_b"]
        + v3_edge_buckets["fallback_with_sense"]
    )
    total_stacks_v3 = sum(stack_entry_freq.values())
    stack_general_v3 = stack_entry_freq.get("relation.stack.general", 0)
    total_rels_v3 = sum(rel_entry_freq.values())

    report = {
        "schema_counts": dict(schema_freq),
        "totals": dict(totals),
        "edge_concise_vs_coarse": {
            "total_edges_raw": total_edges_raw,
            "concise_edges_raw": concise_edges_raw,
            "concise_ratio_pct": round(concise_edges_raw * 100 / max(1, total_edges_raw), 2),
            "coarse_edges_raw": coarse_edges_raw,
            "coarse_ratio_pct": round(coarse_edges_raw * 100 / max(1, total_edges_raw), 2),
            "coarse_still_uncovered_after_l9_v1_2": coarse_still_uncovered,
            "coarse_still_uncovered_ratio_pct": round(coarse_still_uncovered * 100 / max(1, total_edges_raw), 2),
        },
        "v3_metrics": {
            "edge_refinement": {
                "total_edges": v3_total_edges,
                "refined_edges": v3_refined_edges,
                "refined_ratio_pct": round(v3_refined_edges * 100 / max(1, v3_total_edges), 2),
                "buckets": dict(v3_edge_buckets),
                "general_dep_fallback_pct": round(
                    rel_entry_freq.get("relation.mod.general_dep", 0) * 100 / max(1, total_rels_v3),
                    2,
                ),
            },
            "relation_explanations": {
                "total": total_rels_v3,
                "sense_resolved_pct": round(rel_sense_present * 100 / max(1, total_rels_v3), 2),
                "preserves_l7_pct": round(rel_preserves_l7 * 100 / max(1, total_rels_v3), 2),
                "l4_bridged_count": rel_l4_bridged,
                "subdomain_a_governed_count": rel_occ_governed,
                "by_target_kind": rel_target_kind_freq.most_common(),
                "by_status": rel_status_freq.most_common(),
                "top_entries": rel_entry_freq.most_common(30),
                "top_short_labels": rel_short_label_freq.most_common(25),
            },
            "particle_stacks": {
                "total": total_stacks_v3,
                "dedicated_count": total_stacks_v3 - stack_general_v3,
                "dedicated_ratio_pct": round((total_stacks_v3 - stack_general_v3) * 100 / max(1, total_stacks_v3), 2),
                "general_fallback_count": stack_general_v3,
                "general_fallback_ratio_pct": round(stack_general_v3 * 100 / max(1, total_stacks_v3), 2),
                "sense_resolved_pct": round(stack_sense_present * 100 / max(1, total_stacks_v3), 2),
                "layer_length_dist": sorted(stack_layer_len_freq.items()),
                "entries": stack_entry_freq.most_common(),
            },
            "morphology_groups": {
                "total": totals["l9_morphology_groups"],
                "enclosed_l4_ops_total": mgroup_enclosed_ops_total,
                "shadowed_conflicts": mgroup_shadowed_conflicts,
                "by_kind": mgroup_kind_freq.most_common(),
                "rules": mgroup_rule_freq.most_common(),
            },
            "grammar_index": {
                "content_morphemes_total": grammar_index_content_total,
                "content_morphemes_covered": grammar_index_content_covered,
                "coverage_pct": round(grammar_index_content_covered * 100 / max(1, grammar_index_content_total), 2),
                "by_role": grammar_index_role_freq.most_common(),
            },
        },
        "mod_method_raw": mod_method_raw.most_common(),
        "mod_method_after_l9": mod_method_after_l9.most_common(),
        "case_role_raw": case_role_raw.most_common(),
        "case_role_after_l9": case_role_after_l9.most_common(),
        "fallback_dep_raw": fallback_dep_raw.most_common(),
        "advcl_l9_refined_top20": advcl_l9_refined.most_common(20),
        "advcl_uncovered_markers_top30": [
            {"marker": k, "count": v, "examples": advcl_uncovered_examples[k]}
            for k, v in advcl_uncovered_markers.most_common(30)
        ],
        "adj_cont_markers_top15": [
            {"marker": k, "count": v, "examples": adj_cont_examples[k]}
            for k, v in adj_cont_markers.most_common(15)
        ],
        "oblique_markers_top20": oblique_markers.most_common(20),
        "indirect_target_markers_top15": indirect_target_markers.most_common(15),
        "compound_oblique_uncovered_top15": compound_oblique_uncovered.most_common(15),
        "single_particle_top25": single_particle_freq.most_common(25),
        "uncovered_func_tokens_top25": uncovered_func_tokens.most_common(25),
        "particle_stack_uncovered_top30": [
            {"stack": k, "count": v, "examples": particle_stack_examples[k]}
            for k, v in particle_stack_freq.most_common(30)
        ],
        "discourse_uncovered_top25": [
            {"surface": k, "count": v, "examples": discourse_uncovered_examples[k]}
            for k, v in discourse_uncovered.most_common(25)
        ],
        "morph_step_len_dist": sorted(morph_step_len_dist.items()),
        "morph_seq_top35": [
            {"seq": k, "count": v, "examples": morph_seq_examples[k]}
            for k, v in morph_seq_freq.most_common(35)
        ],
        "missing_semi_fixed_top40": [
            {"pattern": k, "count": v, "examples": missing_semi_fixed_examples[k]}
            for k, v in missing_semi_fixed.most_common(40)
        ],
        "user_probes": {
            k: {
                "total": v["total"],
                "l9_hit": v["l9_hit"],
                "hit_rate_pct": round(v["l9_hit"] * 100 / max(1, v["total"]), 1),
                "l9_v3_all_hit": v["l9_v3_all_hit"],
                "v3_all_hit_rate_pct": round(v["l9_v3_all_hit"] * 100 / max(1, v["total"]), 1),
                "l9_rules": v["l9_rules"].most_common(5),
                "l9_v3_all_entries": v["l9_v3_all_entries"].most_common(6),
                "missed_samples": v["missed_samples"],
            }
            for k, v in probe_stats.items()
        },
        "l9_cat_freq": l9_cat_freq.most_common(),
        "l9_rule_top25": l9_rule_freq.most_common(25),
        "density": {
            "avg_l9_constructions_per_sentence": avg(sent_const_counts),
            "avg_clause_relations_per_sentence": avg(sent_crel_counts),
            "avg_l9_relations_per_sentence": avg(sent_rel_counts),
            "avg_l9_morphology_groups_per_sentence": avg(sent_mgroup_counts),
            "avg_multi_op_morph_chains_per_sentence": avg(sent_multi_morph_counts),
            "morpheme_overlap_layer_dist": sorted(morpheme_overlap_dist.items()),
            "morpheme_overlap_v3_layer_dist": sorted(morpheme_overlap_v3_dist.items()),
        },
    }
    return report


def build_baseline_comparison(report: dict[str, Any], baseline_path: Path) -> dict[str, Any]:
    base = json.loads(baseline_path.read_text(encoding="utf-8"))
    b_t = base.get("totals") or {}
    c_t = report.get("totals") or {}
    b_ec = base.get("edge_concise_vs_coarse") or {}
    c_ec = report.get("edge_concise_vs_coarse") or {}
    c_v3 = report.get("v3_metrics") or {}
    c_er = c_v3.get("edge_refinement") or {}

    base_refined_pct = round(100.0 - float(b_ec.get("coarse_still_uncovered_ratio_pct", 0.0)), 2)
    cur_v3_refined_pct = float(c_er.get("refined_ratio_pct", 0.0))

    probe_comp = {}
    b_probes = base.get("user_probes") or {}
    for name, st in (report.get("user_probes") or {}).items():
        bp = b_probes.get(name)
        probe_comp[name] = {
            "baseline_hit_pct": bp.get("hit_rate_pct") if bp else None,
            "v3_a_hit_pct": st["hit_rate_pct"],
            "v3_all_hit_pct": st["v3_all_hit_rate_pct"],
            "total": st["total"],
        }

    return {
        "baseline_path": str(baseline_path),
        "baseline_units": b_t.get("units", 0),
        "current_units": c_t.get("units", 0),
        "baseline_edge_refined_pct_est": base_refined_pct,
        "v3_edge_refined_pct": cur_v3_refined_pct,
        "delta_refined_pct": round(cur_v3_refined_pct - base_refined_pct, 2),
        "v3_relation_explanations": c_t.get("l9_relation_explanations", 0),
        "v3_morphology_groups": c_t.get("l9_morphology_groups", 0),
        "v3_grammar_index_coverage_pct": (c_v3.get("grammar_index") or {}).get("coverage_pct", 0.0),
        "v3_stack_dedicated_pct": (c_v3.get("particle_stacks") or {}).get("dedicated_ratio_pct", 0.0),
        "probe_comparison": probe_comp,
    }


def main() -> None:
    parser = argparse.ArgumentParser(description="L9 语料覆盖率与盲区统计审计")
    parser.add_argument(
        "--db",
        type=Path,
        default=ROOT / "data" / "cache-v2.sqlite",
        help="sqlite 缓存路径",
    )
    parser.add_argument(
        "--out",
        type=Path,
        default=ROOT / "data" / "validation" / "l9_corpus_audit_v3_2026-12-07.json",
        help="统计结果 JSON 输出路径",
    )
    parser.add_argument("--max-units", type=int, default=500, help="最多扫描单元数")
    parser.add_argument("--require-v3", action="store_true", help="仅统计 v3 schema 单元")
    parser.add_argument(
        "--compare-baseline",
        type=Path,
        default=None,
        help="用于对比的 v2 基线审计 JSON 路径",
    )
    args = parser.parse_args()

    report = audit_cache(args.db, max_units=args.max_units, require_v3=args.require_v3)
    if args.compare_baseline and args.compare_baseline.is_file():
        report["comparison_vs_baseline"] = build_baseline_comparison(report, args.compare_baseline)
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8")

    t = report["totals"]
    ec = report["edge_concise_vs_coarse"]
    v3m = report["v3_metrics"]
    er = v3m["edge_refinement"]
    gi = v3m["grammar_index"]
    ps = v3m["particle_stacks"]
    mg = v3m["morphology_groups"]
    print(f"已统计 {t['units']} 单元 | {t['chars']} 字符 | {t['logical_sentences']} 逻辑句 | {t['bunsetsu']} 文节 | schemas={report['schema_counts']}")
    print(
        f"总句法边 {ec['total_edges_raw']}: 仅子域A后未精化粗桶 {ec['coarse_still_uncovered_after_l9_v1_2']} ({ec['coarse_still_uncovered_ratio_pct']}%) "
        f"| v3全量精化率 {er['refined_edges']}/{er['total_edges']} ({er['refined_ratio_pct']}%)"
    )
    print(
        f"v3 三角色产出: 关系解释={v3m['relation_explanations']['total']} (义项解析={v3m['relation_explanations']['sense_resolved_pct']}%) "
        f"| 连续活用={mg['total']} (屏蔽冲突={mg['shadowed_conflicts']}) "
        f"| 实词索引覆盖={gi['content_morphemes_covered']}/{gi['content_morphemes_total']} ({gi['coverage_pct']}%)"
    )
    print(
        f"助词叠加栈: 总计={ps['total']} | 专属词条={ps['dedicated_count']} ({ps['dedicated_ratio_pct']}%) "
        f"| stack.general回退={ps['general_fallback_count']} ({ps['general_fallback_ratio_pct']}%)"
    )
    if "comparison_vs_baseline" in report:
        cmp_b = report["comparison_vs_baseline"]
        print(
            f"v3 vs baseline 对比: 边精化率 {cmp_b['baseline_edge_refined_pct_est']}% -> {cmp_b['v3_edge_refined_pct']}% "
            f"(delta=+{cmp_b['delta_refined_pct']}pp)"
        )
    print("\n--- 用户与设计典型项全子域命中率 ---")
    for name, st in report["user_probes"].items():
        print(
            f"  {name}: 全子域 {st['l9_v3_all_hit']}/{st['total']} ({st['v3_all_hit_rate_pct']}%) "
            f"[仅A {st['hit_rate_pct']}%] entries={st['l9_v3_all_entries'][:3]}"
        )
    print(f"\n完整报告已写入: {args.out}")


if __name__ == "__main__":
    main()
