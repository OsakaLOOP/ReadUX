export type Span = [number, number];
export type Status = "pending" | "review" | "doubt" | "confirmed" | "skipped";
export type Layer = "relation" | "construction" | "group" | "voice" | "attachment";
export type ViewMode = "detail" | "questionnaire" | "audit";
export type SortMode = "normal" | "random";

export interface OverviewBook {
  period?: string | null;
  book: string;
  author: string;
  genre: string;
  split: string;
  total?: number;
  confirmed?: number;
  human?: number;
  synth?: number;
  doubt?: number;
  soft?: number;
  train_count?: number;
  cal_count?: number;
  blind_count?: number;
}

export interface SplitStats {
  total: number;
  confirmed: number;
  human: number;
  soft: number;
  sentences: number;
}

export interface EvalScopeCounts {
  in_book: number;
  same_author: number;
  cross_author: number;
}

export interface OverviewSummary {
  overlap_sentences: number;
  splits: {
    train: SplitStats;
    calibration: SplitStats;
    blind_test: SplitStats;
  };
  eval_breakdown: {
    calibration: EvalScopeCounts;
    blind_test: EvalScopeCounts;
  };
}

export interface Overview {
  books: OverviewBook[];
  groups: Group[];
  summary?: OverviewSummary;
}

export interface Group {
  category: string;
  genre: string;
  split: string;
  books: number;
  total: number;
  todo: number;
  pilot: number;
  target: number | null;
  confirmed: number;
  doubt: number;
  review: number;
  stale: number;
  available: number;
  reserved: number;
  manual: number;
  verified: number;
  corrected: number;
  soft?: number;
  human_confirmed?: number;
}

export interface AnnotationRow {
  text_source?: "book" | "synthetic";
  number?: number;
  book_id: string;
  origin: string | null;
  provenance: string | null;
  split?: string | null;
  stale: number;
  unmatched?: boolean;
  option_missing?: boolean;
  branch_id?: string | null;
  suppressed_by?: string | null;
  id: number;
  offset: number;
  unit: number;
  surface: string;
  category: string;
  layer: Layer;
  excerpt: string;
  status: Status;
  has_scores?: boolean;
}

export interface FacetStatusCounts {
  total: number;
  pending: number;
  review: number;
  doubt: number;
  confirmed: number;
  skipped: number;
}

export interface FacetCategoryItem {
  category: string;
  layer: Layer;
  total: number;
  count: number;
}

export interface AnnotationFacets {
  status_counts: FacetStatusCounts;
  categories: FacetCategoryItem[];
  stale_unit_count: number;
  clearable_stale_count: number;
}

export type OpenPagePayload = Omit<PageQueryResponse, "facets"> & {
  facets?: AnnotationFacets;
};

/** 生成空的聚合筛选统计结构，避免页面状态出现未定义字段。 */
export function emptyAnnotationFacets(): AnnotationFacets {
  return {
    status_counts: { total: 0, pending: 0, review: 0, doubt: 0, confirmed: 0, skipped: 0 },
    categories: [],
    stale_unit_count: 0,
    clearable_stale_count: 0,
  };
}

/** 将 open 或 query_page 返回的分页负载规范化为完整的 PageQueryResponse。 */
export function normalizePageQueryResponse(
  res: OpenPagePayload,
  fallbackFacets?: AnnotationFacets,
): PageQueryResponse {
  const facets = res.facets ?? fallbackFacets ?? emptyAnnotationFacets();
  const baseCounts = emptyAnnotationFacets().status_counts;
  return {
    ...res,
    rows: res.rows ?? [],
    details: res.details ?? [],
    facets: {
      status_counts: { ...baseCounts, ...facets.status_counts },
      categories: facets.categories ?? [],
      stale_unit_count: facets.stale_unit_count ?? 0,
      clearable_stale_count: facets.clearable_stale_count ?? 0,
    },
  };
}

export interface PageQueryResponse {
  page: number;
  page_size: number;
  total: number;
  rows: AnnotationRow[];
  details: AnnotationDetail[];
  facets: AnnotationFacets;
}

export interface BookVersionStatus {
  stale: boolean;
  legacy_version?: string;
  legacy_samples?: number;
  legacy_edited?: number;
}

