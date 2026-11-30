import type { DocumentSession } from "./session";
import type { AnalysisProgress } from "./analysisProgress";

export interface ReaderViewportProgressStatus {
  active: boolean;
  viewportReady: boolean;
  phase: "preparing" | "processing" | "paused" | "failed" | "completed";
  label: string;
  detail: string;
  percent: number;
  indeterminate: boolean;
  failed: number;
  paused: boolean;
}

export function readerAnalysisProgress(
  session: DocumentSession | null,
  preparing: boolean,
): AnalysisProgress {
  if (preparing || !session) {
    return {
      requestId: session?.session_id || "reader",
      mode: "analysis",
      phase: "preparing",
      completed: 0,
      total: 0,
      percent: 0,
      message: "准备分析",
    };
  }

  const { analysis, cache, failed } = session.progress;
  const completed = analysis.complete + cache.complete;
  const total = analysis.total + cache.total;
  const remaining = total - completed;
  const weightedComplete = 3 + analysis.complete + cache.complete / 4;
  const weightedTotal = 3 + analysis.total + cache.total / 4;
  const phase = remaining > failed ? "processing" : "completed";
  const message = failed > 0
    ? "部分单元失败"
    : session.paused
      ? "分析已暂停"
      : phase === "processing"
        ? `剩余 ${remaining} 个单元`
        : "分析完成";

  return {
    requestId: session.session_id,
    mode: "analysis",
    phase,
    completed,
    total,
    percent: Math.floor((weightedComplete / weightedTotal) * 1000) / 10,
    message,
    work: { analysis, cache },
  };
}

/** 面向正文顶部非阻断进度条的紧凑状态摘要，区分当前视口就绪度与后台全书推进。 */
export function readerViewportProgressStatus(
  session: DocumentSession | null,
  preparing: boolean,
  viewportRange?: [number, number] | null,
): ReaderViewportProgressStatus {
  if (preparing || !session) {
    return {
      active: true,
      viewportReady: false,
      phase: "preparing",
      label: "正在准备正文",
      detail: "",
      percent: 0,
      indeterminate: true,
      failed: 0,
      paused: false,
    };
  }

  const progress = readerAnalysisProgress(session, false);
  const { failed } = session.progress;
  const remaining = Math.max(0, progress.total - progress.completed);

  let viewportReady = false;
  if (viewportRange && viewportRange[1] > viewportRange[0]) {
    const overlapping = session.plan.units.filter(
      (unit) =>
        unit.anchor.char_range[1] > viewportRange[0]
        && unit.anchor.char_range[0] < viewportRange[1],
    );
    viewportReady = overlapping.length > 0 && overlapping.every((unit) => {
      const state = session.units[unit.id];
      return state?.stage === "complete";
    });
  } else {
    viewportReady = session.progress.basic > 0 || progress.phase === "completed";
  }

  if (failed > 0 && remaining <= failed) {
    return {
      active: true,
      viewportReady,
      phase: "failed",
      label: "部分单元失败",
      detail: `${failed} 个单元`,
      percent: progress.percent,
      indeterminate: false,
      failed,
      paused: session.paused,
    };
  }

  if (session.paused) {
    return {
      active: true,
      viewportReady,
      phase: "paused",
      label: "分析已暂停",
      detail: progress.total > 0 ? `${progress.completed}/${progress.total} · ${Math.round(progress.percent)}%` : "",
      percent: progress.percent,
      indeterminate: false,
      failed,
      paused: true,
    };
  }

  if (progress.phase === "processing") {
    return {
      active: true,
      viewportReady,
      phase: "processing",
      label: viewportReady ? "后台分析中" : "当前页分析中",
      detail: progress.total > 0 ? `${progress.completed}/${progress.total} · ${Math.round(progress.percent)}%` : "",
      percent: progress.percent,
      indeterminate: progress.total <= 0,
      failed,
      paused: false,
    };
  }

  return {
    active: failed > 0,
    viewportReady: true,
    phase: failed > 0 ? "failed" : "completed",
    label: failed > 0 ? "部分单元失败" : "分析完成",
    detail: failed > 0 ? `${failed} 个单元` : "100%",
    percent: 100,
    indeterminate: false,
    failed,
    paused: false,
  };
}
