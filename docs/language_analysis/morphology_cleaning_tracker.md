# 活用规则全量清洗追踪表

更新日期：2026-11-25。本表追踪 `configs/unidic-nlp/morphology/source/operators/` 全部 157 条规则及其关联 `rules/`、`paths/`、`classical/` 与 `concept` 解说的清洗进度。评价与验收标准见 [活用规则清洗规范](morphology_cleaning_standard.md)。

## 一、总体进度统计

| 指标 | 数量 | 说明 |
| --- | --- | --- |
| 规则总计 | 157 | 覆盖 7 个 `operators/*.json` 源文件 |
| 首轮抽样已审查 | 50 | 5 个大类各 10 条，已逐条阅读与打分 |
| A 级（90–100 分，标杆级） | 1 | 优先作为清洗模板，仅做微调 |
| B 级（80–89 分，良好） | 13 | 补齐局部文案、分组与例句即可达标 |
| C 级（65–79 分，待清洗） | 29 | 需系统修正分组、文案、规则组或前接范围 |
| D 级（0–64 分，重点缺陷） | 7 | 含状态机报错、语言学误判、重复失效或零例句问题 |
| 未审查 | 107 | 按批次顺序逐条展开审查与清洗 |

## 二、清洗批次规划

建议清洗顺序优先解决影响运行正确性的 D 级高危缺陷与跨规则共享污染，再按批次逐一收口：

1. **Phase 0（高危缺陷与共享架构先行）**：清理 `te_form`（重复失效）、`negative_ba`（输入冲突）、`classical_classical_nu`（未然形误判）、`te_tamaranai`（表面串死锁）、`polite_negative` + `copula_past`（`ませんでした` 衔接）、`kamoshirenai`/`you_modality`/`hazu_modality`（名词/代词输入报错），并补齐 `negative`/`past`/`polite_negative` 零例句概念。
2. **Phase 1（批次 C + 批次 E：判断、转换、副词、插入，共 32 条）**：体量适中且含标杆 `ge_appearance`/`desire_ge`，先将这批全部清洗至 90+ 并固定 `七组 group` 范式。
3. **Phase 2（批次 A：动词循环与接续，47 条）**：拆分共用不当的 `ba`/`continuative`/`negative_conditions`/`attributive_connections`，统一 12 条义务与禁止构式。
4. **Phase 3（批次 B：补助动词与连接器，45 条）**：解除前端 `steps` 文字依赖后，统一清洗 `te` 与 `contracted_te` 路径，对齐 19 个て形补助与 12 个连用形补助的 `rule_group` 与例句。
5. **Phase 4（批次 D：文言用言与助动词，33 条）**：逐条核对额外输入分支的古典/UniDic依据，精简文言路径超长标签，补充双语例句。

| 批次 | 源文件 | 条目数 | 已审查 | 未审查 | 当前状态 |
| --- | --- | --- | --- | --- | --- |
| 批次 A：动词循环与接续类 | `operators/verb.json` | 47 | 10 | 37 | 抽样完成 |
| 批次 B：补助动词与连接器类 | `operators/auxiliary.json` | 45 | 10 | 35 | 抽样完成 |
| 批次 C：判断与情态类 | `operators/judgement.json` | 18 | 10 | 8 | 抽样完成 |
| 批次 D：文言用言与助动词类 | `operators/classical.json` | 33 | 10 | 23 | 抽样完成 |
| 批次 E1：转换派生类 | `operators/conversion.json` | 9 | 6 | 3 | 抽样完成 |
| 批次 E2：副词述语化类 | `operators/adverb.json` | 3 | 3 | 0 | 抽样完成 |
| 批次 E3：插入成分类 | `operators/insertion.json` | 2 | 1 | 1 | 抽样完成 |

## 三、全量规则追踪明细

状态说明：`未审查` → `已审查待修` → `已清洗` → `已验证`（标杆微调亦需进入 `已清洗` 与 `已验证`）。