export type WriteProtectionStatus =
  | { mode: "writable" }
  | {
      mode: "read_only_protected";
      db_catalog_generated_at: number;
      current_catalog_generated_at: number;
      db_catalog_revision: string | null;
      last_writer_repo: string | null;
      reason: string;
    };

export interface AnnotationEnvInfo {
  db_path: string;
  catalog_source: "live_file" | "bundled" | string;
  catalog_revision: string;
  in_worktree: boolean;
  worktree_global_db: boolean;
  write_protection?: WriteProtectionStatus;
}

export interface BackgroundTaskState {
  kind: "extract" | "refresh" | "scan";
  doneUnits: number;
  totalUnits: number;
  decisions: number;
  cancelling: boolean;
}

export interface AnnotationProgressPayload {
  kind: "extract" | "refresh" | "scan";
  book: string;
  done_units: number;
  total_units: number;
  decisions: number;
}

// 固定配额优先，其余名额在有余量的体裁间轮流分配。
export function pilotTargets(groups: Group[]) {
  const byEntry = new Map<string, Group[]>();
  const result = new Map<Group, number>();
  for (const g of groups) {
    const key = g.split + "/" + g.category;
    const list = byEntry.get(key) ?? [];
    list.push(g);
    byEntry.set(key, list);
    result.set(g, g.target ?? g.pilot + g.reserved);
  }
  for (const list of byEntry.values()) {
    let left = (list[0].split === "train" ? 50 : 10)
      - list.reduce((sum, g) => sum + Math.max(g.pilot, result.get(g)!), 0);
    const auto = list.filter(g => g.target == null);
    while (left > 0) {
      let next: Group | undefined;
      for (const g of auto) {
        if (result.get(g)! >= g.pilot + g.todo) continue;
        if (!next || result.get(g)! < result.get(next)!) next = g;
      }
      if (!next) break;
      result.set(next, result.get(next)! + 1);
      left--;
    }
  }
  return result;
}

export interface DecisionOptionView {
  option_id: string;
  label: string;
  gloss: string;
  is_fallback: boolean;
}

export interface CandidateHeadView {
  option_id: string;
  head_char_range: Span;
}

export interface AnnotationDetail {
  text_source?: "book" | "synthetic";
  generation?: { method:string; model:string; batch:number; original:string; sense:string };
  book_id: string;
  model: string | null;
  rubric_version: number | null;
  confidence: number | null;
  origin: string | null;
  provenance: string | null;
  split?: string | null;
  book_split?: string | null;
  stale: number;
  unmatched?: boolean;
  option_missing?: boolean;
  branch_id?: string | null;
  suppressed_by?: string | null;
  id: number;
  sentence_start: number;
  status: Status;
  selected_option_id: string | null;
  confidence_scores?: Record<string, number> | null;
  suggestion: string | null;
  reason: string | null;
  note: string;
  sentence: {
    sentence_text: string;
    prev_sentence?: string;
    next_sentence?: string;
  };
  point: {
    target_char_range: Span;
    head_char_range: Span | null;
    initial_tier: string;
    options: DecisionOptionView[];
    candidate_heads: CandidateHeadView[];
  };
}

export interface SentenceSegment {
  text: string;
  kind: "target" | "head" | "";
}

export interface OptionColumnsSummary {
  maxOptions: number;
  sharedHeaders: DecisionOptionView[] | null;
}

export const RATIO_PRESETS: ReadonlyArray<{ label: string; primary: number }> = [
  { label: "9:1", primary: 90 },
  { label: "8:2", primary: 80 },
  { label: "7:3", primary: 70 },
  { label: "6:4", primary: 60 },
  { label: "5:5", primary: 50 },
];

