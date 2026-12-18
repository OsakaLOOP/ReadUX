# L10 联合消歧与局部挂靠修复

第一轮只训练义项，详见[条目、语料配额和 Colab 操作](system1_round1.md)。挂靠标注与训练安排在第二轮。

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

## 消歧标注与数据集

桌面端打开「消歧标注 → 语料与配额」，填写作者或来源组、体裁和数据集。同一作者使用统一名称，笔名、合著或同系列作品可共用一个来源组。首次入池时锁定分组，相同正文仅收录一次。SQLite 中的 `corpus` 记录书籍及其有效正文版本，`pool` 视图供统计、抽样和导出共用。书架中的作者信息用于预填。

1. 首次采集可随机提取 10 个分析单元，或继续提取全书。分布表按条目、体裁、集合统计已提取的候选。各条目默认分配训练 50 条、校准和盲测各 10 条，自动配额优先计入已完成和已领取的样本，再按各体裁的候选余量分配。手动修改后立即保存，可恢复自动分配。「继续先导」优先选择有待办的条目，交替展示不同体裁的样本。同一体裁内按各书已抽取数分配新样本。
2. 在训练集开展先导标注，参照 50 至 100 条人工样本整理判例。用「疑问」和备注记录边界情况，在「条目准则」编辑纯文本。切换条目时保留本次会话的草稿，按 Ctrl+Enter 保存。同步规则和刷新当前单元时保留跨书队列与当前样本。保存后，[准则文件](../../configs/unidic-nlp/constructions/source/rubrics.json) 中对应条目的版本递增。单条辅助和批量合成都在请求时读取通用指令及该条目的准则。将准则文件随规则一同提交可保留修改历史。
3. 在源码工作区内通过「应用分档」调整条目，或编辑规则源文件后点击「同步规则」。工作台调用 [分档脚本](../../scripts/annotation_policy.py) 编译目录，同步分档、候选和释义。候选变化时原判断留待复核。匹配条件、硬判分支的变化需要重新编译桌面程序，再用「刷新本段」分析目标单元。单书已确认和疑问导出保留待复核样本。旧库首次打开书籍时按正文版本迁入，旧规则版本的重复记录保存在原库。
4. 从训练集选择「合成」，按当前准则生成待审样本，可暂停并继续。低置信度队列按模型自报的置信度升序排列，随机抽检比例按该组剩余待审数计算。确认原建议记为 `llm_verified`，改选或调整分布记为 `llm_corrected`。模型成功返回后，批量合成样本记为 `llm_synth`，单条辅助建议记为 `llm_assist`。取消发送时，未处理样本仍可参与人工抽样。
5. 选择导出目录后写入 `train.jsonl`、`calibration.jsonl` 和 `blind_test.jsonl`，同名文件会被覆盖。所有集合排除待复核、疑问和跳过的样本。训练集默认包含人工确认的自选和历史标注，未审批量合成需单独勾选。校准和盲测只接收 `origin=random` 且已审阅的样本，人工、AI 和 API 标注同等计入。

[数据读取接口](../../scripts/system1/dataset.py) 的 `examples(directory, split)` 依次返回原句输入、裁决点、标签索引和可选软目标。义项按 `options` 排列，挂靠按 `candidate_heads` 排列。样本的 `book_id`、`text_version` 和 `offset` 用于定位原文，`origin` 记录抽样来源，`provenance` 记录标注来源和复核结果。模型建议保留 `model`、`rubric_version`、`confidence`、`suggestion` 和 `reason`。

## 样本协议

`readux-nlp decisions [--ginza]` 从标准输入按行读取日文，每行输出一个 UTF-8 JSON 对象。带 `--ginza` 时使用完整分析服务和现行冻结策略，采集挂靠样本时使用此模式。原始训练语料采集时清除模型目录设置，保留原始挂靠与规则主选。

[协议定义](../../crates/readux-nlp/src/disambiguation/schema.rs)中，`sentences` 按逻辑句存储原文、相邻句和词素输入。`decisions[].point.logical_sentence_idx` 引用对应句子。字符、词素范围均为分析单元内左闭右开区间，字符按 Unicode 标量计数。句内词素行号等于全局下标减去 `morpheme_start`。每个裁决点包含目标、候选、默认项和池化区间。`outcome` 保存校准概率、选择和模型来源，`applied` 表示实际写回。阅读器会话只传递消费后的各层结果。

标注数据按 `decision_id` 关联 `selected_option_id`。教师软目标按同一裁决点的 `options` 顺序排列，挂靠头与 `candidate_heads` 顺序一致。训练、校准和盲测按原文来源分组隔离。教师和学生分别按 UniDic 边界平均池化，隐藏层用可训练的 768 到 256 维投影对齐。蒸馏温度为 2，软目标、监督分类和表征对齐的权重分别为 1、0.8、0.2。详见[训练流程](system1_round1.md)。

## 模型与导出

[模型定义](../../scripts/system1/model.py)采用 24,000 项 Unigram 词表、128 维嵌入、256 维隐藏层、8 层 RoPE、4 个注意力头、640 维 SwiGLU 和 RMSNorm。按词素训练分词器，启用字节回退。训练时按等长输入组批。短于 15 字或无谓语时在句首加入上句末尾至多 32 个子词。全长含起始符最多 128 个子词，保留完整词素，超出范围的裁决点沿用规则。

| 图 | 输入 | 输出 |
| --- | --- | --- |
| encoder | int64 [1, L, 4]，依次为子词 ID、UPOS、粗依存标签、引号深度 | float32 [1, L, 256] |
| sense | float32 [N, 1024]，依次为依存项、中心项、逐元素乘积、起始符向量 | float32 [N, 256] |
| attachment | float32 [M, 512]，依存项与候选中心项拼接 | float32 [M, 1] |

[导出脚本](../../scripts/system1/export.py)提供 `train_tokenizer`、`encode` 和 `catalog_slots`。义项键为 `entry_id::sense_id`（含 `construction.tame::literal_split`），四个语态键采用 `L4.passive_potential::` 前缀。首轮共 109 个槽位，默认上限为 `SLOT_COUNT = 256`（已预留扩展空间）。增量训练传入原槽位列表以保留既有编号。推理按候选取出对应 logits，义项先加槽位偏置，再按条目温度归一化，缺省采用全局温度。

检查点字段为 `student`（模型 state_dict）、`tokenizer`（分词器 JSON 字符串）、`slots`（有序键列表）、`temperatures`（义项、挂靠两个正数）及 `resolver_id`（以 `sys1:` 开头）。使用 `python -X utf8 scripts/system1/export.py checkpoint.pt model_dir` 导出动态 INT8 模型。版本标识为 `readux.system1.rope8.v1`。

## 冻结与缓存

桌面执行器按文本、模型与裁决 ID 读取 `frozen_disambiguation_sources`，命中后复用分数。自动冻结随现有来源设置启用，实时模式跳过冻结读写。裁决 ID 包含句子输入、规则版本、目标位置与合法候选。模型摘要、改挂开关和冻结记录参与分析缓存键，词典目标缓存继承分析键。
