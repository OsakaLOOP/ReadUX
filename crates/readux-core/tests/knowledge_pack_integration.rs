//! 端到端集成测试：Python 编译带 Ed25519 签名的全量 `.rkpack` → Rust 验签解包热装载 →
//! 验证 L4/L7/L9 分析结果与改造前默认编译期配置完全一致，并核验分段摘要与前端水合包输出。

use readux_core::knowledge_pack::{
    active_pack_summary, active_section_digests, export_frontend_knowledge_bundle_json,
    install_knowledge_pack_file,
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
fn full_rkpack_roundtrip_matches_default_analysis_and_verifies_signature() {
    let root = repo_root();
    let sample_sentence = "彼は雨の中を急いで家へ帰ってしまったらしい。";

    // 1. 装载前基线快照（当前内置/开发态默认规则）
    let morph_before = readux_nlp::morphology_config::current();
    let lex_before_l7 = readux_nlp::lexicon::l7_lexicon_digest();
    let lex_before_l9 = readux_nlp::lexicon::l9_lexicon_digest();
    let l9_before_rev = readux_construction::construction::catalog_revision();
    let gc_before = readux_core::grammar_catalog::get("morphology.chain").unwrap();

    // 使用内置构造的最小 ProviderToken / UniDic 校验（不强依赖外部大 .dic，若存在则进一步跑完整分析）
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

    // 2. 调用通用编译器从当前全量源编译标准 ZIP `.rkpack` 并使用测试 Ed25519 密钥签名
    let seed = [42u8; 32];
    let seed_hex: String = seed.iter().map(|b| format!("{b:02x}")).collect();
    let pubkey = ed25519_dalek::SigningKey::from_bytes(&seed)
        .verifying_key()
        .to_bytes();

    let tmp_dir = std::env::temp_dir().join(format!("readux-rkpack-int-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp_dir);
    std::fs::create_dir_all(&tmp_dir).unwrap();
    let pack_path = tmp_dir.join("full.rkpack");
    let audit_path = tmp_dir.join("audit.json");

    let status = Command::new("python")
        .arg("-X")
        .arg("utf8")
        .arg(root.join("scripts/build_knowledge_pack.py"))
        .arg("--tier")
        .arg("full")
        .arg("--pack-version")
        .arg("1.0.0-test")
        .arg("--out")
        .arg(&pack_path)
        .arg("--audit-out")
        .arg(&audit_path)
        .arg("--sign-key-hex")
        .arg(&seed_hex)
        .current_dir(&root)
        .status()
        .expect("调用 build_knowledge_pack.py 失败");
    assert!(status.success(), "build_knowledge_pack.py 返回非零退出码");
    assert!(pack_path.is_file());

    // 3. Rust 侧按指定公钥验签并装载 `.rkpack`
    let summary = install_knowledge_pack_file(
        &pack_path,
        VerifyPolicy::TrustPublicKey(pubkey),
        "integration_test",
    )
    .expect("装载全量 .rkpack 失败");
    assert_eq!(summary.signature_status, SignatureStatus::VerifiedCustomKey);
    assert_eq!(summary.pack_id, "readux.core.full");
    assert_eq!(active_pack_summary().unwrap().pack_id, "readux.core.full");

    // 4. 校验各层规则均已由 .rkpack 热装且核心计数/摘要保持等价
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
    let gc_after = readux_core::grammar_catalog::get("morphology.chain").unwrap();
    assert_eq!(gc_before.concept.concept_id, gc_after.concept.concept_id);
    assert_eq!(gc_before.explanation.title, gc_after.explanation.title);

    // 5. 校验分段摘要与前端水合包均完整可用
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
    assert!(frontend_val["grammar_frontend"]["particles"]["entries"]
        .as_array()
        .is_some_and(|a| !a.is_empty()));

    // 6. 若本机已准备 UniDic CWJ，则验证装载 .rkpack 前后单句 L4/L7/L9 分析结果完全一致
    if let (Some(prov), Some(before)) = (provider.as_ref(), baseline_doc) {
        let source = prov.analyze(&prepared.text).unwrap();
        let after = readux_construction::unify::unify(&prepared, source, routing.clone()).unwrap();
        assert_eq!(
            serde_json::to_value(&before.morphology).unwrap(),
            serde_json::to_value(&after.morphology).unwrap(),
            "装载全量 .rkpack 后 L4 活用分析输出必须与改造前完全一致"
        );
        assert_eq!(
            serde_json::to_value(&before.phrase).unwrap(),
            serde_json::to_value(&after.phrase).unwrap(),
            "装载全量 .rkpack 后 L7 句法分析输出必须与改造前完全一致"
        );
        assert_eq!(
            serde_json::to_value(&before.construction).unwrap(),
            serde_json::to_value(&after.construction).unwrap(),
            "装载全量 .rkpack 后 L9 构式分析输出必须与改造前完全一致"
        );
    }

    let _ = std::fs::remove_dir_all(&tmp_dir);
}
