# 活用规则清洗规范

更新日期：2026-11-25。本文基于 50 条跨类抽样规则的逐条审查与状态机源码核对制订，用于指导全部 157 条 `morphology` 规则（含 `operators`、`rules`、`paths`、`classical` 及关联 `concept` 解说）的清洗与验收。相关协议与显示设计见 [L5 活用规则与配置维护](morphology_configuration.md)、[规则分类指南](morphology_rule_categories.md) 与 [显示规范](morphology_display_conventions.md)。

## 一、标杆模板

根据抽样打分结果，下列规则在各自类别中综合得分最高，后续同族规则清洗时直接参照其结构与写法：

| 标杆规则 | 类别 | 得分 | 可直接复用的规范要点 |
| --- | --- | --- | --- |
| `ge_appearance` | 判断与情态 | 93 | `execution` 与 `connections`、`paths` 三端逐项对齐；精细区分形容词词干、形状词、形状词可能名词、`さ` 名词化及动词连用形；`concept` 具备完整摘要、接续说明与 2 条 `example_pair` |
| `desire_ge`（抽样外校准确认） | 判断与情态 | 93 | 严格遵守 `definition → execution → connection_type → connection_rule` 顶层与内部键序；`input_label` 采用规范中文短语「动词连用形」；主动考虑 UniDic 一段／变格动词未然／连用同形容错分支 |
| `volitional` | 动词循环 | 89 | `features` 准确区分 `助動詞-ム` 与 `意志推量形` 并排除判断词尾；`display_forms` 与 `variants` 配套；7 条路径全部采用规范七组名称与 `exact_category: true` |
| `inceptive` | 补助动词 | 86 | `support` 声明清晰，`rule_group` 使用具体功能分类「连用形补助」，`token_lemma: true` 与 `compound_candidate: true` 按需声明，`connections` 与 `paths` 无多余耦合（仅待将 `input_label` 从「動詞」改为「动词连用形」） |
| `desire` / `ease` | 转换派生 | 86 | 状态转换输入输出精确（`output_category: "形容詞"`，排除 `マス／タ／デス／ダ`），`concept` 含双语例句（仅待将 `input_label` 改为「动词连用形」及统一 `rule_group`） |

---

## 二、四维度清洗标准

每条规则清洗后须同时满足以下四个维度的全部要求。

### 2.1 正确性（35 分）

1. **语言学前接边界准确**：
   - 现代动词、イ形容词、ナ形容词、名词／代词、助动词的合法接续形必须符合现代日语语法；文言规则必须符合古典文法接续（例如「き」「ぬ（完了）」只接连用形，「り」只接サ变未然形与四段已然形）。
   - 若因兼容 UniDic 分词误差而放宽某前接形（例如 `classical_ki` 的 `し` 容错、一段动词未然／连用同形容错），必须有明确窄条件（指定 `ctypes`、`surface` 或前接 `operators`），并在路径 `label` 或注释文档中说明原因，不得无条件放开。
2. **三端条件一致（`execution` × `rules` × `paths`）**：
   - `execution.input_categories`、`input_category_mode`、`input_forms`、`exclude_input_ctypes` 必须覆盖且不冲突于 `features`/`connections`/`sequences`/`predicates` 以及 `paths` 声明的全部前项类别与连接形。
   - **禁止隐式报错**：使用 `judgement_compatible` 时，`accepts_category` 仅在「`副詞` 且具备判断类且 `Stem`」或「`名詞/代名詞` 且具备判断类且非 `Stem`」时兼容为 `形状詞`。若规则接收普通名词／代词词干（如 `you_modality`、`hazu_modality`、`kamoshirenai`、`rashii_modality`），必须在 `execution.input_categories` 中显式列出 `"名詞"` 与 `"代名詞"`。
   - **禁止孤立特判依赖**：核对 `morphology_machine.rs` 对每条规则的消费路径，消除如 `te_form`（无 `support` 却走 `AuxiliaryVerbExecutor` 必然失败）、`negative_ba`（`execution` 仅允许 `動詞` 却接收形容词）等运行时降级为 `candidate` 的配置错误。
