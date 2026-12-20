# System 1 Route A 第四轮架构升级与管线打磨方案

更新日期：2026-12-21  
适用分支：`feat/system1-distill`  
前置基线：Run 2（`ec246c6`，`train=4734 / val=536 / validation=560`，无标蒸馏池 `168,669` 点，10/32 活跃类别）

---

## 1. 基线诊断与核心约束

### 1.1 Run 2 实测基线与瓶颈

| 指标 | 教师 (`modernbert-ja-310m`) | 学生 Route A (`10L, lr=4e-5`) | 差距 / 问题 |
| :--- | ---: | ---: | :--- |
| Val Accuracy | `0.8792` | `0.8254`（OOF `0.8076`） | 师生落差 `-5.4%` |
| Val `macro_f1_stable` | `0.8498` | `0.7748`（OOF `0.7181`） | 师生落差 `-7.5%` |
| Val Loss | `0.4115` | `0.5797` | 蒸馏池 `kl=0.1165, gn=5.33` 未收敛；`sup=0.0164` 过拟合 |
| 高置信覆盖 / 精确率 (`>=0.85`) | — | `62.5%` / `91.71%` | `de`/`kara`/`ha`/`no` 落入 `deep_reasoning` |
| 全局 ECE / 分项 ECE | — | `0.0350` | `de=0.132, kara=0.166, yori=0.213` 校准偏糙 |
| 包体 / 单线程耗时 | — | `18.93 MB` / `8.63 ms` | 6–8 ms 均满足体验需求，欢迎适度体积换性能 |
| `cross_author` 评估样本 | — | `0`（100% `in_book`） | `split()` 整作者抽取过严，跨作者泛化未测 |

### 1.2 硬约束与取舍原则

1. **桌面 ONNX 接口协议不变**：`encoder.onnx` 保持 `[1, L, 4] -> [1, L, 256]`，`sense.onnx` 保持 `[N, 1024] -> [N, 256]`，零改动兼容现有 `crates/readux-system1/src/model.rs`。
2. **欢迎体积换性能（除非边际收益不足）**：默认保留 10 层主干（同时提供 7L/8L 结构化选层开关供对照）、`sense.onnx` 保留 FP32 不量化、升级 `Heads.sense` 容量。
3. **范围边界**：
   - 本轮在仓库内落地 **方向 1–3 的训练架构与导出改动** + **数据集/导出/验证/审计管线全部打磨项**；
   - **方向 4（桌面端自适应阈值/Margin 路由与 `readux-system1` 联调）**留待本机本地集成开发，本方案仅预留清晰边界。

---

## 2. 训练架构升级设计（方向 1–3）

### 2.1 方向一：修复训练目标、对齐投影与三阶段优化（零推理成本）

1. **按锚点深度拆分独立投影层（`train_teacher.py`）**
   - 将原先跨 3 个锚点复用的单个 `Linear(teacher_dim, 256)` 替换为 `nn.ModuleList([nn.Linear(teacher_dim, 256) for _ in range(3)])`，分别对接浅/中/深三层隐藏态，消除不同深度子空间干扰。
   - 对齐损失升级为 `1 - cos(w, p(t)) + 0.2 * SmoothL1(normalize(w), normalize(p(t)))`。保存和导出检查点时剥离 `projections.*`，零推理开销。
2. **修复学生监督损失类权重 + 缓解有标样本 KL/CE 冲突**
   - 学生 `supervision` 补回 `classes[p[:, 6]]` 逆频类权重，并加入合法槽位 masked `label_smoothing=0.03`（教师保持 `0.05`）。
   - 对批次中带有真值标签（`y >= 0`）的样本，将其 KL 权重乘以 `--labelled-kl-weight`（默认 `0.3`），防止教师错误软标签压制真值监督。
3. **三阶段课程调度 + 模型 EMA**
   - **Stage 1（冻结预热，默认 2 ep）**：冻结 `encoder.base`，高学习率（`5e-4`）先对齐 `heads`、`structure` 和 3 个 `projections`。
   - **Stage 2（主蒸馏，默认 22 ep）**：解冻主干，Route A 默认峰值 `lr=8e-5`（`llrd=0.92`），充分收敛 16.8 万无标池。
   - **Stage 3（低 LR 校准精修，默认 `--polish-epochs 2`，`--polish-lr 1.5e-5`）**：以有标样本为主 + 轻权重无标 KL（`0.2`）锚定防遗忘，拉回被无标池多数类冲偏的长尾槽位。
   - **Model EMA（`--ema-decay 0.996`）**：在 Stage 2 起维护影子权重并在验证集上同步评估，自动保存 raw 与 EMA 中的更优权重，消除 epoch 间 2%+ 震荡。

