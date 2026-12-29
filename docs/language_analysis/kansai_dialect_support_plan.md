# 常见关西方言支持、完善与预处理修复设计与实施记录

- **日期**：2026-12-30
- **范围**：词法预处理修复（`readux-nlp`）、L4 活用算子与前接路径（`morphology/source/`）、语法讲解词条（`grammar/source/`）、L9 连续活用分组（`constructions/source/`）与前端展示自环修复（`lookupPresentation.ts`）。
- **关联基线**：185 句 ReadUX vs Yomitan 对比评测报告（含原 100 句基线与扩展 85 句中的 `kansai_dialect` 18 句）及本次 149 句关西方言全类探针 + 226 句 `cwj`/`csj` 边界探针。

---

## 1. 问题现状与根因归类

通过对比评测报告与 375 句 `cwj`/`csj` 双语域实测，关西方言分析缺陷可归为三类独立根因：

### 1.1 UniDic 双语域分词与词形预处理缺陷

| 编号 | 现象与代表样例 | `cwj` / `csj` 实测错误 | 根因 |
| --- | --- | --- | --- |
| P1 | 五段カ行 `書かへん` / `書かへんかった` | `cwj`（及 `csj` 过去形）切分为 `書かへ[動詞/下一段-ア行/書き替える] + ん[ず]` / `んかっ[ない]` | UniDic 收录历史假名旧词条「書かへる（書き替える）」，抢占五段未然形 `書か` + `へん` 切分边界 |
| P2 | サ变/カ变否定变体前项误标（`せーへん`、`せへん`、`こーへん`、`けーへん`、`きいひん`、`きーひん`、`来いひん`、`しーひん`） | `せー`/`来い` 误标 `命令形`；`こー`/`きー`/`しー` 误标 `副詞`；`きい` 误标 `聞く(イ音便)`；`けーへん` 在 `csj` 拆为三连感叹词；`せへん` 在 `cwj` 标为 `文語サ行変格(す)` | 口语长音化未然形/连用形在 `cwj`/`csj` 缺少与 `助動詞-ヘン/ヒン` 的边界协同 |
| P3 | 五段ワ行ウ音便活用形误标（`買うて`、`買うてへん`、`買うたり`、`買うとる`、`違うた`、`払うて`、`洗うて`、`使うてもうた`） | 紧接 `て`/`た`/`たら`/`たり`/`とる` 的五段ワ行动词在 `cwj` 或 `csj` 中被标为 `終止形-一般` 或 `連体形-一般` | UniDic 将与终止形同形的ウ音便标错活用形，导致 L4 连用形条件断开，并引发前端独立 `て` 自环 |
| P4 | イ形容词ウ音便 + `なる` 误切（`白うなった`、`黒うなった`、`青うなった`、`丸うなった`、`軽うなった`、`冷とうなった`） | 拆为 `白/黒/青/丸/軽[名詞] + うなっ[動詞/唸る]`；`冷とう` 误标 `名詞/冷凍` | 词干后 `うなっ` 与动词「唸る（うなる）」同形冲突 |
| P5 | `寝とる` / `しとる` 误合并为单动词 | `寝とる`/`寝とっ`/`寝とら` 误标 `動詞/寝取る`；`しとる` 在 `cwj` 误标 `動詞/湿る` | UniDic 优先匹配单 token 动词 `寝取る` 与古/方言词条 `湿る(しとる)`，未拆出 `とる` 助动词 |
| P6 | 关西断定、确认、告知与口语缩约误标 | `ええやん` (`cwj`) 拆为 `や[未然]+ん[ず]`；`学生や。`/`中止や。` (`csj`) 标为 `終助詞`；`行くで。` (`cwj`) 标为 `接続助詞(て)`；`これええで` (`cwj`) 标为 `感動詞+格助詞`；`使うてもうた` (`cwj`) 标为 `副詞(もう)+た`；`雨やったら`/`雨やろう`/`学生やった` (`cwj`) 标为 `動詞(遣る)`；`そらちゃうやろ` (`csj`) 标为 `助動詞(ちゃう)`；`言わんといて`/`見んといて`/`暑うてかなわん` 标为 `文語助動詞-ム` 或合并 `見ん` | `cwj` 偏书面语模型缺少关西口语词类转移概率，`csj` 在部分句末/跨词位置与 `cwj` 标注口径不统一 |