3. **序列与排除条件完备**：
   - `sequences` 不得过度限定 `surface` 而导致后续活用失效（如 `te_tamaranai` 不应将末尾 `助動詞-ナイ` 死锁为 `surface: ["ない"]`，应允许「たまらなかった」「たまらなく」）。
   - 存在词类转换或停机边界的规则，必须准确设定 `output_category`、`output_form` 与 `terminal_mode`。
4. **共用规则组拆分**：
   - 前接条件不同或语义冲突的规则禁止强行共用同一 `connection_rule` 组。例如：`ba`（条件 `ば`）与 `concessive_connection`（文言逆接 `ど/ども`）应拆分；`polite_negative`（`ません`）与 `desire`（`たい`）不宜共享过于宽泛的 `continuative` 若两者对 `助動詞` 前接限制不同；`negative_ba`、`negative_tewa`、`negative_to`、`negative_de` 需核对是否各自具备独立分支需求。

### 2.2 全面性（25 分）

1. **UniDic 分词与词形覆盖**：
   - 覆盖 UniDic 对同一语法成分的常见切分差异（如 `助動詞` vs `形状詞-助動詞語幹` vs `名詞-助動詞語幹`，独立连接助词 `のに` vs `準体助詞 の + 格助詞 に`）。
   - 覆盖清浊音便、口语缩略（如 `なきゃ`/`じゃ`）、汉字与假名异形写法（`base`/`lemma` 兼顾）。
2. **变体与显示形完整**：
   - 存在多表面形式且需要统一或切换显示时，必须同步声明 `display_forms` 与 `variants`，且每个 `variant.form` 均须包含在 `display_forms` 中。
3. **解说资源完备（`concept`）**：
   - 所有被 operator（含 `variants.concept`）引用的 `concept`，均须具备：
     - 准确的中文 `title` 与 `function_summary`（禁止使用 `受身`、`丁寧`、`〜` 等非规范残余表述，语义范围与 `definition.title` 一致）；
     - 清晰的 `connection`（接续条件说明）；
     - **至少 1 条（建议 2 条）双语 `example_pair`**（`label` 为自然日语例句，`text` 为准确中文翻译），禁止出现空 `examples`（如当前 `negative`、`past`、`polite_negative`）或仅单语无翻译例句。
   - 独立语法身份（如 `polite_negative`、「ません」，`negative_ba`/`tewa`/`to`）应具备对应的独立讲解或清晰的专有摘要，避免直接挂载到过宽的通用概念导致例句失配。

### 2.3 规范性（20 分）

1. **JSON 字段编排顺序**：
   - 顶层键固定为：`definition → execution → connection_type → connection_rule`。
   - `definition` 内部建议顺序：`label → title → concept → prototype → display_forms → variants → normalized → token_lemma → candidates → support → compound_candidate → connector → connector_alternatives → display_suffix`。
   - `execution` 内部建议顺序：`stage → executor → rule_group → input_label → input_category_mode → input_categories → input_forms → exclude_input_ctypes → output_category → output_form → preserve_state → terminal_mode → order_rank`。
2. **文案与符号规范（维基式标准用语＋高度概括）**：
   - 全部规则标题、路径说明与概念解说必须采用**标准日语文法／语言学术语**（动词、形容词、形容动词、形容动词性名词、名词、代名词、副词、助动词、补助动词、接尾辞、接续助词、准体助词、格助词；五段／一段／カ变／サ变活用；未然形／连用形／终止形／连体形／假定形／已然形／命令形／意向形）。
   - **禁用 UniDic 内部标签直译与自造黑话**（如「形状词可能词干」「さ后接」「判断连用」「谓语连体形」「口语断定缩约」「サ变连用形兼容」）。
   - **简洁概括、避免截断**：
     - `execution.input_label` 不超过 12 字（如 `动词未然形`、`动词连用形`、`词干／动词连用形`、`可接「する」的副词`）。
     - `paths[].label`（分支标题）简洁直白，控制在 2–8 字内（如 `形容词`、`形容动词`、`形容动词性名词`、`「さ」派生名词`、`サ变动词`、`五段（清音）`）。
     - `paths[].steps`（条件行）只保留关键前接形或极简组合（如 `["未然形"]`、`["连用形"]`、`["词干"]`、`["词干＋「さ」"]`、`["连体形＋「だけな」"]`）。
   - `definition.label` 与 `definition.title` 统一使用规范中文功能名，两者保持一致。
   - **先写详实草稿再提炼**：复杂或同形多义词条先编写维基式内部完整说明，再从中提炼出气泡摘要、接续公式与前接树短标签。
   - 符号统一：并列用全角 `／`，属性备注用中文括号 `（）`，组合用 `＋`，变化用 ` → `，现象附注用 ` · `，补充限制用 `；`，正文引用日语形式用 `「」`。
