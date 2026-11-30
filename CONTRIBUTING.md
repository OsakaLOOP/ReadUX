# Contributing to ReadUX

Thank you for your interest in contributing to ReadUX. Please review the licensing and ownership rules below before submitting a pull request.

## 1. Licensing Boundary

ReadUX separates **software source code** from **linguistic content and rules**:

- **Source code** (`crates/`, `src/` excluding `src/grammar-guide/`, `src-tauri/`, `server/`, `scripts/`) is licensed under the **Apache License, Version 2.0** ([LICENSE](LICENSE)).
- **Linguistic rules, lexicon entries, and guide content** (`configs/unidic-nlp/morphology/`, `configs/grammar/`, `crates/readux-core/resources/grammar/`, `src/grammar-guide/`, `starter.kdict`) are **All Rights Reserved** ([LICENSE-CONTENT.md](LICENSE-CONTENT.md)).
- **Third-party dictionaries and models** are excluded from both and remain under their original licenses ([THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)).

## 2. Contribution Terms

### Software Code Contributions
Under Section 5 of the Apache License 2.0, any code contribution intentionally submitted for inclusion in the software directories is licensed under the Apache License 2.0 without additional terms.

### Linguistic Rules & Content Contributions
Contributions targeting the protected content directories (`configs/unidic-nlp/morphology/`, `configs/grammar/`, `crates/readux-core/resources/grammar/`, `src/grammar-guide/`) are accepted only by prior agreement. By submitting a pull request to these directories, you represent that the submission is your original work and grant the project maintainer (OsakaLOOP) a perpetual, worldwide, non-exclusive, royalty-free, irrevocable license to use, modify, sublicense, and distribute your contribution as part of ReadUX (including future open or commercial releases).

## 3. Development & Verification Checklist

Before opening a pull request, please verify locally according to your change scope:

- Morphology config changes: `npm run morphology:check`
- Rust linguistic & core checks: `cargo test -p readux-nlp --lib` and `cargo check -p readux-core -p tauri-app`
- Frontend & backend tests: `npm run test:ui`, `npm run test:backend`, `npm run build`
