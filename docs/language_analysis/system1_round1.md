# 第一轮义项消歧

首轮共 32 个条目、109 个槽位。挂靠标注和训练安排在第二轮。阅读器并列展示「を、ものだ、ことだ、かと思う、次第」的有效义项，硬判命中项排在首位。「からは」系列、引用叠用及「だけで」系列按规则解释。35 个仅区分惯用与字面组合的构式按单义展示。「ため」保留原因、目的和受益者三种选择。

## 准则与配额

[单规则条目](../../configs/unidic-nlp/constructions/source/bundles/)内含准则，其余见[共用准则](../../configs/unidic-nlp/constructions/source/rubrics.json)。语态在工作台使用 passive_potential，槽位前缀为 L4.passive_potential。以下配额按每个条目计算。

| 条目 | 训练 | 校准 | 盲测 |
|---|---:|---:|---:|
| に、で、から、は、と、连体の、て从句 | 500–650 | 45–55 | 55–65 |
| も、が、より、でも、には、にも、とは、けど／が、と／たら、连用修饰、んだ、ていた、ため、という、语态 | 320–420 | 35–40 | 40–45 |
| とか、连体从句、ながら、のに、し、って、てしまった、だった、ようとする、つもりだ | 220–280 | 25–30 | 30–40 |

## 选书与采样

工作台 genre 使用单一体裁名。书目清单另记年代，按日文初刊年划分，例如 1900-1910 表示 1900 年至 1909 年。译本采用译文发表年，待核实的年份留空。训练、校准、盲测按作者隔离，译本同时检查译者。书内对照单列。

| 集合 | 体裁 | 书目 | 分析单元 | 目标条数 |
|---|---|---|---:|---:|
| mixed | 现代小说 | 吾輩は猫である | 475 | 1400 |
| train | 轻小说 | 涼宮ハルヒの憂鬱 | 80 | 1100 |
| train | 轻小说 | 安達としまむら 2 | 75 | 1000 |
| train | 轻小说 | わたしが恋人になれるわけないじゃん、ムリムリ！ | 75 | 1000 |
| train | 轻小说 | 幼女戦記 1 | 90 | 1100 |
| train | 轻小说 | Re：ゼロから始める異世界生活 短編集４ | 70 | 900 |
| train | 推理小说 | 不連続殺人事件 | 75 | 900 |
| train | 现代小说 | 人間失格 | 60 | 800 |
| train | 历史小说 | さぶ | 70 | 800 |
| train | 说明文 | 哲学入門 | 80 | 1000 |
| train | 法律条文 | 日本国憲法 | 70 | 800 |
| train | 散文、随笔、传记 | 古寺巡礼、陰翳礼讃、ファラデーの伝 | 各 30 | 共 900 |
| calibration | 轻小说 | 文学少女シリーズ 01 | 80 | 650 |
| calibration | 推理小说 | 怪人二十面相 | 80 | 550 |
| blind_test | 轻小说 | 組織の宿敵と結婚したらめちゃ甘い | 90 | 750 |
| blind_test | 戏剧、现代小说、现代小说 | かもめ、羅生門・鼻、変身 | 各 35 | 共 750 |

1. 按章节均匀随机选取冻结单元，记录书号和单元号。先从《吾輩は猫である》和一部轻小说各取每项 30–50 例，核对准则与硬判边界。按[条目工作流](disambiguation_entry_workflow.md)处理误匹配，准则修订后再扩大标注。以条目配额为准，按缺口增加同体裁训练单元。
2. 训练集约 11900 条，人工约 2700 条。稀有义项可定向补至 30–50 条，记为 manual。DeepSeek 按条目附最新版准则，最低置信度的 20%–25% 全审，其余随机复核 10%。一致率达到 92% 放行，90% 至 92% 扩大抽检，低于 90% 修订后重新合成。确认、改选、放行分别对应 llm_verified、llm_corrected、llm_synth。
3. 校准约 1200 条、盲测约 1420 条，均采用 random 与 human，关闭辅助。导出允许训练集包含 manual 和已放行的合成数据，关闭 include_manual_eval。核对句子交集为零、跨作者集合无重叠。mixed 的书内对照按句隔离。
4. 蒸馏池从其他冻结书中按体裁抽取 3000–5000 个单元，排除评测作者及重复句。每行保存原始 sentence 和 point 对象，目标 15 万至 25 万条。分词器另备 50 万至 100 万个训练语料词素，每行一个表层串。

## Colab L4

上传 scripts/system1 目录和编译产物 construction_matcher.json。在 data 目录放置 train.jsonl、calibration.jsonl、blind_test.jsonl，可选 unlabeled_distill.jsonl.gz 和 surfaces.txt。缺少后者时按训练集和蒸馏池顺序取前一百万个词素。以下命令从上传目录执行，使用 Colab 自带的 PyTorch。

```bash
pip install 'transformers>=4.50,<5' onnx onnxruntime scikit-learn scipy
python scripts/system1/train_teacher.py data out --matcher construction_matcher.json
python scripts/system1/train_student.py data out
python scripts/system1/calibrate_and_eval.py data out --resolver round1-v1
```

教师按 UniDic 词界执行 WordPiece。学生使用 24k Unigram 和八层 RoPE。每轮以校准集宏平均 F1 选优，断点保存在 out 下的 *_last.pt，同一配置追加 --resume 恢复。在线蒸馏使用温度 3，KL、词素余弦距离、监督损失系数分别为 0.7、0.1、0.3。人工和改选权重为 1，确认合成为 0.9，未逐条复核的合成为 0.6。

检查 baseline_metrics.json 和 blind_eval_report.json。温度只用校准集拟合。盲测按全部、跨作者、书内及逐条目汇报。规则增益仅统计存在默认项的样本，语态单看模型表现。阈值 0.85，目标精确率 90%，核心助词 92%，ECE 至多 0.04。高置信净改对数不大于零或精确率低于 85% 时列入 deep_reasoning 建议，先核查 insufficient 中的无覆盖项，再通过工作台调整分档。盲测用于选档后，下一轮另留独立评测集。

将 READUX_SYSTEM1_DIR 指向下载的 out/system1_v1，设置 READUX_SYSTEM1_REPAIR=0。挂靠头仅用于协议兼容。用同一输入核对桌面端与 ONNX Runtime 的候选顺序、概率和写回结果。正式模型目标为 25 MB 以内、桌面 CPU 每句 8 ms 以内。报告中的 mean_ms 按单个裁决点独立编码计时。
