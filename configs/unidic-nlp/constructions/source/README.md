# 构式与句法关系规则源文件

本目录维护 L9 统一句级语法解释层（构式、UD 句法关系与格助词/叠加栈、连续活用分组）的源数据，编译入口为 `scripts/build_construction_catalog.py`。

```powershell
npm run constructions:build
npm run constructions:check
```

`constructions:build` 将 `source/` 编译并校验后生成 `compiled/` 下的三份运行产物；`constructions:check` 在内存中重算并校验源目录与已提交产物是否一致。

## 目录结构

| 路径 | 协议 / 作用 |
| --- | --- |
| `schema_registry.json` | `readux.construction-registry.v3`：统一定义 G1–G7、R1–R2、E1 分类、短标签词表（`preserved_l7` / `refined_*`）、变体标签与合法枚举 |
| `rules/g1_postpositions.json` – `g7_collocations.json` | `readux.construction-rules-source.v2`：子域 A 构式匹配拓扑、分支条件与维护备注（`dev_notes`） |
| `rules/r1_case_and_stacks.json`, `r2_clause_and_mod.json` | `readux.relation-rules-source.v1`：子域 B 格助词细化、助词叠加栈、修饰/从句分支判定与短标签精化规则 |
| `rules/e1_morphology_groups.json` | `readux.morphology-group-rules-source.v1`：子域 C 连续活用算子序列分组规则 |
| `entries/*.json` | `readux.construction-entries-source.v2`：面向阅读界面的纯净中文词条（含释义、模板、接续、用法、辨析、例句；可拆分构式含 `literal_split` 义项） |
| `disambiguation.json` | 定义 `deterministic` / `fast_local` / `deep_reasoning` 消歧分档、`candidate_pools`、`hard_branches` 与 `sense_display_map`（含 `literal_split` 构式） |
| `regression/cases.json` | `readux.construction-regression.v1`：端到端正反例回归用例，由 Rust 回归测试与校验工具共用 |
| `../compiled/construction_matcher.json` | `readux.construction-matcher.v3`：嵌入 Rust 二进制的纯匹配规则包 |
| `../compiled/construction_entries.json` | `readux.construction-entries.v3`：供前端消费的纯净词条包与标签词表 |
| `../compiled/manifest.json` | `readux.construction-manifest.v3`：确定性 `catalog_revision` 与各类统计计数 |

## 维护与校验约束

1. **动静分离**：规则条件、分支判定（`branch_rules`）与工程备注（`dev_notes`）仅写在 `rules/*.json`；`entries/*.json` 只写学习者可见文本。
2. **文案纯净度**：编译器阻断泄露内部术语（`GiNZA`、`UniDic`、`UD`、`L4/L7/L8/L9`、`Pass 1/2/3`、`G1–G7`、`R1/R2`、`E1`、`obj/obl/acl/advcl/fixed/advmod`、`QuoteScope`、`DepClass`、`skeleton/antecedent/consequent` 等）、英文括号注释、对话体自白及 `function_title` 中重复的假名括号。
3. **低 Context 核查与单句诊断**：禁止直接通读大体积规则/词条 JSON、raw diff 或 `readux-nlp inspect` 全量 JSON，查看变更与定位单句误判使用：
   ```powershell
   python -X utf8 scripts/inspect_json_summary.py --file configs/unidic-nlp/constructions/source/rules/g3_predicates.json
   python -X utf8 scripts/inspect_json_summary.py --id r1.stack.quote_focus
   python -X utf8 scripts/inspect_json_summary.py --git-diff
   python -X utf8 scripts/inspect_l9_sentence.py "例句"
   ```

总体架构与协议字段见 [L9 统一句级语法解释架构设计与实施记录](../../../../docs/language_analysis/l9_unified_grammar_design_and_plan.md)，规则与词条编写体例见 [L9 编写规范](../../../../docs/language_analysis/l9_authoring_standard.md)，消歧分档与 `literal_split` 两阶段裁决见 [L10 联合消歧文档](../../../../docs/language_analysis/system1.md)。