/** 将逻辑句拆分为原文、目标词高亮与候选修饰头词高亮片段。 */
export function buildSentenceSegments(
  detail: AnnotationDetail,
  activeOptionId?: string | null,
): SentenceSegment[] {
  const text = Array.from(detail.sentence.sentence_text);
  const start = detail.sentence_start;
  const target = detail.point.target_char_range;
  const head =
    (activeOptionId
      ? detail.point.candidate_heads.find((h) => h.option_id === activeOptionId)?.head_char_range
      : undefined) || detail.point.head_char_range;
  const points = [...target, ...(head || [])].map((i) =>
    Math.min(text.length, Math.max(0, i - start)),
  );
  const cuts = [...new Set([0, text.length, ...points])].sort((a, b) => a - b);
  return cuts.slice(0, -1).map((i, j) => ({
    text: text.slice(i, cuts[j + 1]).join(""),
    kind:
      i + start >= target[0] && i + start < target[1]
        ? "target"
        : head && i + start >= head[0] && i + start < head[1]
          ? "head"
          : "",
  }));
}

/** 分析当前页样本的选项列结构；若所有样本选项一致，则返回共享表头。 */
export function analyzeOptionColumns(
  details: ReadonlyArray<AnnotationDetail | undefined>,
): OptionColumnsSummary {
  const valid = details.filter((d): d is AnnotationDetail => Boolean(d));
  if (!valid.length) {
    return { maxOptions: 0, sharedHeaders: null };
  }
  let maxOptions = 0;
  for (const d of valid) {
    if (d.point.options.length > maxOptions) {
      maxOptions = d.point.options.length;
    }
  }
  const base = valid[0].point.options;
  const shared =
    base.length > 0 &&
    valid.every(
      (d) =>
        d.point.options.length === base.length &&
        d.point.options.every(
          (o, idx) => o.option_id === base[idx].option_id && o.label === base[idx].label,
        ),
    );
  return {
    maxOptions,
    sharedHeaders: shared ? base : null,
  };
}

/** 生成用于稳定随机排序的 32 位正整数种子。 */
export function nextRandomSeed(prev?: number): number {
  const candidate = Math.floor(Math.random() * 0x7ffffffe) + 1;
  if (prev != null && candidate === prev) {
    return (candidate % 0x7ffffffd) + 1;
  }
  return candidate;
}

function hashRowRank(id: number, seed: number): number {
  let x = (Math.imul(id | 0, 0x9e3779b1) ^ (seed | 0)) >>> 0;
  x = Math.imul(x ^ (x >>> 16), 0x85ebca6b) >>> 0;
  x = Math.imul(x ^ (x >>> 13), 0xc2b2ae35) >>> 0;
  return (x ^ (x >>> 16)) >>> 0;
}

/** 按正常顺序（偏移优先）或稳定随机种子重排样本列表。 */
export function sortAnnotationRows<T extends Pick<AnnotationRow, "id" | "offset">>(
  rows: ReadonlyArray<T>,
  mode: SortMode,
  seed: number,
): T[] {
  const list = [...rows];
  if (mode === "random") {
    list.sort((a, b) => hashRowRank(a.id, seed) - hashRowRank(b.id, seed) || a.id - b.id);
    return list;
  }
  list.sort((a, b) => a.offset - b.offset || a.id - b.id);
  return list;
}

/** 在列表状态变化后计算下一条应聚焦的样本 ID，兼容后台提取追加行的场景。 */
export function resolveNextFocusId(
  nextList: ReadonlyArray<Pick<AnnotationRow, "id">>,
  savedId: number,
  prevPos: number,
  nextIdCandidate?: number,
): number {
  if (!nextList.length) return 0;
  const savedIdx = nextList.findIndex((r) => r.id === savedId);
  if (savedIdx >= 0) {
    return nextList[savedIdx + 1]?.id ?? nextList[savedIdx].id;
  }
  if (nextIdCandidate && nextList.some((r) => r.id === nextIdCandidate)) {
    return nextIdCandidate;
  }
  const fallbackIdx = Math.max(0, Math.min(prevPos, nextList.length - 1));
  return nextList[fallbackIdx]?.id ?? 0;
}