### 批次 A：动词循环与接续类（`operators/verb.json`，47 条）

| kind | 标题 | 原型 | 当前 rule_group | 连接规则 | 得分 / 等级 | 清洗状态 | 核心问题与修订要点 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `ba_connection` | 条件接续 | ば | 兼容接续 | `ba` | **73 (C)** | 已审查待修 | rule_group为兼容接续；与文言ど共用ba组「条件／逆接」；paths含非七组「名词」 |
| `causative` | 使役 | せる | 使役 | `irrealis` | **85 (B)** | 已审查待修 | irrealis组含auxiliary与input_categories不一致；sahen路径未限cType；input_label偏简 |
| `concessive_connection` | 逆接 | ど | 兼容接续 | `ba` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `conditional` | 假定形 | （空） | 兼容接续 | `conditional` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `darou_question` | 推量疑问 | だろうか | 兼容接续 | `judgement_modality` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `de_form` | て形接续 | で | 兼容接续 | `te` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `degree` | 程度／约量 | くらい | 兼容接续 | `degree` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `desire_outward` | 愿望表现 | たがる | 动词活用 | `continuative` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `enumerative` | 列举 | たり | 兼容接续 | `enumerative` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `ga_connection` | 逆接 | が | 兼容接续 | `terminal_connections` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `imperative` | 命令形 | （空） | 动词活用 | `imperative` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `kara_connection` | 原因 | から | 兼容接续 | `terminal_connections` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `kedo_connection` | 逆接 | けれど | 兼容接续 | `terminal_connections` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `keredomo_connection` | 逆接 | けれども | 兼容接续 | `terminal_connections` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `nagara_connection` | 伴随 | ながら | 兼容接续 | `continuative` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `necessity_negative_ba_dame` | 义务 | なければだめ | 兼容接续 | `necessity_negative_ba_dame` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `necessity_negative_ba_ikeru` | 义务 | なければいけない | 兼容接续 | `necessity_negative_ba_ikeru` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `necessity_negative_ba_naru` | 义务 | なければならない | 兼容接续 | `necessity_negative_ba_naru` | **74 (C)** | 已审查待修 | rule_group为兼容接续；predicate直接继承negative_ba的瑕疵路径 |
| `necessity_negative_tewa_dame` | 义务 | なくてはだめ | 兼容接续 | `necessity_negative_tewa_dame` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `necessity_negative_tewa_ikeru` | 义务 | なくてはいけない | 兼容接续 | `necessity_negative_tewa_ikeru` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `necessity_negative_tewa_naru` | 义务 | なくてはならない | 兼容接续 | `necessity_negative_tewa_naru` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `necessity_negative_to_dame` | 义务 | ないとだめ | 兼容接续 | `necessity_negative_to_dame` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `necessity_negative_to_ikeru` | 义务 | ないといけない | 兼容接续 | `necessity_negative_to_ikeru` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `necessity_negative_to_naru` | 义务 | ないとならない | 兼容接续 | `necessity_negative_to_naru` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `negative` | 否定 | ない | 否定 | `negative` | **64 (D)** | 已审查待修 | concept无任何例句；variants抢占ん→ない；paths含非七组「名词／ナ形容词」「口语判断否定」 |
| `negative_ba` | 否定条件 | なければ | 动词活用 | `negative_conditions` | **57 (D)** | 已审查待修 | execution限exact动词却在sequences/paths含形容词与形状词导致运行时报错；concept共用意向条件 |
| `negative_de` | 否定接续 | ないで | 动词活用 | `negative_conditions` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `negative_tewa` | 否定条件 | なくては | 动词活用 | `negative_conditions` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `negative_to` | 否定条件 | ないと | 动词活用 | `negative_conditions` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `negative_volitional` | 否定推量／否定意志 | まい | 动词活用 | `negative_volitional` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `node_connection` | 原因 | ので | 兼容接续 | `attributive_connections` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `nominal_change_ni` | 变化接续 | に | 变化接续 | `nominal_change` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `noni_connection` | 逆接／用途与评价 | のに | 兼容接续 | `attributive_connections` | **70 (C)** | 已审查待修 | rule_group为兼容接续；paths含「名词+终止/连体→のに」不合语法；concept缺example_pair |
| `passive_potential` | 被动／可能等 | れる | 受身・可能 | `irrealis` | **79 (C)** | 已审查待修 | rule_group含受身；candidates含受身/自発；concept标题为られる候选；irrealis同causative |
| `past` | 过去 | た | 过去与完成 | `past` | **65 (D)** | 已审查待修 | concept无任何例句；paths含非七组「判断」且steps含目标「た/だ」；auxiliary缺categories |
| `polite_negative` | 敬体否定 | ません | 动词活用 | `continuative` | **59 (D)** | 已审查待修 | concept无例句且共用negative；rule_group为动词活用；input_label为日文；ます後接でした缺动词前项支持 |
| `politeness_masu` | 敬体 | ます | 礼貌 | `continuative` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `prohibition_tewa_condition_dame` | 禁止 | てはだめ | 兼容接续 | `prohibition_tewa_condition_dame` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `prohibition_tewa_condition_ikeru` | 禁止 | てはいけない | 兼容接续 | `prohibition_tewa_condition_ikeru` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `prohibition_tewa_condition_naru` | 禁止 | てはならない | 兼容接续 | `prohibition_tewa_condition_naru` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `prohibitive` | 禁止 | な | 兼容接续 | `prohibitive` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `tara_condition` | 条件接续 | たら | 兼容接续 | `tara` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `tewa_condition` | ては条件 | ては | 兼容接续 | `tewa` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `to_condition` | 条件接续 | と | 兼容接续 | `terminal_connections` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `tsutsu_connection` | 伴随／持续 | つつ | 兼容接续 | `continuative` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `volitional` | 意向形 | う | 意向 | `volitional` | **89 (B)** | 已审查待修 | 7条路径全符合七组；标杆候选；仅input_label偏简且attached_*路径label含「＋う／よう」 |
| `volitional_to_connection` | 意向接续 | と | 意向接续 | `volitional_to` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |

### 批次 B：补助动词与连接器类（`operators/auxiliary.json`，45 条）

| kind | 标题 | 原型 | 当前 rule_group | 连接规则 | 得分 / 等级 | 清洗状态 | 核心问题与修订要点 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `adjectival_naru` | 变化 | なる | 变化接续 | `adjectival_change` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `completion` | 彻底完成 | 切る | 连用形补助 | `continuative` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `continuative_aspect` | 动作持续 | 続ける | 连用形补助 | `continuative` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `contracted_te_iku` | 远离／持续发展 | ていく | 趋向与发展 | `contracted_te` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `contracted_te_iru` | 进行／状态持续 | ている | 补助动词接续 | `contracted_te` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `contracted_te_oku` | 预先处置／保持 | ておく | 补助动词接续 | `contracted_te` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `contracted_te_shimau` | 完成／遗憾／感慨 | てしまう | 补助动词接续 | `contracted_te` | **66 (C)** | 已审查待修 | rule_group笼统；contracted_te组混入形容词/名词/否定且label超长串；与verbs不匹配 |
| `corrective` | 重新进行 | 直す | 连用形补助 | `continuative` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `excessive` | 过度 | すぎる | 连用形补助 | `excessive` | **83 (B)** | 已审查待修 | paths很规范；connections[34]すぎ仅限pos=動詞未兼容接尾辞；未明确なさすぎる等さ插入 |
| `failure` | 实施失败 | 損なう | 连用形补助 | `continuative` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `inceptive` | 动作开始 | 始める | 连用形补助 | `continuative` | **86 (B)** | 已审查待修 | 标杆候选；结构干净；仅input_label为日文「動詞」且continuative组含助动词 |
| `inchoative` | 开始发生 | 出す | 连用形补助 | `continuative` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `incomplete` | 动作未完 | 掛ける | 连用形补助 | `continuative` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `iterative_aspect` | 反复动作 | まくる | 连用形补助 | `continuative` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `missed_opportunity` | 错失机会 | そびれる | 连用形补助 | `continuative` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `ni_naru` | 变化 | になる | 变化接续 | `via:nominal_change_ni` | **84 (B)** | 已审查待修 | 连接器与状态闭环良好；connector路径缺副词分支且nominal_change含非七组「名词」 |
| `reluctance` | 难以实施 | 兼ねる | 连用形补助 | `continuative` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `tari_dekiru` | 列举（可能） | たりできる | 列举接续 | `via:enumerative` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `tari_suru` | 列举 | たりする | 列举接续 | `via:enumerative` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `te_ageru` | 给予 | てあげる | 补助动词接续 | `via:te_connection` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `te_aru` | 结果存续 | てある | 结果存续 | `via:te_connection` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `te_connection` | て形接续 | て | て形接续 | `te` | **76 (C)** | 已审查待修 | execution仅声明exact动词靠代码特判绕过；paths含非七组「名词」「否定」且steps含「て/で」 |
| `te_form` | て形接续 | て | 补助动词接续 | `te` | **36 (D)** | 已审查待修 | 与te_connection重复且无support与特判，触发auxiliary_missing_connector必然失效 |
| `te_goran` | 建议尝试 | てごらん | 补助动词接续 | `via:te_connection` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `te_hoshii` | 希望 | てほしい | 补助动词接续 | `via:te_connection` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `te_ii` | 许可／认可 | ていい | 许可与认可 | `via:te_connection` | **74 (C)** | 已审查待修 | input_label为空；input_categories缺形状词/名词（静かでいい）；concept缺example_pair |
| `te_iku` | 远离／持续发展 | ていく | 趋向与发展 | `via:te_connection` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `te_iru` | 进行／状态持续 | ている | 持续与状态 | `via:te_connection` | **82 (B)** | 已审查待修 | rule_group清晰；input_categories缺形容词/形状词（如ないでいる/元気でいる）；paths随te含非七组 |
| `te_itadaku` | 受惠（自谦） | ていただく | 补助动词接续 | `via:te_connection` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `te_kakaru` | 态度／应对 | てかかる | 态度接续 | `via:te_connection` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `te_kudasaru` | 受惠（尊敬） | てくださる | 补助动词接续 | `via:te_connection` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `te_kureru` | 受惠 | てくれる | 补助动词接续 | `via:te_connection` | **78 (C)** | 已审查待修 | rule_group退回补助动词接续；order_rank与te_iru不齐；input_categories仅动词 |
| `te_kuru` | 趋近／逐渐显现 | てくる | 补助动词接续 | `via:te_connection` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `te_miru` | 尝试 | てみる | 补助动词接续 | `via:te_connection` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `te_miseru` | 决心／展示 | てみせる | 补助动词接续 | `via:te_connection` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `te_morau` | 受惠／请求 | てもらう | 补助动词接续 | `via:te_connection` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `te_naranai` | 自发感受 | てならない | 补助动词接续 | `via:te_connection` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `te_oku` | 预先处置／保持 | ておく | 预先处置 | `via:te_connection` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `te_shimau` | 完成／遗憾／感慨 | てしまう | 完成与遗憾 | `via:te_connection` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `te_tamaranai` | 强烈感受 | てたまらない | 补助动词接续 | `via:te_connection` | **63 (D)** | 已审查待修 | sequence末token死锁surface:ない导致たまらなかった/たまらなく漏匹配；rule_group笼统；缺example_pair |
| `te_yamanai` | 感情持续 | てやまない | 补助动词接续 | `via:te_connection` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `te_yaru` | 给予 | てやる | 补助动词接续 | `via:te_connection` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `te_yuku` | 远离／持续发展 | てゆく | 趋向与发展 | `via:te_connection` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `terminative` | 动作结束 | 終わる | 连用形补助 | `continuative` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `volitional_to_suru` | 尝试／即将 | ようとする | 意向接续 | `via:volitional_to_connection` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |

