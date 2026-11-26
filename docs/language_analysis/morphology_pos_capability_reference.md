# A–B 级各词性已知细分类型整合与编写索引

更新日期：2026-11-25。本文针对 A–B 级（共 14 条规则、75 条路径）中实际出现的**所有已知细分类型**，按规范七大词性分组进行全面梳理、去重整合与命名统一，并定位同一细分在跨规则之间的归属冲突，供后续规则清洗与路径编写直接对照使用。

---

## 一、汇总总览

| 词性分组 | A–B 级涉及路径数 | 整合后已知细分类型数 | 涉及规则 | 主要分化维度 |
| --- | --- | --- | --- | --- |
| 1. 动词 | 19 | **6 类**（＋3 种结构位置） | `causative`, `volitional`, `te_iru`, `inceptive`, `excessive`, `ge_appearance`, `desire`, `ease`, `nominalization`, `insertion` | 活用型（五段清浊／一段／カ变／サ变）、连接形、特殊搭配 |
| 2. イ形容词 | 10 | **3 类**（＋3 种结构位置） | `volitional`, `te_iru`, `excessive`, `ge_appearance`, `nominalization`, `insertion` | 词干／连用／连体、助动词派生「ない／たい」归属 |
| 3. ナ形容词 | 14 | **4 类**（＋3 种结构位置） | `volitional`, `te_iru`, `excessive`, `ni_naru`, `ge_appearance`, `nominalization`, `adverb_suru`, `adverb_to`, `adverb_to_suru`, `insertion` | 词干／连体「な」、副词性／タリ活用资格 |
| 4. 名词／代词 | 8 | **4 类**（＋2 种结构位置） | `te_iru`, `ni_naru`, `ge_appearance`, `nominalization`, `insertion` | 普通名词、形容动词性名词、「さ」派生名词、判断／「な」连接 |
| 5. 副词 | 6 | **5 类** | `te_iru`, `ni_naru`, `adverb_suru`, `adverb_to`, `adverb_to_suru` | `adverb_capabilities` 资格位（1 / 2 / 4 / 8）与「と」后状态 |
| 6. 助动词 | 14 | **5 类**（＋3 种结构位置） | `causative`, `volitional`, `te_iru`, `inceptive`, `desire`, `ease`, `nominalization`, `insertion` | 使役被动、「ます」、形容词型（「たい／ない」）、独立「う」前项 |
| 7. 文言用言 | 4 | **1 类**（＋2 种结构位置） | `volitional`, `nominalization`, `insertion` | 通用文言活用形（待 C–D 级并入文言 32 项助动词细分） |

---

## 二、分词性已知细分类型整合清单

### 1. 动词

| 整合后细分名称 | 标准条件（`steps`） | 机器判定条件 | 已知来源（A–B 级规则） | 整合与统一说明 |
| --- | --- | --- | --- | --- |
| **动词（通用）** | `未然形` / `连用形` / `连体形` / `意向形` | `categories: ["動詞"]`，按 `forms` 区分 | `causative`, `volitional`, `inceptive`, `excessive`, `ge_appearance`, `desire`, `ease`, `nominalization` | 无需按五段／一段分化时，统一标为「动词」 |
| **一段动词** | `连用形` | `ctypes: ["上一段", "下一段"]`，`te` 中排除使役／被动 | `te_iru` (`te`) | 统一去除「连用形：去る」等冗余操作说明 |
| **五段（清音）** | `连用形（音便）` | `ctypes: ["五段"]`，`exclude_ctypes: ["五段-ガ行", "五段-ナ行", "五段-バ行", "五段-マ行"]` | `te_iru` (`te`) | 对应促音便／イ音便接「て」 |
| **五段（浊音）** | `连用形（拨音／イ音便）` | `ctypes: ["五段-ガ行", "五段-ナ行", "五段-バ行", "五段-マ行"]` | `te_iru` (`te`) | 对应浊音便接「で」 |
| **カ变动词** | `连用形「き」` | `ctypes: ["カ行変格"]` | `te_iru` (`te`) | 统一简写，不写冗余目标「て」 |
| **サ变动词** | `连用形「し」` | `ctypes: ["サ行変格"]`（含 `causative` 的 `連用形-一般`＋`助動詞-サセル` 兼容） | `te_iru` (`te`), `causative` | 将 `causative` 的 `verb_renyo_sahen_causative` 统合为「サ变动词」分支 |
| *结构分支：独立词尾「う／よう」* | `未然形` | `forms: ["irrealis"]` | `volitional` (`attached_verb`) | 仅当「う／よう」被切分为独立助动词 token 时命中 |
| *结构分支：「だけ」后接「の」* | `连体形＋「だけな」` | `forms: ["attributive"]`，`connector: "attributive_na"` | `nominalization` (`no_restriction_na_verb`) | 限定助词「だけ」接「な」再接准体「の」 |
| *位置分支：插入成分* | `て形（补助用言前）` / `终止形／连体形` / `连用形` | `evidence: ["insertion_position:..."]` | `insertion`（3 个位置） | 分别标为「て形补助间」「谓语末尾」「连用形焦点」 |