/** 用最大余数法把正权重数组按整数总额（默认 100）归一化分配。 */
function distributeIntegers(entries: ReadonlyArray<[string, number]>, total = 100): Record<string, number> {
  const positive = entries.filter(([, v]) => Number.isFinite(v) && v > 0);
  if (!positive.length || total <= 0) return {};
  const sum = positive.reduce((acc, [, v]) => acc + v, 0);
  if (sum <= 0) return {};
  const parts = positive.map(([id, v], index) => {
    const exact = (v / sum) * total;
    const floor = Math.floor(exact);
    return { id, floor, rem: exact - floor, index };
  });
  let leftover = total - parts.reduce((acc, p) => acc + p.floor, 0);
  const byRem = [...parts].sort((a, b) => b.rem - a.rem || a.index - b.index);
  for (let i = 0; i < byRem.length && leftover > 0; i++) {
    byRem[i].floor += 1;
    leftover -= 1;
  }
  const out: Record<string, number> = {};
  for (const p of parts) {
    if (p.floor > 0) out[p.id] = p.floor;
  }
  return out;
}

/** 将后端保存的 0..1 置信度映射转换为和为 100 的整数百分比。 */
export function scoresToPercents(
  scores: Record<string, number> | null | undefined,
  optionIds: ReadonlyArray<string>,
): Record<string, number> {
  if (!scores) return {};
  const ordered: Array<[string, number]> = [];
  for (const id of optionIds) {
    const val = scores[id];
    if (typeof val === "number" && Number.isFinite(val) && val > 0) {
      ordered.push([id, val]);
    }
  }
  return distributeIntegers(ordered, 100);
}

/** 将百分比映射转换为和为 1.0 的浮点分布。 */
export function percentsToScores(percents: Record<string, number>): Record<string, number> | null {
  const entries = Object.entries(percents).filter(([, v]) => Number.isFinite(v) && v > 0);
  if (!entries.length) return null;
  const sum = entries.reduce((acc, [, v]) => acc + v, 0);
  if (sum <= 0) return null;
  const out: Record<string, number> = {};
  let maxKey = entries[0][0];
  let maxVal = -1;
  let totalRounded = 0;
  for (const [id, v] of entries) {
    const ratio = Math.round((v / sum) * 10000) / 10000;
    if (ratio > 0) {
      out[id] = ratio;
      totalRounded += ratio;
      if (ratio > maxVal) {
        maxVal = ratio;
        maxKey = id;
      }
    }
  }
  if (!Object.keys(out).length) return null;
  const drift = Math.round((1 - totalRounded) * 10000) / 10000;
  if (drift !== 0 && maxKey in out) {
    out[maxKey] = Math.max(0, Math.min(1, Math.round((out[maxKey] + drift) * 10000) / 10000));
  }
  return out;
}

/** 返回百分比分布中的最高权重项 ID；并列时优先取 preferred 或候选项靠前者。 */
export function dominantOptionId(
  percents: Record<string, number>,
  optionIds: ReadonlyArray<string>,
  preferred?: string,
): string {
  const maxVal = Math.max(0, ...optionIds.map((id) => percents[id] ?? 0));
  if (maxVal <= 0) return preferred || optionIds[0] || "";
  if (preferred && (percents[preferred] ?? 0) === maxVal) return preferred;
  return optionIds.find((id) => (percents[id] ?? 0) === maxVal) || optionIds[0] || "";
}

/** 应用双项固定档位（如 8:2、7:3、5:5）。 */
export function applyRatioPreset(
  current: Record<string, number> | undefined,
  optionIds: ReadonlyArray<string>,
  primaryRatio: number,
  primaryHint?: string,
  secondaryHint?: string,
): Record<string, number> {
  if (!optionIds.length) return {};
  const activeOrdered = optionIds
    .filter((id) => (current?.[id] ?? 0) > 0)
    .sort((a, b) => (current?.[b] ?? 0) - (current?.[a] ?? 0));
  const primaryId =
    activeOrdered[0] ||
    (primaryHint && optionIds.includes(primaryHint) ? primaryHint : optionIds[0]);
  const secondaryId =
    activeOrdered.find((id) => id !== primaryId) ||
    (secondaryHint && secondaryHint !== primaryId && optionIds.includes(secondaryHint)
      ? secondaryHint
      : optionIds.find((id) => id !== primaryId));

  const clamped = Math.max(50, Math.min(99, Math.round(primaryRatio)));
  if (!secondaryId) return { [primaryId]: 100 };
  return { [primaryId]: clamped, [secondaryId]: 100 - clamped };
}