### 批次 C：判断与情态类（`operators/judgement.json`，18 条）

| kind | 标题 | 原型 | 当前 rule_group | 连接规则 | 得分 / 等级 | 清洗状态 | 核心问题与修订要点 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `adverbial_ni` | 连用修饰 | に | 判断与推量 | `judgement_adverbial` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `attributive_na` | 连体修饰 | な | 判断与推量 | `judgement_attributive` | **71 (C)** | 已审查待修 | rule_group为判断与推量；paths含非七组「名词」「用言」；steps含日文繁体；缺example_pair |
| `copula` | 断定 | だ | 判断与推量 | `judgement` | **73 (C)** | 已审查待修 | rule_group为判断与推量；paths含非七组「名词」「用言口语断定否定」；じゃない拆分别扭 |
| `copula_aru` | 断定 | である | 判断与推量 | `judgement_aru` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `copula_de` | 断定连用 | で | 断定连用 | `te` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `copula_past` | 断定过去 | だった | 断定过去 | `judgement_past` | **69 (C)** | 已审查待修 | sequences[1]でした漏动词（ません＋でした）；paths steps含目标「だっ／でし／た」及非七组「名词」 |
| `darou_modality` | 推量 | だろう | 判断与推量 | `judgement_modality` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `deshou_modality` | 推量 | でしょう | 判断与推量 | `polite_judgement` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `desire_ge` | 愿望神情 | たげ | 愿望表现 | `desire_ge` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `ge_appearance` | 神情／样态 | げ | 样态判断 | `ge` | **93 (A)** | 已审查待修 | 全库标杆；三端严格对齐、条件精细、concept双语完备；仅paths含「名词」且input_label带「等」 |
| `hazu_modality` | 预期 | はず | 判断与推量 | `hazu` | **65 (C)** | 已审查待修 | exe缺代名詞；paths允许名词+な+はず不规范；steps含内部术语；缺example_pair |
| `mitai_modality` | 比况／推量 | みたいだ | 比况判断 | `mitai` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `nara_condition` | 条件接续 | なら | 判断与推量 | `nara` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `obligation` | 当为 | べきだ | 当为判断 | `obligation` | **74 (C)** | 已审查待修 | paths含助动词但exe仅动词/文言；独立べき落入文言べし；concept缺example_pair |
| `politeness_desu` | 敬体 | です | 敬体判断 | `polite_judgement` | **70 (C)** | 已审查待修 | 与deshou共用polite_judgement；动词continuative接です不合法；paths含auxiliary但exe未列出 |
| `rashii_modality` | 推量 | らしい | 推量判断 | `rashii` | **72 (C)** | 已审查待修 | exe缺代名詞；无connections独立限制；paths含非七组「名词」；concept缺example_pair |
| `sou_modality` | 样态／传闻 | そうだ | 样态判断 | `sou` | **76 (C)** | 已审查待修 | rule_group漏传闻；connections含形容词continuative及缺文言；paths含非七组「名词」；缺example_pair |
| `you_modality` | 比况／推量 | ようだ | 比况判断 | `you` | **68 (C)** | 已审查待修 | exe缺代名詞导致Stem报错；paths允许名词+な+よう不规范且label漏比况；缺example_pair |