### 1.2 L4 活用算子、接续规则与前接路径缺失

1. **关西否定助动词 `へん` / `ひん`（`助動詞-ヘン` / `助動詞-ヒン`）**：未登记算子与连接规则，导致 `pending`、`unattached_auxiliary` 及接过去形 `へんかった`/`ひんかった` 触发 `past:0` 诊断。
2. **关西断定助动词 `や`（`助動詞-ヤ`）及其派生**：未登记 `kansai_copula`（`や`）、`kansai_copula_past`（`やった`）、`kansai_yaro`（`やろ`/`やろう`），且 `volitional` 未排除 `助動詞-ヤ`，`tara_condition`/`enumerative`/`nominalization` 及下游路径未覆盖 `助動詞-ヤ`。
3. **西日本/关西体貌助动词 `とる` / `どる`（`ておる` 缩约）**：未在 `contracted` 补助组登记 `kansai_toru`，导致全部 `食べとる`/`読んどる`/`知っとる`/`待っとった` 落入 `pending` 与 `past:0`。
4. **关西轻敬语助动词 `はる`**：未登记 `kansai_haru`，导致 `帰りはった`/`勉強しはる`/`来はらへんかった` 落入 `pending` 与 `past:0`。
5. **关西高频连用/缩约补全**：
   - `te_shimau` 补助词表未收录关西缩约 `まう`（`忘れてまう`、`使うてもうた`、`食べてまった`）；
   - `adjectival_change` 连接条件仅放行 `連用形-一般`，未放行 `連用形-ウ音便`（导致 `白うなった`/`寒うなってきた` 无法合并为单链家族）；
   - `negative_ba` 仅支持 `助動詞-ナイ` 融合形，未支持关西/口语 `助動詞-ヌ/仮定形-融合`（`書かなあかん`/`行かなあかん`/`せなあかん`）；
   - `contracted_te_oku` 未支持否定拨音便 `ん + とく`（`言わんといて`/`見んといて`）。

### 1.3 讲解词条、L9 分组与前端自环

- 新增关西方言算子需要配套纯净中文语法讲解词条（`grammar/source/bundles/kansai_dialect_20261230.json`），确保所有 hit 具备摘要、接续、双语例句与规则树。
- L9 `e1_morphology_groups.json` 需将 `kansai_negative`、`kansai_copula`、`kansai_copula_past` 纳入对应连续活用分组（过去否定、否定判断、过去断定、断定原因/转折/逆接）。
- 前端 `lookupPresentation.ts` 中 `transitionDescription` 对 `input === output` 独立词元仍拼出 `X → X` 自环文本，需改为输出规范原形/描述。

---

## 2. 架构设计与防误伤边界

### 2.1 统一预处理层：`crates/readux-nlp/src/dialect_preprocess.rs`

在 `readux-nlp/src/unify.rs` 的 `build_layer_b1`、`assemble_pre_l9`、`assemble_pre_l9_from_b1` 入口处统一调用幂等函数 `normalize_source_analysis` / `normalize_source_tokens`：

