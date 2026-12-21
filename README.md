<div align="center">

# ReadUX

### _Reading, brought back to where it belongs._

A Japanese reading workspace integrating multi-layer linguistic analysis, structured dictionary lookup, and syntax visualization.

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

Japanese prose lacks whitespace word delimiters and combines agglutinative inflection chains, okurigana alternation, inline furigana, and multi-level nested clauses. Conventional pop-up tools rely on manual text selection, heuristic suffix stripping, and greedy matching—which struggle with complex conjugations, multi-word expressions, and nested sentence structure.

**ReadUX** integrates Japanese linguistic analysis, structured multi-dictionary lookup, sentence-level grammatical breakdown, an interactive grammar guide, and reading state tracking into a unified workspace. Whether importing full-length e-books or pasting Japanese passages, readers can inspect accurate lemmatization, dictionary entries, inflection trees, and syntax diagrams right on demand within a customizable reading layout.

---

## Core Design Principles

1. **Engineer the flow to assist reading and minimize friction**: Rather than relying on manual selection, heuristic suffix stripping, or greedy matching, ReadUX is built to deliver high accuracy, instant responsiveness, and rich, complete lexical and grammatical context on click.
2. **Utilize modern NLP resources and original methods to deconstruct grammatical structure and patterns in context**: Building on established Japanese tokenization and dependency parsing, ReadUX combines original inflection state machines, particle-stack decomposition, and construction rules to unpack how expressions function in real sentences.
3. **Bridge formal analysis and educational grammar into a clearer, essential model**: School grammar and computational dependency parsing operate at a granularity far removed from how learners read Japanese, while traditional educational grammar fragments related mechanics into isolated lists of memorized patterns. ReadUX bridges this gap through internal inflection chaining, syntactic boundary repair, semantic relation refinement, and construction matching—going beyond conventional educational grammar to deliver a more coherent, traceable, and beginner-friendly model across entries, explanations, and interactive visuals.
4. **Stay open and accessible for both on-device and mobile experiences**: Keep the core engine open source and shared across desktop and WebAssembly runtimes, supporting local offline reading alongside lightweight content reuse for cross-device and mobile workflows.

---

## What You Get Out of the Box

### One Unified Side Panel — Five Layers on Click

ReadUX centers around an adaptive **explanation dock**: pinned to the right side panel on wide screens without covering text, collapsing into a bottom drawer on narrow viewports, or available as floating popovers. Clicking or focusing a word or syntactic element reveals five coordinated layers from top to bottom:

1. **Lexical Lookup & 2D Orthography × Dictionary Matrix**: The header pairs the headword and reading with its lexical POS/conjugation type and **in-sentence syntactic role**, alongside an inline stem-to-surface step summary and exposure/known-status controls. Orthographic variants (kanji/kana forms, readings, and per-dictionary coverage) and installed dictionaries (_Daijirin_, _Shogakukan_, _Crown_, built-in starter lexicon, and custom `.kdict` bundles) form a **linked 2D matrix** with priority ordering, keyboard shortcuts, cross-reference navigation, and lookup history.
2. **Compound & Derivational Component Layer**: When a word contains prefixes, suffixes, or compound nouns, the panel automatically opens a dedicated component lookup showing definitions and navigation for the inner sub-words without re-selecting text.
3. **Step-by-Step Inflection Entry Layer**: Unlike simple suffix-stripping heuristics, ReadUX annotates **every state transition** along an inflection chain with its POS judgment, conjugation form / euphonic change / colloquial contraction, and functional explanation—presenting canonical forms, summaries, bilingual examples, and collapsible candidate meanings when ambiguous.
4. **Interactive Inflection & Attachment Graphs**: Displays the **in-sentence inflection chain** (click any node or grouped inflection sequence to switch the entry above; hover to highlight the matching span in text) paired with an expandable **attachment rule tree** organized by part of speech, branch conditions, and explicit stem transformations.
5. **Dual-Mode Sentence Grammar Layer**: Anchored at the bottom of the side panel. By default, it lists concise grammatical hints across the current sentence; clicking a syntax label, particle, or construction switches to full explanation mode—showing interactive **in-sentence composition slots** (hover to highlight, click to jump), **inflected-construction syntactic roles**, **layer-by-layer particle-stack breakdowns**, contextual meanings, matched connection rules, usage contrasts, bilingual examples, and links to related grammar in the sentence.