### 批次 D：文言用言与助动词类（`operators/classical.json`，33 条）

| kind | 标题 | 原型 | 当前 rule_group | 连接规则 | 得分 / 等级 | 清洗状态 | 核心问题与修订要点 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `classical_adjective` | 文言活用 | （空） | 文言形容词活用 | `classical_adjective` | **71 (C)** | 已审查待修 | rule_group偏窄；paths label/steps全为8形拼接且含现代「假定形」；缺example_pair |
| `classical_beranari` | 推量 | べらなり | ナリ活用 | `classical_beranari` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `classical_beshi` | 推量／当然等 | べし | 文言助动词 | `classical_beshi` | **67 (C)** | 已审查待修 | input0未排除ズ/ヌ；paths steps达110字超长列表撑爆UI；rule_group笼统；缺example_pair |
| `classical_classical_nu` | 完了／自然成立 | ぬ | ナ変型 | `classical_classical_nu` | **61 (D)** | 已审查待修 | 完了ぬinputs误含未然形irrealis（极易误吞否定ぬ）；rule_group用ナ変型；缺example_pair |
| `classical_gotokunari` | 比况 | ごとくなり | ナリ活用 | `classical_gotokunari` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `classical_gotoshi` | 比况 | ごとし | 文言比况 | `classical_gotoshi` | **69 (C)** | 已审查待修 | 缺display_forms；sequences漏形状詞/助動詞；paths.label为如同／仿佛不统一；缺example_pair |
| `classical_ji` | 否定推量／否定意志 | じ | 特殊型 | `classical_ji` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `classical_kemu` | 过去推量／传闻 | けむ | 四段型 | `classical_kemu` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `classical_kerashi` | 过去推定／咏叹 | けらし | 无变化型 | `classical_kerashi` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `classical_keri` | 过去／咏叹 | けり | ラ変型 | `classical_keri` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `classical_ki` | 过去 | き | 特殊型 | `classical_ki` | **67 (C)** | 已审查待修 | inputs含terminal缺文档与窄条件说明；rule_group用特殊型；input_label为日文；缺example_pair |
| `classical_mahoshi` | 愿望 | まほし | シク活用 | `classical_mahoshi` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `classical_maji` | 否定推量／禁止 | まじ | ク活用 | `classical_maji` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `classical_mashi` | 反实／愿望 | まし | 特殊型 | `classical_mashi` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `classical_meri` | 推定／婉曲 | めり | ラ変型 | `classical_meri` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `classical_mu` | 推量／意志／婉曲 | む | 四段型 | `classical_mu` | **74 (C)** | 已审查待修 | 活用表及paths较简洁；rule_group用四段型；input_label偏简；缺example_pair |
| `classical_muzu` | 推量／意志 | むず | サ変型 | `classical_muzu` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `classical_nari_copula` | 断定／存在 | なり | ナリ活用 | `classical_nari_copula` | **72 (C)** | 已审查待修 | 条件清楚；rule_group用ナリ活用；paths含非七组「名词」；缺example_pair |
| `classical_nari_hearsay` | 传闻／推定 | なり | ナリ活用 | `classical_nari_hearsay` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `classical_ramu` | 现在推量／传闻 | らむ | 四段型 | `classical_ramu` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `classical_raru` | 被动／自发／可能／尊敬 | らる | 下二段型 | `classical_raru` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `classical_rashi` | 推定 | らし | 无变化型 | `classical_rashi` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `classical_ri` | 完了／存续 | り | ラ変型 | `classical_ri` | **73 (C)** | 已审查待修 | 古典条件最准确；rule_group用ラ変型；input_label为日文；paths.label词序不统一；缺example_pair |
| `classical_ru` | 被动／自发／可能／尊敬 | る | 下二段型 | `classical_ru` | **71 (C)** | 已审查待修 | rule_group用下二段型；input_label为日文；paths.label含受身；steps长串重复；缺example_pair |
| `classical_sasu` | 使役／尊敬 | さす | 下二段型 | `classical_sasu` | **71 (C)** | 已审查待修 | rule_group用下二段型；input_label为日文；steps为「排除指定活用型」无说明；缺example_pair |
| `classical_shimu` | 使役／尊敬 | しむ | 下二段型 | `classical_shimu` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `classical_su` | 使役 | す | 下二段型 | `classical_su` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `classical_tari_copula` | 断定 | たり | タリ活用 | `classical_tari_copula` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `classical_tari_perfect` | 完了／存续 | たり | ラ変型・タリ活用 | `classical_tari_perfect` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `classical_tashi` | 愿望 | たし | ク活用 | `classical_tashi` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `classical_tsu` | 完了／强意 | つ | 下二段型 | `classical_tsu` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `classical_yaunari` | 比况／例示 | やうなり | ナリ活用 | `classical_yaunari` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `negative_zuni` | 文言否定 | ず | 文言否定 | `zuni` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |

