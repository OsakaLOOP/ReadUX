# 运行期资产包协议（`.rkpack` / `.rmpack` / `.rgpack`）

更新日期：2026-12-21。本文规范 ReadUX 运行期资产包的统一容器格式、完整性校验、ABI 协商、声明式分层裁剪契约及跨端发现链。对应纯 Rust 解码与验签内核见 [`crates/readux-pack`](../crates/readux-pack/src/lib.rs)，通用打包编译器见 [`scripts/build_knowledge_pack.py`](../scripts/build_knowledge_pack.py)。

---

## 1. 资产包分类与缓存失效域

公开仓库仅托管通用语言分析引擎、推理运行时、通用编译器与编译后的基线二进制包 [`packs/free.rkpack`](../packs/free.rkpack)；完整知识规则源、消歧模型权重与语法指南课节内容以标准化资产包形式按需装载。

| 包类型 | 扩展名 | `kind` | 承载内容 | 缓存失效域（`CacheV2Store` / IndexedDB） |
| --- | --- | --- | --- | --- |
| **语言知识与规则包** | `.rkpack` | `knowledge` | `l4_morphology`、`l7_lexicon`、`l9_matcher`、`l9_entries`、`grammar_catalog`、`expression_patterns`、`morphology_frontend`、`grammar_frontend` | 分段独立失效：<br/>• `l4_morphology` / `l7_lexicon` 变更 → Layer B1 + B2<br/>• `l9_matcher` 变更 → 仅 Layer B2<br/>• `l9_entries` / `grammar_catalog` / 前端展示段变更 → **零分析缓存失效**<br/>• **Layer A（GiNZA/UniDic）永不因换包失效** |
| **System 1 模型包** | `.rmpack` | `model` | `manifest.json`、`tokenizer.json`、`encoder.onnx`、`sense.onnx`、`attachment.onnx` | `model_sha256` + `repair` 开关 → 仅 L10 冻结表与 Layer B2 |
| **语法指南课节包** | `.rgpack` | `guide` | 课节正文 JSON、预编译分析快照、预提取词典快照 | 独立模块，零分析缓存影响 |

---

## 2. 标准 ZIP 容器格式

三类资产包共用同一套标准 ZIP 容器结构（桌面端与 `wasm32` 共用纯 Rust `zip` + `flate2` + `rmp-serde` 解码，零 C 依赖）：

```text
<pack>.rkpack (Standard ZIP)
├── manifest.json                         # Stored（未压缩），Canonical UTF-8 JSON
├── manifest.sig                          # Stored（未压缩，可选），64 字节 Ed25519 原始签名
└── sections/
    ├── l4_morphology.msgpack             # Deflate，Rust L4 活用状态机配置
    ├── l7_lexicon.msgpack                # Deflate，Rust L6.5/L7 共享词表、结构词表与掩码
    ├── l9_matcher.msgpack                # Deflate，Rust L9 构式/关系/连续活用匹配目录
    ├── l9_entries.json                   # Deflate，前端 L9 词条展示数据
    ├── grammar_catalog.msgpack           # Deflate，Rust 语法概念与讲解库
    ├── expression_patterns.msgpack       # Deflate（可选），表达模式表
    ├── morphology_frontend.json          # Deflate（可选），前端 L4 展示投影子集
    └── grammar_frontend.json             # Deflate（可选），前端助词/助动词与迁移映射
```

### 2.1 `manifest.json`（Schema：`readux.pack-manifest.v1`）

关键字段：
- `schema`：固定为 `"readux.pack-manifest.v1"`；
- `kind`：`"knowledge"` | `"model"` | `"guide"`；
- `pack_id`：包逻辑标识（如 `"readux.core.free"`、`"readux.core.full"`、自定义包 ID）；
- `tier`：`"free"` | `"full"` | `"custom"`；
- `pack_version`、`generated_at`、`content_license_notice`；
- `min_engine_abi`：各层最低引擎 ABI 要求（当前默认：`l4: 1`, `l7_lex: 1`, `l9_matcher: 3`, `l9_entries: 3`, `grammar_catalog: 1`），低于要求时拒绝装载并返回 `PackError::AbiIncompatible`；
- `section_digests`：各逻辑段未压缩载荷的 64 位十六进制 SHA-256，直接作为缓存失效键；
- `entries`：段清单数组，含 `name`、`path`、`raw_len`、`sha256`、`format`、`required`。

