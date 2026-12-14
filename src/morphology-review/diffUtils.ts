import { mergeConnectionGroups, type ConnectionDiagram, type ConnectionGroupView } from "../reader/morphologyBubble";
import type { ReaderMorphologyDetail } from "../reader/lookupPresentation";
import type {
  DiffEntry,
  MorphologyBatchExport,
  MorphologyBatchExportItem,
  MorphologyPendingExport,
  MorphologyPendingExportItem,
  MorphologyReviewItem,
  PathItem,
  RuleSnapshot,
} from "./types";

const NORM_GROUPS = new Set([
  "动词／助动词",
  "イ形容词",
  "ナ形容词",
  "名词",
  "副词",
  "文言用言",
]);

const GROUP_ORDER = [
  "动词／助动词",
  "イ形容词",
  "ナ形容词",
  "名词",
  "副词",
  "文言用言",
];

function strVal(value: unknown): string {
  if (value === undefined) return "—";
  if (value === null) return "null";
  if (typeof value === "string") return value === "" ? '""（空字符串）' : value;
  return JSON.stringify(value, null, 2);
}

/**
 * 扁平/浅层键值对 Diff，便于人工对比 operator.definition / execution 的字段变更与顺序。
 */
export function diffRecord(
  before: Record<string, unknown> | undefined,
  after: Record<string, unknown> | undefined,
): DiffEntry[] {
  const b = before ?? {};
  const a = after ?? {};
  const keys: string[] = [];
  for (const k of Object.keys(a)) if (!keys.includes(k)) keys.push(k);
  for (const k of Object.keys(b)) if (!keys.includes(k)) keys.push(k);

  return keys.map((key) => {
    const hasB = Object.prototype.hasOwnProperty.call(b, key);
    const hasA = Object.prototype.hasOwnProperty.call(a, key);
    const bStr = hasB ? strVal(b[key]) : "（缺失）";
    const aStr = hasA ? strVal(a[key]) : "（已移除）";
    let kind: DiffEntry["kind"] = "same";
    if (!hasB && hasA) kind = "added";
    else if (hasB && !hasA) kind = "removed";
    else if (JSON.stringify(b[key]) !== JSON.stringify(a[key])) kind = "changed";
    return { key, beforeVal: bStr, afterVal: aStr, kind };
  });
}

/**
 * 推断模拟在真实阅读器词条卡片中的「语法身份」展示文本（与 morphologyBubble.ts 口径一致）。
 */
function inferIdentity(kind: string, snap: RuleSnapshot): string {
  const def = snap.operator.definition;
  const exe = snap.operator.execution;
  const ct = snap.operator.connection_type;
  const executor = String(exe.executor ?? "");
  const support = def.support as { group?: string } | undefined;

  if (support) {
    if (String(exe.output_category) === "形容詞") return "补助形容词";
    if (String(exe.output_category) === "名詞") return "补助表达";
    return "补助动词";
  }
  if (executor === "adverbial_predicate") return kind === "adverb_to" ? "状态修饰助词" : "サ变接续";
  if (executor === "insertion") return "插入成分";
  if (ct === "predicate") return "谓语构式";
  if (executor === "classical_conjugation") {
    return kind === "classical_adjective" ? "文言形容词／形容动词" : "文言助动词";
  }
  if (ct === "sequence") return "复合语法形式";
  if (kind.endsWith("_connection") || kind.endsWith("_condition")) return "接续助词";
  if (kind === "nominalization" || kind === "ease" || kind === "difficulty" || kind === "ge_appearance") return "接尾辞／派生";
  return "助动词／语法成分";
}

function inferHeadword(snap: RuleSnapshot): string {
  const def = snap.operator.definition;
  const proto = String(def.prototype ?? "");
  const support = def.support as { group?: string; bases?: string[]; expanded?: string[] } | undefined;
  if (support?.expanded?.[0]) return support.expanded[0];
  if (support?.group === "te" || support?.group === "contracted") return proto.replace(/^(?:て|で)/u, "");
  if (support?.group && ["enumerative", "volitional", "nominal_change"].includes(support.group)) {
    return support.bases?.[0] ?? proto;
  }
  return proto || String(def.title ?? "");
}

/**
 * 将快照投影为阅读器真实消费的 ReaderMorphologyDetail，用于 1:1 渲染气泡/侧栏词条卡片。
 */