### In-Text Visuals, Typography & Study Assets

- **Line-Preserving Syntax Highlights & Inline Diagrams**: In-text highlights and orthogonal focus arcs mark relations without disturbing line spacing; double-clicking any element expands a full-width sentence structure diagram below the sentence.
- **Multi-Format Dual-Mode Reader & Local Tracking**: Imports major e-book and plain-text formats across desktop and browser runtimes with scroll and paginated modes, horizontal and native `vertical-rl` layout, single/double columns, five themes (including e-ink), and three `<ruby>` visibility modes. Includes an **interactive Japanese grammar guide** sharing live analysis components, plus local tracking for exposures, familiarity, highlights, notes, and JSON export.

---

## Ahead-of-Time Analysis, Parallelism & Performance

ReadUX moves heavy linguistic analysis and dictionary index construction ahead of interactive reading for two primary reasons: **performance optimization** and **content reuse / distribution**.

- **Performance & Background Parallelism**: Text units are scheduled and processed concurrently in the background during book preparation and reading, separating tokenization, dependency inference, and target indexing from click-time interaction. Combined with compact local caching and shared memory-resident dictionary indexes, lookups resolve in milliseconds with a modest memory footprint.
- **Content Reuse & Distribution**: Linguistic annotations are decoupled from book formatting via layout-stripped paragraph fingerprints and layered outputs, allowing completed analyses to be reused across sessions and distributed efficiently as lightweight shards.

Measured performance across the three main stages of the pipeline (GPU inference measured on RTX 3050 Laptop 4 GiB and Colab L4; post-processing measured with release builds across single-book and 10-book cross-genre samples; a 100,000-character novel corresponds to ~130 units and ~61,400 tokens):

| Pipeline Stage & Metric                                                               | Measured Performance                                                                                                                                                                                                                                                      |
| ------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Analysis unit size**                                                                | ~**768 chars / unit** (~770–830 chars avg across test books)                                                                                                                                                                                                              |
| **1. Dependency GPU inference (`ja_ginza_bert_large`, FP16)**                         | • **Local laptop GPU (RTX 3050 4 GiB, 6-worker overlap)**: **2,019–2,847 tok/s** (~22–30 s per 100k-char book; `~989–1,042 MiB` peak VRAM; output matches FP32)<br/>• **Cloud batch GPU (Colab L4)**: **~25,000 tok/s** (~**12–20 ms / unit**, ~2.5 s per 100k-char book) |
| **2. Rust post-processing (tokenization + inflection & syntax + dictionary targets)** | • **Single unit**: **~107–174 ms / unit** (cold median P50) · **~7 ms / unit** (warm target build)<br/>• **Full book**: **5,432–9,272 chars/s** (~**11–18 s** per 100k-char book) · **~0.2 s** to reopen 10 cached units (`45,111 chars/s`)                               |
| **3. In-app interactive lookup latency**                                              | **~8.1 ms** (cold query) · **0.33 ms** (warm cache hit)                                                                                                                                                                                                                   |
| **Local compressed cache (SQLite + Zstd)**                                            | **~1.9–2.5 MB per 10 units** (~**25–33 MB** per 100k-char book; 10 books × 10 units = `25.24 MB` total)                                                                                                                                                                   |
| **Resident memory & VRAM footprint**                                                  | **~20–28 MB** shared dictionary index & cache; **~1.0 GiB** GPU VRAM only while local GiNZA FP16 is active                                                                                                                                                                |

---

## Feature Scope & Completion Status

### Progress Tracker