3. **路径文案纯洁性**：
   - `paths[].steps` **只描述前项输入条件**，不得把目标规则自身（如「た」「だ」「て」「で」「だっ／でし」）或内部实现名词（如「连续词尾成员」）混入条件行；对尚存在前端文字耦合的 `te`/`contracted_te`/`zuni`，在解除前端耦合后同步清洗 `steps`。
   - 文言路径的 `label` 与 `steps` 禁止直接拼接超长原始 `cType` 列表或完整重复（应改为简明范式名与活用形，如 `label: "サ变"`, `steps: ["未然形"]`）。

### 2.4 统一性（20 分）

1. **`paths[].group` 严格限定为七组**：
   - 全部显式路径与文言路径的 `group` 必须严格属于以下 7 个值之一，并按此固定顺序组织显示：
     1. `动词`（对应 `動詞`）
     2. `イ形容词`（对应 `形容詞`）
     3. `ナ形容词`（对应 `形状詞`）
     4. `名词／代词`（对应 `名詞`、`代名詞`）
     5. `副词`（对应 `副詞`）
     6. `助动词`（对应 `助動詞`）
     7. `文言用言`（对应 `文語用言`）
   - 清除所有历史非规范分组（如 `名词`、`否定`、`判断`、`用言`、`形容词`、`可活用副词`、`列举`、`名词／ナ形容词`、`口语判断否定`、`用言口语断定否定`），拆分为对应词类并将限定条件移入 `label`/`steps`。
2. **`execution.rule_group` 统一使用功能细类名称**：
   - 清除笼统占位标签（`兼容接续`、`动词活用`、`补助动词接续`、`判断与推量`、`文言助动词`）以及直接以活用型充当分类的写法（如 `下二段型`、`ナリ活用`、`特殊型`）。
   - 采用 [规则分类与编写指南](morphology_rule_categories.md) 规定的功能细类（如 `使役`、`被动／可能等`、`否定`、`敬体否定`、`敬体`、`过去与完成`、`条件接续`、`逆接`、`原因`、`动作阶段`、`持续与状态`、`授受`、`义务`、`禁止`、`断定`、`样态／传闻`、`推量`、`文言使役`、`文言完了／存续` 等）。
3. **同族规则元数据与 `order_rank` 对齐**：
   - 同族规则（如 19 个て形补助、12 个连用形补助、12 个义务与禁止、32 个文言助动词）保持一致的 `stage`、`order_rank`、`input_label` 格式与解说粒度。

---

## 三、评分标准与验收线

单条规则按 100 分制评估：

| 分段 | 等级 | 处置要求 |
| --- | --- | --- |
| 90 – 100 分 | A（标杆级） | 仅做微调（如统一七组 `group` 或补齐单个字段），可作为同族模板 |
| 80 – 89 分 | B（良好） | 存在局部文案、分组或非核心例句缺失，按规范补齐即可 |
| 65 – 79 分 | C（待清洗） | 存在路径分组混乱、缺失双语例句、规则组共用不当或轻微前接范围偏差 |
| 0 – 64 分 | D（重点缺陷） | 存在执行条件与路径冲突、语言学边界错误、核心例句完全缺失或职责重复失效 |

**全量清洗验收门槛**：
1. 全部留存规则得分均达到 **90 分以上**（不存在 C/D 级规则，无历史遗留失效条目）。
2. 运行配置编译与完整性检查 100% 通过：
   - `python -X utf8 scripts/build_grammar_catalog.py --check`
   - `npm run morphology:check`
   - `python -X utf8 scripts/check_morphology_connections.py`
3. Rust 单元测试与真实语料回归测试 100% 通过：
   - `cargo test -p readux-nlp`
   - `cargo test -p readux-core --test p4_language`
4. 若涉及前端投影或静态规则消费改动，需通过对应测试及 `npm run build` 检查。