- **统一生效**：覆盖桌面端（Tauri）、CLI（`readux-nlp`）、静态 Web（`readux-wasm`）及离线缓存重建链路；同步修正 `SourceRun.token_range` 与 `token.index`。
- **坐标严格守恒**：重切分或合并均严格按字符区间 `[start, end]` 与 UTF-8 字节区间切分，不改变原文长度与任意未命中 token 的坐标，保持与 GiNZA 外部对齐索引兼容。
- **防误伤约束**：
  - `寝とる` 仅在平假名表记 `寝と*`、同分句无 `格助詞「を」`、且后不接 `れ`/`られ`（受身）时拆分；保护 `彼女を寝とる`、`人の妻を寝取った`、`寝とられた`。
  - `しとる` 仅在纯平假名 `しと*` 被标为 `湿る` 时拆分；保护汉字 `湿る`。
  - `やっ`/`やろう` (`遣る`) 仅在紧跟 `形状詞`、`準体助詞`、用言/助动词终止形，或受控非动作谓语名词（如 `雨`/`晴れ`/`学生`/`嘘`/`ほんま`/`中止`/`休み`/`暇`）且无 `を` 时恢复为 `助動詞-ヤ`；保护标准语 `ゲームやった`、`勉強やろう`、`明日やろう`、`宿題やったら`、`それやった`。
  - `白うなった` 类重切分仅匹配受控イ形容词单字词干表 + `唸る(うな*)`，不干扰合法主谓结构。
  - `ん(文語助動詞-ム)` 仅在 `〜んといて` 或同句具备明确关西形态标记且前接 `かなわ`/`わから`/`しら`/`あか` 时恢复为否定 `助動詞-ヌ`，不干扰 `戦はん`/`行かむ`/`出発せんとする` 等文言意向表达。

### 2.2 L4 规则与词条设计

| 算子 ID | 所属文件 | 执行器 | 概念 ID | 对应形态 |
| --- | --- | --- | --- | --- |
| `kansai_negative` | `operators/verb.json` | `verb_cycle+i_adjective_conversion` | `grammar.auxiliary.hen` | `へん`、`ひん`、`へんかっ`、`ひんかっ` |
| `kansai_copula` | `operators/judgement.json` | `na_adjective_judgement` | `grammar.auxiliary.ya` | `や`（断定/否定前接） |
| `kansai_copula_past` | `operators/judgement.json` | `na_adjective_judgement` | `grammar.auxiliary.yatta` | `やった` |
| `kansai_yaro` | `operators/judgement.json` | `na_adjective_judgement` | `grammar.modality.yaro` | `やろ`、`やろう` |
| `kansai_toru` | `operators/auxiliary.json` | `auxiliary_verb`（`contracted`） | `grammar.auxiliary.toru` | `とる`、`どる`（`ておる` 缩约） |
| `kansai_haru` | `operators/verb.json` | `verb_cycle` | `grammar.auxiliary.haru` | `はる`（轻敬语） |

同步在 `paths/explicit.json` 中：
1. 新增 `kansai_negative`、`kansai_copula`、`kansai_copula_past`、`kansai_toru`、`kansai_haru` 路径规则；
2. 将 `助動詞-ヘン` / `助動詞-ヒン` 同步到依赖 `助動詞-ナイ` 分类的下游路径（`past`、`tara`、`enumerative`、`judgement_modality`、`to_condition`、`kara_connection`、`kedo_connection`、`noni`、`node`、`rashii`、`mitai`、`sou`、`you`、`hazu`、`kamoshirenai`、`nara`、`nominalization` 等）的对应分支与 `exclude_ctypes`，保证每步路径唯一匹配；
3. 将 `kansai_copula` / `kansai_copula_past` 同步到下游 `previous_operators` 列表；
4. 在 `contracted_te_oku` 补充否定拨音便 `ん` 接续路径，在 `te_shimau` 补充 `まう` 补助词元与显示变体。

---

## 3. 实施进度与验证记录

- [x] 问题探针与根因定界（149 句关西全类探针 + 226 句边界探针）
- [x] Rust 词法预处理模块 [dialect_preprocess.rs](../../crates/readux-nlp/src/dialect_preprocess.rs) 与 [unify.rs](../../crates/readux-nlp/src/unify.rs) 接入
- [x] L4 活用算子、规则、路径与 6 条关西词条（[kansai_dialect_20261230.json](../../crates/readux-core/resources/grammar/source/bundles/kansai_dialect_20261230.json)）编译校验通过
- [x] L9 E1 连续活用分组（[e1_morphology_groups.json](../../configs/unidic-nlp/constructions/source/rules/e1_morphology_groups.json)）与前端 [lookupPresentation.ts](../../src/reader/lookupPresentation.ts) 自环收口
- [x] 全量回归验证（Rust 单测/集成测试、前端单测、149 句双语域关西探针与 185 句基准复测）

---

## 4. 最终验证与对比实测结果

### 4.1 规则编译与测试矩阵

