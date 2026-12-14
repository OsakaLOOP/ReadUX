# L10 联合消歧与局部挂靠修复

## 应用入口

桌面端在创建 `AnalysisEngine` 时读取 `READUX_SYSTEM1_DIR`。该目录应包含 `manifest.json`、`tokenizer.json`、`encoder.onnx`、`sense.onnx` 和 `attachment.onnx`。ONNX Runtime 动态库可放在同一目录，或由 `ORT_DYLIB_PATH` 指定绝对路径。重启后可从状态字段 `system1` 查看加载结果、模型摘要、挂靠开关和加载错误。

正式权重待训练。未配置模型时，桌面端和 WASM 均保留规则主选与候选，L7 保留原边。临时随机权重只用于验证模型协议。挂靠写回默认关闭，评估时设置 `READUX_SYSTEM1_REPAIR=1` 开启。默认启用前需在独立样本中确认负向改错率低于 1%，净收益为正，且环路和引号越界均为零。

## 数据流

[统一装配](../../crates/readux-nlp/src/unify.rs)为一个分析单元建立一次裁决上下文。句子以 L7 逻辑句编号，每句最多执行一次编码。两轮分类共享同一句的词素向量。

1. L7 完成逻辑句、引号域与小句分析后，对跨分句论元、连体修饰、引号内外谓语、并列中顿生成 2 至 3 个文节候选。原边参与竞争。新边概率达到 0.90 时再次核对逻辑句、引号域和祖先链。改挂后重新计算小句，再构建词组、修饰关系和基础格（[case_relations.rs](../../crates/readux-nlp/src/phrase/structure/case_relations.rs) 同步排除 L4 `insertion` 内部标记、接续 `て`/`で` 后附着 `は` 及已建 `ClausalAdverbial` 的准体 `の`/`ん` 重复标记）。
2. L9 根据[分档配置](../../configs/unidic-nlp/constructions/source/disambiguation.json)处理形态确定项（含 `r1.case.adverbial_ha` 等）和硬判分支，并采用**「整体优先、单点消歧、内部决定性生成；可拆分构式保留 `literal_split` 回退分支」**两阶段裁决（[construction/mod.rs](../../crates/readux-nlp/src/construction/mod.rs)、[sense.rs](../../crates/readux-nlp/src/disambiguation/sense.rs)）：
   - **第一阶段（构式裁决 `select_construction_senses`）**：[construction_relations/mod.rs](../../crates/readux-nlp/src/construction_relations/mod.rs) 通过 `build_relation_explanations_with_dormant` 对构式覆盖/接管的底层关系建立休眠缓冲（不入库、不入句法图、不进 `decisions`），正常路径仅将多义或含 `literal_split` 分支（归入 `fast_local`）的构式送入裁决；
   - **可逆拆分回流**：若某构式裁决达到阈值（`0.85`）且选出 `literal_split`（`applied == true`），则将该实例置为 `superseded_by_occurrence_id = "split:literal"`（从 `morpheme_index`、`category_index`、`grammar_index` 与 `clause_relations` 移除），释放其 `shadowed_l4_operator_ids`，移除其治理关系（跨关联关系仅清除 `related_occurrence_id`），并将休眠缓冲中的底层 `RelationExplanation` 恢复回流；
   - **第二阶段（关系/连续活用/语态裁决 `select_remaining_senses`）**：其余 `L9Relation`（含回流恢复的关系）、`L9MorphologyGroup` 与 L4 被动/可能/尊敬/自发共同裁决，义项概率达到 `0.85` 时更新主选、显示字段和状态；未触发关联构式裁决的从属关系在构式确定时同步复用构式结果。最后生成复句关系和 `grammar_index`。
3. 剩余候选沿用规则主选。非确定性多义条目默认全部归入 `fast_local` 放行推理，通过温度校准与 `0.85` 置信度门控按实例动态分流；`deep_reasoning` 仅作为盲测净收益为负或精确率不达标条目的熔断黑名单（跳过推理并禁止写回）。单句低置信（`< 0.85`）且命中双层引号、无谓语或超过 64 个词素且有并列嵌套的裁决会动态标为深层推理（`DeepReasoning`），保留规则默认主选等待 System 2。