---

### 2. イ形容词

| 整合后细分名称 | 标准条件（`steps`） | 机器判定条件 | 已知来源（A–B 级规则） | 整合与统一说明 |
| --- | --- | --- | --- | --- |
| **形容词（通用）** | `词干` / `连用形「く」` / `连体形` / `意向形` | `categories: ["形容詞"]`，按 `forms` 区分 | `volitional`, `te_iru`, `excessive`, `nominalization` | `te_iru` 排除 `助動詞-ナイ`/`タイ` 后标「连用形「く」」 |
| **否定「ない」** | `连用形「なく」` | `categories: ["形容詞"]`，`ctypes: ["助動詞-ナイ"]` | `te_iru` (`negative`) | 原先孤立在非七组「否定」中，已整合归入 `イ形容词` |
| **词干（含「たい／ない」）** | `词干（含「たい／ない」）` | `categories: ["形容詞"]`，`forms: ["stem"]` | `ge_appearance` (`adjective`) | 注明涵盖 `ない`/`たい` 转换后的形容词词干（如「言いたげ」） |
| *位置分支：插入成分* | `て形（补助用言前）` / `终止形／连体形` / `连用形` | `evidence: ["insertion_position:..."]` | `insertion`（3 个位置） | 同动词位置分支命名 |

> **跨规则归属冲突提示**：`助動詞-タイ`（`たい`）与 `助動詞-ナイ`（`ない`）均输出为 `category: "形容詞"`、`entity_class: "イ形容词转换类"`，但在 `te_iru` 中 `ない` 归在 `イ形容词`，`たい` 却归在 `助动词`；在 `nominalization` 中二者又通过 `sa_auxiliary` 归在 `助动词`。清洗下一阶段建议统一约定：**输出已转换为形容词性的 `ない`/`たい`，前接树按功能来源归 `助动词` 还是按当前词性归 `イ形容词` 需二选一固定**（按显示规范表建议：已转换为形容词状态的 `ない／たい` 归入 `イ形容词` 组，或仅在 `cType` 显式区分时标注）。

---

### 3. ナ形容词

