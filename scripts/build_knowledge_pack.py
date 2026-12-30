#!/usr/bin/env python3
"""ReadUX 通用知识包编译器与声明式 tiers.json 裁剪引擎。

生成标准 ZIP 容器格式的 `.rkpack`（与 `crates/readux-pack` 字节级兼容）：
- 根部 Stored 未压缩 `manifest.json`（Canonical/UTF-8 JSON）+ 可选 Stored `manifest.sig`（64B Ed25519 签名）；
- 内部 `sections/*` 按需 Deflate 压缩存放 `.msgpack` / `.json` 载荷；
- 执行严格 `tiers.json` 校验：缺失显式 ID 直接报错，区分强依赖闭包拉入与弱引用直接裁剪，
  输出 `tier-audit-report.json` 并强制校验条目数与体积上限。
"""
from __future__ import annotations

import argparse
from copy import deepcopy
from datetime import datetime, timezone
import fnmatch
import hashlib
import json
import os
from pathlib import Path
import re
import sys
import zipfile
from typing import Any

import msgpack

MANIFEST_SCHEMA = "readux.pack-manifest.v1"
TIER_POLICY_SCHEMA = "readux.tier-policy.v1"
FIXED_ZIP_DATETIME = (2026, 1, 1, 0, 0, 0)
LEXICON_REF_RE = re.compile(r"@lexicon:([a-zA-Z0-9_]+)")

ENGINE_ABI_DEFAULTS = {
    "l4": 1,
    "l7_lex": 1,
    "l9_matcher": 3,
    "l9_entries": 3,
    "grammar_catalog": 1,
}


class TierPolicyError(ValueError):
    """tiers.json 校验失败、显式 ID 缺失或超限错误。"""