| 校验项 | 命令 | 结果 |
| --- | --- | --- |
| 活用规则校验 | `npm run morphology:check` | 通过（163 个 operator、158 组规则、690 条路径） |
| 语法讲解库校验 | `python -X utf8 scripts/build_grammar_catalog.py --check` | 通过（237 概念、252 义项、225 讲解） |
| L9 构式与连续活用校验 | `npm run constructions:check` | 通过（288 构式、65 关系、38 连续活用、377 词条、103 回归用例） |
| 前端类型检查与单测 | `npm run check:fast` | 通过（`vue-tsc` 零报错、`test:ui:quiet` 230/230、`test:backend:quiet` 1/1） |
| Rust 核心库单测 | `cargo test -p readux-nlp -p readux-construction --lib -q` | 通过（`readux-nlp` 85/85、`readux-construction` 23/23） |
| Rust 端到端形态集成测试 | `cargo test -p readux-core --test p4_language -q` | 通过（16/16，含新增 `kansai_dialect_preprocessing_and_morphology_regression` 及标准语防误伤反例） |

> 注：`l9_construction_regression` 中 10/11 通过，唯一失败用例 `l9_covers_eight_regression_cases_and_boundary_fixes`（`"しかも昨日のきょうで。"` 格助词 `で` 义项）源于工作区既有未提交的 `relation.case.*` / `semantic_sets.json` 改动，已通过 `inspect_l9_sentence.py` 核实本任务预处理未改动该句任一词元。

### 4.2 185 句对比基准与 149 句双语域关西探针实测

| 评测范围 | 指标 | 修复前（`cwj`） | 修复后（`cwj`） | 修复后（`csj`） | 变化 |
| --- | --- | :---: | :---: | :---: | :---: |
| **原 100 句基线** | `exact / split / miss` | `89 / 11 / 0` | **`90 / 10 / 0`** | — | `#99 食べへん` 恢复 `exact` |
| **原 100 句基线** | `mid_click` / `cand·pend` / `diag` | `90` / `1` / `0` | **`91` / `0` / `0`** | — | `cand/pend` 清零，有图 196/196 |
| **扩展 `kansai_dialect`（18 句）** | `exact / split / miss` | `5 / 9 / 4` | **`17 / 0 / 1`**\* | **`17 / 0 / 1`**\* | `exact` +12，`split` 清零，双语域一致 |
| **扩展 `kansai_dialect`（18 句）** | `mid_click` / `cand·pend` / `diag` | `6` / `8` / `>0` | **`17` / `0` / `0`** | **`17` / `0` / `0`** | 诊断与待定全部清零 |
| **全量 185 句汇总** | `exact / split / miss` | `138 / 38 / 9` | **`151 / 28 / 6`** | — | `exact` +13，`mid_click` 145→157，L9 分组 45→48，自环 `0` |
| **扩展 149 句关西全类探针** | 异常句（含任一诊断或 `cand/pend`） | 大量 `pending`/`past:0`/误切 | **`0 / 149`** | **`0 / 149`** | 双语域 298/298 全量无诊断通过 |

\* 注：扩展 `kansai_dialect` 中脚本口径唯一 `miss` 为 `#103 明日は勉強せえへん`（脚本点击子串 `せえへん` 并期待 `lemma=する`，ReadUX 正确合并输出完整サ变复合链 `勉強せえへん → 勉強する`，`cp=False`、`diag=0`）；剔除此口径差异后，18/18 关西样本在 `cwj` 与 `csj` 均全部准确还原。

### 4.3 未纳入本轮范围的剩余非关西事项

以下报告剩余问题与关西方言无直接关联，按要求暂不处理并留档追踪：
1. 俗语助动词 `ちまう`、`やがる`（`#119`/`#122`/`#160`）与强调否定 `やしません` 误归 `やす`（`#124`）；
2. 文言カリ活用 `険しかりき`（`#140`）与历史假名 `戦はん`（`#147`）；
3. `でしまう` 命中节点 `で` 透传后继 `促音便` 标签（`#4`/`#55`）及 `#81 読みはしない` 中 `み` 的词性展示标签。
