import { nextTick, ref, shallowRef, type Ref } from "vue";
import {
  explanationPanelWidth,
  isWithinPanelGroupTriangle,
  measureIntrinsicPanel,
  placeExplanationPanels,
  placeMorphologyPanels,
  snapshotRect,
  type RectSnapshot,
  type Size,
} from "../../explanation/geometry";
import type { BookWritingMode } from "../../reader/ast/types";

export interface FloatingPanelBox {
  left: number;
  top: number;
  width: number;
  maxHeight: number;
}

export interface LookupPanelIds {
  primary: string;
  particlePrimary?: string;
  component: string;
  particleComponent?: string;
  detail: string;
  connection: string;
}

/**
 * 滚动端与分页端共享的查词会话与伴随面板定位控制：
 * 管理词典/活用/接续浮动面板的自适应排版、安全三角区检测、防抖关闭定时器以及停靠模式下的连接树锚点保持。
 */
export function useReaderLookupSession(params: {
  docked: Ref<boolean>;
  writingMode?: Ref<BookWritingMode>;
  panelIds: LookupPanelIds;
  extraInsideSelectors?: string[];
  closeGraceMs?: number;
  hasActiveDetailConnection: () => boolean;
  isDetailEntryVisible: () => boolean;
  hasComponentCompanion: () => boolean;
  isDetailCompanionActive: () => boolean;
  isCloseSuppressed: () => boolean;
  getAnchorRect: () => DOMRect | RectSnapshot | null;
  getActiveKey?: () => string | undefined;
  onClose: () => void;
}) {
  const lookupPlacement = ref<FloatingPanelBox>({ left: 24, top: 72, width: 380, maxHeight: 420 });
  const componentPlacement = ref<FloatingPanelBox>({ left: 416, top: 72, width: 340, maxHeight: 420 });
  const detailPlacement = ref<FloatingPanelBox>({ left: 24, top: 72, width: 340, maxHeight: 300 });
  const connectionPlacement = ref<FloatingPanelBox>({ left: 380, top: 72, width: 400, maxHeight: 500 });

  const lookupAnchor = shallowRef<RectSnapshot | null>(null);
  const lookupCompanion = ref<"component" | "detail" | null>(null);
  let positionObserver: ResizeObserver | null = null;
  let positionRafId: number | null = null;
  let closeTimer: number | undefined;
  let lastPointerPos: { x: number; y: number } | null = null;

  function boxEqual(a: FloatingPanelBox, b: FloatingPanelBox): boolean {
    return (
      Math.abs(a.left - b.left) < 0.5
      && Math.abs(a.top - b.top) < 0.5
      && Math.abs(a.width - b.width) < 0.5
      && Math.abs(a.maxHeight - b.maxHeight) < 0.5
    );
  }

  function assignBox(target: { value: FloatingPanelBox }, next: FloatingPanelBox) {
    if (!boxEqual(target.value, next)) {
      target.value = next;
    }
  }

  function cancelPositionFrame() {
    if (positionRafId !== null) {
      cancelAnimationFrame(positionRafId);
      positionRafId = null;
    }
  }

  function scheduleRefreshLookupPosition() {
    if (positionRafId !== null) return;
    positionRafId = requestAnimationFrame(() => {
      positionRafId = null;
      refreshLookupPosition();
    });
  }

  function intrinsicPanelSize(panelId: string, fallback: Size): Size {
    const el = document.getElementById(panelId);
    return el ? measureIntrinsicPanel(el) : fallback;
  }

  function resolvePrimaryId(): string {
    const pEl = params.panelIds.particlePrimary && document.getElementById(params.panelIds.particlePrimary);
    return pEl ? params.panelIds.particlePrimary! : params.panelIds.primary;
  }

  function resolveComponentId(): string {
    const pEl = params.panelIds.particleComponent && document.getElementById(params.panelIds.particleComponent);
    return pEl ? params.panelIds.particleComponent! : params.panelIds.component;
  }

  function updateFloatingPlacements(anchorInput: DOMRect | RectSnapshot) {
    if (params.docked.value) return;
    const wm = params.writingMode?.value;
    const vp = { width: window.innerWidth, height: window.innerHeight };
    const snap = "right" in anchorInput && "bottom" in anchorInput
      ? snapshotRect(anchorInput as DOMRect)
      : anchorInput;
    lookupAnchor.value = snap;

    const companion = params.hasComponentCompanion()
      ? "component"
      : params.isDetailCompanionActive()
        ? "detail"
        : null;
    lookupCompanion.value = companion;

    const width = explanationPanelWidth(vp.width, Boolean(companion));
    const dictFallback: Size = wm
      ? { width: 360, height: 340 }
      : { width: companion === "component" ? Math.min(365, width) : width, height: 420 };
    const dictSize = intrinsicPanelSize(resolvePrimaryId(), dictFallback);

    if (params.isDetailCompanionActive() && params.hasActiveDetailConnection()) {
      const entrySize = params.isDetailEntryVisible()
        ? intrinsicPanelSize(params.panelIds.detail, { width: Math.min(340, width), height: 225 })
        : null;
      const connSize = intrinsicPanelSize(params.panelIds.connection, { width: Math.min(400, width), height: 310 });
      const placed = placeMorphologyPanels(snap, entrySize, connSize, dictSize, vp, wm);
      assignBox(detailPlacement, placed.entry);
      assignBox(connectionPlacement, placed.connection);
      assignBox(lookupPlacement, placed.dictionary);
      return;
    }

    const companionSize = companion === "component"
      ? (wm
          ? { width: 340, height: 340 }
          : intrinsicPanelSize(resolveComponentId(), { width: Math.min(365, width), height: 420 }))
      : companion === "detail" && !wm
        ? intrinsicPanelSize(params.panelIds.detail, { width: Math.min(310, width), height: 240 })
        : undefined;

    const placed = placeExplanationPanels(
      snap,
      snap,
      wm ? { width: 360, height: 340 } : (companionSize ?? dictSize),
      vp,
      wm ? (companion === "component" ? companionSize : undefined) : (companion ? dictSize : undefined),
      wm,
    );
    const useWholeAsPrimary = wm ? (companion === "component" && Boolean(placed.whole)) : (Boolean(companion) && Boolean(placed.whole));
    const primaryBox = useWholeAsPrimary ? placed.whole! : placed.component;
    assignBox(lookupPlacement, {
      left: primaryBox.left,
      top: primaryBox.top,
      width: primaryBox.width,
      maxHeight: primaryBox.maxHeight,
    });
    if (useWholeAsPrimary || (!wm && companion)) {
      const nextCompanion = {
        left: placed.component.left,
        top: placed.component.top,
        width: placed.component.width,
        maxHeight: placed.component.maxHeight,
      };
      assignBox(componentPlacement, nextCompanion);
      assignBox(detailPlacement, nextCompanion);
    }
  }

  function refreshLookupPosition() {
    if (params.docked.value) return;
    const anchor = lookupAnchor.value ?? params.getAnchorRect();
    if (anchor) updateFloatingPlacements(anchor);
  }

  function observeLookupPosition() {
    cancelPositionFrame();
    positionObserver?.disconnect();
    const ids = [
      params.panelIds.primary,
      params.panelIds.particlePrimary,
      params.panelIds.component,
      params.panelIds.particleComponent,
      params.panelIds.detail,
      params.panelIds.connection,
    ].filter((id): id is string => Boolean(id));
    const elements = [
      ...ids.map((id) => document.getElementById(id)),
      ...ids.map((id) => document.querySelector(`[data-explanation-content="${id}"]`)),
    ].filter((el): el is Element => Boolean(el));
    if (!elements.length) return;
    positionObserver = new ResizeObserver(scheduleRefreshLookupPosition);
    elements.forEach((el) => positionObserver?.observe(el));
  }

  function positionLookupAt(anchor: DOMRect | RectSnapshot) {
    updateFloatingPlacements(anchor);
    void nextTick().then(() => {
      refreshLookupPosition();
      observeLookupPosition();
    });
  }

  function cancelCloseLookup() {
    if (closeTimer !== undefined) {
      window.clearTimeout(closeTimer);
      closeTimer = undefined;
    }
  }

  function isPointerInsideExplanation(
    target: EventTarget | null,
    x: number,
    y: number,
    activeCapsuleEl?: HTMLElement | null,
  ): boolean {
    if (target instanceof Element) {
      const part = target.closest<HTMLElement>("[data-lookup-key]");
      const activeKey = params.getActiveKey?.();
      if (part && (!activeKey || part.dataset.lookupKey === activeKey)) {
        return true;
      }
      if (
        target.closest("[data-explanation-panel]")
        || target.closest("[data-morphology-layout-shell]")
        || target.closest(".l7-overlay-svg")
        || params.extraInsideSelectors?.some((sel) => Boolean(target.closest(sel)))
      ) {
        return true;
      }
    }
    if (activeCapsuleEl && target instanceof Node && activeCapsuleEl.contains(target)) {
      return true;
    }
    const wm = params.writingMode?.value;
    const checkTriangle = (idA: string, idB: string) => {
      const a = document.getElementById(idA);
      const b = document.getElementById(idB);
      if (!a || !b) return false;
      return isWithinPanelGroupTriangle(
        x,
        y,
        snapshotRect(a.getBoundingClientRect()),
        snapshotRect(b.getBoundingClientRect()),
        wm,
      );
    };
    if (checkTriangle(resolvePrimaryId(), resolveComponentId())) return true;
    if (checkTriangle(params.panelIds.detail, params.panelIds.connection)) return true;
    return false;
  }

  function scheduleCloseLookup(event?: PointerEvent, activeCapsuleEl?: HTMLElement | null) {
    if (params.docked.value || params.isCloseSuppressed()) return;
    if (event) {
      lastPointerPos = { x: event.clientX, y: event.clientY };
      if (isPointerInsideExplanation(event.relatedTarget, event.clientX, event.clientY, activeCapsuleEl)) {
        return;
      }
    }
    if (closeTimer !== undefined) return;
    closeTimer = window.setTimeout(() => {
      closeTimer = undefined;
      if (
        lastPointerPos
        && isPointerInsideExplanation(
          document.elementFromPoint(lastPointerPos.x, lastPointerPos.y),
          lastPointerPos.x,
          lastPointerPos.y,
          activeCapsuleEl,
        )
      ) {
        return;
      }
      params.onClose();
    }, params.closeGraceMs ?? 140);
  }

  async function anchorDockedConnection(
    beforeTop: number | null,
    sheetElement: HTMLElement | null,
  ) {
    if (beforeTop === null || !params.docked.value) return;
    await nextTick();
    await nextTick();
    const scroll = sheetElement?.querySelector<HTMLElement>("[data-explanation-scroll]");
    const conn = document.getElementById(params.panelIds.connection);
    if (!scroll || !conn) return;
    const delta = conn.getBoundingClientRect().top - beforeTop;
    if (Math.abs(delta) >= 1) scroll.scrollTop += delta;
  }

  function clearSessionPlacement() {
    cancelCloseLookup();
    cancelPositionFrame();
    positionObserver?.disconnect();
    lookupAnchor.value = null;
    lookupCompanion.value = null;
    lastPointerPos = null;
  }

  return {
    lookupPlacement,
    componentPlacement,
    detailPlacement,
    connectionPlacement,
    lookupAnchor,
    lookupCompanion,
    updateFloatingPlacements,
    refreshLookupPosition,
    observeLookupPosition,
    positionLookupAt,
    cancelCloseLookup,
    isPointerInsideExplanation,
    scheduleCloseLookup,
    anchorDockedConnection,
    clearSessionPlacement,
  };
}
