# 词条、用法与解说资源水合协议

更新日期：2026-12-23。本文说明公开引擎仓 `ReadUX` 中运行期词条、内置助词助动词与语法概念解说的 `.rkpack` 装载路径与实际取用顺序。私有规则与讲解源目录的编审维护规范见 `ReadUX-Studio`。状态机与配置协议分别见 [L4](morphology.md)、[L5](morphology_configuration.md)。

## 资源职责与运行期水合

阅读说明组合词汇词典、内置语法词条与活用概念解说。公开引擎仓不再直接静态打包源 JSON，所有规则与讲解载荷均由 `.rkpack` 容器在运行期水合（桌面端经 [`knowledge_pack.rs`](../../crates/readux-core/src/knowledge_pack.rs) 装载至 [`readux-storage`](../../crates/readux-storage/src/grammar_catalog.rs)，前端经 [`knowledgePack.ts`](../../src/reader/knowledgePack.ts) 水合）：

| 资产包段名 / 资源 | 维护源（私有仓 / 自定义包） | 公开仓消费模块与实际用途 |
| --- | --- | --- |
| `l4_morphology` | `unidic-nlp/morphology/source/operators/` | Rust 状态机（`morphology_config.rs`）读取标题、原型、概念及变体 |
| `grammar_frontend.particles` | `grammar/particles.json` | 前端 [`particleEntries.ts`](../../src/grammar/particleEntries.ts) 内置助词兜底词条与例句 |
| `grammar_frontend.auxiliaries` | `grammar/auxiliaries.json` | 前端 `particleEntries.ts` 与 [`morphologyBubble.ts`](../../src/reader/morphologyBubble.ts) |
| `grammar_frontend.te_migrations` | `grammar/migrations/te_construction_ids.json` | 前端历史 ID、补助本体与部分构式查询回退映射 |
| `grammar_catalog`（`grammar_explanations`） | `grammar/source/` → `build_grammar_catalog.py` | `readux-storage/grammar_catalog.rs` 概念检索及 `grammar_frontend.explanations` 活用解说 |
| `l9_entries` | `unidic-nlp/constructions/source/entries/` → `build_construction_catalog.py` | 前端 `construction/config.ts` 水合 L9 句级词条展示 |
| 词典 `.kdict` 及查询索引 | 用户自备或随附词典源包 | `readux-dictionary` 词汇查询与前端词典面板 |

文言执行条件（`classical/auxiliaries.json`）编译入 `l4_morphology`，内置助动词讲解（`auxiliaries.json`）编译入 `grammar_frontend`，两者各自维护。

## 规则、概念与实际出现

规则定义通过 `concept` 指向知识身份；`variants.concept` 可依据完整 token 条件选择不同概念。Rust 的 `concept(kind, token)` 将本句选择写入 `MorphologyOperator.concept_id`，前端按该值从水合后的 `explanationByConcept` Map 读取解说。

| 身份 | 当前用途 |
| --- | --- |
| operator kind | 已登记的操作，如 `past`、`copula_past`、`te_kureru` |
| operator 实例 ID | 本句某一步及其状态、范围和证据 |
| concept_id | 相关知识或词条内容，如 `grammar.auxiliary.da` |
| sense_id | 概念目录中的具体用法身份 |
| realization_id／rule_id | grammar 目录中的实现形式与通用识别规则身份 |
| explanation_id | 一份版本化解说内容 |
| occurrence ID | 正文中一次命中及其 operators、成员和实际范围 |

活用 operator 当前直接关联 concept。样态、传闻等执行证据和 candidates 可记录具体解释依据；活用说明的主读取路径按 `concept_id` 对应解说，具体用法选择由 L10（[system1.md](system1.md)）在语态等条目上进一步细化。

前端 `explanationByConcept` 直接以 concept 为键建立索引（随 `.rkpack` 热加载自动重建）；同 concept 存在多份解说时，按优先级规则选择默认条目。

## 活用内容的读取顺序

[morphologyBubble.ts](../../src/reader/morphologyBubble.ts) 的 `morphologyEntry` 返回 headword、identity、conjugation、usage、transition、summary 和 examples。

| 显示内容 | 当前来源与顺序 |
| --- | --- |
| 本句原型 | `normalized_form`，缺失时读静态 normalized／prototype |
| headword | 优先 support.expanded；て形和缩约用法移除原型开头て／で；列举、意向、名词变化用法取 support.bases 首项；其他取原型 |
| 身份 | support、本句 POS、执行器及接续结构联合生成补助动词、复合语法形式、插入成分等名称 |
| 当前活用 | 当前末成员的来源 cForm、状态及现象标签 |
| 用法名称 | 统一的morphologyUsage；普通规则读取定义title，そう按已有evidence区分样态／传闻，の／さ按concept区分准体／性质名词化 |
| 局部变化 | `lookupPresentation.ts` 的推导步骤，缩约分支保留实际缩略词形 |
| 一般摘要 | そう优先读取对应样态／传闻definition_list；随后为concept解说function_summary → 内置同headword首个sense的meaning → 功能名 → operator.description |
| `polite_negative` 摘要 | 内置「ません」首个 sense 的 meaning；缺失时使用代码内的敬体否定摘要 |
| 例句 | concept 的 example_pair 内容块；缺失时取内置首个 sense 的 examples；随后使用 concept 的单语 examples；最多显示两条 |

例句选择按当前数组存在性实现，内置空 examples 数组也会作为可用值参与选择。`example_pair.label` 是日文，`text` 是中文；普通 examples 只有日文时中文留空。