| Capability Area                                       |                Completion                 | Implemented                                                                                                                                                                                                                               | In Progress / Planned                                                                                                         |
| ----------------------------------------------------- | :---------------------------------------: | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------- |
| **Tokenization & Inflection Resolution**              |                **80%–90%**                | Dual-register written/spoken tokenization, _kyūjitai_ and `<ruby>` coordinate alignment, productive inflection chains, colloquial contractions, and connection trees                                                                      | Long-tail irregular forms, rare contractions, and edge attachment rules                                                       |
| **Syntactic Structure & Visualization**               | **Raw display ~50%**<br/>**Refined ~30%** | _Bunsetsu_ segmentation, quote scopes, logical sentences, clause hierarchy, closed noun phrases, focus arcs, line-preserving highlights, and full-width inline syntax diagrams (synced across scroll & paged readers)                     | Boundary cleanup on complex sentences, cross-clause attachment refinement, and compact mobile controls                        |
| **Sentence-Level Grammar, Particles & Constructions** |                 **~30%**                  | Multi-word constructions and frames, semantic case-particle sub-classification, layered particle-stack decomposition, continuous inflection grouping, inflected-construction resolution, and dual-mode grammar panel                      | Expanded long-tail construction and particle-stack coverage, clause-final markers, and contextual disambiguation              |
| **Multi-Format Import & Dual-Mode Reader**            |                 **~85%**                  | `EPUB`, `MOBI`, `AZW3`, `AZW`, `PRC`, `FB2`, `HTML`, `TXT`, and pasted `Markdown`; scroll & paged modes, horizontal/`vertical-rl` layout, single/double columns, 5 themes (including e-ink), furigana display modes, and full-text search | Virtualized row-height resync, touch gestures, and narrow-screen polish                                                       |
| **Multi-Dictionary Lookup**                           |                 **~85%**                  | Built-in starter lexicon and user-imported `.kdict` bundles, drag-to-reorder priority, whole-word and inner sub-word lookup, navigation history, and quick search                                                                         | Additional dictionary format edge cases and transitivity/compound-verb matrix                                                 |
| **Static Web Runtime (WebAssembly)**                  |                 **~70%**                  | Client-side book & `.kdict` import, multi-worker local analysis, and paragraph-fingerprint matching against pre-analyzed shards                                                                                                           | Cloud state sync, on-demand rule packs, and full mobile browser optimization                                                  |
| **Study Tracking, Notes & Extensions**                |                 **~40%**                  | Local reading progress, word exposure counts, known/unknown tracking, highlights, notes, and JSON export                                                                                                                                  | Bi-directional Anki sync, syntactic telescoping, first-ruby memory, lore glossary, concordancer, and contextual Q&A assistant |
| **Interactive Grammar Guide**                         |                 **~35%**                  | Guide framework reusing reader highlights, inflection trees, and syntax diagrams with initial lessons                                                                                                                                     | Ongoing expansion of structured grammar lessons                                                                               |

### Upcoming Roadmap

- In-place subordinate clause folding (syntactic telescoping), book-wide first-ruby memory and character/term glossaries, cross-book collocation concordancing, chapter vocabulary previews, and a transitivity/compound-verb matrix;
- Bi-directional Anki integration, optional contextual Q&A/disambiguation assistant, and a lightweight desktop package without local Python dependencies.

---

## Linguistic Methodology

ReadUX combines three complementary Japanese grammatical frameworks within one coordinate-aligned pipeline:

| Framework                                | Role                                                                                                                                                               | Implementation                                                                                                                                                                                                                                          |
| ---------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **School Grammar (_Gakkō Bunpō_)**       | Lexical part-of-speech taxonomy, conjugation types and forms, euphonic (_onbin_) rules, and agglutinative attachment conditions.                                   | Formalized as a finite-state morphology engine ([`morphology_machine/`](crates/readux-nlp/src/morphology_machine/mod.rs)) driven at runtime by compiled `.rkpack` bundles ([`docs/pack_format.md`](docs/pack_format.md)). |
| **Universal Dependencies (UD / GiNZA)**  | Cross-_bunsetsu_ dependencies, compound boundaries, quote scopes, named entities, and grammatical relations (`nsubj`, `obj`, `obl`, `advcl`, `acl`, `nmod`, etc.). | Mapped via coordinate alignment ([`source_alignment.rs`](crates/readux-nlp/src/source_alignment.rs)) to inform morphological resolution and build the phrase/clause structure ([`phrase/`](crates/readux-nlp/src/phrase/mod.rs)). |
| **Educational Grammar (_Kyōiku Bunpō_)** | Learner-facing functional meanings, usage distinctions, particle-stack breakdowns, and registered multi-word constructions.                                        | Driven by [`crates/readux-construction`](crates/readux-construction) matchers and runtime-hydrated `.rkpack` entries, with optional local ONNX disambiguation via [`crates/readux-system1`](crates/readux-system1). |

**How internal processing bridges the gap**: A substantial structural gap separates these three frameworks—school grammar and morphological tokenization split agglutinative forms too finely and lack cross-phrase context; computational dependencies (UD) capture cross-phrase trees, yet collapse distinct case roles, clausal relations, and compound expressions into coarse tags; and traditional educational grammar, while aligned with learner intuition, suffers from its own fragmentation—breaking unified inflectional and case-marking principles into hundreds of disconnected pattern lists with no formal parsing model behind them. ReadUX bridges this divide and improves upon conventional educational grammar through coordinated internal processing and progressive presentation:

