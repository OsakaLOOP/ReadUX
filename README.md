<div align="center">

# ReadUX

### *Reading, brought back to where it belongs.*

A redux of the Japanese reader—integrating ahead-of-time multi-layer linguistic analysis, structured dictionary lookup, and syntax visualization in a single workspace.

[![English](https://img.shields.io/badge/lang-English-1f6feb.svg)](README.md)
[![简体中文](https://img.shields.io/badge/lang-%E7%AE%80%E4%BD%93%E4%B8%AD%E6%96%87-d97706.svg)](README.zh-CN.md)
[![CI](https://github.com/OsakaLOOP/ReadUX/actions/workflows/ci.yml/badge.svg)](https://github.com/OsakaLOOP/ReadUX/actions/workflows/ci.yml)
[![Rust](https://img.shields.io/badge/Rust-Workspace-000000.svg?logo=rust)](Cargo.toml)
[![Tauri 2](https://img.shields.io/badge/Tauri-2.0-24C8DB.svg?logo=tauri&logoColor=white)](src-tauri/tauri.conf.json)
[![Vue 3](https://img.shields.io/badge/Vue-3.5-4FC08D.svg?logo=vue.js&logoColor=white)](package.json)
[![WebAssembly](https://img.shields.io/badge/WebAssembly-readux--wasm-654FF0.svg?logo=webassembly&logoColor=white)](crates/readux-wasm/Cargo.toml)
[![Code License: Apache-2.0](https://img.shields.io/badge/Code-Apache--2.0-blue.svg)](LICENSE)
[![Content: All Rights Reserved](https://img.shields.io/badge/Rules%20%26%20Entries-All%20Rights%20Reserved-red.svg)](LICENSE-CONTENT.md)

</div>

---

## Overview

Japanese prose lacks whitespace word delimiters and combines agglutinative inflection chains, okurigana alternation, inline furigana (`<ruby>`), and multi-level nested clauses. Conventional pop-up readers rely on manual text selection and evaluate lookups per click.

**ReadUX** moves linguistic analysis and indexing ahead of reading. Upon EPUB or text import, the core engine tokenizes, aligns, inflects, and caches structured linguistic data—combining **UniDic (via Vibrato)**, **GiNZA** Universal Dependencies, a finite-state morphology machine, and multi-dictionary indexes—so interactive lookup and grammatical inspection read directly from cached results without re-running analysis on click.

---

## Linguistic Methodology & Grammar Framework

ReadUX integrates three complementary Japanese grammatical frameworks within a single coordinate-aligned pipeline:

| Framework | Role in ReadUX | Implementation Basis |
| --- | --- | --- |
| **School Grammar (*Gakkō Bunpō*)** | Supplies lexical part-of-speech taxonomy, conjugation types (*katsuyōkei*), conjugation forms, and agglutinative attachment conditions (e.g., *onbin* euphonic rules and *bunsetsu* boundaries). | Formalized as a finite-state morphology machine ([`morphology_machine/`](crates/readux-nlp/src/morphology_machine/mod.rs)) driven by declarative rules ([`configs/unidic-nlp/morphology/source/`](configs/unidic-nlp/morphology/source/README.md); 157 operators, 95 rule groups, 474 paths). |
| **Universal Dependencies (UD / GiNZA)** | Resolves cross-bunsetsu dependencies, compound word boundaries, quote scopes, named entities (ENE), and syntactic relations (`nsubj`, `obj`, `obl`, `advcl`, `acl`, `nmod`, `aux`, `cop`, `mark`) beyond local lexical windows. | Integrated via `SourceAlignmentIndex` ([`source_alignment.rs`](crates/readux-nlp/src/source_alignment.rs)) to supply directional syntactic context to the morphology machine and construct the L7 phrase/clause graph ([`phrase/`](crates/readux-nlp/src/phrase/mod.rs)). |
| **Pedagogical Grammar (*Kyōiku Bunpō*)** | Organizes functional meanings, usage distinctions, learner-facing explanations, and registered constructions (e.g., voice, desire, evidentials, compound particles, and correlative frames). | Mapped from operator `concept` IDs and built-in particle/auxiliary entries ([`configs/grammar/`](configs/grammar), [`resources/grammar/`](crates/readux-core/resources/grammar)), and extended in planned L8/L9 modules to classify coarse UD relations into pedagogical categories. |

**Design Principles**:
1. **Structural conditions linked to functional explanations**: Inflection chains and syntactic boundaries are resolved from morphological features and UD dependency context, then mapped to concise learner explanations.
2. **Unified character coordinate mapping**: Original text, `<ruby>`-stripped normalized text, UniDic morphemes, and GiNZA tokens share aligned character spans so text capsules, dictionary targets, and syntax graphs reference identical boundaries.

---

## Core Capabilities & Functional Scope

### 1. Multi-Layer Linguistic Pipeline (`L1–L10`)

- **Lexical Input & Ruby Alignment (`L1–L3`, Implemented)**: Dual-register UniDic tokenization (CWJ written / CSJ spoken via Vibrato), *kyūjitai* normalization, and `<ruby>`-safe coordinate alignment.
- **Morphology State Machine (`L4–L6`, Implemented)**: Resolution of productive inflection chains, auxiliary verb recursion, colloquial contractions, and concept-linked explanations.
- **Foundational Syntax & Graph Projection (`L7`, Implemented)**: Syntactic *bunsetsu*, quote scopes, logical sentences, clause hierarchy, closed noun phrases, coordination, and base case roles—projected into the main reader via capsule highlights, focus arcs, and D3/SVG structure diagrams.
- **Refined Relations & Constructions (`L8–L9`, Planned)**:
  - **L8**: Sub-classification of coarse UD tags (`obl`, `nmod`, `advcl`, `acl`), ordered particle-stack decomposition (e.g., `とだけは`, `なんかとは`), contextual relation explanations, and rule-based implicit subject (zero-anaphora) inference.
  - **L9**: Anchor-indexed matching across six construction classes (compound case particles, formal-noun connectives, modal predicates, non-continuous correlative frames, discourse framing, and case collocations) with `ClauseFoldingHint` for clause-tray compaction.
- **Contextual Disambiguation (`L10`, Planned)**: Context-aware selection for polysemous particles, constructions, dictionary senses, and continuous dialogue speaker tracking.

### 2. Dictionary Lookup & Study Workspace

- **Structured Dictionary Adapters (Implemented)**: Built-in adapters for *Daijirin*, *Shogakukan*, *Crown*, and generic `.kdict` bundles, supported by a memory-resident Layer-1 `ExactExistenceIndex`, multi-granularity targets (whole-word and inner sub-words), and Zstd tiered caching (`cache_v2`).
- **Interactive Grammar Guide (Implemented)**: Three built-in lessons reusing reader capsules, conjugation trees, and syntax diagrams.
- **Reader Environment (Implemented & Planned)**:
  - **Implemented**: Bookshelf management (`library.sqlite`), EPUB and Markdown import, incremental unit scheduling, full-text search, e-ink display mode, virtualized scrolling, and typography controls.
  - **Planned**: Native `vertical-rl` vertical writing and CSS Multi-Column pagination sharing a common `RichDocumentAST`.

### 3. User State, Assistant, Diagnostics & AST Extensions (`P7–P9` & Roadmap)

- **`P7` User State, Collections & Export (Core Implemented / Expanding)**: Isolated `reader-state.sqlite` persistence for reading offset, word exposure counts, familiarity status, text selections, notes, and JSON export; planned expansion to bi-directional **Anki** synchronization (`AnkiConnect` / `.apkg` export) and cross-device sync.
- **`P8` Contextual Dictionary Assistant (`L10` / LLM, Planned)**: Optional assistant using query targets and dictionary entries to highlight context-relevant senses and answer single-sentence grammar questions without blocking local lookups.
- **`P9` Quality Regression & Performance Diagnostics (Scaffolding Present / On Demand)**: Side-by-side output comparison across rule/pipeline revisions (`crates/readux-quality-audit`) and end-to-end latency/memory benchmarking.
- **Planned AST-Based Reading Features**:
  - **Syntactic Telescoping**: Collapsing subordinate clauses in place to expose the main clause predicate–argument skeleton.
  - **First-Ruby Memory & Book Lore Glossary**: Propagating author-supplied `<ruby>` readings from first occurrence across the book and aggregating character/proper-noun cards.
  - **In-Book Syntactic Concordancer & Chapter `i+1` Briefing**: Lemma + case-frame collocation queries across analyzed books and per-chapter vocabulary/construction previews.
  - **Transitivity & Compound Verb Matrix**: Pairing intransitive/transitive verbs and displaying schematic meanings for compound-verb second components.

---

## Performance Summary

End-to-end throughput and latency across the three major stages of the pipeline (measured on RTX 3050 Laptop 4 GiB / Colab L4 for GiNZA BERT-large FP16, and release `readux-nlp` across single-book and 10-book cross-genre samples; a typical 100,000-character novel corresponds to ~130 units and ~61,400 GiNZA tokens):

| Pipeline Stage & Metric | Measured Performance |
| --- | --- |
| **Analysis unit size** | ~**768 chars / unit** (`DocumentPlan` chunking; ~770–830 chars avg across test books) |
| **1. GiNZA GPU inference (`ja_ginza_bert_large`, FP16)** | • **Local laptop GPU (RTX 3050 4 GiB, 6-worker overlap)**: **2,019–2,847 tok/s** (~22–30 s per 100k-char book; `~989–1,042 MiB` PyTorch peak VRAM; output matches FP32)<br/>• **Cloud batch GPU (Colab L4)**: **~25,000 tok/s** (~**12–20 ms / unit**, ~2.5 s per 100k-char book) |
| **2. Rust post-processing (`readux-nlp`: UniDic + L4/L7 + dictionary targets)** | • **Single unit**: **~107–174 ms / unit** (cold median P50) · **~7 ms / unit** (warm dictionary target build)<br/>• **Full book**: **5,432–9,272 chars/s** (~**11–18 s** per 100k-char book) · **~0.2 s** to reopen 10 cached units (`45,111 chars/s`) |
| **3. In-app interactive lookup (`query_lookup_document`)** | **~8.1 ms** (cold query) · **0.33 ms** (warm cache hit) |
| **Disk cache (`cache-v2.sqlite`, Zstd)** | **~1.9–2.5 MB per 10 units** (~**25–33 MB** per 100k-char book; 10 books × 10 units = `25.24 MB` total) |
| **Resident memory footprint** | **~20–28 MB** shared dictionary index & LRU (`ExactExistenceIndex` + `CompactMetaCache`); **~1.0 GiB** GPU VRAM only while local GiNZA FP16 is active |

---

## Architecture Overview

ReadUX shares a unified Rust linguistic core across the **desktop application (Tauri 2)** and the **official Web/WASM runtime (`readux-wasm`)**:

```mermaid
flowchart LR
    UI["Vue 3 + D3/SVG Reader UI"] --> Service["Unified Service Contract (reader.ts / nlp.ts)"]
    Service -->|Desktop| Tauri["Tauri 2 Host (src-tauri)"]
    Service -->|Browser| WasmDriver["WebWasmCloudDriver + Worker"]

    Tauri --> Core["readux-core (Sessions, SQLite, Cache v2, .kdict)"]
    Core --> NLP["readux-nlp (L1–L9 Pure Rust Pipeline)"]
    Core --> Ginza["GiNZA Python Provider (Optional / Local)"]

    WasmDriver --> Wasm["readux-wasm (readux-nlp + EPUB + .kdict Adapters)"]
    WasmDriver --> LocalWeb["Browser OPFS & IndexedDB (BYOB / BYOD)"]
    WasmDriver -.-> Server["Control Plane (server/ — Sync & Batch Queue)"]
```

### Workspace Layout

| Path | Role |
| --- | --- |
| [`crates/readux-nlp`](crates/readux-nlp) | Pure Rust linguistic pipeline: text preparation, UniDic/Vibrato tokenization, GiNZA alignment, modular L4 morphology FSM (`morphology_machine/`), L7 phrase/clause graph (`phrase/`), L9 explanation catalog (`construction/`, `construction_relations/`), and unification. |
| [`crates/readux-core`](crates/readux-core) | Core engine: EPUB/Markdown import, `DocumentPlan` & `DocumentSession`, `cache_v2` Zstd cache, `ExactExistenceIndex`, shared `DictionaryLookupBackend` with SQLite/`.kdict` adapters (`dictionary/{targets,lookup,kdict}/`), SQLite library/state, and `readux-nlp` CLI. |
| [`crates/readux-wasm`](crates/readux-wasm) | WebAssembly (`wasm32-unknown-unknown`) target exposing shared analysis, paragraph `SHA-256`/`SimHash` fingerprinting, and OPFS `.kdict` lookup to Web Workers. |
| [`crates/readux-quality-audit`](crates/readux-quality-audit) | Regression comparison and benchmarking crate (excluded from default workspace build; scoped under `P9`). |
| [`src-tauri`](src-tauri) | Tauri 2 desktop host, command registration, `ReaderEngine`, and portable/installer resource bundling. |
| [`src`](src) | Vue 3 + TypeScript frontend: bookshelf, scroll & paged readers (`composables/reader/{scroll,paged}/`, `ReaderExplanationDock`), unified syntax SVG layer (`SyntaxOverlaySvg`, `reader/syntax/overlayLayout/`), Web/WASM driver (`services/webWasm/`), L7 inspector (`l7-inspector.html`), D3 graphs, and grammar guide. |
| [`server`](server) | Node.js control-plane prototype for auth verification, incremental state sync, and deduplicated batch inference tickets. |
| [`configs`](configs) | Declarative morphology source rules (`configs/unidic-nlp/morphology/source/`), compiled `morphology.json`, and built-in grammar entries. |
| [`scripts`](scripts) | Resource setup, morphology/grammar compilers, static library/EdgeOne builders, verification, and packaging scripts. |

### Desktop & Static Web Distribution Model

- **Desktop Full & Lite (`~35 MB` Planned)**: Full mode supports local UniDic and optional local Python/GiNZA execution; planned Desktop Lite omits the local Python/CUDA stack.
- **Official Static Web (EdgeOne + `readux-wasm`, BYOB + BYOD)**: Users load their own EPUB/TXT files and `.kdict` dictionaries into browser **OPFS** (with open-source dictionary fallback). Layout-stripped paragraph `SHA-256` keys match pre-analyzed annotations without hosting copyrighted book text on CDN, while `SimHash` detects similar pre-analyzed editions.

---

## Roadmap Status

ReadUX tracks desktop integration milestones (`P0–P10` in [docs/TODO.md](docs/TODO.md)) alongside the four-phase product roadmap ([docs/language_analysis_and_product_roadmap.md](docs/language_analysis_and_product_roadmap.md)):

| Phase / Track | Scope | Status |
| --- | --- | --- |
| **`P0–P7` Core Baseline** | Unified protocol, GiNZA provider, alignment, incremental document session, L4 morphology, multi-dictionary matrix, library/EPUB import, reader, and `reader-state.sqlite` | **Implemented** |
| **L7 & Perf Optimization** | L7 syntactic phrases/clauses integrated into main reader (`src/reader/syntax/`), `cache_v2` Zstd cache, exact micro-index, multi-core session scheduling, and Colab batch pre-analysis | **Implemented** |
| **Phase 0.5 (Consolidation)** | `readux-wasm` / `server/` test consolidation, corpus-wide L7 boundary cleanup, virtualized row-height resync, and narrow-screen explanation drawer updates | **In Progress** |
| **Phase 1 (`L8` + Telescoping)** | `case_dep.rs` (refined UD relations, particle stacks, implicit subjects), Syntactic Telescoping, First-Ruby Memory & Lore Glossary | **Planned** |
| **Phase 2 (`L9` + `.rkpack`)** | `pattern.rs` 4-stage construction matcher, `ClauseFoldingHint`, 150–250 C1–C6 constructions, and signed `.rkpack` bundles | **Planned** |
| **Phase 3 (Reader + Anki)** | `vertical-rl` vertical reading & CSS Columns pagination, In-Book Concordancer, transitivity/compound verb matrix, `i+1` briefing, and bi-directional Anki sync | **Planned** |
| **Phase 4 (`P8`, Lite & Cloud)** | Web/WASM manual selection & pre-analyzed shard integration, Desktop Lite, `P8` contextual LLM disambiguation, external OAuth/storage/Colab/GPU streaming integration | **Planned** |
| **`P9` Quality & Diagnostics** | Dual-side regression comparison runner & UI (`readux-quality-audit`) and end-to-end performance benchmarking | **Deferred / On Demand** |

---

## Getting Started

### Prerequisites

- **Rust** (`stable`), **Node.js** `20+`, **Python** `3.11+`, and Tauri 2 platform toolchains (Windows: MSVC + WebView2; Linux: `libwebkit2gtk-4.1-dev` etc.).
- **[GitHub CLI (`gh`)](https://cli.github.com/)** authenticated with access to this repository (`gh auth login`) to fetch prebuilt UniDic Vibrato dictionaries from Release `resources-v1`.

### Setup & Resource Preparation

```bash
# 1. Clone the repository
git clone https://github.com/OsakaLOOP/ReadUX.git
cd ReadUX

# 2. Install frontend dependencies
npm ci

# 3. Download prebuilt UniDic CWJ/CSJ Vibrato dictionaries (from release resources-v1)
npm run setup:dev

# Optional: create experiments/ginza311 venv with GiNZA (for full-sentence UD/clause analysis)
python -X utf8 scripts/setup_dev_resources.py --with-ginza
```

### Developing & Debugging by Module

- **`readux-nlp` (morphological & syntactic pipeline)**:
  ```bash
  npm run morphology:check
  cargo test -p readux-nlp --lib
  ```
- **`readux-core` & `readux-nlp` CLI (analysis engine, dictionary lookup, EPUB, stdio service)**:
  ```bash
  cargo test -p readux-core --lib
  cargo run -p readux-core --bin readux-nlp -- inspect cwj "七日は警察署へ向かった。"
  cargo run -p readux-core --bin readux-nlp -- stdio
  ```
- **`readux-wasm` & Web backend**:
  ```bash
  npm run wasm:build
  npm run test:backend
  npm run web:dev
  ```
- **`tauri-app` (desktop application)**:
  ```bash
  # Windows (includes target/ cache size guard)
  npm run dev

  # Cross-platform Tauri dev
  npm run dev:tauri
  ```
- **Frontend UI & L7 Inspector**:
  ```bash
  npm run test:ui
  npm run l7:dev
  ```

Windows portable builds are generated via `npm run insider` (`packages/ReadUX-insider-portable-win64.zip`).

---

## Documentation

- [Documentation Index](docs/README.md) — Central map of active architecture, language analysis, and module specifications.
- [Agent Workspace Guide](AGENTS.md) — Context-control boundaries, quick commands, code conventions, and commit discipline.
- [Development Guide](docs/development.md) — Environment paths, CLI/stdio protocol, rule compilation, snapshot generation, and release packaging.
- [Architecture Overview](docs/architecture.md) — Current implementation call paths, state machine, dictionary targets, and data ownership.
- [Language Analysis & Product Roadmap](docs/language_analysis_and_product_roadmap.md) — Long-term product roadmap, AST-powered extensions, and `Phase 0.5–4` schedule.
- [Web & WASM Architecture](docs/web_wasm_architecture.md) — `readux-wasm` crate boundary, OPFS `.kdict` block reader, and `SHA-256`/`SimHash` protocol.
- [Active TODO Tracker](docs/TODO.md) — Delivered baseline (`P0–P7`, `L7`, `L9 v2.0`) and remaining `Phase 0.5–4` items.
- [Contributing Guide](CONTRIBUTING.md) — Contribution workflow and licensing terms for code vs. linguistic content.

---

## Licensing & Copyright

- **Software Source Code ([LICENSE](LICENSE), [NOTICE](NOTICE))**: Licensed under the **Apache License, Version 2.0** (`crates/`, `src/` excluding `src/grammar-guide/`, `src-tauri/`, `server/`, `scripts/`).
- **Linguistic Rules, Entries & Guide Content ([LICENSE-CONTENT.md](LICENSE-CONTENT.md))**: **All Rights Reserved** (`configs/unidic-nlp/morphology/`, `configs/grammar/`, `crates/readux-core/resources/grammar/`, `src/grammar-guide/`, `starter.kdict`). Permitted for local compilation and personal non-commercial use with ReadUX; extraction, redistribution, or commercial use requires prior written permission.
- **Third-Party Resources ([THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md))**: UniDic, GiNZA/Sudachi, Vibrato, and packaged third-party `.kdict` dictionaries remain governed by their respective licenses and copyright holders.