| 整合后细分名称 | 标准条件（`steps`） | 机器判定条件 | 已知来源（A–B 级规则） | 整合与统一说明 |
| --- | --- | --- | --- | --- |
| **形容动词（通用）** | `词干` / `连体形` / `意向形` | `categories: ["形状詞"]`，按 `forms` 区分 | `volitional`, `te_iru`, `excessive`, `ni_naru`, `ge_appearance`, `nominalization` (`sa_na`, `no_na`) | 统一将「ナ形容词」「判断连用」「谓语连体形」等写法规整为「形容动词」 |
| **经「な」接「の」** | `词干＋「な」` | `categories: ["形状詞"]`，`forms: ["attributive"]`，`connector: "attributive_na"` | `nominalization` (`no_na_attributive`) | 专用于「静かなの／静かなんだ」 |
| **副词性形容动词** | `词干（可接「する」）` | `categories: ["形状詞"]`，`forms: ["stem"]`，`capabilities: 2` | `adverb_suru` (`suru_na`) | 来自 `adverb.json` 对 `形状詞` 的 `SURU` 资格许可 |
| **タリ活用形容动词** | `词干（可接「と」）` / `「と」形` | `categories: ["形状詞"]`，`capabilities: 8` | `adverb_to` (`to_na`), `adverb_to_suru` (`to_suru_na`) | 含タリ活用词干接「と」与「と」后接「する」两步 |
| *位置分支：插入成分* | `て形（补助用言前）` / `终止形／连体形` / `词干` | `evidence: ["insertion_position:..."]` | `insertion`（3 个位置） | 「名词词干后」在此组下仅允许 `形状詞` `stem` |

---

### 4. 名词／代词

| 整合后细分名称 | 标准条件（`steps`） | 机器判定条件 | 已知来源（A–B 级规则） | 整合与统一说明 |
| --- | --- | --- | --- | --- |
| **名词／代名词（通用）** | `词干` | `categories: ["名詞", "代名詞"]`，`forms: ["stem"]` | `te_iru` (`noun`), `ni_naru` (`noun`) | 统一合并原「名词」组，覆盖普通名词与代名词 |
| **形容动词性名词** | `词干` | `categories: ["名詞"]`，`forms: ["stem"]`，`exclude_previous_operators: ["nominalization"]` | `ge_appearance` (`noun_keiyoudoushi`) | 替换原黑话「形状词可能词干」 |
| **「さ」派生名词** | `词干＋「さ」` | `categories: ["名詞"]`，`forms: ["stem"]`，`previous_operators: ["nominalization"]` | `ge_appearance` (`noun_sa`) | 替换原黑话「性质名词化さ后接」（如「なさげ」） |
| **名词谓语接「の」** | `连体形` | `categories: ["名詞", "代名詞"]`，`forms: ["terminal", "attributive"]`，`exclude_previous_operators: ["attributive_na"]` | `nominalization` (`no_judgement_noun`) | 替换原「谓语连体形」 |
| **经「な」接「の」** | `词干＋「な」` | `categories: ["名詞", "代名詞"]`，`forms: ["attributive"]`，`connector: "attributive_na"` | `nominalization` (`no_noun_na`) | 专用于「学生なの／学生なんだ」 |
| *位置分支：插入成分* | `て形（补助用言前）` / `词干` | `evidence: ["insertion_position:..."]` | `insertion`（2 个位置） | 对应 `te_support_noun` 与 `nominal_suffix_noun` |

---

### 5. 副词

| 整合后细分名称 | 标准条件（`steps`） | 机器判定条件 | 已知来源（A–B 级规则） | 整合与统一说明 |
| --- | --- | --- | --- | --- |
| **情态副词（可接「だ」）** | `词干（可接「だ」）` | `categories: ["副詞"]`，`forms: ["stem"]`，`capabilities: 4` | `te_iru` (`adverb`), `ni_naru` (`adverb`) | 具备 `na_da` 资格，可进入判断「で／だ／な」与「になる」 |
| **句中判断副词** | `词干（显式判断）` | `categories: ["副詞"]`，`forms: ["stem"]`，`capabilities: 1` | `te_iru` (`adverb_context`) | `none` 资格副词仅在句中显式带判断词「で」时纳入 |
| **情态副词（可接「する」）** | `词干（可接「する」）` | `categories: ["副詞"]`，`forms: ["stem"]`，`capabilities: 2` | `adverb_suru` (`suru`) | 原「可活用副词 / サ变可能」已统一并入 `副词` |
| **情态副词（可接「と」）** | `词干（可接「と」）` | `categories: ["副詞"]`，`forms: ["stem"]`，`capabilities: 8` | `adverb_to` (`to`) | 原「可活用副词 / トス可能」已统一并入 `副词` |
| **「と」修饰成分** | `「と」形` | `categories: ["副詞"]`，`forms: ["other"]`，`capabilities: 8`，`connector: "adverb_to"` | `adverb_to_suru` (`to_suru`) | 由 `adverb_to` 连接后接「する」 |

