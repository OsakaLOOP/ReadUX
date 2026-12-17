import { computed, shallowRef, type Ref, type ShallowRef } from "vue";
import {
  adjustOptionPercent,
  applyEqualSplit,
  applyRatioPreset,
  dominantOptionId,
  scoresToPercents,
  toggleDistributionOption,
  type AnnotationDetail,
  type AnnotationRow,
} from "./model";

export interface UseDistributionDeps {
  currentId: Ref<number>;
  visible: Readonly<Ref<AnnotationRow[]>>;
  detailsMap: ShallowRef<Map<number, AnnotationDetail>>;
  getDetailById: (id: number) => AnnotationDetail | undefined;
  rowChoice: (id: number) => string;
  setDraftChoice: (id: number, optionId: string) => void;
}

const EMPTY_PERCENTS: Record<string, number> = Object.freeze({});

export function useDistribution(deps: UseDistributionDeps) {
  const draftPercents = shallowRef<Map<number, Record<string, number>>>(new Map());
  const distributionOpenIds = shallowRef<Set<number>>(new Set());

  // 记忆化当页可见行与当前焦点的百分比映射，避免问卷模式下每次渲染重复调用 scoresToPercents 分配大量临时对象。
  const rowPercentsMap = computed(() => {
    const map = new Map<number, Record<string, number>>();
    const drafts = draftPercents.value;
    const details = deps.detailsMap.value;
    const add = (id: number) => {
      if (map.has(id)) return;
      const draft = drafts.get(id);
      if (draft) {
        map.set(id, draft);
        return;
      }
      const d = details.get(id);
      if (d?.confidence_scores) {
        map.set(
          id,
          scoresToPercents(
            d.confidence_scores,
            d.point.options.map((o) => o.option_id),
          ),
        );
      } else {
        map.set(id, EMPTY_PERCENTS);
      }
    };
    for (const r of deps.visible.value) add(r.id);
    if (deps.currentId.value) add(deps.currentId.value);
    return map;
  });

  function isDistributionOpen(id: number): boolean {
    return distributionOpenIds.value.has(id);
  }

  function rowPercents(id: number): Record<string, number> {
    const cached = rowPercentsMap.value.get(id);
    if (cached !== undefined) return cached;
    const draft = draftPercents.value.get(id);
    if (draft) return draft;
    const d = deps.getDetailById(id);
    if (!d?.confidence_scores) return EMPTY_PERCENTS;
    return scoresToPercents(
      d.confidence_scores,
      d.point.options.map((o) => o.option_id),
    );
  }

  function setRowPercents(id: number, percents: Record<string, number>) {
    const d = deps.getDetailById(id);
    const nextMap = new Map(draftPercents.value);
    nextMap.set(id, percents);
    draftPercents.value = nextMap;
    if (d) {
      const primary = dominantOptionId(
        percents,
        d.point.options.map((o) => o.option_id),
        deps.rowChoice(id),
      );
      if (primary) deps.setDraftChoice(id, primary);
    }
  }

  function openDistribution(id: number, seedPercents?: Record<string, number>) {
    const d = deps.getDetailById(id);
    if (!d) return;
    const optionIds = d.point.options.map((o) => o.option_id);
    const initial =
      seedPercents ||
      draftPercents.value.get(id) ||
      (d.confidence_scores ? scoresToPercents(d.confidence_scores, optionIds) : undefined);

    if (initial && Object.keys(initial).length > 0) {
      setRowPercents(id, initial);
    } else {
      const hint =
        deps.rowChoice(id) ||
        d.suggestion ||
        d.point.options.find((o) => o.is_fallback)?.option_id ||
        optionIds[0];
      setRowPercents(id, hint ? { [hint]: 100 } : {});
    }
    const nextOpen = new Set(distributionOpenIds.value);
    nextOpen.add(id);
    distributionOpenIds.value = nextOpen;
  }

  function closeDistribution(id: number) {
    if (distributionOpenIds.value.has(id)) {
      const nextOpen = new Set(distributionOpenIds.value);
      nextOpen.delete(id);
      distributionOpenIds.value = nextOpen;
    }
    if (draftPercents.value.has(id)) {
      const nextMap = new Map(draftPercents.value);
      nextMap.delete(id);
      draftPercents.value = nextMap;
    }
  }

  function resetDistributionState() {
    draftPercents.value = new Map();
    distributionOpenIds.value = new Set();
  }

  function toggleDistributionMode(id: number) {
    deps.currentId.value = id;
    if (isDistributionOpen(id)) {
      closeDistribution(id);
    } else {
      openDistribution(id);
    }
  }

  function applyPresetToRow(id: number, primaryRatio: number) {
    const d = deps.getDetailById(id);
    if (!d) return;
    deps.currentId.value = id;
    const optionIds = d.point.options.map((o) => o.option_id);
    const primaryHint =
      deps.rowChoice(id) ||
      d.suggestion ||
      d.point.options.find((o) => o.is_fallback)?.option_id ||
      optionIds[0];
    const secondaryHint =
      (d.suggestion && d.suggestion !== primaryHint ? d.suggestion : undefined) ||
      optionIds.find((oid) => oid !== primaryHint);
    const currentMap = isDistributionOpen(id) ? rowPercents(id) : scoresToPercents(d.confidence_scores, optionIds);
    const next = applyRatioPreset(currentMap, optionIds, primaryRatio, primaryHint, secondaryHint);
    openDistribution(id, next);
  }

  function applyEqualToRow(id: number) {
    const d = deps.getDetailById(id);
    if (!d) return;
    deps.currentId.value = id;
    const optionIds = d.point.options.map((o) => o.option_id);
    const currentMap = isDistributionOpen(id) ? rowPercents(id) : scoresToPercents(d.confidence_scores, optionIds);
    openDistribution(id, applyEqualSplit(currentMap, optionIds));
  }

  function shiftPickOption(id: number, optionId: string) {
    const d = deps.getDetailById(id);
    if (!d) return;
    deps.currentId.value = id;
    const optionIds = d.point.options.map((o) => o.option_id);
    const currentMap = isDistributionOpen(id)
      ? rowPercents(id)
      : d.confidence_scores
        ? scoresToPercents(d.confidence_scores, optionIds)
        : undefined;
    const primaryHint =
      deps.rowChoice(id) ||
      d.suggestion ||
      d.point.options.find((o) => o.is_fallback)?.option_id;
    const next = toggleDistributionOption(currentMap, optionIds, optionId, primaryHint);
    openDistribution(id, next);
  }

  function adjustRowOptionPercent(id: number, optionId: string, nextValue: number) {
    const d = deps.getDetailById(id);
    if (!d) return;
    deps.currentId.value = id;
    const optionIds = d.point.options.map((o) => o.option_id);
    const currentMap = isDistributionOpen(id)
      ? rowPercents(id)
      : d.confidence_scores
        ? scoresToPercents(d.confidence_scores, optionIds)
        : {
            [deps.rowChoice(id) || d.suggestion || d.point.options.find((o) => o.is_fallback)?.option_id || optionIds[0]]: 100,
          };
    const partnerHint =
      (deps.rowChoice(id) && deps.rowChoice(id) !== optionId ? deps.rowChoice(id) : undefined) ||
      (d.suggestion && d.suggestion !== optionId ? d.suggestion : undefined) ||
      optionIds.find((oid) => oid !== optionId);
    const next = adjustOptionPercent(currentMap, optionIds, optionId, nextValue, partnerHint);
    openDistribution(id, next);
  }

  function nudgeRowOptionPercent(id: number, optionId: string, delta: number) {
    const cur = rowPercents(id)[optionId] ?? 0;
    adjustRowOptionPercent(id, optionId, cur + delta);
  }

  return {
    draftPercents,
    distributionOpenIds,
    rowPercentsMap,
    isDistributionOpen,
    rowPercents,
    openDistribution,
    closeDistribution,
    resetDistributionState,
    toggleDistributionMode,
    applyPresetToRow,
    applyEqualToRow,
    shiftPickOption,
    adjustRowOptionPercent,
    nudgeRowOptionPercent,
  };
}