`candidate_pools` 可按规则 ID 缩小可选范围，缺省取词条全部义项。硬判分支独立于模型候选池。例如有谓语的「で」可选场所、手段、原因、范围，无谓语时由规则处理。标注工作台（[AnnotationWorkspace.vue](../../src/components/annotation/AnnotationWorkspace.vue)）与 `DeepSeek` 辅助标注提示词（[src-tauri/src/annotation.rs](../../src-tauri/src/annotation.rs)）及导出格式（[model.ts](../../src/components/annotation/model.ts)）同步标示 `literal_split` 的字面拆分含义；阅读器投影层（[constructions.ts](../../src/reader/construction/constructions.ts)、[unifiedGrammar.ts](../../src/reader/construction/unifiedGrammar.ts)）向用户隐藏 `literal_split` 候选与已拆分实例。修改配置后依次执行 `npm run constructions:build` 和 `npm run constructions:check`。

## 样本协议

`readux-nlp decisions [--ginza]` 从标准输入按行读取日文，每行输出一个 UTF-8 JSON 对象。带 `--ginza` 时使用完整分析服务和现行冻结策略，采集挂靠样本时使用此模式。原始训练语料采集时清除模型目录设置，保留原始挂靠与规则主选。

[协议定义](../../crates/readux-nlp/src/disambiguation/schema.rs)中，`sentences` 按逻辑句存储原文、相邻句和词素输入。`decisions[].point.logical_sentence_idx` 引用对应句子。字符、词素范围均为分析单元内左闭右开区间，字符按 Unicode 标量计数。句内词素行号等于全局下标减去 `morpheme_start`。每个裁决点包含目标、候选、默认项和池化区间。`outcome` 保存校准概率、选择和模型来源，`applied` 表示实际写回。阅读器会话只传递消费后的各层结果。

标注数据按 `decision_id` 关联 `selected_option_id`。教师软目标按同一裁决点的 `options` 顺序排列，挂靠头与 `candidate_heads` 顺序一致。训练、校准和盲测按原文来源分组隔离。教师和学生分别按 UniDic 边界平均池化，隐藏层用可训练的 768 到 256 维投影对齐。蒸馏温度为 3，软目标、监督分类、表征对齐的权重分别为 0.7、0.3、0.1。义项使用类别加权 Focal Loss，挂靠使用交叉熵。

## 模型与导出

[模型定义](../../scripts/system1/model.py)采用 24,000 项 Unigram 词表、128 维嵌入、256 维隐藏层、8 层 RoPE、4 个注意力头、640 维 SwiGLU 和 RMSNorm。按词素训练分词器，启用字节回退。训练时按等长输入组批。短于 15 字或无谓语时在句首加入上句末尾至多 32 个子词。全长含起始符最多 128 个子词，保留完整词素，超出范围的裁决点沿用规则。

| 图 | 输入 | 输出 |
| --- | --- | --- |
| encoder | int64 [1, L, 4]，依次为子词 ID、UPOS、粗依存标签、引号深度 | float32 [1, L, 256] |
| sense | float32 [N, 1024]，依次为依存项、中心项、逐元素乘积、起始符向量 | float32 [N, 192] |
| attachment | float32 [M, 512]，依存项与候选中心项拼接 | float32 [M, 1] |

[导出脚本](../../scripts/system1/export.py)提供 `train_tokenizer`、`encode` 和 `catalog_slots`。义项键为 `entry_id::sense_id`（含可拆分构式的 `::idiomatic` 与 `::literal_split` 槽位），四个语态键采用 `L4.passive_potential::` 前缀。当前共 172 个槽位，默认上限为 `SLOT_COUNT = 256`（已预留扩展空间）。增量训练传入原槽位列表以保留既有编号。推理按候选取出对应 logits，分别除以两头校准温度后归一化。

检查点字段为 `student`（模型 state_dict）、`tokenizer`（分词器 JSON 字符串）、`slots`（有序键列表）、`temperatures`（义项、挂靠两个正数）及 `resolver_id`（以 `sys1:` 开头）。使用 `python -X utf8 scripts/system1/export.py checkpoint.pt model_dir` 导出动态 INT8 模型。版本标识为 `readux.system1.rope8.v1`。

## 冻结与缓存

桌面执行器按文本、模型与裁决 ID 读取 `frozen_disambiguation_sources`，命中后复用分数。自动冻结随现有来源设置启用，实时模式跳过冻结读写。裁决 ID 包含句子输入、规则版本、目标位置与合法候选。模型摘要、改挂开关和冻结记录参与分析缓存键，词典目标缓存继承分析键。