def sha256_hex(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def canonical_json_bytes(obj: Any, *, indent: int | None = None) -> bytes:
    if indent is None:
        text = json.dumps(obj, ensure_ascii=False, separators=(",", ":"), sort_keys=True)
    else:
        text = json.dumps(obj, ensure_ascii=False, indent=indent, sort_keys=True) + "\n"
    return text.encode("utf-8")


def msgpack_bytes(obj: Any) -> bytes:
    return msgpack.packb(obj, use_bin_type=True)


def load_json(path: Path) -> Any:
    return json.loads(path.read_text(encoding="utf-8"))


def resolve_source_files(root: Path, source_dir: Path | None) -> dict[str, Path]:
    """解析源 JSON 路径；支持自定义 `--source-dir` 布局与仓库默认布局。"""
    if source_dir is not None:
        base = source_dir.resolve()
        candidates = {
            "morphology": [
                base / "morphology.json",
                base / "unidic-nlp/morphology.json",
            ],
            "lexicon": [
                base / "shared_lexicon.json",
                base / "lexicons/compiled/shared_lexicon.json",
                base / "unidic-nlp/lexicons/compiled/shared_lexicon.json",
            ],
            "l9_matcher": [
                base / "construction_matcher.json",
                base / "constructions/compiled/construction_matcher.json",
                base / "unidic-nlp/constructions/compiled/construction_matcher.json",
            ],
            "l9_entries": [
                base / "construction_entries.json",
                base / "constructions/compiled/construction_entries.json",
                base / "unidic-nlp/constructions/compiled/construction_entries.json",
            ],
            "grammar_catalog": [
                base / "grammar_catalog.json",
                base / "grammar/compiled/grammar_catalog.json",
            ],
            "grammar_explanations": [
                base / "grammar_explanations.json",
                base / "grammar/compiled/grammar_explanations.json",
            ],
            "expression_patterns": [
                base / "expression_patterns.json",
            ],
            "particles": [
                base / "particles.json",
                base / "grammar/particles.json",
            ],
            "auxiliaries": [
                base / "auxiliaries.json",
                base / "grammar/auxiliaries.json",
            ],
            "te_migrations": [
                base / "te_construction_ids.json",
                base / "grammar/migrations/te_construction_ids.json",
            ],
        }
        resolved: dict[str, Path] = {}
        for key, paths in candidates.items():
            for p in paths:
                if p.is_file():
                    resolved[key] = p
                    break
        required = (
            "morphology",
            "lexicon",
            "l9_matcher",
            "l9_entries",
            "grammar_catalog",
            "grammar_explanations",
        )
        missing = [k for k in required if k not in resolved]
        if missing:
            raise FileNotFoundError(
                f"在 --source-dir ({base}) 下缺少必需源文件：{', '.join(missing)}"
            )
        return resolved

    return {
        "morphology": root / "configs/unidic-nlp/morphology.json",
        "lexicon": root / "configs/unidic-nlp/lexicons/compiled/shared_lexicon.json",
        "l9_matcher": root / "configs/unidic-nlp/constructions/compiled/construction_matcher.json",
        "l9_entries": root / "configs/unidic-nlp/constructions/compiled/construction_entries.json",
        "grammar_catalog": root / "crates/readux-core/resources/grammar/compiled/grammar_catalog.json",
        "grammar_explanations": root / "crates/readux-core/resources/grammar/compiled/grammar_explanations.json",
        "expression_patterns": root / "crates/readux-core/resources/expression_patterns.json",
        "particles": root / "configs/grammar/particles.json",
        "auxiliaries": root / "configs/grammar/auxiliaries.json",
        "te_migrations": root / "configs/grammar/migrations/te_construction_ids.json",
    }


def load_source_bundle(paths: dict[str, Path]) -> dict[str, Any]:
    bundle: dict[str, Any] = {
        "morphology": load_json(paths["morphology"]),
        "lexicon": load_json(paths["lexicon"]),
        "l9_matcher": load_json(paths["l9_matcher"]),
        "l9_entries": load_json(paths["l9_entries"]),
        "grammar_catalog": load_json(paths["grammar_catalog"]),
        "grammar_explanations": load_json(paths["grammar_explanations"]),
    }
    if "expression_patterns" in paths and paths["expression_patterns"].is_file():
        bundle["expression_patterns"] = load_json(paths["expression_patterns"])
    else:
        bundle["expression_patterns"] = {"schema_version": 1, "catalog_version": 1, "source": "empty", "patterns": [], "correlative_patterns": []}

    if "particles" in paths and paths["particles"].is_file():
        bundle["particles"] = load_json(paths["particles"])
    else:
        bundle["particles"] = {"schema": "readux.particles.v1", "version": 1, "entries": []}

    if "auxiliaries" in paths and paths["auxiliaries"].is_file():
        bundle["auxiliaries"] = load_json(paths["auxiliaries"])
    else:
        bundle["auxiliaries"] = {"schema": "readux.auxiliaries.v1", "version": 1, "entries": []}

    if "te_migrations" in paths and paths["te_migrations"].is_file():
        bundle["te_migrations"] = load_json(paths["te_migrations"])
    else:
        bundle["te_migrations"] = {"schema": "readux.te-migrations.v1", "version": 1, "mappings": []}

    return bundle


def strip_fields_recursive(obj: Any, strip_set: set[str], counter: dict[str, int]) -> Any:
    if isinstance(obj, dict):
        out = {}
        for k, v in obj.items():
            if k in strip_set:
                counter[k] = counter.get(k, 0) + 1
                continue
            out[k] = strip_fields_recursive(v, strip_set, counter)
        return out
    if isinstance(obj, list):
        return [strip_fields_recursive(item, strip_set, counter) for item in obj]
    return obj


def collect_lexicon_refs_from_obj(obj: Any, out: set[str]) -> None:
    if isinstance(obj, str):
        for match in LEXICON_REF_RE.finditer(obj):
            out.add(match.group(1))
    elif isinstance(obj, dict):
        for v in obj.values():
            collect_lexicon_refs_from_obj(v, out)
    elif isinstance(obj, list):
        for item in obj:
            collect_lexicon_refs_from_obj(item, out)


def extract_morphology_frontend_projection(morph: dict[str, Any]) -> dict[str, Any]:
    """从完整 L4 配置抽取前端 morphologyConfig.ts 所需的精简展示子集。"""
    front_ops: dict[str, Any] = {}
    for kind, op in morph.get("operators", {}).items():
        slim: dict[str, Any] = {
            "label": op.get("label", ""),
            "title": op.get("title", ""),
            "prototype": op.get("prototype", ""),
        }
        if op.get("normalized") is not None:
            slim["normalized"] = op["normalized"]
        if op.get("support") is not None:
            slim["support"] = op["support"]
        if op.get("connector") is not None:
            slim["connector"] = op["connector"]
        if op.get("connector_alternatives"):
            slim["connector_alternatives"] = op["connector_alternatives"]
        front_ops[kind] = slim

    front_conn_rules: dict[str, Any] = {}
    for rule_id, rule in morph.get("connection_rules", {}).items():
        slim_paths = []
        for path in rule.get("paths", []):
            sp: dict[str, Any] = {
                "id": path.get("id", ""),
                "group": path.get("group", ""),
                "label": path.get("label", ""),
                "steps": path.get("steps", []),
            }
            for opt_key in (
                "branch",
                "capabilities",
                "internal",
                "examples",
                "connector",
                "connector_paths",
                "next",
            ):
                if opt_key in path and path[opt_key] not in (None, [], {}, False, 0):
                    sp[opt_key] = path[opt_key]
            slim_paths.append(sp)
        front_conn_rules[rule_id] = {
            "label": rule.get("label", ""),
            "operators": rule.get("operators", []),
            "paths": slim_paths,
        }

    return {
        "schema": morph.get("schema", "readux.morphology-config.v1"),
        "intrinsic_features": morph.get("intrinsic_features", []),
        "presentation": morph.get("presentation", {}),
        "operators": front_ops,
        "entity_classes": morph.get("entity_classes", {}),
        "rule_tree": morph.get("rule_tree", []),
        "connection_rules": front_conn_rules,
        "connection_types": morph.get("connection_types", {}),
    }


def extract_grammar_frontend_bundle(bundle: dict[str, Any]) -> dict[str, Any]:
    """抽取前端 particleEntries.ts 与 morphologyBubble.ts 所需的轻量词条与讲解映射。"""
    explanations_slim = []
    for item in bundle["grammar_explanations"].get("explanations", []):
        explanations_slim.append(
            {
                "explanation_id": item.get("explanation_id", ""),
                "concept_id": item.get("concept_id", ""),
                "title": item.get("title", ""),
                "compact_summary": item.get("compact_summary", ""),
                "function_summary": item.get("function_summary", ""),
                "connection": item.get("connection", ""),
                "formation": item.get("formation", ""),
                "usage_notes": item.get("usage_notes", []),
                "examples": item.get("examples", []),
                "body_blocks": item.get("body_blocks", []),
            }
        )
    return {
        "schema": "readux.grammar-frontend.v1",
        "particles": bundle["particles"],
        "auxiliaries": bundle["auxiliaries"],
        "te_migrations": bundle["te_migrations"],
        "explanations": explanations_slim,
    }


def _assert_ids_exist(declared: list[str], available: set[str], label: str) -> None:
    missing = sorted(set(declared) - available)
    if missing:
        raise TierPolicyError(f"tiers.json 声明了不存在的 {label}: {', '.join(missing)}")


def _filter_l4_morphology(
    morph: dict[str, Any],
    policy: dict[str, Any],
    audit: dict[str, Any],
) -> tuple[dict[str, Any], set[str]]:
    """按声明式策略裁剪 L4，执行 connector 强依赖闭包与连接路径反向修剪。"""
    all_ops = set(morph.get("operators", {}).keys())
    rule_meta = morph.get("rule_metadata", {})
    all_rule_groups = {
        meta.get("rule_group", "")
        for meta in rule_meta.values()
        if isinstance(meta, dict) and meta.get("rule_group")
    }

    include_groups = list(policy.get("include_rule_groups", []))
    include_ops = list(policy.get("include_operators", []))
    exclude_ops = list(policy.get("exclude_operators", []))

    _assert_ids_exist(include_groups, all_rule_groups, "l4_morphology.include_rule_groups")
    _assert_ids_exist(include_ops, all_ops, "l4_morphology.include_operators")
    _assert_ids_exist(exclude_ops, all_ops, "l4_morphology.exclude_operators")

    include_classical = bool(policy.get("include_classical", False))
    include_input_recoveries = bool(policy.get("include_input_recoveries", False))

    selected_ops: set[str] = set(include_ops)
    for op_id, meta in rule_meta.items():
        if meta.get("rule_group") in include_groups:
            selected_ops.add(op_id)
    # intrinsic_features 作为词形基础标记（如 past/negative）在入选算子集中保持一致
    for feat in morph.get("intrinsic_features", []):
        if feat in all_ops and feat in selected_ops:
            pass
    if not include_classical:
        for op_id, meta in rule_meta.items():
            group = str(meta.get("rule_group", ""))
            if group == "classical_conjugation" or group.startswith("文言") or op_id.startswith("classical_"):
                selected_ops.discard(op_id)
    selected_ops -= set(exclude_ops)

    # 强依赖闭包：算子引用的 connector / connector_alternatives 以及 connection_rules 路径引用的 connector
    conn_rule_by_id = morph.get("connection_rules", {})
    rule_id_to_ops = {rid: list(rule.get("operators", [])) for rid, rule in conn_rule_by_id.items()}
    auto_pulled_connectors: set[str] = set()
    changed = True
    while changed:
        changed = False
        for op_id in list(selected_ops):
            op_def = morph["operators"].get(op_id, {})
            for key in ("connector",):
                c = op_def.get(key)
                if c and c in all_ops and c not in selected_ops:
                    selected_ops.add(c)
                    auto_pulled_connectors.add(c)
                    changed = True
            for c in op_def.get("connector_alternatives", []):
                if c in all_ops and c not in selected_ops:
                    selected_ops.add(c)
                    auto_pulled_connectors.add(c)
                    changed = True
        for rid, rule in conn_rule_by_id.items():
            if not any(op in selected_ops for op in rule.get("operators", [])):
                continue
            for path in rule.get("paths", []):
                conn_ref = path.get("connector")
                if not conn_ref:
                    continue
                # 若路径引用的 connector 对应某个 connection_rule，则拉入其对应 connector operator
                for target_op in rule_id_to_ops.get(conn_ref, []):
                    if target_op in all_ops and target_op not in selected_ops and target_op not in exclude_ops:
                        selected_ops.add(target_op)
                        auto_pulled_connectors.add(target_op)
                        changed = True

    out = deepcopy(morph)
    out["operators"] = {k: v for k, v in morph["operators"].items() if k in selected_ops}
    out["rule_metadata"] = {k: v for k, v in rule_meta.items() if k in selected_ops}
    out["intrinsic_features"] = [
        f for f in morph.get("intrinsic_features", [])
        if f not in all_ops or f in selected_ops
    ]
    out["features"] = [f for f in morph.get("features", []) if f.get("kind") in selected_ops]

    # 过滤 connections / sequences / predicate_links
    kept_support_groups = {
        op.get("support", {}).get("group")
        for op in out["operators"].values()
        if isinstance(op.get("support"), dict) and op["support"].get("group")
    }
    new_connections = []
    for conn in morph.get("connections", []):
        if conn.get("action") == "support":
            sg = conn.get("support_group")
            if sg and sg not in kept_support_groups:
                continue
        kinds = conn.get("kinds", [])
        if kinds:
            kept_kinds = [k for k in kinds if k in selected_ops]
            if not kept_kinds:
                continue
            c2 = deepcopy(conn)
            c2["kinds"] = kept_kinds
            new_connections.append(c2)
        else:
            new_connections.append(deepcopy(conn))
    out["connections"] = new_connections
    if "insertion" not in selected_ops:
        out["insertion"] = []
        out["insertion_positions"] = []
    out["sequences"] = [s for s in morph.get("sequences", []) if s.get("kind") in selected_ops]
    out["predicate_links"] = [
        p
        for p in morph.get("predicate_links", [])
        if p.get("kind") in selected_ops
        and all(req in selected_ops for req in p.get("required_operators", []))
    ]

    if not include_classical:
        out["classical_forms"] = []
        out["classical_auxiliaries"] = []
    else:
        out["classical_auxiliaries"] = [
            ca for ca in morph.get("classical_auxiliaries", []) if ca.get("rule") in selected_ops
        ]

    if not include_input_recoveries:
        out["input_recoveries"] = []

    # 反向修剪 connection_rules 中的悬空 ConnectionPath（依赖未入选 previous_operators 或 connector）
    kept_rule_ids = {
        rid
        for rid, rule in conn_rule_by_id.items()
        if any(op in selected_ops for op in rule.get("operators", []))
    }
    pruned_paths = 0
    new_conn_rules: dict[str, Any] = {}
    for rid, rule in conn_rule_by_id.items():
        if rid not in kept_rule_ids:
            continue
        r2 = deepcopy(rule)
        r2["operators"] = [op for op in rule.get("operators", []) if op in selected_ops]
        kept_paths = []
        for path in rule.get("paths", []):
            prev_ops = path.get("previous_operators", [])
            if prev_ops and not any(p in selected_ops for p in prev_ops):
                pruned_paths += 1
                continue
            if prev_ops:
                path = deepcopy(path)
                path["previous_operators"] = [p for p in prev_ops if p in selected_ops]
            conn_ref = path.get("connector")
            if conn_ref and conn_ref not in kept_rule_ids:
                pruned_paths += 1
                continue
            kept_paths.append(path)
        r2["paths"] = kept_paths
        new_conn_rules[rid] = r2
    out["connection_rules"] = new_conn_rules

    out["connection_types"] = {
        cat: [op for op in ops if op in selected_ops]
        for cat, ops in morph.get("connection_types", {}).items()
    }
    out["insertion_positions"] = [
        pos
        for pos in morph.get("insertion_positions", [])
        if not pos.get("connector") or pos["connector"] in selected_ops
    ]

    # 副词词表过滤
    adverb_policy = policy.get("adverb_lexicon", {"mode": "all"})
    adverb_mode = adverb_policy.get("mode", "all")
    all_adverbs = morph.get("adverb_capabilities", {})
    if adverb_mode == "none":
        out["adverb_capabilities"] = {}
    elif adverb_mode == "allowlist":
        allowed_lemmas = list(adverb_policy.get("lemmas", []))
        available_lemmas = {v.get("lemma", "") for v in all_adverbs.values() if isinstance(v, dict)}
        _assert_ids_exist(allowed_lemmas, available_lemmas, "l4_morphology.adverb_lexicon.lemmas")
        allowed_set = set(allowed_lemmas)
        out["adverb_capabilities"] = {
            k: v for k, v in all_adverbs.items() if isinstance(v, dict) and v.get("lemma") in allowed_set
        }
    elif adverb_mode == "all":
        pass
    else:
        raise TierPolicyError(f"不支持的 adverb_lexicon.mode: {adverb_mode}")

    # 收集强依赖的 grammar_catalog concept_id
    pulled_concepts: set[str] = set()
    for op_def in out["operators"].values():
        if op_def.get("concept"):
            pulled_concepts.add(op_def["concept"])
        for var in op_def.get("variants", []):
            if var.get("concept"):
                pulled_concepts.add(var["concept"])

    audit["closures"]["l4_connectors"] = sorted(auto_pulled_connectors)
    audit["pruned"]["l4_connection_paths"] = pruned_paths
    audit["counts"]["l4_operators"] = len(out["operators"])
    audit["counts"]["l4_adverbs"] = len(out["adverb_capabilities"])
    return out, pulled_concepts


def _filter_l9_constructions(
    matcher: dict[str, Any],
    entries_bundle: dict[str, Any],
    policy: dict[str, Any],
    audit: dict[str, Any],
) -> tuple[dict[str, Any], dict[str, Any], set[str]]:
    """按声明式策略裁剪 L9，执行 @lexicon 强依赖拉入与 related_entries/contrast 弱引用裁剪。"""
    all_entries = entries_bundle.get("entries", {})
    all_entry_ids = set(all_entries.keys())
    all_rule_entry_ids = (
        {r["entry_id"] for r in matcher.get("rules", [])}
        | {r["entry_id"] for r in matcher.get("relation_rules", [])}
        | {r["entry_id"] for r in matcher.get("morphology_group_rules", [])}
    )
    known_entry_ids = all_entry_ids | all_rule_entry_ids

    include_entries = list(policy.get("include_entry_ids", []))
    exclude_entries = list(policy.get("exclude_entry_ids", []))
    include_tags = set(policy.get("include_tags", []))

    _assert_ids_exist(include_entries, known_entry_ids, "l9_constructions.include_entry_ids")
    _assert_ids_exist(exclude_entries, known_entry_ids, "l9_constructions.exclude_entry_ids")

    selected_entries: set[str] = set(include_entries)
    if include_tags:
        for eid, entry in all_entries.items():
            tags = set(entry.get("tags", []))
            if tags & include_tags:
                selected_entries.add(eid)
    selected_entries -= set(exclude_entries)

    disambig_mode = policy.get("disambiguation_mode", "full")

    def filter_rule_list(rules: list[dict[str, Any]]) -> list[dict[str, Any]]:
        kept = []
        for r in rules:
            if r.get("entry_id") not in selected_entries:
                continue
            r2 = deepcopy(r)
            if disambig_mode == "rule_default_only":
                r2.pop("disambiguation_pool", None)
            kept.append(r2)
        return kept

    out_matcher = deepcopy(matcher)
    out_matcher["rules"] = filter_rule_list(matcher.get("rules", []))
    out_matcher["relation_rules"] = filter_rule_list(matcher.get("relation_rules", []))
    out_matcher["morphology_group_rules"] = filter_rule_list(matcher.get("morphology_group_rules", []))
    out_matcher["entry_revisions"] = {
        k: v for k, v in matcher.get("entry_revisions", {}).items() if k in selected_entries
    }

    # 强依赖拉入：扫描入选 L9 规则中的 @lexicon:<name> 引用
    lexicon_refs: set[str] = set()
    collect_lexicon_refs_from_obj(out_matcher["rules"], lexicon_refs)
    collect_lexicon_refs_from_obj(out_matcher["relation_rules"], lexicon_refs)
    collect_lexicon_refs_from_obj(out_matcher["morphology_group_rules"], lexicon_refs)

    # 弱引用直接裁剪：绝不通过 related_entries / contrast_notes 拉入私有条目
    pruned_weak_refs = 0
    out_entries_map: dict[str, Any] = {}
    for eid in sorted(selected_entries):
        if eid not in all_entries:
            continue
        entry = deepcopy(all_entries[eid])
        if "related_entries" in entry and isinstance(entry["related_entries"], list):
            kept_rel = []
            for item in entry["related_entries"]:
                ref_id = item.get("entry_id") if isinstance(item, dict) else item
                if isinstance(ref_id, str) and ref_id in selected_entries:
                    kept_rel.append(item)
                else:
                    pruned_weak_refs += 1
            entry["related_entries"] = kept_rel
        if "contrast_notes" in entry and isinstance(entry["contrast_notes"], list):
            kept_contrast = []
            for item in entry["contrast_notes"]:
                if isinstance(item, dict) and isinstance(item.get("entry_id"), str):
                    if item["entry_id"] in selected_entries:
                        kept_contrast.append(item)
                    else:
                        pruned_weak_refs += 1
                else:
                    kept_contrast.append(item)
            entry["contrast_notes"] = kept_contrast
        out_entries_map[eid] = entry

    out_entries = deepcopy(entries_bundle)
    out_entries["entries"] = out_entries_map

    # 重新计算裁剪后目录摘要，避免与 full 共用 revision
    matcher_digest = sha256_hex(canonical_json_bytes({
        "rules": out_matcher["rules"],
        "relation_rules": out_matcher["relation_rules"],
        "morphology_group_rules": out_matcher["morphology_group_rules"],
    }))[:16]
    out_matcher["catalog_revision"] = f"{matcher.get('catalog_revision', 'tier')}:{matcher_digest}"
    out_entries["catalog_revision"] = out_matcher["catalog_revision"]

    audit["pruned"]["l9_weak_references"] = pruned_weak_refs
    audit["counts"]["l9_entries"] = len(out_entries_map)
    audit["counts"]["l9_rules"] = len(out_matcher["rules"])
    audit["counts"]["l9_relation_rules"] = len(out_matcher["relation_rules"])
    audit["counts"]["l9_morphology_group_rules"] = len(out_matcher["morphology_group_rules"])
    return out_matcher, out_entries, lexicon_refs


def _filter_l7_lexicon(
    lexicon: dict[str, Any],
    policy: dict[str, Any],
    required_l9_refs: set[str],
    audit: dict[str, Any],
) -> dict[str, Any]:
    """按声明式策略裁剪 L7 共享词表，仅拉入入选规则/掩码强依赖的正字法与语义词表。"""
    all_shields = lexicon.get("morpheme_shields", [])
    shield_ids = {s["id"] for s in all_shields if isinstance(s, dict) and "id" in s}

    shield_patterns = list(policy.get("include_morpheme_shields", []))
    selected_shields = []
    selected_shield_ids: set[str] = set()
    for pat in shield_patterns:
        is_glob = any(ch in pat for ch in "*?[]")
        matched = [s for s in all_shields if fnmatch.fnmatchcase(s.get("id", ""), pat)]
        if not matched:
            if not is_glob:
                raise TierPolicyError(f"tiers.json 声明了不存在的 l7_lexicon.include_morpheme_shields: {pat}")
            raise TierPolicyError(f"tiers.json 通配符 l7_lexicon.include_morpheme_shields 未匹配任何条目: {pat}")
        for s in matched:
            if s["id"] not in selected_shield_ids:
                selected_shield_ids.add(s["id"])
                selected_shields.append(deepcopy(s))

    # 收集入选掩码强依赖的正字法与语义集名称
    shield_ortho_refs: set[str] = set()
    shield_sem_refs: set[str] = set()
    for s in selected_shields:
        for atom in s.get("pattern", []):
            if atom.get("surface_in_orthography"):
                shield_ortho_refs.add(atom["surface_in_orthography"])
            if atom.get("lemma_not_in_orthography"):
                shield_ortho_refs.add(atom["lemma_not_in_orthography"])
            if atom.get("surface_in_semantic"):
                shield_sem_refs.add(atom["surface_in_semantic"])

    all_ortho = lexicon.get("orthography_groups", {})
    all_sem = lexicon.get("semantic_sets", {})

    explicit_ortho = list(policy.get("include_orthography_groups", []))
    explicit_sem = list(policy.get("include_semantic_sets", []))
    _assert_ids_exist(explicit_ortho, set(all_ortho.keys()), "l7_lexicon.include_orthography_groups")
    _assert_ids_exist(explicit_sem, set(all_sem.keys()), "l7_lexicon.include_semantic_sets")

    auto_closure = bool(policy.get("auto_closure_orthography_and_semantics", True))
    kept_ortho_names = set(explicit_ortho) | shield_ortho_refs
    kept_sem_names = set(explicit_sem) | shield_sem_refs
    pulled_from_l9: list[str] = []
    if auto_closure:
        for ref in sorted(required_l9_refs):
            if ref in all_ortho:
                kept_ortho_names.add(ref)
                pulled_from_l9.append(f"orthography:{ref}")
            elif ref in all_sem:
                kept_sem_names.add(ref)
                pulled_from_l9.append(f"semantic:{ref}")
            else:
                raise TierPolicyError(f"入选 L9 规则引用了不存在的 @lexicon:{ref}")

    out_ortho = {k: deepcopy(all_ortho[k]) for k in sorted(kept_ortho_names) if k in all_ortho}
    out_sem = {k: deepcopy(all_sem[k]) for k in sorted(kept_sem_names) if k in all_sem}
    structural_lists = deepcopy(policy.get("structural_lists", lexicon.get("structural_lists", {})))

    l7_digest = sha256_hex(canonical_json_bytes({
        "morpheme_shields": selected_shields,
        "structural_lists": structural_lists,
        "orthography_groups": {k: out_ortho[k] for k in sorted(shield_ortho_refs & set(out_ortho))},
        "semantic_sets": {k: out_sem[k] for k in sorted(shield_sem_refs & set(out_sem))},
    }))[:16]
    l9_digest = sha256_hex(canonical_json_bytes({
        "orthography_groups": out_ortho,
        "semantic_sets": out_sem,
    }))[:16]

    out = {
        "schema": lexicon.get("schema", "readux.shared-lexicon.v1"),
        "l7_lexicon_digest": l7_digest,
        "l9_lexicon_digest": l9_digest,
        "orthography_groups": out_ortho,
        "semantic_sets": out_sem,
        "morpheme_shields": selected_shields,
        "structural_lists": structural_lists,
    }
    audit["closures"]["l7_lexicon_from_l9"] = pulled_from_l9
    audit["closures"]["l7_lexicon_from_shields"] = sorted(
        [f"orthography:{k}" for k in shield_ortho_refs] + [f"semantic:{k}" for k in shield_sem_refs]
    )
    audit["counts"]["l7_morpheme_shields"] = len(selected_shields)
    audit["counts"]["l7_orthography_groups"] = len(out_ortho)
    audit["counts"]["l7_semantic_sets"] = len(out_sem)
    return out


def _filter_grammar_catalog(
    catalog: dict[str, Any],
    explanations: dict[str, Any],
    policy: dict[str, Any],
    pulled_concepts: set[str],
    audit: dict[str, Any],
) -> tuple[dict[str, Any], dict[str, Any]]:
    """裁剪 grammar_catalog 与 grammar_explanations；弱引用 related/contrast 仅裁剪不拉入。"""
    all_concepts = {c["concept_id"]: c for c in catalog.get("concepts", [])}
    include_ids = list(policy.get("include_concept_ids", []))
    exclude_ids = list(policy.get("exclude_concept_ids", []))
    _assert_ids_exist(include_ids, set(all_concepts.keys()), "grammar_catalog.include_concept_ids")
    _assert_ids_exist(exclude_ids, set(all_concepts.keys()), "grammar_catalog.exclude_concept_ids")

    selected: set[str] = set(include_ids)
    auto_pulled: set[str] = set()
    if bool(policy.get("auto_closure_from_l4_l9", True)):
        for cid in pulled_concepts:
            if cid in all_concepts and cid not in selected:
                selected.add(cid)
                auto_pulled.add(cid)
    selected -= set(exclude_ids)

    pruned_weak = 0
    kept_concepts = []
    for c in catalog.get("concepts", []):
        if c["concept_id"] not in selected:
            continue
        c2 = deepcopy(c)
        for field in ("related_concept_ids", "contrast_concept_ids"):
            if isinstance(c2.get(field), list):
                orig = c2[field]
                kept = [x for x in orig if x in selected]
                pruned_weak += len(orig) - len(kept)
                c2[field] = kept
        kept_concepts.append(c2)

    kept_senses = []
    kept_sense_ids = {s["sense_id"] for s in catalog.get("senses", []) if s.get("concept_id") in selected}
    for s in catalog.get("senses", []):
        if s.get("concept_id") not in selected:
            continue
        s2 = deepcopy(s)
        for field in ("related_sense_ids", "contrast_sense_ids"):
            if isinstance(s2.get(field), list):
                orig = s2[field]
                kept = [x for x in orig if x in kept_sense_ids]
                pruned_weak += len(orig) - len(kept)
                s2[field] = kept
        kept_senses.append(s2)

    kept_realizations = [r for r in catalog.get("realizations", []) if r.get("concept_id") in selected]
    kept_real_ids = {r["realization_id"] for r in kept_realizations}
    kept_rules = [
        r for r in catalog.get("rules", [])
        if r.get("concept_id") in selected and r.get("realization_id") in kept_real_ids
    ]
    kept_redirects = [
        rd for rd in catalog.get("redirects", [])
        if rd.get("to_concept_id") in selected
    ]
    kept_explanations = [
        e for e in explanations.get("explanations", []) if e.get("concept_id") in selected
    ]

    out_cat = deepcopy(catalog)
    out_cat["concepts"] = kept_concepts
    out_cat["senses"] = kept_senses
    out_cat["realizations"] = kept_realizations
    out_cat["rules"] = kept_rules
    out_cat["redirects"] = kept_redirects

    out_exp = deepcopy(explanations)
    out_exp["explanations"] = kept_explanations

    audit["closures"]["grammar_concepts_from_l4_l9"] = sorted(auto_pulled)
    audit["pruned"]["grammar_weak_references"] = pruned_weak
    audit["counts"]["grammar_concepts"] = len(kept_concepts)
    audit["counts"]["grammar_explanations"] = len(kept_explanations)
    return out_cat, out_exp


def apply_tier_policy(
    bundle: dict[str, Any],
    policy_doc: dict[str, Any],
    tier_name: str,
) -> tuple[dict[str, Any], dict[str, Any], dict[str, Any]]:
    if policy_doc.get("schema") != TIER_POLICY_SCHEMA:
        raise TierPolicyError(f"tiers.json schema 不匹配：{policy_doc.get('schema')}")
    tiers = policy_doc.get("tiers", {})
    if tier_name not in tiers:
        raise TierPolicyError(f"tiers.json 中不存在 tier '{tier_name}'（可选：{sorted(tiers.keys())}）")
    tier_cfg = tiers[tier_name]

    audit: dict[str, Any] = {
        "schema": "readux.tier-audit-report.v1",
        "tier": tier_name,
        "pack_id": tier_cfg.get("pack_id", f"readux.core.{tier_name}"),
        "source_counts": {
            "l4_operators": len(bundle["morphology"].get("operators", {})),
            "l4_adverbs": len(bundle["morphology"].get("adverb_capabilities", {})),
            "l7_morpheme_shields": len(bundle["lexicon"].get("morpheme_shields", [])),
            "l7_orthography_groups": len(bundle["lexicon"].get("orthography_groups", {})),
            "l7_semantic_sets": len(bundle["lexicon"].get("semantic_sets", {})),
            "l9_entries": len(bundle["l9_entries"].get("entries", {})),
            "l9_rules": len(bundle["l9_matcher"].get("rules", [])),
            "l9_relation_rules": len(bundle["l9_matcher"].get("relation_rules", [])),
            "l9_morphology_group_rules": len(bundle["l9_matcher"].get("morphology_group_rules", [])),
            "grammar_concepts": len(bundle["grammar_catalog"].get("concepts", [])),
            "grammar_explanations": len(bundle["grammar_explanations"].get("explanations", [])),
        },
        "counts": {},
        "closures": {},
        "pruned": {},
        "stripped_fields": {},
        "sections": {},
    }

    out = deepcopy(bundle)
    if tier_cfg.get("include_all"):
        audit["counts"] = deepcopy(audit["source_counts"])
        # 保证 lexicon 包含 structural_lists 兼容键
        out["lexicon"].setdefault("structural_lists", {})
    else:
        l4_out, pulled_concepts = _filter_l4_morphology(
            bundle["morphology"], tier_cfg.get("l4_morphology", {}), audit
        )
        l9m_out, l9e_out, required_lex_refs = _filter_l9_constructions(
            bundle["l9_matcher"], bundle["l9_entries"], tier_cfg.get("l9_constructions", {}), audit
        )
        l7_out = _filter_l7_lexicon(
            bundle["lexicon"], tier_cfg.get("l7_lexicon", {}), required_lex_refs, audit
        )
        gc_out, ge_out = _filter_grammar_catalog(
            bundle["grammar_catalog"],
            bundle["grammar_explanations"],
            tier_cfg.get("grammar_catalog", {}),
            pulled_concepts,
            audit,
        )
        out["morphology"] = l4_out
        out["l9_matcher"] = l9m_out
        out["l9_entries"] = l9e_out
        out["lexicon"] = l7_out
        out["grammar_catalog"] = gc_out
        out["grammar_explanations"] = ge_out

    strip_set = set(tier_cfg.get("strip_fields", []))
    if strip_set:
        strip_counter: dict[str, int] = {}
        for section_key in (
            "morphology",
            "lexicon",
            "l9_matcher",
            "l9_entries",
            "grammar_catalog",
            "grammar_explanations",
        ):
            out[section_key] = strip_fields_recursive(out[section_key], strip_set, strip_counter)
        audit["stripped_fields"] = strip_counter

    return out, tier_cfg, audit


def sign_ed25519(seed_bytes: bytes, payload: bytes) -> bytes:
    if len(seed_bytes) != 32:
        raise ValueError(f"Ed25519 私钥种子必须为 32 字节，实际 {len(seed_bytes)} 字节")
    from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey

    priv = Ed25519PrivateKey.from_private_bytes(seed_bytes)
    return priv.sign(payload)


def check_tier_limits(
    audit: dict[str, Any],
    total_zip_bytes: int,
    limits: dict[str, Any],
    cli_max_bytes: int | None,
    cli_max_entries: int | None,
) -> None:
    eff_max_bytes = cli_max_bytes if cli_max_bytes is not None else limits.get("max_total_bytes")
    if eff_max_bytes is not None and total_zip_bytes > int(eff_max_bytes):
        raise TierPolicyError(
            f"生成包体积 {total_zip_bytes} 字节超过上限 {eff_max_bytes} 字节（疑似泄露未裁剪数据）"
        )
    eff_max_l9 = cli_max_entries if cli_max_entries is not None else limits.get("max_l9_entries")
    if eff_max_l9 is not None and audit["counts"].get("l9_entries", 0) > int(eff_max_l9):
        raise TierPolicyError(
            f"L9 词条数 {audit['counts']['l9_entries']} 超过上限 {eff_max_l9}"
        )
    for limit_key, count_key in (
        ("max_l4_operators", "l4_operators"),
        ("max_l4_adverbs", "l4_adverbs"),
        ("max_l7_semantic_sets", "l7_semantic_sets"),
        ("max_l7_orthography_groups", "l7_orthography_groups"),
        ("max_grammar_concepts", "grammar_concepts"),
    ):
        if limit_key in limits and audit["counts"].get(count_key, 0) > int(limits[limit_key]):
            raise TierPolicyError(
                f"{count_key} 数量 {audit['counts'][count_key]} 超过上限 {limits[limit_key]}"
            )


def build_knowledge_pack(
    bundle: dict[str, Any],
    *,
    pack_id: str,
    tier: str,
    pack_version: str,
    out_path: Path,
    generated_at: str | None = None,
    license_notice: str = "ReadUX Knowledge Pack",
    signing_seed: bytes | None = None,
    audit: dict[str, Any] | None = None,
    limits: dict[str, Any] | None = None,
    cli_max_bytes: int | None = None,
    cli_max_entries: int | None = None,
) -> tuple[dict[str, Any], dict[str, Any]]:
    """将处理后的知识源打包为标准 ZIP `.rkpack`。"""
    l4_bytes = msgpack_bytes(bundle["morphology"])
    l7_bytes = msgpack_bytes(bundle["lexicon"])
    l9m_bytes = msgpack_bytes(bundle["l9_matcher"])
    l9e_bytes = canonical_json_bytes(bundle["l9_entries"])
    gc_bytes = msgpack_bytes({
        "catalog": bundle["grammar_catalog"],
        "explanations": bundle["grammar_explanations"],
    })
    expr_bytes = msgpack_bytes(bundle["expression_patterns"])
    morph_front_bytes = canonical_json_bytes(extract_morphology_frontend_projection(bundle["morphology"]))
    grammar_front_bytes = canonical_json_bytes(extract_grammar_frontend_bundle(bundle))

    sections = [
        ("l4_morphology", "sections/l4_morphology.msgpack", "msgpack", l4_bytes, True),
        ("l7_lexicon", "sections/l7_lexicon.msgpack", "msgpack", l7_bytes, True),
        ("l9_matcher", "sections/l9_matcher.msgpack", "msgpack", l9m_bytes, True),
        ("l9_entries", "sections/l9_entries.json", "json", l9e_bytes, True),
        ("grammar_catalog", "sections/grammar_catalog.msgpack", "msgpack", gc_bytes, True),
        ("expression_patterns", "sections/expression_patterns.msgpack", "msgpack", expr_bytes, False),
        ("morphology_frontend", "sections/morphology_frontend.json", "json", morph_front_bytes, False),
        ("grammar_frontend", "sections/grammar_frontend.json", "json", grammar_front_bytes, False),
    ]

    entries_meta = []
    section_digests: dict[str, str] = {}
    for name, rel_path, fmt, raw, required in sections:
        digest = sha256_hex(raw)
        section_digests[name] = digest
        entries_meta.append(
            {
                "name": name,
                "path": rel_path,
                "raw_len": len(raw),
                "sha256": digest,
                "format": fmt,
                "required": required,
            }
        )

    if generated_at:
        ts = generated_at
    elif os.environ.get("SOURCE_DATE_EPOCH"):
        ts = datetime.fromtimestamp(int(os.environ["SOURCE_DATE_EPOCH"]), tz=timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    else:
        ts = datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    manifest = {
        "schema": MANIFEST_SCHEMA,
        "kind": "knowledge",
        "pack_id": pack_id,
        "tier": tier if tier in ("free", "full", "custom") else "custom",
        "pack_version": pack_version,
        "min_engine_abi": dict(ENGINE_ABI_DEFAULTS),
        "generated_at": ts,
        "content_license_notice": license_notice,
        "section_digests": section_digests,
        "entries": entries_meta,
        "metadata": {},
    }
    manifest_bytes = canonical_json_bytes(manifest, indent=2)
    sig_bytes = sign_ed25519(signing_seed, manifest_bytes) if signing_seed is not None else None

    out_path.parent.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(out_path, "w") as zf:
        def write_member(arcname: str, data: bytes, compress_type: int) -> None:
            zi = zipfile.ZipInfo(filename=arcname, date_time=FIXED_ZIP_DATETIME)
            zi.compress_type = compress_type
            zi.external_attr = 0o644 << 16
            zf.writestr(zi, data, compress_type=compress_type)

        # 根部 manifest.json 与 manifest.sig 采用 Stored 未压缩存储
        write_member("manifest.json", manifest_bytes, zipfile.ZIP_STORED)
        if sig_bytes is not None:
            write_member("manifest.sig", sig_bytes, zipfile.ZIP_STORED)
        for _, rel_path, _, raw, _ in sections:
            write_member(rel_path, raw, zipfile.ZIP_DEFLATED)

    total_zip_bytes = out_path.stat().st_size
    if audit is None:
        audit = {"schema": "readux.tier-audit-report.v1", "tier": tier, "pack_id": pack_id, "counts": {}, "sections": {}}

    with zipfile.ZipFile(out_path, "r") as zf:
        for name, rel_path, _, raw, _ in sections:
            info = zf.getinfo(rel_path)
            audit["sections"][name] = {
                "path": rel_path,
                "raw_bytes": len(raw),
                "compressed_bytes": info.compress_size,
                "sha256": section_digests[name],
            }
    audit["total_pack_bytes"] = total_zip_bytes
    audit["signed"] = sig_bytes is not None

    if limits or cli_max_bytes is not None or cli_max_entries is not None:
        check_tier_limits(audit, total_zip_bytes, limits or {}, cli_max_bytes, cli_max_entries)

    return manifest, audit


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="编译并打包 ReadUX 标准 ZIP 知识包 (.rkpack)")
    parser.add_argument("--source-dir", type=Path, default=None, help="知识源目录（默认读取当前仓库编译产物）")
    parser.add_argument("--tier-policy", type=Path, default=None, help="声明式分层策略文件 tiers.json")
    parser.add_argument("--tier", type=str, default="full", help="目标层级（free / full / custom）")
    parser.add_argument("--pack-id", type=str, default=None, help="覆盖包 ID")
    parser.add_argument("--pack-version", type=str, default="0.1.0", help="包版本号")
    parser.add_argument(
        "--generated-at",
        type=str,
        default=None,
        help="清单时间戳（省略时优先读取 SOURCE_DATE_EPOCH，否则使用当前 UTC 时间）",
    )
    parser.add_argument("--out", type=Path, required=True, help="输出 .rkpack 路径")
    parser.add_argument("--audit-out", type=Path, default=None, help="输出 tier-audit-report.json 路径")
    parser.add_argument("--sign-key-file", type=Path, default=None, help="32 字节 Ed25519 私钥种子文件路径")
    parser.add_argument("--max-free-bytes", type=int, default=None, help="覆盖包总字节上限检查")
    parser.add_argument("--max-free-entries", type=int, default=None, help="覆盖 L9 词条数上限检查")
    args = parser.parse_args(argv)

    root = Path(__file__).resolve().parents[1]
    source_files = resolve_source_files(root, args.source_dir)
    bundle = load_source_bundle(source_files)

    audit: dict[str, Any] | None = None
    limits: dict[str, Any] = {}
    pack_id = args.pack_id or f"readux.core.{args.tier}"

    if args.tier_policy is not None:
        policy_doc = load_json(args.tier_policy)
        bundle, tier_cfg, audit = apply_tier_policy(bundle, policy_doc, args.tier)
        pack_id = args.pack_id or tier_cfg.get("pack_id", pack_id)
        limits = tier_cfg.get("limits", {})

    signing_seed: bytes | None = None
    if args.sign_key_file:
        raw_key = args.sign_key_file.read_bytes()
        if len(raw_key) == 32:
            signing_seed = raw_key
        else:
            signing_seed = bytes.fromhex(raw_key.decode("utf-8").strip())
    elif os.environ.get("READUX_SIGN_KEY_HEX"):
        signing_seed = bytes.fromhex(os.environ["READUX_SIGN_KEY_HEX"].strip())

    manifest, audit = build_knowledge_pack(
        bundle,
        pack_id=pack_id,
        tier=args.tier,
        pack_version=args.pack_version,
        out_path=args.out,
        generated_at=args.generated_at,
        signing_seed=signing_seed,
        audit=audit,
        limits=limits,
        cli_max_bytes=args.max_free_bytes,
        cli_max_entries=args.max_free_entries,
    )

    if args.audit_out is not None:
        args.audit_out.parent.mkdir(parents=True, exist_ok=True)
        args.audit_out.write_text(
            json.dumps(audit, ensure_ascii=False, indent=2, sort_keys=True) + "\n",
            encoding="utf-8",
        )

    print(
        f"OK: {args.out} ({audit['total_pack_bytes']} bytes, tier={manifest['tier']}, "
        f"signed={audit['signed']}, entries={len(manifest['entries'])})"
    )
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except TierPolicyError as err:
        print(f"TIER POLICY ERROR: {err}", file=sys.stderr)
        raise SystemExit(2)