1. **Coordinate alignment & boundary repair**: Maps original text, morphological tokens, and dependency edges onto shared character coordinates, while repairing phrase boundaries, absorbing derivational affixes, and constraining quote scopes to eliminate cross-engine mismatches;
2. **Inflection chaining & semantic refinement**: Uses a finite-state morphology engine informed by local dependencies to reassemble fragmented auxiliaries, euphonic changes, and colloquial contractions into traceable inflection chains; then combines lexical traits, predicate case frames, and voice to refine coarse dependency edges into clear case senses, clause relations, and layered particle stacks;
3. **Essential grouping & progressive presentation**: Matches multi-word constructions, non-continuous correlative frames, and recurring inflection sequences as cohesive units—replacing scattered rote pattern lists with a distilled, unified model across entries, connection trees, and the side grammar panel so readers see both whole-unit meaning and step-by-step derivation.

---

## Architecture & Workspace

ReadUX shares a unified Rust linguistic core across the **desktop application (Tauri 2)** and the **WebAssembly runtime (`readux-wasm`)**:

```mermaid
flowchart LR
    UI["Vue 3 + D3/SVG Reader UI"] --> Service["Unified Service Layer"]
    Service -->|Desktop| Tauri["Tauri 2 Host (src-tauri)"]
    Service -->|Browser| WasmDriver["WebAssembly Runtime & Workers"]

    Tauri --> Core["readux-core (Sessions, SQLite, Cache, Dictionaries)"]
    Core --> NLP["readux-nlp (Pure Rust Pipeline)"]
    Core --> Ginza["GiNZA Python Provider (Optional / Local)"]

    WasmDriver --> Wasm["readux-wasm (Core Analysis + E-book + .kdict Adapters)"]
    WasmDriver --> LocalWeb["Browser Storage (OPFS / IndexedDB)"]
    WasmDriver -.-> Server["Control Plane (server/ — Sync & Batch Queue)"]
```

### Workspace Layout

| Path                                                     | Role                                                                                                                                                                        |
| -------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| [`crates/readux-pack`](crates/readux-pack)               | Unified runtime asset container (`.rkpack`/`.rmpack`/`.rgpack`) with ABI negotiation, SHA-256 verification, Ed25519 signature checks, and embedded Free baseline bootstrap.   |
| [`crates/readux-nlp`](crates/readux-nlp)                 | Pure Rust linguistic pipeline: text normalization, UniDic/Vibrato tokenization, GiNZA alignment, L4 morphology FSM, L6.5/L7 shared lexicon, and phrase/clause structures.   |
| [`crates/readux-construction`](crates/readux-construction) | L9 unified sentence grammar engine (`v3`): construction matching, relation refinement, layered particle stacks, morphology groups, and reversible disambiguation rollback.  |
| [`crates/readux-system1`](crates/readux-system1)         | L10 local ONNX disambiguation runtime with transparent offline execution.                                                                                                   |
| [`crates/readux-core`](crates/readux-core)               | Application engine: session scheduling, SQLite WAL storage & compressed cache, knowledge-pack assembly, `.kdict` lookup adapters, and `readux-cli`.                         |
| [`crates/readux-wasm`](crates/readux-wasm)               | WebAssembly target exposing shared analysis, `.rkpack` loading, paragraph fingerprinting, and local `.kdict` lookup for browser Web Workers.                                |
| [`src-tauri`](src-tauri)                                 | Tauri 2 desktop host, native commands, and desktop distribution configuration.                                                                                              |
| [`src`](src)                                             | Vue 3 + TypeScript frontend: bookshelf, scroll & paged readers, shared syntax SVG layer, grammar & dictionary panels, runtime pack hydration, and grammar guide renderer.   |
| [`packs`](packs)                                         | Embedded baseline knowledge pack [`packs/free.rkpack`](packs/free.rkpack) (full packs & models load externally at runtime; see [`docs/pack_format.md`](docs/pack_format.md)). |
| [`scripts`](scripts)                                     | Generic knowledge-pack compiler (`build_knowledge_pack.py`), resource setup, static builders, diagnostics, and verification scripts.                                        |
| [`tests/fixtures`](tests/fixtures)                       | Open synthetic pack schema samples and minimal alignment contract fixtures.                                                                                                 |