「でした」由 `copula_past` 选择实际原型，concept 仍为 `grammar.auxiliary.da`，摘要说明判断及过去形式，例句来自该 concept。「済んだ」中的过去使用 `morphology.tense.past`，词典区的「済む」义项另外来自词汇词典。

## 内置助词与助动词

[particleEntries.ts](../../src/grammar/particleEntries.ts) 直接导入 particles、auxiliaries 和迁移映射，转换为共用 `DictionaryLookup`／`DictEntry`，词典名为「ReadUX 内置语法词条」，mode 为 `builtin-grammar`。

内置 entry 保存 id、headword、reading、pronunciation、variants 和 senses。sense 保存 id、subtype、title、meaning、connection 及日中例句。词性小类例如「格助詞」「接続助詞」用于同形筛选。

`particleLookup` 先按请求的助词／助动词类别选择资源。助动词可按 lemma 匹配；其他分支使用请求表记及词性小类，或表记变体。`makeEntry` 选取相同 subtype 的 senses，未取得子集时使用条目全部 senses。格助词「が」等条目可以同时显示多个同类用法。

`grammarMorphemeLookup` 根据 morpheme 的表面串、词元、读法和 POS 查询；传入文档时，先检查是否属于「ません」整体，再处理持续补助「いる」等特定身份。阅读器和指南例句均调用该函数。

`chainGrammarLookups` 保留复合说明接口：按敬体否定、迁移表中的て形构式、意向、ので整体及组分、普通语素等顺序组织内容。主阅读与指南中的直接调用以 `grammarMorphemeLookup` 为主，引用该辅助接口时需核对使用位置。

## 补助本体与历史映射

活用识别中的「てくれる」「てしまう」由连接规则与补助本体协作，concept 分别关联くれる、しまう等本体解说。实际连接器和后项范围继续保存在 operator、connection 和 occurrence 中。

`te_construction_ids.json` 保存 component 与 operator 两类映射，包括 legacy_id、canonical_operator、representation、component、connector 和 canonical_concept_id。`particleEntries.ts` 仍据此建立部分构式查询和缺少本体词条时的回退内容。活用气泡的主要解说读取使用 operator 的 concept；迁移映射的存在和该主路径分别说明。

## grammar 编译目录协议与前端水合

私有仓或自定义包目录通过通用编译器 [`scripts/build_grammar_catalog.py`](../../scripts/build_grammar_catalog.py) 展开 `concepts/`、`senses/`、`realizations/`、`rules/`、`redirects/`、`explanations/` 与 `bundles/` 并核对引用完整性，编译输出由 `build_knowledge_pack.py` 打包为 `.rkpack` 的 `grammar_catalog` 与 `grammar_frontend` 段：

| 编译产物 | 内容及当前消费 |
| --- | --- |
| `grammar_catalog.json` | 启用概念、senses、realizations、按优先级排列的 rules 及 redirects；由 `readux-storage` 运行期装载 |
| `grammar_explanations.json` | 版本化解释文本；由 `readux-storage` 及前端 `grammar_frontend.explanations` 消费 |
| `grammar_search_index.json` | 标签、别名、领域、形式及义项提示等搜索数据 |
| `manifest.json` | 目录及内容版本、统计和内容身份 |

`GrammarExplanationDocument`（定义于 [`crates/readux-storage/src/grammar_catalog.rs`](../../crates/readux-storage/src/grammar_catalog.rs)）保存 `title`、`compact_summary`、`function_summary`、`connection`、`formation`、`usage_notes`、语义及语用约束、`examples`、`counter_examples`、`source_refs`、`authoring_status`、`content_version`、`provenance` 和 `body_blocks`。在 `free.rkpack` 裁剪策略下，`provenance` 与 `authoring_status` 编审字段会被剥离。

## 现有查询服务与过时设计

[`grammar_catalog.rs`](../../crates/readux-storage/src/grammar_catalog.rs) 从当前激活的 `.rkpack` `grammar_catalog` 段装载并支持热重载。`search` 按启用状态、标签、别名、类别、JLPT、审阅状态和来源筛选；`get` 返回 concept、全部 senses、默认 explanation 及同概念的全部 explanations。

Tauri 注册 `search_grammar_catalog`、`get_grammar_concept`。`GrammarLibraryPanel.vue` 保留界面实现，主应用未接入该组件。原语法库界面设计已过时，现用解说资源继续服务活用及内置查询。

原 grammar 整体分析流程已标记为 deprecated：`language_analysis::apply` 保留规则应用和解释组织，普通分析链路未调用；`refresh_language` 当前复制并保存文档。规则预览通过 `language_analysis::preview` 执行。登记模式与用法消歧见 [L9](l9_unified_grammar_design_and_plan.md) 与 [L10](system1.md)（早期草案见 [archive/grammar_patterns.md](archive/grammar_patterns.md) 与 [archive/matching_usage.md](archive/matching_usage.md)）。

## 协议验证与维护配合

规则细分类别、编写与清洗规范分别维护于私有研发仓 `ReadUX-Studio/docs/language_analysis/`。在公开仓验证自定义 `.rkpack` 或编译器兼容性时，运行：

```powershell
npm run pack:check
```

主阅读与指南中的活用内容统一通过 `morphologyBubble.ts` 与 `particleEntries.ts` 从水合载荷读取；后续多义用法选择由 [L10](system1.md) 承接。
