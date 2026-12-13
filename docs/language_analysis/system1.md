# L10 联合消歧与局部挂靠修复

## 应用入口

桌面端在创建 `AnalysisEngine` 时读取 `READUX_SYSTEM1_DIR`。该目录应包含 `manifest.json`、`tokenizer.json`、`encoder.onnx`、`sense.onnx` 和 `attachment.onnx`。ONNX Runtime 动态库可放在同一目录，或由 `ORT_DYLIB_PATH` 指定绝对路径。重启后可从状态字段 `system1` 查看加载结果、模型摘要、挂靠开关和加载错误。

正式权重待训练。未配置模型时，桌面端和 WASM 均保留规则主选与候选，L7 保留原边。临时随机权重只用于验证模型协议。挂靠写回默认关闭，评估时设置 `READUX_SYSTEM1_REPAIR=1` 开启。默认启用前需在独立样本中确认负向改错率低于 1%，净收益为正，且环路和引号越界均为零。

## 数据流

[统一装配](../../crates/readux-nlp/src/unify.rs)为一个分析单元建立一次裁决上下文。句子以 L7 逻辑句编号，每句最多执行一次编码。两轮分类共享同一句的词素向量。

1. L7 完成逻辑句、引号域与小句分析后，对跨分句论元、连体修饰、引号内外谓语、并列中顿生成 2 至 3 个文节候选。原边参与竞争。新边概率达到 0.90 时再次核对逻辑句、引号域和祖先链。改挂后重新计算小句，再构建词组、修饰关系和基础格。
2. L9 根据[分档配置](../../configs/unidic-nlp/constructions/source/disambiguation.json)处理形态确定项和硬判分支。其余多义实例与 L4 的被动、可能、尊敬、自发用法共同形成第二轮裁决。义项概率达到 0.85 时更新主选、显示字段和状态。关联构式的关系复用构式裁决，复句关系和语法索引在裁决后生成。
3. 剩余候选沿用规则主选。双层引号、无谓语或超过 64 个词素且有并列嵌套的低置信裁决标记为深层推理。初始深层推理项保留候选，暂缓 System 2。

`candidate_pools` 可按规则 ID 缩小可选范围，缺省取词条全部义项。硬判分支独立于模型候选池。例如有谓语的「で」可选场所、手段、原因、范围，无谓语时由规则处理。修改配置后依次执行 `npm run constructions:build` 和 `npm run constructions:check`。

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

[导出脚本](../../scripts/system1/export.py)提供 `train_tokenizer`、`encode` 和 `catalog_slots`。义项键为 `entry_id::sense_id`，四个语态键采用 `L4.passive_potential::` 前缀。当前占用 103 个槽位。增量训练传入原槽位列表以保留既有编号。推理按候选取出对应 logits，分别除以两头校准温度后归一化。

检查点字段为 `student`（模型 state_dict）、`tokenizer`（分词器 JSON 字符串）、`slots`（有序键列表）、`temperatures`（义项、挂靠两个正数）及 `resolver_id`（以 `sys1:` 开头）。使用 `python -X utf8 scripts/system1/export.py checkpoint.pt model_dir` 导出动态 INT8 模型。版本标识为 `readux.system1.rope8.v1`。

## 冻结与缓存

桌面执行器按文本、模型与裁决 ID 读取 `frozen_disambiguation_sources`，命中后复用分数。自动冻结随现有来源设置启用，实时模式跳过冻结读写。裁决 ID 包含句子输入、规则版本、目标位置与合法候选。模型摘要、改挂开关和冻结记录参与分析缓存键，词典目标缓存继承分析键。
