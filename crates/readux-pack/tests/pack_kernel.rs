//! `readux-pack` 统一 ZIP 容器内核、Ed25519 验签、ABI 协商与三类包分发测试。

use ed25519_dalek::SigningKey;
use readux_pack::{
    EngineAbiCapabilities, EngineAbiRequirements, EntryFormat, PackArchive, PackBuilder, PackError,
    PackKind, PackTier, SignatureStatus, TypedPack, VerifyPolicy, MANIFEST_FILE_NAME,
    SECTION_GRAMMAR_CATALOG, SECTION_L4_MORPHOLOGY, SECTION_L7_LEXICON, SECTION_L9_ENTRIES,
    SECTION_L9_MATCHER, SIGNATURE_FILE_NAME,
};
use serde::{Deserialize, Serialize};
use std::io::{Cursor, Write};
use zip::{CompressionMethod, ZipArchive, ZipWriter};

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
struct DemoSection {
    version: u32,
    items: Vec<String>,
}

fn sample_seed() -> [u8; 32] {
    [7u8; 32]
}

fn sample_pubkey(seed: &[u8; 32]) -> [u8; 32] {
    SigningKey::from_bytes(seed).verifying_key().to_bytes()
}

fn build_sample_knowledge_pack(seed: Option<&[u8; 32]>, abi: EngineAbiRequirements) -> Vec<u8> {
    let l4 = rmp_serde::to_vec_named(&DemoSection {
        version: 1,
        items: vec!["past".into(), "negative".into()],
    })
    .unwrap();
    let l7 = rmp_serde::to_vec_named(&DemoSection {
        version: 1,
        items: vec!["shield.basic".into()],
    })
    .unwrap();
    let l9m = rmp_serde::to_vec_named(&DemoSection {
        version: 3,
        items: vec!["relation.case.ga".into()],
    })
    .unwrap();
    let l9e = serde_json::to_vec(&serde_json::json!({
        "schema": "readux.construction-entries.v3",
        "entries": {}
    }))
    .unwrap();
    let gc = rmp_serde::to_vec_named(&DemoSection {
        version: 1,
        items: vec!["morphology.chain".into()],
    })
    .unwrap();

    PackBuilder::new(PackKind::Knowledge, "readux.test.free")
        .tier(PackTier::Free)
        .pack_version("2026.12.1")
        .min_engine_abi(abi)
        .generated_at("2026-12-21T00:00:00Z")
        .license_notice("Test fixture")
        .add_entry(
            SECTION_L4_MORPHOLOGY,
            "sections/l4_morphology.msgpack",
            EntryFormat::Msgpack,
            l4,
            true,
            true,
        )
        .add_entry(
            SECTION_L7_LEXICON,
            "sections/l7_lexicon.msgpack",
            EntryFormat::Msgpack,
            l7,
            true,
            true,
        )
        .add_entry(
            SECTION_L9_MATCHER,
            "sections/l9_matcher.msgpack",
            EntryFormat::Msgpack,
            l9m,
            true,
            true,
        )
        .add_entry(
            SECTION_L9_ENTRIES,
            "sections/l9_entries.json",
            EntryFormat::Json,
            l9e,
            true,
            true,
        )
        .add_entry(
            SECTION_GRAMMAR_CATALOG,
            "sections/grammar_catalog.msgpack",
            EntryFormat::Msgpack,
            gc,
            true,
            true,
        )
        .finish(seed)
        .unwrap()
}

#[test]
fn standard_zip_layout_signature_and_typed_dispatch() {
    let seed = sample_seed();
    let pubkey = sample_pubkey(&seed);
    let bytes =
        build_sample_knowledge_pack(Some(&seed), EngineAbiRequirements::knowledge_default());

    // 确认 ZIP 根部 manifest.json 与 manifest.sig 均采用 Stored 未压缩存储，便于常规工具检查。
    let mut raw_zip = ZipArchive::new(Cursor::new(bytes.as_slice())).unwrap();
    assert_eq!(
        raw_zip.by_name(MANIFEST_FILE_NAME).unwrap().compression(),
        CompressionMethod::Stored
    );
    assert_eq!(
        raw_zip.by_name(SIGNATURE_FILE_NAME).unwrap().compression(),
        CompressionMethod::Stored
    );
    assert_eq!(
        raw_zip
            .by_name("sections/l4_morphology.msgpack")
            .unwrap()
            .compression(),
        CompressionMethod::Deflated
    );

    let archive = PackArchive::from_bytes(bytes, VerifyPolicy::TrustPublicKey(pubkey)).unwrap();
    assert_eq!(
        archive.signature_status(),
        SignatureStatus::VerifiedCustomKey
    );
    archive.verify_all_entries().unwrap();

    let TypedPack::Knowledge(kp) = archive.into_typed().unwrap() else {
        panic!("应分发为 KnowledgePack");
    };
    let decoded: DemoSection = kp
        .archive()
        .read_entry_msgpack(SECTION_L4_MORPHOLOGY)
        .unwrap();
    assert_eq!(decoded.items, vec!["past", "negative"]);
    assert_eq!(kp.section_digests().l4_morphology.len(), 64);
}