### 批次 E1：转换派生类（`operators/conversion.json`，9 条）

| kind | 标题 | 原型 | 当前 rule_group | 连接规则 | 得分 / 等级 | 清洗状态 | 核心问题与修订要点 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `desire` | 愿望 | たい | 主观愿望 | `continuative` | **86 (B)** | 已审查待修 | 标杆候选；exe与paths略差助動詞；input_label为日文「動詞」；concept缺connection |
| `difficulty` | 困难 | にくい | 形容词转换 | `continuative` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `ease` | 容易 | やすい | 形容词转换 | `continuative` | **86 (B)** | 已审查待修 | 标杆候选；rule_group为形容词转换不统一；input_label为日文「動詞」 |
| `kamoshirenai` | 可能性 | かもしれない | 兼容接续 | `kamoshirenai` | **67 (C)** | 已审查待修 | exe缺名詞/代名詞导致名词+かもしれない运行时报错；rule_group为兼容接续；缺example_pair |
| `koto_nominalization` | 内容名词化 | こと | 形式名词 | `koto` | **78 (C)** | 已审查待修 | input_label为空；缺形状词(+な)+こと及名词(+の)+こと；concept缺example_pair |
| `mama` | 状态保持 | まま | 形式名词 | `mama` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `nominalization` | 名词化 | さ | 名词化 | `nominalization` | **81 (B)** | 已审查待修 | 连接器设计精巧但混装さ/の；缺display_forms；paths含非七组及文言（connections无）；さ缺example_pair |
| `rashii_characteristic` | 典型性 | らしい | 典型性 | `rashii_characteristic` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `shika_nai` | 唯一选择 | しかない | 限定与选择 | `shika_nai` | **77 (C)** | 已审查待修 | input_label为空；paths允许形状詞直接接しかない偏宽；含非七组「名词」；缺example_pair |

