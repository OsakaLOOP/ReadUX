# Content, Rules & Lexicon Copyright Notice

Copyright (c) 2026 OsakaLOOP. **All Rights Reserved.**

## 1. Covered Resources

This notice applies to all original linguistic rules, curated lexicon entries, grammatical explanations, instructional guides, and derived compiled data artifacts in the ReadUX repository, including:

| Path | Description |
| --- | --- |
| `configs/unidic-nlp/morphology/` | Declarative morphological rule sources (`source/`) and compiled configuration (`morphology.json`). |
| `configs/grammar/` | Curated Japanese particle entries, auxiliary entries, and grammar mappings (`particles.json`, `auxiliaries.json`, `migrations/`). |
| `crates/readux-core/resources/grammar/` | Original grammar concept explanations, example sentences, rule definitions (`source/`), and compiled catalogs (`compiled/`). |
| `src/grammar-guide/` | Interactive Japanese Grammar Guide lessons, annotated examples, and analysis/dictionary snapshots. |
| `data/dict-sources/starter.kdict` & `public/dicts/fallback-starter.kdict` | ReadUX original starter lexicon bundles. |

## 2. Permitted & Restricted Uses

- **Permitted**: You may inspect, compile, and run the above resources solely as part of building, developing, debugging, or using the ReadUX software locally for personal, non-commercial study and research.
- **Restricted**: Without prior written permission from the copyright holder (OsakaLOOP), you may **not**:
  1. Extract, repackage, mirror, or redistribute the covered rules, entries, explanations, or guide contents independently or as part of another software product, dataset, or service;
  2. Sell, sublicense, or use the covered resources for commercial purposes;
  3. Claim or imply that embedding these resources into compiled binaries (e.g., via `include_str!` or frontend bundling) converts them to the Apache License 2.0.

## 3. Future Licensing Roadmap

The copyright holder reserves the right to release selected rules, guides, or knowledge packs under a Creative Commons license (such as `CC BY-NC-ND 4.0`) or separate commercial/distribution terms in future releases.

---

# 词条、规则与语法指南版权声明

版权所有 (c) 2026 OsakaLOOP，**保留所有权利（All Rights Reserved）**。

## 1. 适用范围

本声明适用于 ReadUX 仓库中的全部原创日语活用规则、内置语法词条、概念解说库、语法指南内容及对应编译产物：

- `configs/unidic-nlp/morphology/`（活用规则源与编译配置 `morphology.json`）
- `configs/grammar/`（内置助词、助动词词条与映射文件）
- `crates/readux-core/resources/grammar/`（语法概念解说源与编译产物）
- `src/grammar-guide/`（《交互式日语语法指南》原稿、例句与分析/词典快照）
- `data/dict-sources/starter.kdict` 与 `public/dicts/fallback-starter.kdict`（ReadUX 原创基础词典包）

## 2. 许可与限制条款

- **允许范围**：允许在本地克隆、编译、开发调试及运行 ReadUX 软件的过程中，于个人非商业学习与研究范围内加载和查看上述资源。
- **限制范围**：未经版权方（OsakaLOOP）事先书面授权，**禁止**将上述规则、词条、解说文案或指南内容单独提取、修改后再分发、公开镜像托管，或用于任何商业用途及第三方产品/数据集集成。即使上述文件在编译或构建时被嵌入可执行程序或前端产物中，亦不因程序代码的 Apache-2.0 许可而改变其原始版权归属。