/** 均分当前参与分配的义项（若不足 2 项则均分全部候选项）。 */
export function applyEqualSplit(
  current: Record<string, number> | undefined,
  optionIds: ReadonlyArray<string>,
): Record<string, number> {
  if (!optionIds.length) return {};
  const active = optionIds.filter((id) => (current?.[id] ?? 0) > 0);
  const targets = active.length >= 2 ? active : optionIds;
  return distributeIntegers(
    targets.map((id) => [id, 1]),
    100,
  );
}

/** 通过 Shift+点击或配比模式内点击，快速建立或增减目标义项的占比。 */
export function toggleDistributionOption(
  current: Record<string, number> | undefined,
  optionIds: ReadonlyArray<string>,
  clickedId: string,
  primaryHint?: string,
): Record<string, number> {
  if (!optionIds.includes(clickedId)) return current ? { ...current } : {};
  const active = optionIds.filter((id) => (current?.[id] ?? 0) > 0);
  if (!active.length) {
    if (primaryHint && primaryHint !== clickedId && optionIds.includes(primaryHint)) {
      return { [primaryHint]: 70, [clickedId]: 30 };
    }
    return { [clickedId]: 100 };
  }
  const existing = current?.[clickedId] ?? 0;
  if (existing <= 0) {
    if (active.length === 1) {
      return { [active[0]]: 70, [clickedId]: 30 };
    }
    const scaled = distributeIntegers(
      active.map((id) => [id, current![id]]),
      70,
    );
    return { ...scaled, [clickedId]: 30 };
  }
  if (active.length === 1) {
    return { [clickedId]: 100 };
  }
  const remaining = active.filter((id) => id !== clickedId);
  return distributeIntegers(
    remaining.map((id) => [id, current![id]]),
    100,
  );
}

/** 调整单个义项百分比并按剩余预算重归一化其他已激活义项，保证总和恒为 100%。 */
export function adjustOptionPercent(
  current: Record<string, number> | undefined,
  optionIds: ReadonlyArray<string>,
  targetId: string,
  nextValue: number,
  partnerHint?: string,
): Record<string, number> {
  if (!optionIds.includes(targetId)) return current ? { ...current } : {};
  const v = Math.max(0, Math.min(100, Math.round(nextValue)));
  const others = optionIds.filter((id) => id !== targetId && (current?.[id] ?? 0) > 0);

  if (!others.length) {
    if (v === 0) return {};
    if (v < 100) {
      const partner =
        (partnerHint && partnerHint !== targetId && optionIds.includes(partnerHint) ? partnerHint : undefined) ||
        optionIds.find((id) => id !== targetId);
      if (partner) {
        return { [targetId]: v, [partner]: 100 - v };
      }
    }
    return { [targetId]: 100 };
  }

  if (v === 100) {
    return { [targetId]: 100 };
  }
  if (v === 0) {
    return distributeIntegers(
      others.map((id) => [id, current![id]]),
      100,
    );
  }
  const rest = distributeIntegers(
    others.map((id) => [id, current![id]]),
    100 - v,
  );
  return { ...rest, [targetId]: v };
}

export interface LlmExportItem {
  row: Pick<AnnotationRow, "layer" | "category">;
  detail: AnnotationDetail;
}

export type LlmExportScope = "current" | "page" | "scope" | "all";
export type LlmExportStatus = "all" | "annotated" | Status;

/** 按导出范围与状态筛选简版导出目标行。 */
export function filterLlmExportRows<T extends { status: Status }>(options: {
  scope: LlmExportScope;
  status: LlmExportStatus;
  current?: T;
  visible: ReadonlyArray<T>;
  filteredByScope: ReadonlyArray<T>;
  all: ReadonlyArray<T>;
}): T[] {
  if (options.scope === "current") {
    return options.current ? [options.current] : [];
  }
  const base =
    options.scope === "page"
      ? options.visible
      : options.scope === "scope"
        ? options.filteredByScope
        : options.all;
  if (options.status === "all") return [...base];
  if (options.status === "annotated") {
    return base.filter((row) => row.status === "confirmed" || row.status === "doubt");
  }
  return base.filter((row) => row.status === options.status);
}