export function buildPreviewDetail(
  kind: string,
  snap: RuleSnapshot,
  mode: "before" | "after",
): ReaderMorphologyDetail {
  const def = snap.operator.definition;
  const exe = snap.operator.execution;
  const exp = snap.explanation;
  const candidates = Array.isArray(def.candidates) ? def.candidates.map(String) : [];
  const diagnostics: string[] = [];

  if (mode === "before") {
    if (snap.rules.features.length === 0 && snap.rules.connections.length === 0 && snap.rules.sequences.length === 0 && snap.rules.predicates.length === 0 && snap.rules.classical_aux.length === 0 && !def.support && exe.executor !== "adverbial_predicate" && exe.executor !== "insertion" && kind !== "classical_adjective") {
      diagnostics.push("未关联独立识别条件（依赖默认流程）");
    }
    if (!exp.has_example_pair) {
      diagnostics.push(exp.examples.length ? "缺少双语 example_pair（仅单语或内置兜底）" : "concept 完全缺少例句");
    }
    const nonNorm = [...new Set((snap.paths?.paths ?? []).map((p) => p.group).filter((g) => !NORM_GROUPS.has(g)))];
    if (nonNorm.length) {
      diagnostics.push(`路径存在非六组分组：${nonNorm.join("、")}`);
    }
    if (kind === "te_form") diagnostics.push("状态机错误风险：auxiliary_missing_connector");
    if (kind === "negative_ba") diagnostics.push("状态机错误风险：verb_cycle_input_category（形容词／形状词）");
    if (kind === "classical_classical_nu") diagnostics.push("语言学误判风险：完了「ぬ」允许未然形");
  }

  const prototype = String(def.normalized ?? def.prototype ?? "");
  const usage = String(def.title ?? def.label ?? "活用");
  const summary = kind === "polite_negative" && mode === "before"
    ? (exp.builtin_meaning || "礼貌地否定动作或状态。（当前共用 morphology.polarity.negative，靠内置兜底）")
    : (exp.function_summary || exp.builtin_meaning || usage);

  return {
    id: `preview:${mode}:${kind}`,
    title: usage,
    surface: prototype,
    description: summary,
    tags: snap.deprecated ? ["拟合并废弃"] : [],
    candidates,
    status: snap.deprecated ? "candidate" : (diagnostics.length && mode === "before" ? "candidate" : "resolved"),
    entryVisible: true,
    entry: {
      headword: inferHeadword(snap),
      identity: inferIdentity(kind, snap),
      conjugation: String(exe.input_label || "未填写输入说明"),
      usage,
      transition: "",
      summary,
      examples: (exp.examples ?? []).slice(0, 2),
    },
    connection: {
      id: `preview-conn:${mode}:${kind}`,
      target: prototype || usage,
      status: snap.deprecated ? "candidate" : "resolved",
      diagnostics,
      branches: [],
      sentence: [],
    },
    ruleMetadata: {
      stage: String(exe.stage ?? ""),
      executor: String(exe.executor ?? ""),
      ruleGroup: String(exe.rule_group ?? ""),
      inputCategory: String(exe.input_label ?? ""),
      outputCategory: String(exe.output_category ?? ""),
      terminalMode: String(exe.terminal_mode ?? ""),
      orderRank: Number(exe.order_rank ?? 0),
    },
  };
}

/**
 * 将快照的 paths 投影为 D3 ReaderConnectionTree 消费的 ConnectionDiagram，
 * 默认展开全部路径以便人工完整对比前接规则树。
 */