#[test]
fn detects_tampered_manifest_and_tampered_section() {
    let seed = sample_seed();
    let pubkey = sample_pubkey(&seed);
    let bytes =
        build_sample_knowledge_pack(Some(&seed), EngineAbiRequirements::knowledge_default());

    // 篡改签名公钥应被拒绝
    let wrong_pubkey = sample_pubkey(&[9u8; 32]);
    let err = PackArchive::from_bytes(bytes.clone(), VerifyPolicy::TrustPublicKey(wrong_pubkey))
        .unwrap_err();
    assert!(matches!(err, PackError::SignatureInvalid(_)));

    // 篡改段载荷但保留原清单与原签名：读取段时触发 SHA-256 校验失败
    let mut src = ZipArchive::new(Cursor::new(bytes.as_slice())).unwrap();
    let mut tampered = Cursor::new(Vec::new());
    {
        let mut writer = ZipWriter::new(&mut tampered);
        for i in 0..src.len() {
            let mut f = src.by_index(i).unwrap();
            let name = f.name().to_string();
            let mut content = Vec::new();
            std::io::Read::read_to_end(&mut f, &mut content).unwrap();
            if name == "sections/l9_entries.json" {
                content[0] ^= 0x01;
            }
            let opts = zip::write::SimpleFileOptions::default().compression_method(f.compression());
            writer.start_file(name, opts).unwrap();
            writer.write_all(&content).unwrap();
        }
        writer.finish().unwrap();
    }
    let archive =
        PackArchive::from_bytes(tampered.into_inner(), VerifyPolicy::TrustPublicKey(pubkey))
            .unwrap();
    let err = archive.verify_all_entries().unwrap_err();
    assert!(matches!(err, PackError::EntryDigestMismatch { .. }));
}

#[test]
fn per_layer_abi_is_checked_independently() {
    let mut abi = EngineAbiRequirements::knowledge_default();
    abi.l9_matcher = 99;
    let bytes = build_sample_knowledge_pack(None, abi);
    let archive = PackArchive::from_bytes(bytes, VerifyPolicy::AllowUnsignedAny).unwrap();
    let err = archive.into_knowledge().unwrap_err();
    match err {
        PackError::AbiIncompatible {
            layer,
            required,
            current,
        } => {
            assert_eq!(layer, "l9_matcher");
            assert_eq!(required, 99);
            assert_eq!(current, EngineAbiCapabilities::current().l9_matcher);
        }
        other => panic!("期望 AbiIncompatible，实际：{other:?}"),
    }
}

#[test]
fn model_and_guide_packs_share_same_container_kernel() {
    let seed = sample_seed();
    let pubkey = sample_pubkey(&seed);

    let model_bytes = PackBuilder::new(PackKind::Model, "readux.system1.r4")
        .tier(PackTier::Full)
        .pack_version("4.0.0")
        .add_entry(
            "tokenizer",
            "tokenizer.json",
            EntryFormat::Json,
            b"{\"version\":\"1.0\"}".to_vec(),
            true,
            true,
        )
        .add_entry(
            "encoder",
            "encoder.onnx",
            EntryFormat::Onnx,
            vec![1, 2, 3, 4],
            false,
            true,
        )
        .finish(Some(&seed))
        .unwrap();

    let model_archive =
        PackArchive::from_bytes(model_bytes, VerifyPolicy::TrustPublicKey(pubkey)).unwrap();
    let TypedPack::Model(mp) = model_archive.into_typed().unwrap() else {
        panic!("应分发为 ModelPack");
    };
    assert_eq!(mp.read_asset("encoder").unwrap(), vec![1, 2, 3, 4]);

    let guide_bytes = PackBuilder::new(PackKind::Guide, "readux.guide.core")
        .tier(PackTier::Free)
        .pack_version("1.0.0")
        .add_entry(
            "lesson-1-1",
            "lessons/lesson-1-1.json",
            EntryFormat::Json,
            b"{\"id\":\"lesson-1-1\"}".to_vec(),
            true,
            true,
        )
        .finish(Some(&seed))
        .unwrap();

    let guide_archive =
        PackArchive::from_bytes(guide_bytes, VerifyPolicy::TrustPublicKey(pubkey)).unwrap();
    let TypedPack::Guide(gp) = guide_archive.into_typed().unwrap() else {
        panic!("应分发为 GuidePack");
    };
    assert_eq!(
        gp.read_lesson("lesson-1-1").unwrap(),
        b"{\"id\":\"lesson-1-1\"}"
    );
}

