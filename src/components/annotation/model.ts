export type Span = [number, number];
export type Status = "pending" | "review" | "confirmed" | "skipped";
export type Layer = "relation" | "construction" | "group" | "voice" | "attachment";
export type ViewMode = "detail" | "questionnaire";

export interface AnnotationRow {
  id: number;
  offset: number;
  unit: number;
  surface: string;
  category: string;
  layer: Layer;
  excerpt: string;
  status: Status;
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
  id: number;
  sentence_start: number;
  status: Status;
  selected_option_id: string | null;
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
