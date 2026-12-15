# 单条目消歧整治标准流程与工程入口

本文沉淀自 `relation.case.ha`（`〜は`）在《吾輩は猫である》全书 475 段标注中的整治实践，适用于后续对单个虚词、助词或叠加关系（如 `に`、`を`、`で`、`も`、`の` 等）开展“体系定型 → 引擎修正 → 准则编写 → 全量刷新 → 历史人工标注清洗”闭环作业。

## 1. 核心入口一览

| 维度 | 关键文件 / 指令 | 职责说明 |
| --- | --- | --- |
| 规则与义项源 | `configs/unidic-nlp/constructions/source/rules/` | 关系规则（`r1_*.json` / `r2_*.json`）与构式规则（`g*.json`） |
| 词条与释义 | `configs/unidic-nlp/constructions/source/entries/` | 义项 `senses`、接续模式、对比与例句（严禁出现内部术语） |
| 分档与硬判 | `configs/unidic-nlp/constructions/source/disambiguation.json` | `candidate_pools` 与 `hard_branches`（确定性分支不入人工标注队列） |
| 判定依据 | `configs/unidic-nlp/constructions/source/rubrics.json` | 人工与模型共用的判定准则、边界用例与排除说明（同步显示版本号） |
| L7 基础格边界 | `crates/readux-nlp/src/phrase/structure/case_relations.rs` | 决定哪些语法位置进入或跳过格关系通道 |
| L7 缓存修订号 | `crates/readux-nlp/src/phrase/mod.rs`（`ALGORITHM_REVISION`） | 修改 `phrase/` 逻辑后必须递增，否则 `cache-v2.sqlite` 命中旧 Layer B |
| L9 规则求值 | `crates/readux-nlp/src/construction_relations/rule_eval.rs`、`crates/readux-nlp/src/construction/schema.rs` | 新增或修改规则条件谓词与 L9 算法修订号 |
| 标注核心与同步 | `crates/readux-core/src/annotation.rs`、`annotation/dataset.rs` | 队列持久化（`stale` 状态流转、自动归档旧 `pending`、选项同步） |
| 工作台界面 | `src/components/annotation/AnnotationWorkspace.vue`、`useAnnotation.ts` | 问卷审核、判定依据编辑、`归档本条`、`刷新过期段` |
| 批量重析工具 | `cargo run --release -p readux-core --bin readux-nlp -- refresh-annotations` | 对指定书籍全书或指定段落重析并强制同步目录至 `annotations.sqlite` |
| 单句诊断 | `python -X utf8 scripts/inspect_l9_sentence.py [--ginza] "例句"` | 低噪音核查分词、L4、L7、L9 实际命中的规则与义项 |
| 规则编译校验 | `npm run morphology:build` / `constructions:build` / `constructions:check` | 更新源码 JSON 后编译 `compiled/` 并校对引用、回归与文案纯净度 |

## 2. 推荐工作流（按闭环顺序执行）

### 第一阶段：先导抽样与体系定型（切忌先盲标大量数据）
1. 在独立 `git worktree` 建立专题分支（如 `feat/l9-<entry>-disambiguation`）。
2. 从语料中抽取 50–120 条自然分布样本与已标记「疑问」样本，梳理两类结构性问题：
   - **颗粒度与合并策略**：区分核心多义（交由同一目标词条统一消歧，如合并副词性用法）与独立整体叠加/构式（如 `には`、`のは` 作为整体条目解释，固定语法化句型交由 `g*` 构式或 L4/L7 排除）。
   - **确定性 vs 候选拆分**：能由局部形态句法无歧义判定的分支放入 `disambiguation.json` 的 `hard_branches` 生成 `Observed`，避免污染待标注队列。
3. 先敲定全部目标义项 ID 与标签名称，并在 `rubrics.json` 写出清晰的判别依据、边界对照及显性排除清单。