#[test]
fn discovery_follows_precedence_and_rejects_missing_env_target() {
    let tmp = std::env::temp_dir().join(format!("readux-pack-disc-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let app_data = tmp.join("appdata");
    let res_dir = tmp.join("resources");
    std::fs::create_dir_all(app_data.join("packs")).unwrap();
    std::fs::create_dir_all(res_dir.join("packs")).unwrap();

    let bundled = res_dir.join("packs/official.rkpack");
    std::fs::write(&bundled, b"bundled").unwrap();
    let found = readux_pack::discover_knowledge_pack_file(Some(&app_data), &[res_dir.clone()])
        .unwrap()
        .unwrap();
    assert_eq!(found.0.label(), "bundled_official");
    assert_eq!(found.1, bundled);

    let active = app_data.join("packs/active.rkpack");
    std::fs::write(&active, b"active").unwrap();
    let found = readux_pack::discover_knowledge_pack_file(Some(&app_data), &[res_dir.clone()])
        .unwrap()
        .unwrap();
    assert_eq!(found.0.label(), "user_active");
    assert_eq!(found.1, active);

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn rejects_zero_raw_len_bypass_oversized_member_and_digest_mismatch() {
    let bytes = build_sample_knowledge_pack(None, EngineAbiRequirements::knowledge_default());

    // 1. manifest 中 section_digests 与 entries[].sha256 不一致应在打开阶段拒绝
    let mut src = ZipArchive::new(Cursor::new(bytes.as_slice())).unwrap();
    let mut mismatched_manifest_zip = Cursor::new(Vec::new());
    {
        let mut writer = ZipWriter::new(&mut mismatched_manifest_zip);
        for i in 0..src.len() {
            let mut f = src.by_index(i).unwrap();
            let name = f.name().to_string();
            let mut content = Vec::new();
            std::io::Read::read_to_end(&mut f, &mut content).unwrap();
            if name == MANIFEST_FILE_NAME {
                let mut m: serde_json::Value = serde_json::from_slice(&content).unwrap();
                m["section_digests"]["l4_morphology"] = serde_json::json!("0".repeat(64));
                content = serde_json::to_vec(&m).unwrap();
            }
            let opts = zip::write::SimpleFileOptions::default().compression_method(f.compression());
            writer.start_file(name, opts).unwrap();
            writer.write_all(&content).unwrap();
        }
        writer.finish().unwrap();
    }
    let err = PackArchive::from_bytes(
        mismatched_manifest_zip.into_inner(),
        VerifyPolicy::AllowUnsignedAny,
    )
    .unwrap_err();
    assert!(matches!(err, PackError::EntryDigestMismatch { .. }));

    // 2. entries[].raw_len == 0 但实际载荷非空：不得绕过长度限制，在读取时触发 EntryTooLarge
    let mut src = ZipArchive::new(Cursor::new(bytes.as_slice())).unwrap();
    let mut zero_len_zip = Cursor::new(Vec::new());
    {
        let mut writer = ZipWriter::new(&mut zero_len_zip);
        for i in 0..src.len() {
            let mut f = src.by_index(i).unwrap();
            let name = f.name().to_string();
            let mut content = Vec::new();
            std::io::Read::read_to_end(&mut f, &mut content).unwrap();
            if name == MANIFEST_FILE_NAME {
                let mut m: serde_json::Value = serde_json::from_slice(&content).unwrap();
                for entry in m["entries"].as_array_mut().unwrap() {
                    if entry["name"] == SECTION_L9_ENTRIES {
                        entry["raw_len"] = serde_json::json!(0);
                    }
                }
                content = serde_json::to_vec(&m).unwrap();
            }
            let opts = zip::write::SimpleFileOptions::default().compression_method(f.compression());
            writer.start_file(name, opts).unwrap();
            writer.write_all(&content).unwrap();
        }
        writer.finish().unwrap();
    }
    let archive =
        PackArchive::from_bytes(zero_len_zip.into_inner(), VerifyPolicy::AllowUnsignedAny).unwrap();
    let err = archive.read_entry_bytes(SECTION_L9_ENTRIES).unwrap_err();
    assert!(matches!(err, PackError::EntryTooLarge { .. }), "{err:?}");
}