---

## Getting Started

### Prerequisites

- **Rust** (`stable`), **Node.js** `22.12+` (see `.nvmrc`), **Python** `3.11+`, and Tauri 2 platform build toolchains (Windows: MSVC + WebView2; Linux: `libwebkit2gtk-4.1-dev`, etc.).
- Optional **[GitHub CLI (`gh`)](https://cli.github.com/)** (`gh auth login`) if working with private mirrors or release uploads; public `resources-v1` assets are downloaded automatically via HTTPS with SHA-256 verification.

### Setup & Resource Preparation

```bash
# 1. Clone the repository
git clone https://github.com/OsakaLOOP/ReadUX.git
cd ReadUX

# 2. Install frontend dependencies
npm ci

# 3. Fetch large dev assets (UniDic CWJ/CSJ, external .kdict, guide snapshots) from release resources-v1 into shared cache & link
npm run setup:dev

# Secondary git worktree on the same machine: zero-copy hardlink from shared cache
npm run setup:worktree

# Optional: create experiments/ginza311 venv with GiNZA (for full dependency parsing)
python -X utf8 scripts/setup_dev_resources.py --with-ginza
```

### Common Development & Verification Commands

- **Knowledge Pack Contract & Rust Core**:
  ```bash
  npm run pack:check
  npm run check:rust
  ```
- **CLI Inspection & Local Service**:
  ```bash
  cargo run -p readux-cli --bin readux-nlp -- inspect cwj "七日は警察署へ向かった。"
  cargo run -p readux-cli --bin readux-nlp -- stdio
  ```
- **WebAssembly & Frontend**:
  ```bash
  npm run check:fast
  npm run wasm:build
  npm run wasm:verify
  npm run web:dev
  ```
- **Desktop Application (Tauri 2)**:

  ```bash
  # Windows (includes target cache size guard)
  npm run dev

  # Cross-platform Tauri dev
  npm run dev:tauri
  ```

Windows portable packages are built via `npm run insider` (`packages/ReadUX-insider-portable-win64.zip`).

---

## Documentation

Detailed engineering design, internal architecture layers, and active development trackers live in `docs/`:

- [Documentation Index](docs/README.md) — Central map of active architecture, language analysis, and module specifications.
- [Runtime Asset Pack Specification](docs/pack_format.md) — `.rkpack` / `.rmpack` / `.rgpack` container layout, Ed25519 verification, `tiers.json` policy schema, and discovery chain.
- [Agent Workspace Guide](AGENTS.md) — Repository engineering boundaries, diagnostics, commands, and commit discipline.
- [Development Guide](docs/development.md) — Environment paths, CLI/stdio protocol, rule compilation, snapshot generation, and packaging.
- [Architecture Overview](docs/architecture.md) — Internal call paths, state machines, dictionary targets, and data ownership.
- [Language Analysis & Product Roadmap](docs/language_analysis_and_product_roadmap.md) — Long-term product roadmap and scheduling.
- [Web & WASM Architecture](docs/web_wasm_architecture.md) — `readux-wasm` runtime boundaries, OPFS `.kdict` reader, and fingerprint protocol.
- [Active TODO Tracker](docs/TODO.md) — Delivered internal baselines and active engineering tasks.
- [Contributing Guide](CONTRIBUTING.md) — Contribution workflow and licensing terms for code vs. linguistic content.

---

## Licensing & Copyright

- **Software Source Code ([LICENSE](LICENSE), [NOTICE](NOTICE))**: Licensed under the **Apache License, Version 2.0** (`crates/`, `src/`, `src-tauri/`, `server/`, `scripts/`, `tests/fixtures/`).
- **Compiled Knowledge Packs & Starter Lexicon ([LICENSE-CONTENT.md](LICENSE-CONTENT.md))**: **All Rights Reserved** (`packs/free.rkpack`, `starter.kdict`, and externally distributed official `.rkpack`/`.rmpack`/`.rgpack` bundles). Permitted for local compilation and personal non-commercial use with ReadUX; extraction, redistribution, or commercial use requires prior written permission.
- **Third-Party Resources ([THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md))**: UniDic, GiNZA/Sudachi, Vibrato, ONNX Runtime, and packaged third-party `.kdict` dictionaries remain governed by their respective licenses and copyright holders.