### 2.2 签名与完整性校验

- 验签对象为 `manifest.json` 原始字节流；`manifest.sig` 存放 64 字节 Ed25519 签名；
- 装载时先按 `VerifyPolicy` 核验签名，再校验 `min_engine_abi`，随后对每个读取段同时核验 `raw_len` 与 `sha256`，任一校验失败均在修改全局运行时状态前中止；
- 社区自建或开发态无签名包（`tier = "custom"`）在允许策略下（如环境变量覆盖或开发模式）放行。

---

## 3. 跨端发现链与加载优先级

桌面端（[`crates/readux-pack/src/discovery.rs`](../crates/readux-pack/src/discovery.rs)、[`crates/readux-core/src/knowledge_pack.rs`](../crates/readux-core/src/knowledge_pack.rs)）与浏览器 WASM 端按以下优先级确定生效 `.rkpack`：

1. **环境变量覆盖**：`READUX_KNOWLEDGE_PACK`（指向本地 `.rkpack` 路径；若设置但文件无效直接报错，不静默回退）；
2. **用户已激活包**：桌面端 `$APP_DATA/packs/active.rkpack` / Web 端 OPFS `/packs/active.rkpack`；
3. **发行随附包**：桌面端 `<resource_dir>/packs/{official,default,free}.rkpack` / Web 端 `/packs/default.rkpack`；
4. **编译期内嵌基线包**：`packs/free.rkpack`（通过 `readux-pack` 默认 Cargo feature `embed-free-pack` 内嵌，保证公开仓零外部配置即可完整编译、单测并运行）。

前端展示数据（L9 词条、L4 投影子集、助词/助动词映射）统一由宿主导出 `readux.frontend-knowledge-pack.v1` 水合载荷并灌入 [`src/reader/knowledgePack.ts`](../src/reader/knowledgePack.ts)，主 JS bundle 不再静态打包规则 JSON。

---

## 4. 通用编译器与声明式分层契约（`tiers.json`）

通用编译器 [`scripts/build_knowledge_pack.py`](../scripts/build_knowledge_pack.py) 支持按声明式策略文件（Schema：`readux.tier-policy.v1`）从单一规则源树确定性产出不同层级 `.rkpack`：

```bash
python -X utf8 scripts/build_knowledge_pack.py \
  --source-dir tests/fixtures/pack-schema-sample \
  --tier-policy tests/fixtures/pack-schema-sample/tiers.json \
  --tier free \
  --out /tmp/sample-free.rkpack \
  --audit-out /tmp/sample-free.audit.json
```

编译管线执行四个确定性阶段：
1. **白名单求值**：校验 `tiers.json` 中显式声明的算子、词条、词表与概念 ID 均真实存在（缺失即报错）；
2. **依赖闭包计算与悬空裁剪**：自动拉入选中 L4 算子依赖的 `connector`、`grammar_catalog` 概念及选中 L9 规则引用的 `@lexicon:<name>` 词表；反向修剪引用未入选前置算子的 `ConnectionPath`、悬空 `support_group` 连接规则及未入选的弱引用跳转链接；
3. **编审字段剥离**：按 `strip_fields` 递归删除 `rubrics`、`internal_notes`、`provenance`、`regression` 等生产过程字段；
4. **体积与条目数审计**：写出 `tier-audit-report.json` 并校验 `limits` 上限阈值。

公开仓自带最小合成契约夹具 [`tests/fixtures/pack-schema-sample/`](../tests/fixtures/pack-schema-sample/) 及单元测试 [`scripts/test_knowledge_pack_compiler.py`](../scripts/test_knowledge_pack_compiler.py)（通过 `npm run pack:check` 执行），用于验证编译器与社区自定义包格式。