/** 统计候选集合中各导出状态的数量。 */
export function countLlmExportStatuses<T extends { status: Status }>(
  rows: ReadonlyArray<T>,
): Record<LlmExportStatus, number> {
  const counts: Record<LlmExportStatus, number> = {
    all: rows.length,
    annotated: 0,
    pending: 0,
    review: 0,
    doubt: 0,
    confirmed: 0,
    skipped: 0,
  };
  for (const row of rows) {
    counts[row.status]++;
    if (row.status === "confirmed" || row.status === "doubt") {
      counts.annotated++;
    }
  }
  return counts;
}

function localSpanAndText(detail: AnnotationDetail, span: Span): { span: Span; text: string } {
  const chars = Array.from(detail.sentence.sentence_text);
  const start = detail.sentence_start;
  const a = Math.max(0, Math.min(chars.length, span[0] - start));
  const b = Math.max(a, Math.min(chars.length, span[1] - start));
  return { span: [a, b], text: chars.slice(a, b).join("") };
}

function markedSentenceText(detail: AnnotationDetail): string {
  return buildSentenceSegments(detail)
    .map((seg) => (seg.kind === "target" ? `【${seg.text}】` : seg.kind === "head" ? `〈${seg.text}〉` : seg.text))
    .join("");
}

/** 生成面向对话式 LLM 的最简可读文本，仅保留上下文、范围标注与消歧状态。 */
export function formatLlmReadableText(
  items: ReadonlyArray<LlmExportItem>,
  labels: {
    category: (id: string) => string;
    layer: (layer: Layer) => string;
    status: (status: Status) => string;
  },
): string {
  return items
    .map(({ row, detail }, idx) => {
      const target = localSpanAndText(detail, detail.point.target_char_range);
      const head = detail.point.head_char_range
        ? localSpanAndText(detail, detail.point.head_char_range)
        : null;
      const catText = labels.category(row.category);
      const catTag = catText !== row.category ? `${catText} / ${row.category}` : row.category;
      const lines = [
        `[${idx + 1}] 状态: ${labels.status(detail.status)} | 类型: ${labels.layer(row.layer)} (${catTag})`,
      ];
      if (detail.sentence.prev_sentence) {
        lines.push(`前句: ${detail.sentence.prev_sentence}`);
      }
      const spanParts = [`目标[${target.span[0]},${target.span[1]}]=${target.text}`];
      if (head) spanParts.push(`挂靠[${head.span[0]},${head.span[1]}]=${head.text}`);
      lines.push(`本句: ${markedSentenceText(detail)} (${spanParts.join(" | ")})`);
      if (detail.sentence.next_sentence) {
        lines.push(`后句: ${detail.sentence.next_sentence}`);
      }

      const labelOf = (id: string) => detail.point.options.find((o) => o.option_id === id)?.label || id;
      const optionParts = detail.point.options.map((opt) => {
        const tags: string[] = [];
        if (opt.is_fallback) tags.push(row.layer === "attachment" ? "原挂靠" : "规则主选");
        if (opt.option_id === "literal_split") tags.push("非构式拆分，恢复底层句法");
        const candHead = detail.point.candidate_heads.find((h) => h.option_id === opt.option_id);
        if (candHead) {
          const loc = localSpanAndText(detail, candHead.head_char_range).span;
          tags.push(`@${loc[0]}..${loc[1]}`);
        }
        return tags.length ? `${opt.label}[${tags.join(", ")}]` : opt.label;
      });
      lines.push(`候选: ${optionParts.join(" | ")}`);

      if (detail.confidence_scores && Object.keys(detail.confidence_scores).length > 0) {
        const dist = Object.entries(detail.confidence_scores)
          .sort((a, b) => b[1] - a[1])
          .map(([id, score]) => `${labelOf(id)} (${score.toFixed(2)})`)
          .join(" / ");
        lines.push(`结果: ${dist}`);
      } else if (detail.selected_option_id) {
        lines.push(`结果: ${labelOf(detail.selected_option_id)}`);
      }
      if (detail.suggestion) {
        lines.push(
          `模型建议: ${labelOf(detail.suggestion)}${detail.reason ? ` (${detail.reason})` : ""}`,
        );
      }
      if (detail.note.trim()) {
        lines.push(`备注: ${detail.note.trim()}`);
      }
      return lines.join("\n");
    })
    .join("\n\n");
}