export function buildPreviewDiagram(kind: string, snap: RuleSnapshot, mode: "before" | "after" = "before"): ConnectionDiagram {
  const def = snap.operator.definition;
  const pathBundle = snap.paths;
  const visiblePaths = (pathBundle?.paths ?? []).filter((p) => !(mode === "after" && p.internal));
  const explicitBranches = [...new Set(visiblePaths.map((p) => p.branch).filter((b): b is string => Boolean(b)))];
  const hasExplicitBranch = explicitBranches.length > 0;
  const target: string | null = hasExplicitBranch && !def.support
    ? null
    : def.support
      ? inferHeadword(snap)
      : String(def.normalized ?? def.prototype ?? def.title ?? kind);
  if (!pathBundle || !visiblePaths.length) {
    return {
      id: `diagram:${kind}`,
      target,
      status: "resolved",
      diagnostics: [],
      branches: [],
      sentence: [],
    };
  }

  const connectorLabel = def.connector
    ? String(
        def.connector === "te_connection"
          ? "て／で"
          : def.connector === "nominal_change_ni"
            ? "に"
            : def.connector === "adverb_to" || def.connector === "volitional_to_connection"
              ? "と"
              : def.connector === "enumerative"
                ? "たり／だり"
                : def.connector,
      )
    : "";

  const branchEntries: [string, PathItem[]][] = hasExplicitBranch
    ? explicitBranches
        .map((b) => [b, visiblePaths.filter((p) => p.branch === b)] as [string, PathItem[]])
        .filter(([, list]) => list.length > 0)
    : [[connectorLabel, visiblePaths]];

  const buildGroupsForBranch = (branchLabel: string, branchPaths: PathItem[]): ConnectionGroupView[] => {
    const groupMap = new Map<string, PathItem[]>();
    for (const p of branchPaths) {
      const arr = groupMap.get(p.group) ?? [];
      arr.push(p);
      groupMap.set(p.group, arr);
    }
    const sortedEntries = [...groupMap.entries()].sort(([a], [b]) => {
      const ia = GROUP_ORDER.indexOf(a);
      const ib = GROUP_ORDER.indexOf(b);
      if (ia !== -1 && ib !== -1) return ia - ib;
      if (ia !== -1) return -1;
      if (ib !== -1) return 1;
      return 0;
    });
    const rawGroups = sortedEntries.map(([groupLabel, items]) => ({
      id: `${kind}:${branchLabel}:${groupLabel}`,
      label: groupLabel,
      paths: items.map((p) => ({
        id: p.id,
        label: p.label,
        condition: (p.steps ?? []).join(" · "),
        matched: true, // 在审阅观察台默认全部高亮展开展示，无需折叠隐藏
        ...(mode === "after" && p.examples?.length ? { examples: p.examples } : {}),
      })),
    }));
    return mergeConnectionGroups(rawGroups, `${kind}:${branchLabel || "default"}`);
  };

  return {
    id: `diagram:${kind}`,
    target,
    status: "resolved",
    diagnostics: [],
    branches: branchEntries.map(([branchLabel, branchPaths]) => ({
      id: `branch:${pathBundle.rule_id}:${branchLabel || "default"}`,
      label: branchLabel,
      matched: true,
      groups: buildGroupsForBranch(branchLabel, branchPaths),
    })),
    sentence: [],
  };
}

function deepCloneJson<T>(value: T): T {
  return JSON.parse(JSON.stringify(value)) as T;
}

/**
 * 构建首批规则清洗前配置的批量导出数据结构（不含审批状态与清洗后快照）。
 */
export function buildBatchBeforeConfigExport(
  items: MorphologyReviewItem[],
  sourceSchema: string,
  limit = 50,
): MorphologyBatchExport {
  const selected = limit > 0 ? items.slice(0, limit) : items;
  const exportedItems: MorphologyBatchExportItem[] = selected.map((item) => {
    const before = item.before;
    return {
      id: item.id,
      order: item.order,
      category: item.category,
      file: item.file,
      score: item.score,
      grade: item.grade,
      issues: [...item.issues],
      operator: deepCloneJson(before.operator),
      rules: deepCloneJson(before.rules),
      paths: deepCloneJson(before.paths),
      explanation: deepCloneJson(before.explanation),
    };
  });

  return {
    schema: "readux.morphology-batch-export.v1",
    exported_at: new Date().toISOString(),
    source_schema: sourceSchema,
    total: exportedItems.length,
    items: exportedItems,
  };
}

/**
 * 构建待审批或全量清洗后配置（after 快照）的导出数据结构，便于批阅交接或落盘应用。
 */
export function buildBatchPendingConfigExport(
  items: MorphologyReviewItem[],
  sourceSchema: string,
  batch: number,
  scope: "pending" | "all" = "pending",
): MorphologyPendingExport {
  const selected = scope === "pending" ? items.filter((item) => item.status === "pending") : items;
  const exportedItems: MorphologyPendingExportItem[] = selected.map((item) => {
    const after = item.after;
    return {
      id: item.id,
      order: item.order,
      category: item.category,
      file: item.file,
      status: item.status,
      score: item.score,
      expected_score: item.expected_score,
      grade: item.grade,
      issues: [...item.issues],
      comment: item.comment,
      change_summary: [...(after.change_summary ?? [])],
      ...(after.deprecated ? { deprecated: true } : {}),
      operator: deepCloneJson(after.operator),
      rules: deepCloneJson(after.rules),
      paths: deepCloneJson(after.paths),
      explanation: deepCloneJson(after.explanation),
    };
  });

  return {
    schema: "readux.morphology-pending-export.v1",
    exported_at: new Date().toISOString(),
    source_schema: sourceSchema,
    batch,
    scope,
    total: exportedItems.length,
    items: exportedItems,
  };
}