### 批次 E2：副词述语化类（`operators/adverb.json`，3 条）

| kind | 标题 | 原型 | 当前 rule_group | 连接规则 | 得分 / 等级 | 清洗状态 | 核心问题与修订要点 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `adverb_suru` | 副词动词化 | する | 副词述语化 | `adverb_suru` | **81 (B)** | 已审查待修 | 状态机严格准确；paths含非七组「可活用副词」；shapes詞写在此处需核实；缺example_pair |
| `adverb_to` | 状态修饰 | と | 副词状态修饰 | `adverb_to` | **81 (B)** | 已审查待修 | 状态机准确；paths含非七组「可活用副词」；input_label含トス；缺example_pair |
| `adverb_to_suru` | 状态述语化 | する | 副词述语化 | `adverb_to_suru` | **81 (B)** | 已审查待修 | 连接器闭环准确；paths含非七组「可活用副词」；input_label含日文と；缺example_pair |

### 批次 E3：插入成分类（`operators/insertion.json`，2 条）

| kind | 标题 | 原型 | 当前 rule_group | 连接规则 | 得分 / 等级 | 清洗状态 | 核心问题与修订要点 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `exemplification` | 举例 | とか | 插入语 | `exemplification` | — | 未审查 | 待逐条核对条件、路径、术语与双语例句 |
| `insertion` | 插入成分 | （空） | 插入语 | `insertion` | **82 (B)** | 已审查待修 | 16路径覆盖4组位置准确，但label/steps全相同无区分且含非七组「名词」；缺example_pair |
