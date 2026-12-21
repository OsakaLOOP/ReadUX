# Contributing to ReadUX

Thank you for your interest in contributing to ReadUX. Please review the licensing and ownership boundaries below before submitting a pull request.

## 1. Licensing Boundary

ReadUX separates **open-source software** from **compiled linguistic knowledge packs**:

- **Source code & test fixtures** (`crates/`, `src/`, `src-tauri/`, `server/`, `scripts/`, `tests/fixtures/`) are licensed under the **Apache License, Version 2.0** ([LICENSE](LICENSE)).
- **Compiled linguistic knowledge packs & starter lexicon** (`packs/free.rkpack`, `starter.kdict`, and externally distributed official `.rkpack`/`.rmpack`/`.rgpack` bundles) are **All Rights Reserved** ([LICENSE-CONTENT.md](LICENSE-CONTENT.md)).
- **Third-party dictionaries and models** are excluded from both and remain under their original licenses ([THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)).

## 2. Contribution Terms

### Software Code Contributions
Under Section 5 of the Apache License 2.0, any code contribution intentionally submitted for inclusion in the software directories is licensed under the Apache License 2.0 without additional terms.

### Custom Knowledge Packs
You can use `scripts/build_knowledge_pack.py` and the synthetic schema sample under `tests/fixtures/pack-schema-sample/` to build and load your own custom `.rkpack` files (`tier = "custom"`) via `READUX_KNOWLEDGE_PACK`. See [docs/pack_format.md](docs/pack_format.md) for the container specification.

## 3. Development & Verification Checklist

Before opening a pull request, please verify locally according to your change scope:

- Knowledge pack compiler & schema contract: `npm run pack:check`
- Rust linguistic, pack & core checks: `npm run check:rust`
- Frontend & backend checks: `npm run check:fast` and `npm run build`
- WebAssembly parity (when touching shared Rust crates or WASM): `npm run wasm:build && npm run wasm:verify`