/** 生成精简 JSONL，去掉分词数组与内部索引，仅保留上下文、范围标注、候选与消歧状态。 */
export function formatLlmCompactJsonl(
  items: ReadonlyArray<LlmExportItem>,
  categoryLabel: (id: string) => string,
): string {
  return items
    .map(({ row, detail }) => {
      const target = localSpanAndText(detail, detail.point.target_char_range);
      const head = detail.point.head_char_range
        ? localSpanAndText(detail, detail.point.head_char_range)
        : null;
      const record: Record<string, unknown> = {
        status: detail.status,
        layer: row.layer,
        category: row.category,
        category_label: categoryLabel(row.category),
      };
      if (detail.sentence.prev_sentence) record.prev = detail.sentence.prev_sentence;
      record.sentence = detail.sentence.sentence_text;
      record.marked = markedSentenceText(detail);
      if (detail.sentence.next_sentence) record.next = detail.sentence.next_sentence;
      record.target = target;
      if (head) record.head = head;
      record.options = detail.point.options.map((opt) => {
        const candHead = detail.point.candidate_heads.find((h) => h.option_id === opt.option_id);
        return {
          id: opt.option_id,
          label: opt.label,
          ...(opt.is_fallback ? { default: true } : {}),
          ...(opt.option_id === "literal_split"
            ? { literal_split: true, effect: "split_to_underlying_relations" }
            : {}),
          ...(candHead ? { span: localSpanAndText(detail, candHead.head_char_range).span } : {}),
        };
      });
      if (detail.selected_option_id) record.selected = detail.selected_option_id;
      if (detail.confidence_scores) record.confidence_scores = detail.confidence_scores;
      if (detail.suggestion) record.suggestion = detail.suggestion;
      if (detail.reason) record.reason = detail.reason;
      if (detail.note.trim()) record.note = detail.note.trim();
      return JSON.stringify(record);
    })
    .join("\n");
}


export type ModelFilterMode =
  | ""
  | "unaudited_err"
  | "high_conf_err"
  | "disagree_rule"
  | "low_margin"
  | "regression"
  | "fixed"
  | "prev_model_err"
  | "audited";

export type AuditVerdict = "model_error" | "label_error" | "ambiguous" | "rule_issue";

export interface OnnxModelInfo {
  model_sha256: string;
  name: string;
  resolver_id: string;
  dir_path: string;
  registered_at: number;
  pred_count: number;
  hce_count: number;
  audit_count: number;
}

export interface OnnxAuditInfo {
  verdict: AuditVerdict;
  note: string;
  audited_at: number;
  label_before: string | null;
  label_after: string | null;
}

export interface OnnxComparePred {
  pred_option: string;
  confidence: number;
  disagree_label: boolean;
}

export interface OnnxSamplePred {
  pred_option: string;
  confidence: number;
  second_option: string | null;
  margin: number;
  scores: Record<string, number>;
  disagree_rule: boolean;
  disagree_label: boolean;
  audit: OnnxAuditInfo | null;
  compare: OnnxComparePred | null;
}

export interface OnnxCompareStats {
  shared: number;
  old_acc: number | null;
  new_acc: number | null;
  old_hce: number;
  new_hce: number;
  fixed: number;
  regression: number;
  prev_model_err_total: number;
  prev_model_err_fixed: number;
  prev_label_err_total: number;
  prev_label_err_matched: number;
  changed_or_new_total: number;
  changed_or_new_acc: number | null;
}

export interface OnnxMetricsBucket {
  category?: string;
  total: number;
  correct: number;
  acc: number | null;
  high_conf_total: number;
  high_conf_cov: number | null;
  high_conf_prec: number | null;
  hce_count: number;
  unaudited_hce: number;
  rule_fixes: number;
  rule_errs: number;
  rule_net: number;
  compare: OnnxCompareStats | null;
}

export interface OnnxModelSummary {
  model_sha256: string;
  compare_sha256: string | null;
  split: string;
  threshold: number;
  overall: OnnxMetricsBucket;
  categories: OnnxMetricsBucket[];
}

export interface OnnxRuntimeInfo {
  lib_name: string;
  saved_path: string | null;
  env_path: string | null;
  resolved_path: string | null;
}
