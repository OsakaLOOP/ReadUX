#!/usr/bin/env python3
"""build_knowledge_pack.py 与 tiers.json 声明式裁剪策略契约单测。"""
from __future__ import annotations

import json
from pathlib import Path
import sys
import tempfile
import unittest
import zipfile

import msgpack
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey

sys.path.insert(0, str(Path(__file__).resolve().parent))
import build_knowledge_pack as compiler

ROOT = Path(__file__).resolve().parents[1]
SAMPLE_DIR = ROOT / "tests/fixtures/pack-schema-sample"


class KnowledgePackCompilerTest(unittest.TestCase):
    def test_free_tier_closures_pruning_strip_and_signature(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            tmp_dir = Path(tmp)
            out_pack = tmp_dir / "free.rkpack"
            audit_path = tmp_dir / "tier-audit-report.json"
            seed = bytes([7] * 32)
            key_path = tmp_dir / "sign.key"
            key_path.write_bytes(seed)

            rc = compiler.main([
                "--source-dir", str(SAMPLE_DIR),
                "--tier-policy", str(SAMPLE_DIR / "tiers.json"),
                "--tier", "free",
                "--out", str(out_pack),
                "--audit-out", str(audit_path),
                "--sign-key-file", str(key_path),
            ])
            self.assertEqual(rc, 0)
            self.assertTrue(out_pack.is_file())
            self.assertTrue(audit_path.is_file())

            audit = json.loads(audit_path.read_text(encoding="utf-8"))
            # 强依赖闭包：te_iru 自动拉入 te_connection；r1.case.ga 自动拉入 sample_subject_predicates；
            # shield.basic_demo 自动拉入 sample_ortho_used
            self.assertIn("te_connection", audit["closures"]["l4_connectors"])
            self.assertIn("semantic:sample_subject_predicates", audit["closures"]["l7_lexicon_from_l9"])
            self.assertIn("orthography:sample_ortho_used", audit["closures"]["l7_lexicon_from_shields"])
            # 私有词表与私有条目绝不可被隐性拉入
            self.assertEqual(audit["counts"]["l7_semantic_sets"], 1)
            self.assertEqual(audit["counts"]["l7_orthography_groups"], 1)
            self.assertEqual(audit["counts"]["l9_entries"], 1)
            # 弱引用与悬空连接路径被裁剪
            self.assertEqual(audit["pruned"]["l4_connection_paths"], 1)
            self.assertGreaterEqual(audit["pruned"]["l9_weak_references"], 2)
            self.assertGreaterEqual(audit["pruned"]["grammar_weak_references"], 1)
            # 编审字段被剥离
            self.assertGreaterEqual(audit["stripped_fields"].get("rubrics", 0), 1)
            self.assertGreaterEqual(audit["stripped_fields"].get("internal_notes", 0), 1)
            self.assertGreaterEqual(audit["stripped_fields"].get("provenance", 0), 1)

            # 校验标准 ZIP 容器布局与 Ed25519 签名
            with zipfile.ZipFile(out_pack, "r") as zf:
                self.assertEqual(zf.getinfo("manifest.json").compress_type, zipfile.ZIP_STORED)
                self.assertEqual(zf.getinfo("manifest.sig").compress_type, zipfile.ZIP_STORED)
                self.assertEqual(zf.getinfo("sections/l4_morphology.msgpack").compress_type, zipfile.ZIP_DEFLATED)

                manifest_bytes = zf.read("manifest.json")
                sig_bytes = zf.read("manifest.sig")
                pub = Ed25519PrivateKey.from_private_bytes(seed).public_key()
                pub.verify(sig_bytes, manifest_bytes)

                l4 = msgpack.unpackb(zf.read("sections/l4_morphology.msgpack"), raw=False)
                self.assertNotIn("private_advanced_op", l4["operators"])
                self.assertIn("te_connection", l4["operators"])
                self.assertEqual(list(l4["adverb_capabilities"].keys()), ["totemo"])
                te_iru_paths = [p["id"] for p in l4["connection_rules"]["te_iru"]["paths"]]
                self.assertEqual(te_iru_paths, ["te_iru.main"])

                l7 = msgpack.unpackb(zf.read("sections/l7_lexicon.msgpack"), raw=False)
                self.assertNotIn("private_giant_lexicon", l7["semantic_sets"])
                self.assertIn("sample_subject_predicates", l7["semantic_sets"])
                self.assertEqual(l7["structural_lists"], {"formal_nouns": ["こと"]})

                l9m = msgpack.unpackb(zf.read("sections/l9_matcher.msgpack"), raw=False)
                self.assertEqual(len(l9m["rules"]), 0)
                self.assertEqual(len(l9m["relation_rules"]), 1)
                self.assertNotIn("disambiguation_pool", l9m["relation_rules"][0])

                l9e = json.loads(zf.read("sections/l9_entries.json").decode("utf-8"))
                self.assertEqual(list(l9e["entries"].keys()), ["relation.case.ga"])
                self.assertEqual(l9e["entries"]["relation.case.ga"]["related_entries"], [])
                self.assertEqual(l9e["entries"]["relation.case.ga"]["contrast_notes"], [])
                self.assertNotIn("rubrics", l9e["entries"]["relation.case.ga"])

    def test_missing_explicit_id_fails_strictly(self) -> None:
        bundle = compiler.load_source_bundle(compiler.resolve_source_files(ROOT, SAMPLE_DIR))
        policy = compiler.load_json(SAMPLE_DIR / "tiers.json")
        policy["tiers"]["free"]["l9_constructions"]["include_entry_ids"].append("entry.renamed_or_missing")
        with self.assertRaises(compiler.TierPolicyError) as ctx:
            compiler.apply_tier_policy(bundle, policy, "free")
        self.assertIn("entry.renamed_or_missing", str(ctx.exception))

        policy2 = compiler.load_json(SAMPLE_DIR / "tiers.json")
        policy2["tiers"]["free"]["l4_morphology"]["include_operators"].append("op.nonexistent")
        with self.assertRaises(compiler.TierPolicyError) as ctx2:
            compiler.apply_tier_policy(bundle, policy2, "free")
        self.assertIn("op.nonexistent", str(ctx2.exception))

    def test_limit_overflow_fails_strictly(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            out_pack = Path(tmp) / "too_big.rkpack"
            with self.assertRaises(compiler.TierPolicyError):
                compiler.main([
                    "--source-dir", str(SAMPLE_DIR),
                    "--tier-policy", str(SAMPLE_DIR / "tiers.json"),
                    "--tier", "free",
                    "--out", str(out_pack),
                    "--max-free-bytes", "64",
                ])

    def test_deterministic_output_bytes(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            p1 = Path(tmp) / "a.rkpack"
            p2 = Path(tmp) / "b.rkpack"
            args_base = [
                "--source-dir", str(SAMPLE_DIR),
                "--tier-policy", str(SAMPLE_DIR / "tiers.json"),
                "--tier", "free",
                "--generated-at", "2026-12-21T00:00:00Z",
            ]
            compiler.main([*args_base, "--out", str(p1)])
            compiler.main([*args_base, "--out", str(p2)])
            self.assertEqual(p1.read_bytes(), p2.read_bytes())


if __name__ == "__main__":
    unittest.main()