### 2.2 方向二：升级蒸馏信号（双教师集成 + DKD + 熵置信度加权）

1. **双架构多教师集成蒸馏（`compare_teachers.py` + `extract_teacher_cache.py`）**
   - 对比完 `modernbert-ja-310m` 与 `bert-large-japanese-v2` 后，自动在 `val` 上分别拟合温度 `T_k`，按验证 NLL 生成融合权重（默认写入 `ensemble_teachers.json`）。
   - `extract_teacher_cache.py --ensemble` 在提取缓存时：
     - **隐藏层 3-anchor 目标**固定取主同家族 `modernbert-ja-310m`（保持几何同构）；
     - **软标签分布**取多教师校准概率加权融合 `p_ens = sum(w_k * softmax(z_k / T_k))`，以 `log(p_ens)` 写入 `soft`，实现“跨架构教师互补 + 同家族表征对齐”。
   - 同步输出 **`teacher_disagreement.json`**（无标池中双教师各自高置信但预测冲突的 Top-200 难句），直接服务下一轮主动学习补标。
2. **解耦知识蒸馏（DKD）与教师熵加权（`train_teacher.py`）**
   - 支持 `--kd-mode kl|dkd`（默认 `dkd`，`--dkd-alpha 1.0`, `--dkd-beta 2.5`）：在 `active_pos` 合法活跃槽位掩码内，将蒸馏拆分为目标类二元 KL（TCKD）与非目标类条件分布 KL（NCKD），显著提升小模型对多义项暗知识（`de`/`ni`/`kara`）的吸收率。
   - 支持 `--conf-weight`（默认开启）：对无标池样本按归一化教师熵计算权重 `w = clamp(1 - H(p_t)/log(K), 0.25, 1.0)`，抑制高熵模糊句的梯度噪声。
3. **蒸馏池稀有活跃类别轻度均衡（`--pool-balance`）**
   - 对无标池中含稀有活跃类别（如 `yori / kara / passive_potential / no_attributive`）的句子在每个 epoch 做轻度重复采样，缓解多数助词梯度淹没。

### 2.3 方向三：架构感知选层、SwiGLU 分类头与 ONNX 导出增强

1. **ModernBERT 全局注意力周期感知选层（`prune_modernbert.py`）**
   - 默认保持 **10 层全量**（`layers=None`，优先性能）。
   - 当指定 `--layers`（或显式 `--layer-indices`）做轻量化对照实验时，不再暴力截断丢弃顶层全局注意力（Layer 9）：
     - `7` 层自动选用 `[0, 1, 2, 3, 5, 7, 9]` → 重编号 `0..6` 后，`layer_idx % 3 == 0` 恰好命中原 `0, 3, 9` 三层原生全局注意力；
     - `8` 层自动选用 `[0, 1, 2, 3, 4, 6, 8, 9]`。
2. **升级 `Heads.sense` 为残差 SwiGLU 瓶颈块（`model.py`）**
   - 严格保持输入 `[N, 1024]`、输出 `[N, 256]` 外部协议不变；
   - 内部升级为 `LayerNorm(1024) -> SwiGLU(1024 -> 512) -> Dropout(0.15) -> Linear(512, 256) + Residual(1024 -> 256) -> LayerNorm(256) -> Linear(256, 256)`（通过 `--sense-head swiglu|mlp` 兼容旧检查点，并在 `student_best.pt` 中持久化 `sense_head` 配置）。
   - 体积仅增加约 `~1 MB`，每句耗时增加 `< 0.05 ms`，换取 `de / ni / kara / ha` 更强的非线性特征交互能力。
3. **ONNX 预优化 + `sense.onnx` 保留 FP32 + 量化差分审计（`export.py` + `calibrate_and_eval.py`）**
   - 在 `quantize_dynamic` 前执行 ONNX Runtime 离线图优化（`ORT_ENABLE_EXTENDED` 常量折叠与算子融合），免费提速 CPU 推理。
   - **`sense.onnx` 保持 FP32 不量化**（体积极小，彻底消除输出 logits 量化抖动对温度校准和 ECE 的破坏）。
   - `calibrate_and_eval.py` 同步评测 FP32 与导出后量化模型的准确率和 ECE，写入 `quantization_audit` 字段。

---

## 3. 数据集、导出与验证管线打磨（P0 + P1）