---

### 6. 助动词

| 整合后细分名称 | 标准条件（`steps`） | 机器判定条件 | 已知来源（A–B 级规则） | 整合与统一说明 |
| --- | --- | --- | --- | --- |
| **助动词（通用）** | `未然形` / `连用形` / `词干` / `连体形` / `意向形` | `categories: ["助動詞"]`，部分规则 `exclude_ctypes: ["助動詞-マス", "助動詞-タ", "助動詞-デス", "助動詞-ダ"]` | `causative`, `volitional`, `ease`, `nominalization` (`sa_auxiliary`, `no_auxiliary`) | 未特化具体助动词词元时统一标「助动词」 |
| **使役／被动助动词** | `连用形` | `te` 中 `previous_operators: ["causative", "passive_potential"]`；`inceptive`/`desire` 中同属于可接连用助动词 | `te_iru` (`voice`), `inceptive`, `desire` | 区分使役「せる／させる」与被动「れる／られる」连用形 |
| **敬体「ます」** | `连用形「まし」` | `ctypes: ["助動詞-マス"]`，`forms: ["continuative"]` | `te_iru` (`masu`) | 特指「まして」等极有限用法 |
| **愿望「たい」** | `连用形「たく」` | `ctypes: ["助動詞-タイ"]`，`forms: ["continuative"]` | `te_iru` (`desire`) | 同上述提示：后续全量清洗需统一 `ない` 与 `たい` 的词性分组归属 |
| *结构分支：独立词尾「う／よう」* | `未然形` | `categories: ["助動詞"]`，`forms: ["irrealis"]` | `volitional` (`attached_auxiliary`) | 助动词未然形接独立「う／よう」（如「せよう」「られよう」） |
| *位置分支：插入成分* | `て形（补助用言前）` / `终止形／连体形` / `连用形` | `evidence: ["insertion_position:..."]` | `insertion`（3 个位置） | 同动词位置分支命名 |

---

### 7. 文言用言

| 整合后细分名称 | 标准条件（`steps`） | 机器判定条件 | 已知来源（A–B 级规则） | 整合与统一说明 |
| --- | --- | --- | --- | --- |
| **文言用言（通用）** | `意向形` / `连体形` | `categories: ["文語用言"]` | `volitional`, `nominalization` (`no_classical`) | A–B 级中仅涉及通用接续，尚未展开文言活用型细分 |
| *位置分支：插入成分* | `て形（补助用言前）` / `终止形／连体形` | `evidence: ["insertion_position:..."]` | `insertion`（2 个位置） | 对应 `te_support_classical` 与 `predicate_suffix_classical` |

---

## 三、待决统一项（供后续清洗 C–D 级前定稿）

1. **`ない` 与 `たい` 的词性归属**：目前 `te_iru` 把 `ない` 放在 `イ形容词`、把 `たい` 放在 `助动词`；`nominalization` 把两者的 `さ` 放在 `助动词`；`ge_appearance` 把两者放在 `イ形容词`。建议统一规定：**`ない`/`たい` 按当前已转换状态归入 `イ形容词`，并在分支名写明 `否定「ない」` / `愿望「たい」`**。
2. **「位置分支／特殊结构分支」与「固有词型分支」的分离**：`insertion`（て形补助间／谓语末尾／名词词干后／连用形焦点）和 `volitional`（独立词尾「う／よう」）属于接续位置或分词切分分支，与五段／一段／情态副词等固有词性子类处于不同维度，展示时应保持简短（不超过 8 字）。