### 第二阶段：规则编译与底层通道对齐
1. 更新 `source/{rules,entries,disambiguation,rubrics}.json` 后执行 `npm run constructions:build` 与 `npm run constructions:check`。
2. 针对泄漏（应由构式或接续吸收却落入消歧队列）与误漏（合法用法被上游过滤器吞掉）样本，使用 `scripts/inspect_l9_sentence.py --ginza` 排查是在 L4、L7（`case_relations.rs` / `bunsetsu.rs`）还是 L9（`rule_eval.rs` / `rules/`）发生偏差。
3. **关键易错点**：只要修改了 `crates/readux-nlp/src/phrase/` 或 `construction/` 下的分析代码，必须同步递增对应模块的 `ALGORITHM_REVISION`，确保既有 `cache-v2.sqlite` 缓存失效重建。
4. 在 `crates/readux-nlp/src/unify.rs` 与 `crates/readux-core/tests/l9_construction_regression.rs` 补充最小回归用例并运行通过。

### 第三阶段：全量刷新 `annotations.sqlite`
1. 在合并前使用本专题分支代码运行批量刷新（需关闭正在写库的桌面端实例，并事先备份数据库）：
   ```powershell
   $env:READUX_DATA_DIR="C:\Users\WRH\AppData\Roaming\com.readux.app"
   $env:READUX_EXTRA_FROZEN_STORES="<主仓库>\data\frozen-sources.sqlite"
   $env:READUX_GINZA_PYTHON="<主仓库>\experiments\ginza311\Scripts\python.exe"
   cargo run --release -p readux-core --bin readux-nlp -- refresh-annotations --book <book_id>
   ```
   仅局部调整少数段落时可追加 `--units u1,u2,...`。
2. `refresh-annotations` 会重析单元（自动归档不再命中的旧 `pending` 记录）并同步 `options`、`point` 与 `rule_shapes`。

### 第四阶段：人工标注迁移核查与状态收口
刷新后必须对目标条目做三项 SQL / 逻辑核查，确认全部收敛：
1. **`stale = 2`（规则未再命中）的已确认条目**：逐条区分是
   - **正当条目被上游误吞**（修复代码并重刷该 `unit` 即可自动恢复为 `stale = 1`），还是
   - **已被排除的语法化用法 / 已并入整体叠加层**（按归档语义设为 `archived = 1, stale = 0, decision_id = decision_id || '#archived:' || id`）。
2. **`stale = 1`（选项集合或分支变更）的已确认条目**：逐条对照新版 `rubrics.json` 复核 `selected` 是否正确、是否仍受旧体系误标惯性影响，修正后将 `stale` 清零为 `0`。
3. **全库一致性验收**：
   - `archived = 0` 的目标条目 `stale != 0` 应为 `0` 条；
   - `options` 集合应与当前 `rubrics` / `rules` 完全一致；
   - 核对关键语法化模式未再泄漏至该条目的 `pending` 队列。

## 3. 已沉淀的典型避坑经验

- **启动目录决定运行时准则版本**：桌面端开发模式（`src-tauri/src/annotation.rs`）默认基于编译期 `CARGO_MANIFEST_DIR/..` 读取磁盘规则源文件；从旧分支目录启动应用会看到旧版甚至空白 `rubrics`（如 `v0`），且可能将旧规则写回共享 `annotations.sqlite`。
- **`cache-v2.sqlite` 与 `phrase::ALGORITHM_REVISION`**：`cache_v2` 的 Layer B 键由各层 `SCHEMA`、`ALGORITHM_REVISION` 与配置摘要构成。未递增 `ALGORITHM_REVISION` 时，全书刷新会继续命中旧缓存，导致 Rust 解析改动在数据库中“看似无效”。
- **`stale = 3` 与队列更新阻塞**：`sync_rules` 同步新规则时，选项结构变化记录需先于或独立于 `stale = 3` 标记完成 `options`/`point` 写入；否则历史已确认记录会长期停留在旧选项数量上。
- **准体助词「の」与体言省略「〜のは」分离**：准体「の」仅当所在论元核心为用言/谓语从句时并入 `relation.stack.no_case`；体言省略（如「君のは」「あの男のは」）保留独立「は」进入 `relation.case.ha`。
- **L4 `insertion` 与连体助动词后接「は」**：活用链内部插入（如「若くはない」「ではない」）由 L4/连续活用层吸收；而连体形「ざるは」等处于文节末尾且为小句主语的「は」需放行至格关系通道。