| 编号 | 痛点 | 具体修复方案 | 涉及文件 |
| :--- | :--- | :--- | :--- |
| **P0-1** | 先导 `split()` 整作者硬约束导致 `cross_author=0` | 改为“优先保底锁 1–2 个体量合适的自然作者/整书进 `held`（允许单槽位配额放宽至 `1.35x`），再用剩余配额逐句补齐稀有槽位”；导出结束打印 `eval_scope` 分布，`cross_author==0` 时显式警告 | `scripts/system1/round1.py` |
| **P0-2** | Pilot 模式下评估书/作者的其他句子会漏进 `unlabeled_distill` | 将 `val/validation` 中划为跨作者/跨书的 `book_id` 与 `author` 同步加入蒸馏池黑名单 | `scripts/system1/round1.py` |
| **P0-3** | Formal 模式下 `val` 与 `calibration` 复用同一批样本导致温度校准偏乐观 | Formal 模式下若无独立 `val.jsonl`，自动从 `train` 内部按整书/整作者切出约 10% 作为内部 `val` 专供早停选优，确保 `calibration` 纯净只做校准 | `scripts/system1/prep_corpus.py`, `dataset.py` |
| **P0-4** | `audit_errors.json` / `teacher_review.json` 字符坐标偏移导致高亮错位 | 直接从 `sentence["tokens"]` + `dep_morpheme_range - morpheme_start` 提取 `dep_surface`、`head_surface` 与带 `【】` 标记的 `marked_text` | `scripts/system1/prep_corpus.py`, `audit_errors.py` |
| **P0-5** | Pilot 5 折 OOF 按句分组存在同书泄漏 & 缺少 FP32/INT8 量化审计 | OOF 优先按 `book_id` 分组（不足 5 本时退化到按句）；报告中补齐 `quantization_audit` 与完整训练超参/git commit 快照 | `scripts/system1/calibrate_and_eval.py`, `dataset.py` |
| **P1-1** | Python CLI 导出与桌面端 Rust 导出割裂（绕过 `overlay_point_from_catalog` 且漏 `chat_reserved`） | 新增 `crates/readux-cli/src/bin/system1-export.rs` 统一命令行导出入口（复用 Rust `export_pilot_pool`/`export_sets_with_options` 并自动调用 `round1.py`）；同步修复 `dataset.rs` 和 `round1.py` `FALLBACK_SQL` 中的 `chat_reserved` 过滤并在直连 SQLite 时显式打印告警 | `crates/readux-cli/src/bin/system1-export.rs`, `crates/readux-cli/Cargo.toml`, `crates/readux-annotation/src/dataset.rs`, `scripts/system1/round1.py` |
| **P1-2** | Colab Notebook 超参暴露不足、落选教师日志未回收、`--vocab` 写死 | Notebook 顶部暴露完整 Route 4 实验开关与透传参数；结果 zip 同步打包 `teachers/*/` 评估日志与 `teacher_disagreement.json`；`--vocab` 放宽为任意正整数 | `scripts/system1/round1.py`, `prep_corpus.py`, `compare_teachers.py` |

---

## 4. 递进实验矩阵（Colab 实操路线）

| 批次 | 实验目标 | 核心开关配置 | 重点观察指标 |
| :--- | :--- | :--- | :--- |
| **Exp 1** | 管线修复 + 方向一/三基线验证 | `ROUTES="A"`, `STUDENT_A_LAYERS=None` (10L), `SENSE_HEAD="swiglu"`, `KD_MODE="kl"`, `EMA_DECAY=0.996`, `STUDENT_A_LR=8e-5`, `STUDENT_EPOCHS=22`, `POLISH_EPOCHS=2` | `cross_author > 0`、`quant_drop`、F1_stable 相对 Run 2 提升幅度、epoch 震荡是否收敛 |
| **Exp 2** | 蒸馏信号上限（方向二） | 在 Exp 1 基础上开启 `TEACHER_ENSEMBLE=True`, `KD_MODE="dkd"`, `CONF_WEIGHT=True`, `POOL_BALANCE=True`（并单跑一次 `TEACHER_STRUCTURE=True` 消融） | 师生落差是否收窄至 `2–3%` 内、`de / kara / ha / no` 分项精确率与 ECE、`teacher_disagreement.json` 难句质量 |
| **Exp 3** | 体积/速度帕累托对照 | 对比 `10L vs 7L([0,1,2,3,5,7,9])`、`VOCAB_SIZE=24000 vs 32000` | 确认 10L/32k 相对 7L/24k 的边际精度收益是否值得对应体积与耗时 |
| **Exp 4（本机本地集成）** | 桌面端路由与正式盲测 | 在本机对接 `crates/readux-system1` 分词条阈值/Margin 路由，并用 `formal` 模式锁定跨作者 `blind_test` | 跨作者 `prec >= 0.85`、`ECE <= 0.04`、正式上线封版 |
