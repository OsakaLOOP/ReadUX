# Content, Rules & Knowledge Pack Copyright Notice

Copyright (c) 2026 OsakaLOOP. **All Rights Reserved.**

## 1. Covered Resources

This notice applies to all original linguistic rules, curated lexicon entries, grammatical explanations, instructional guides, and compiled knowledge/model/guide packages distributed by ReadUX, including:

| Resource | Description |
| --- | --- |
| `packs/free.rkpack` | Official compiled baseline Free-tier knowledge pack embedded in the public repository. |
| Official `.rkpack` / `.rmpack` / `.rgpack` packages | Signed full-tier knowledge packs, System 1 ONNX disambiguation model packs, and interactive Grammar Guide lesson packs distributed outside the public source tree. |
| `data/dict-sources/starter.kdict` & `public/dicts/fallback-starter.kdict` | ReadUX original starter lexicon bundles. |

> Note: Full linguistic rule sources, authoring rubrics, full grammar guide manuscripts, and model training datasets are maintained outside this public source repository. The synthetic fixtures under `tests/fixtures/` contain minimal schema examples for testing the open-source compiler and runtime under Apache-2.0.

## 2. Permitted & Restricted Uses

- **Permitted**: You may compile, embed, and run `packs/free.rkpack` and `starter.kdict` solely as part of building, developing, debugging, or using the ReadUX software locally for personal, non-commercial study and research.
- **Restricted**: Without prior written permission from the copyright holder (OsakaLOOP), you may **not**:
  1. Decompile, extract, repackage, mirror, or redistribute the covered rules, entries, explanations, model weights, or guide contents independently or as part of another software product, dataset, or service;
  2. Sell, sublicense, or use the covered resources for commercial purposes;
  3. Claim or imply that embedding these assets into compiled binaries (e.g., via `include_bytes!` or frontend bundling) converts them to the Apache License 2.0.

## 3. Custom Community Packs

Users and contributors are free to author and compile their own independent `.rkpack` packages (`tier = "custom"`) using the open-source compiler (`scripts/build_knowledge_pack.py`) under any license they choose, provided such packages do not incorporate protected OsakaLOOP content.

---

# 词条、规则与知识包版权声明

版权所有 (c) 2026 OsakaLOOP，**保留所有权利（All Rights Reserved）**。

## 1. 适用范围

本声明适用于 ReadUX 仓库内嵌及官方分发的全部原创日语语言知识包、消歧模型包、语法指南课节包及原创基础词典：

- `packs/free.rkpack`（公开仓内嵌的官方 Free 基线编译知识包）
- 官方渠道分发的完整版 `.rkpack` 知识包、`.rmpack` System 1 模型包与 `.rgpack` 语法指南课节包
- `data/dict-sources/starter.kdict` 与 `public/dicts/fallback-starter.kdict`（ReadUX 原创基础词典包）

> 说明：完整规则源码、语法指南原稿与模型训练数据集不托管于本公开代码仓；`tests/fixtures/` 下仅为极简人工合成 Schema 测试夹具，随源码适用 Apache-2.0。

## 2. 许可与限制条款

- **允许范围**：允许在本地克隆、编译、开发调试及运行 ReadUX 软件的过程中，于个人非商业学习与研究范围内加载和使用上述资源。
- **限制范围**：未经版权方（OsakaLOOP）事先书面授权，**禁止**对上述知识包、模型权重、词条解说或指南内容进行反编译提取、修改后再分发、公开镜像托管，或用于任何商业用途及第三方产品/数据集集成。即使上述文件在编译或构建时被嵌入可执行程序或前端产物中，亦不因程序代码的 Apache-2.0 许可而改变其原始版权归属。
