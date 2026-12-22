//! 端到端集成测试：
//! 1. 验证默认内嵌基线包 `packs/free.rkpack` 的热装载前后 L4/L7/L9 等价性与前端水合包输出；
//! 2. 使用公开最小契约夹具 `tests/fixtures/pack-schema-sample/` 验证 Python 编译 + Ed25519 签名 + Rust 验签全链路。

use readux_core::knowledge_pack::{
    active_pack_summary, active_section_digests, export_frontend_knowledge_bundle_json,
    install_knowledge_pack_bytes, install_knowledge_pack_file,
};
use readux_pack::{SignatureStatus, VerifyPolicy};
use std::path::PathBuf;
use std::process::Command;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

#[test]
fn free_pack_roundtrip_and_signed_fixture_verification() {
    let root = repo_root();
    let sample_sentence = "彼は雨の中を急いで家へ帰ってしまった。";

    // 1. 默认内嵌 packs/free.rkpack 启动后的基线快照
    let morph_before = readux_nlp::morphology_config::current();
    let lex_before_l7 = readux_nlp::lexicon::l7_lexicon_digest();
    let lex_before_l9 = readux_nlp::lexicon::l9_lexicon_digest();
    let l9_before_rev = readux_construction::construction::catalog_revision();
    let gc_before = readux_core::grammar_catalog::get("grammar.particle.ga").unwrap();

    let paths = readux_core::analysis::ResourcePaths::development(&root);
    let has_unidic = paths.cwj.is_file();
    let provider = has_unidic.then(|| {
        readux_nlp::sources::UniDicProvider::open(readux_nlp::model::Register::Cwj, &paths.cwj)
            .unwrap()
    });
    let prepared = readux_nlp::prepare::prepare_text(sample_sentence);
    let routing = readux_nlp::routing::route_text(
        &prepared.text,
        readux_nlp::routing::RegisterPolicy::default(),
    );
    let baseline_doc = provider.as_ref().map(|prov| {
        let source = prov.analyze(&prepared.text).unwrap();
        readux_construction::unify::unify(&prepared, source, routing.clone()).unwrap()
    });

    // 2. 用公开最小 Schema 夹具编译带 Ed25519 签名的样本包并验签装载
    let seed = [42u8; 32];
    let seed_hex: String = seed.iter().map(|b| format!("{b:02x}")).collect();
    let pubkey = ed25519_dalek::SigningKey::from_bytes(&seed)
        .verifying_key()
        .to_bytes();

    let tmp_dir = std::env::temp_dir().join(format!("readux-rkpack-int-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp_dir);
    std::fs::create_dir_all(&tmp_dir).unwrap();
    let sample_pack_path = tmp_dir.join("sample-free.rkpack");
    let audit_path = tmp_dir.join("audit.json");
    let key_path = tmp_dir.join("test-sign.key");
    std::fs::write(&key_path, seed_hex.as_bytes()).unwrap();
    let fixture_dir = root.join("tests/fixtures/pack-schema-sample");

    let status = Command::new("python")
        .arg("-X")
        .arg("utf8")
        .arg(root.join("scripts/build_knowledge_pack.py"))
        .arg("--source-dir")
        .arg(&fixture_dir)
        .arg("--tier-policy")
        .arg(fixture_dir.join("tiers.json"))
        .arg("--tier")
        .arg("free")
        .arg("--pack-version")
        .arg("1.0.0-test")
        .arg("--out")
        .arg(&sample_pack_path)
        .arg("--audit-out")
        .arg(&audit_path)
        .arg("--sign-key-file")
        .arg(&key_path)
        .current_dir(&root)
        .status()
        .expect("调用 build_knowledge_pack.py 失败");
    assert!(status.success(), "build_knowledge_pack.py 返回非零退出码");
    assert!(sample_pack_path.is_file());

    let signed_summary = install_knowledge_pack_file(
        &sample_pack_path,
        VerifyPolicy::TrustPublicKey(pubkey),
        "signed_fixture_test",
    )
    .expect("装载已签名夹具 .rkpack 失败");
    assert_eq!(
        signed_summary.signature_status,
        SignatureStatus::VerifiedCustomKey
    );
    assert_eq!(signed_summary.pack_id, "readux.sample.free");

    // 3. 重新装载公开基线 packs/free.rkpack，验证热切回后分析输出与摘要完全一致
    let free_bytes = readux_pack::embedded_free_pack_bytes().expect("应启用 embed-free-pack");
    let summary = install_knowledge_pack_bytes(
        free_bytes.to_vec(),
        VerifyPolicy::AllowUnsignedCustom,
        "embedded_baseline",
        None,
    )
    .expect("重装内嵌 free.rkpack 失败");
    assert_eq!(summary.pack_id, "readux.core.free");
    assert_eq!(active_pack_summary().unwrap().pack_id, "readux.core.free");

    let morph_after = readux_nlp::morphology_config::current();
    assert_eq!(
        morph_before.config.operators.len(),
        morph_after.config.operators.len()
    );
    assert_eq!(
        morph_before.config.adverb_capabilities.len(),
        morph_after.config.adverb_capabilities.len()
    );
    assert_eq!(lex_before_l7, readux_nlp::lexicon::l7_lexicon_digest());
    assert_eq!(lex_before_l9, readux_nlp::lexicon::l9_lexicon_digest());
    assert_eq!(
        l9_before_rev,
        readux_construction::construction::l9_matcher_digest()
    );
    let gc_after = readux_core::grammar_catalog::get("grammar.particle.ga").unwrap();
    assert_eq!(gc_before.concept.concept_id, gc_after.concept.concept_id);
    assert_eq!(gc_before.explanation.title, gc_after.explanation.title);

    let digests = active_section_digests();
    assert_eq!(digests.l4_morphology.len(), 64);
    assert_eq!(digests.l7_lexicon.len(), 64);
    assert_eq!(digests.l9_matcher.len(), 64);
    assert_eq!(digests.l9_entries.len(), 64);
    assert_eq!(digests.grammar_catalog.len(), 64);

    let frontend_json = export_frontend_knowledge_bundle_json().unwrap();
    let frontend_val: serde_json::Value = serde_json::from_str(&frontend_json).unwrap();
    assert_eq!(
        frontend_val["schema"],
        readux_core::knowledge_pack::FRONTEND_KNOWLEDGE_PACK_SCHEMA
    );
    assert!(frontend_val["construction_entries"]["entries"]
        .as_object()
        .is_some_and(|m| !m.is_empty()));
    assert!(frontend_val["morphology_frontend"]["operators"]
        .as_object()
        .is_some_and(|m| !m.is_empty()));

    if let (Some(prov), Some(before)) = (provider.as_ref(), baseline_doc) {
        let source = prov.analyze(&prepared.text).unwrap();
        let after = readux_construction::unify::unify(&prepared, source, routing.clone()).unwrap();
        assert_eq!(
            serde_json::to_value(&before.morphology).unwrap(),
            serde_json::to_value(&after.morphology).unwrap(),
            "热重装 free.rkpack 后 L4 活用分析输出应与启动基线一致"
        );
        assert_eq!(
            serde_json::to_value(&before.phrase).unwrap(),
            serde_json::to_value(&after.phrase).unwrap(),
            "热重装 free.rkpack 后 L7 句法分析输出应与启动基线一致"
        );
        assert_eq!(
            serde_json::to_value(&before.construction).unwrap(),
            serde_json::to_value(&after.construction).unwrap(),
            "热重装 free.rkpack 后 L9 构式分析输出应与启动基线一致"
        );
    }

    let _ = std::fs::remove_dir_all(&tmp_dir);
}
