// 连续阅读器单元目标缓存同步、可视区文本胶囊投影、注音归并与句法叠层切片投影。

import { computed, shallowRef, type ComputedRef, type Ref } from "vue";
import { convertFileSrc, isTauri } from "@tauri-apps/api/core";
import { grammarMorphemeLookup } from "../../../grammar/particleEntries";
import type { ReaderAppearance } from "../../../reader/reading";
import { capsulesForParts } from "../../../reader/capsuleProjection";
import type { ReaderDocument, ReaderTextBlock } from "../../../reader/document";
import {
  kanjiRubySegments,
  readerCapsuleRanges,
  readerMorphologyHits,
  readerRubyAnnotations,
} from "../../../reader/lookupPresentation";
import { resourceKey, type LibraryResource } from "../../../reader/library";
import type { DocumentPlan } from "../../../reader/session";
import {
  isSessionGenerationError,
  matchesSessionGeneration,
  type AnalysisUnit,
  type DocumentSession,
  type UnitUpdate,
} from "../../../reader/session";
import {
  hasActiveSyntaxDecoration,
  type SyntaxDisplayOptions,
} from "../../../reader/syntax/options";
import type {
  CharRange,
  L7CorpusIndex,
  L7FocusContext,
  ParagraphL7Slice,
} from "../../../reader/syntax/model";
import type { L7SessionIndex } from "../../../reader/syntax/store";
import type { ReaderRow, ReaderTextRow } from "../../../reader/rows";
import type { FindMatch } from "../../../reader/find";
import { nlpRequest } from "../../../services/nlp";
import type {
  LookupGroup,
  LookupTarget,
  TargetHit,
  TextCapsule,
  TextPart,
  UnitLookup,
} from "./types";

const FRONTEND_UNIT_LRU_LIMIT = 64;

export function builtinParticleForHit(hit: TargetHit) {
  const doc = hit.selectionDocument ?? hit.unit.unit.document;
  const morpheme = doc?.morphemes.find(
    (item) =>
      hit.target.morpheme_ids.includes(item.id)
      && ["助詞", "助動詞"].includes(item.pos[0] ?? "")
      && item.surface === hit.target.surface,
  );
  return morpheme ? grammarMorphemeLookup(morpheme, doc ?? undefined) : null;
}

export function outerForHit(hit: TargetHit): TargetHit {
  if (!hit.target.parent_outer_id) return hit;
  const outer = hit.unit.group.outer_targets.find((target) => target.id === hit.target.parent_outer_id);
  if (!outer) return hit;
  return {
    key: `${hit.unit.unit.unit_id}:${outer.id}`,
    unit: hit.unit,
    target: outer,
    range: [outer.char_range[0] + hit.unit.contextOffset, outer.char_range[1] + hit.unit.contextOffset],
    children: hit.unit.group.inner_targets
      .filter((target) => target.parent_outer_id === outer.id)
      .map((target) => ({
        ...target,
        char_range: [
          target.char_range[0] + hit.unit.contextOffset,
          target.char_range[1] + hit.unit.contextOffset,
        ] as [number, number],
      })),
  };
}

export function useScrollTargetSync(params: {
  session: ComputedRef<DocumentSession>;
  readerDocument: ComputedRef<ReaderDocument>;
  resources: ComputedRef<LibraryResource[]>;
  appearance: ComputedRef<ReaderAppearance>;
  preparedText: ComputedRef<string>;
  preparedCharacters: ComputedRef<string[]>;
  paragraphAnnotationsMap: ComputedRef<Map<string, DocumentPlan["prepared"]["annotations"]>>;
  visibleRows: ComputedRef<{ row: ReaderRow }[]>;
  coreViewportRange: ComputedRef<[number, number]>;
  visibleRange: ComputedRef<[number, number]>;
  offsetRestored: Ref<boolean>;
  findMatches: ComputedRef<FindMatch[]>;
  mergedHit: Ref<TargetHit | null>;
  highlightedRange: ComputedRef<[number, number] | null>;
  syntaxCorpus: Ref<L7CorpusIndex | null>;
  syntaxIndex: L7SessionIndex;
  syntaxIndexVersion: Ref<number>;
  syntaxOptions: Ref<SyntaxDisplayOptions>;
  hoveredSyntaxRanges: Ref<CharRange[] | null>;
  activeSyntaxFocus: ComputedRef<L7FocusContext | null>;
  activeConstructionHighlight: ComputedRef<{ skeletonRanges: CharRange[]; argumentRanges: CharRange[]; label?: string } | null>;
  activeDiagramSplit: ComputedRef<{ rowKey: string; before: TextCapsule[]; after: TextCapsule[]; paraBeforeRange: CharRange } | null>;
  isDisposed: () => boolean;
  onEmitRange: (range: [number, number]) => void;
  onEmitSync: () => void;
  onEmitRetry: (unitId?: string) => void;
  onHasPendingLookup: () => void;
}) {
  const groups = shallowRef(new Map<string, UnitLookup>());
  const targetErrors = shallowRef(new Map<string, string>());
  const targetError = computed(() => [...targetErrors.value.values()][0] ?? "");
  const pendingTargets = new Set<string>();
  let requestedRange = "";
  let pendingRequestedRange = "";
  let rangeTimer: ReturnType<typeof setTimeout> | undefined;

  function resolveImage(source: string) {
    const resource = params.resources.value.find((item) => resourceKey(item.href) === resourceKey(source));
    if (!resource) return undefined;
    return {
      src: isTauri() ? convertFileSrc(resource.path) : resource.path,
      width: resource.width,
      height: resource.height,
    };
  }

  function documentUnit(unitId: string): UnitUpdate | undefined {
    return params.session.value.units[unitId];
  }

  function localLookupRange(
    unit: AnalysisUnit,
    document: NonNullable<UnitUpdate["document"]>,
  ): [number, number] {
    const offset = unit.context_range[0];
    return [
      Math.max(0, unit.anchor.char_range[0] - offset),
      Math.min(document.characters, unit.anchor.char_range[1] - offset),
    ];
  }

  function createUnitLookup(unitPlan: AnalysisUnit, unit: UnitUpdate, group: LookupGroup): UnitLookup {
    const offset = unitPlan.context_range[0];
    const [start, end] = localLookupRange(unitPlan, unit.document!);
    const globalRange = (range: [number, number]): [number, number] => [range[0] + offset, range[1] + offset];
    return {
      sessionId: params.session.value.session_id,
      generation: params.session.value.generation,
      unit,
      group,
      contextOffset: offset,
      range: unitPlan.anchor.char_range,
      capsules: readerCapsuleRanges(group.outer_targets, unit.document!)
        .filter((capsule) => capsule.range[0] >= start && capsule.range[1] <= end)
        .map((capsule) => ({
          key: `${unit.unit_id}:${capsule.id}`,
          range: globalRange(capsule.range),
        })),
      morphology: readerMorphologyHits(
        [
          ...group.inner_targets.filter((target) => target.decision === "queryable"),
          ...group.outer_targets,
        ],
        unit.document,
      )
        .filter((hit) => hit.range[0] >= start && hit.range[1] <= end)
        .map((hit) => ({ ...hit, range: globalRange(hit.range) })),
    };
  }

  function unitLookupKey(sessionId: string, generation: number, unit: UnitUpdate): string {
    return `${sessionId}:${generation}:${unit.unit_id}:${unit.artifact_revision}:${unit.lookup_revision ?? 0}`;
  }

  async function loadTargets(unitPlan: AnalysisUnit, unit: UnitUpdate) {
    if (!unit.document || unit.stage !== "complete") return;
    const session = params.session.value;
    const sessionId = session.session_id;
    const generation = session.generation;
    const key = unitLookupKey(sessionId, generation, unit);
    if (groups.value.has(key) || pendingTargets.has(key) || targetErrors.value.has(key)) return;
    if (unit.lookup) {
      groups.value = new Map(groups.value).set(key, createUnitLookup(unitPlan, unit, unit.lookup as LookupGroup));
      return;
    }
    pendingTargets.add(key);
    try {
      const group = await nlpRequest<LookupGroup>({
        command: "lookup_document",
        session_id: sessionId,
        text_version: session.text_version,
        generation,
        unit_id: unit.unit_id,
        artifact_revision: unit.artifact_revision,
        range: localLookupRange(unitPlan, unit.document),
      });
      if (
        params.isDisposed()
        || !matchesSessionGeneration(params.session.value, sessionId, generation)
        || params.session.value.units[unit.unit_id]?.artifact_revision !== unit.artifact_revision
        || (params.session.value.units[unit.unit_id]?.lookup_revision ?? 0) !== (unit.lookup_revision ?? 0)
        || !params.session.value.units[unit.unit_id]?.document
      ) {
        return;
      }
      groups.value = new Map(groups.value).set(key, createUnitLookup(unitPlan, unit, group));
      if (targetErrors.value.has(key)) {
        const errors = new Map(targetErrors.value);
        errors.delete(key);
        targetErrors.value = errors;
      }
    } catch (error) {
      if (
        !params.isDisposed()
        && matchesSessionGeneration(params.session.value, sessionId, generation)
        && params.session.value.units[unit.unit_id]?.artifact_revision === unit.artifact_revision
      ) {
        if (isSessionGenerationError(error)) {
          params.onEmitSync();
          return;
        }
        targetErrors.value = new Map(targetErrors.value).set(
          key,
          error instanceof Error ? error.message : String(error),
        );
      }
    } finally {
      pendingTargets.delete(key);
    }
  }

  const readyUnitIds = computed(() => {
    const ids = new Set<string>();
    for (const lookup of groups.value.values()) ids.add(lookup.unit.unit_id);
    return ids;
  });

  function rowAnalysisState(
    row: ReaderTextRow,
  ): { kind: "ready" } | { kind: "analyzing" } | { kind: "failed"; unitId: string; error: string } {
    const [pStart, pEnd] = row.paragraph.charRange;
    const readyIds = readyUnitIds.value;
    let allReady = true;
    let hasOverlap = false;
    for (const unitPlan of params.session.value.plan.units) {
      const [uStart, uEnd] = unitPlan.anchor.char_range;
      if (uEnd <= pStart || uStart >= pEnd) continue;
      hasOverlap = true;
      const unit = documentUnit(unitPlan.id);
      if (unit?.stage === "failed") {
        return { kind: "failed", unitId: unit.unit_id, error: unit.error || "分析失败" };
      }
      if (!readyIds.has(unitPlan.id)) allReady = false;
    }
    return hasOverlap && !allReady ? { kind: "analyzing" } : { kind: "ready" };
  }

  const visibleRowStates = computed(() => {
    const map = new Map<
      string,
      { kind: "ready" } | { kind: "analyzing" } | { kind: "failed"; unitId: string; error: string }
    >();
    for (const { row } of params.visibleRows.value) {
      if (row.kind === "text") map.set(row.key, rowAnalysisState(row));
    }
    return map;
  });

  function retryFailedRow(rowKey: string) {
    const state = visibleRowStates.value.get(rowKey);
    if (state?.kind === "failed") params.onEmitRetry(state.unitId);
  }

  async function syncTargets(retry = false) {
    const session = params.session.value;
    if (retry) targetErrors.value = new Map();
    if (targetErrors.value.size) {
      const validKeys = new Set(
        Object.values(session.units)
          .filter((unit) => unit.stage === "complete" && unit.document)
          .map((unit) => unitLookupKey(session.session_id, session.generation, unit)),
      );
      const errors = new Map([...targetErrors.value].filter(([key]) => validKeys.has(key)));
      if (errors.size !== targetErrors.value.size) targetErrors.value = errors;
    }
    const [vStart, vEnd] = params.visibleRange.value;
    const sessionId = session.session_id;
    const generation = session.generation;
    const retained = new Map<string, UnitLookup>();
    let groupsMutated = false;

    for (const [, lookup] of groups.value) {
      if (lookup.sessionId !== sessionId) {
        groupsMutated = true;
        continue;
      }
      const current = documentUnit(lookup.unit.unit_id);
      if (
        current
        && (current.stage === "failed"
          || current.artifact_revision !== lookup.unit.artifact_revision
          || (current.lookup_revision ?? 0) !== (lookup.unit.lookup_revision ?? 0))
      ) {
        groupsMutated = true;
        continue;
      }
      const adoptedLookup = lookup.generation === generation ? lookup : { ...lookup, generation };
      if (adoptedLookup !== lookup) groupsMutated = true;
      retained.set(unitLookupKey(sessionId, generation, lookup.unit), adoptedLookup);
    }

    const prefetchStart = Math.max(0, vStart - 3072);
    const prefetchEnd = vEnd + 4608;
    const asyncTasks: Promise<void>[] = [];

    for (const unitPlan of session.plan.units) {
      const [uStart, uEnd] = unitPlan.anchor.char_range;
      if (uEnd <= prefetchStart || uStart >= prefetchEnd) continue;
      const unit = documentUnit(unitPlan.id);
      if (!unit || unit.stage !== "complete" || !unit.document) continue;
      const key = unitLookupKey(sessionId, generation, unit);
      const inVisible = uEnd > vStart && uStart < vEnd;
      const existing = retained.get(key);
      if (existing) {
        if (inVisible) {
          retained.delete(key);
          retained.set(key, existing);
        }
        continue;
      }
      if (unit.lookup) {
        retained.set(key, createUnitLookup(unitPlan, unit, unit.lookup as LookupGroup));
        groupsMutated = true;
      } else if (inVisible) {
        asyncTasks.push(loadTargets(unitPlan, unit));
      }
    }

    while (retained.size > FRONTEND_UNIT_LRU_LIMIT) {
      let evicted = false;
      for (const [key, lookup] of retained) {
        if (lookup.range[1] <= vStart || lookup.range[0] >= vEnd) {
          retained.delete(key);
          groupsMutated = true;
          evicted = true;
          break;
        }
      }
      if (!evicted) break;
    }

    if (groupsMutated || retained.size !== groups.value.size) {
      groups.value = retained;
    }
    if (asyncTasks.length) await Promise.all(asyncTasks);
    params.onHasPendingLookup();
  }

  function requestVisibleUnits(immediate = false, overrideRange?: [number, number]) {
    const session = params.session.value;
    if (session.paused) return;
    if (!overrideRange && !params.visibleRows.value.length && params.offsetRestored.value) return;
    const [vStart, vEnd] = overrideRange ?? params.coreViewportRange.value;
    const visible = session.plan.units.filter(
      (unit) => unit.anchor.char_range[1] > vStart && unit.anchor.char_range[0] < vEnd,
    );
    if (!visible.length) return;
    const sessionId = session.session_id;
    const generation = session.generation;
    const needsEvictedReload = visible.some((unitPlan) => {
      const unit = documentUnit(unitPlan.id);
      if (!unit || unit.stage !== "complete" || unit.document) return false;
      return !groups.value.has(unitLookupKey(sessionId, generation, unit));
    });
    const key = `${sessionId}:${generation}:${visible[0].id}:${visible[visible.length - 1].id}`;
    if (!needsEvictedReload && (key === requestedRange || (!immediate && key === pendingRequestedRange))) return;
    clearTimeout(rangeTimer);
    const fire = () => {
      rangeTimer = undefined;
      pendingRequestedRange = "";
      requestedRange = key;
      params.onEmitRange([visible[0].anchor.char_range[0], visible[visible.length - 1].anchor.char_range[1]]);
    };
    if (immediate || !requestedRange || needsEvictedReload) fire();
    else {
      pendingRequestedRange = key;
      rangeTimer = setTimeout(fire, 80);
    }
  }

  function unitLookups(): UnitLookup[] {
    return [...groups.value.values()];
  }

  function lookupIsCurrent(lookup: UnitLookup): boolean {
    const session = params.session.value;
    const current = session.units[lookup.unit.unit_id];
    return (
      !params.isDisposed()
      && matchesSessionGeneration(session, lookup.sessionId, lookup.generation)
      && current?.stage === "complete"
      && current.artifact_revision === lookup.unit.artifact_revision
      && Boolean(current.document || lookup.unit.document)
    );
  }

  function hitsForBlock(block: ReaderTextBlock, lookups = unitLookups()): TargetHit[] {
    const hits: TargetHit[] = [];
    for (const lookup of lookups) {
      for (const target of lookup.group.outer_targets) {
        const range: [number, number] = [
          target.char_range[0] + lookup.contextOffset,
          target.char_range[1] + lookup.contextOffset,
        ];
        if (range[1] <= block.charRange[0] || range[0] >= block.charRange[1]) continue;
        const children = lookup.group.inner_targets
          .filter((child) => child.parent_outer_id === target.id)
          .map((child) => ({
            ...child,
            char_range: [
              child.char_range[0] + lookup.contextOffset,
              child.char_range[1] + lookup.contextOffset,
            ] as [number, number],
          }));
        hits.push({ key: `${lookup.unit.unit_id}:${target.id}`, unit: lookup, target, range, children });
      }
      for (const grammar of lookup.group.grammar_targets) {
        const range: [number, number] = [
          grammar.char_range[0] + lookup.contextOffset,
          grammar.char_range[1] + lookup.contextOffset,
        ];
        if (range[1] <= block.charRange[0] || range[0] >= block.charRange[1]) continue;
        const target: LookupTarget = {
          id: `grammar:${lookup.unit.unit_id}:${grammar.char_range[0]}:${grammar.char_range[1]}`,
          parent_outer_id: null,
          char_range: grammar.char_range,
          surface: grammar.display_form,
          morpheme_ids: [],
          lexical_core_ids: [],
          source_formation_ids: [],
          lookup_forms: [],
          reading_evidence: [],
          decision: "grammar",
          reason: grammar.normalized_form,
        };
        hits.push({ key: `${lookup.unit.unit_id}:${target.id}`, unit: lookup, target, range, children: [] });
      }
    }
    return hits.sort((left, right) => left.range[0] - right.range[0] || right.range[1] - left.range[1]);
  }

  function partsFor(row: ReaderTextRow, lookups: UnitLookup[]): TextPart[] {
    const block = row.paragraph;
    const outerHits = hitsForBlock(block, lookups);
    const hits = outerHits;
    const selection =
      params.mergedHit.value
      && params.mergedHit.value.range[0] < block.charRange[1]
      && params.mergedHit.value.range[1] > block.charRange[0]
        ? params.mergedHit.value
        : null;
    if (selection) hits.unshift(selection);
    const details = lookups
      .flatMap((lookup) => lookup.morphology.map((hit) => ({ ...hit, lookup })))
      .filter((item) => item.range[0] < block.charRange[1] && item.range[1] > block.charRange[0])
      .filter((item) => !selection || item.range[1] <= selection.range[0] || item.range[0] >= selection.range[1])
      .map((item) => ({
        ...item,
        hit:
          hits.find((hit) => hit.unit === item.lookup && hit.target.id === item.targetId)
          ?? hits.find(
            (hit) =>
              hit.unit === item.lookup
              && hit.target.decision === "grammar"
              && hit.range[0] < item.range[1]
              && hit.range[1] > item.range[0],
          )
          ?? null,
      }))
      .filter((item) => item.hit)
      .sort((left, right) => left.range[1] - left.range[0] - (right.range[1] - right.range[0]));
    if (selection?.selectionDocument) {
      details.unshift(
        ...readerMorphologyHits([selection.target], selection.selectionDocument).map((item) => ({
          ...item,
          range: [item.range[0] + selection.range[0], item.range[1] + selection.range[0]] as [number, number],
          lookup: selection.unit,
          hit: selection,
        })),
      );
    }
    const boundaries = new Set<number>([block.charRange[0], block.charRange[1]]);
    const highlight = params.highlightedRange.value;
    if (highlight && highlight[0] < block.charRange[1] && highlight[1] > block.charRange[0]) {
      boundaries.add(Math.max(block.charRange[0], highlight[0]));
      boundaries.add(Math.min(block.charRange[1], highlight[1]));
    }
    for (const match of params.findMatches.value) {
      if (match.start < block.charRange[1] && match.end > block.charRange[0]) {
        boundaries.add(Math.max(block.charRange[0], match.start));
        boundaries.add(Math.min(block.charRange[1], match.end));
      }
    }
    const capsules = lookups
      .flatMap((lookup) => lookup.capsules)
      .filter((capsule) => capsule.range[0] < block.charRange[1] && capsule.range[1] > block.charRange[0]);
    if (selection) capsules.unshift({ key: selection.key, range: selection.range });
    const componentRanges = outerHits.flatMap((outer) => outer.children.map((child) => ({ range: child.char_range })));
    for (const hit of [...hits, ...componentRanges, ...details, ...capsules]) {
      if (hit.range[0] >= block.charRange[1] || hit.range[1] <= block.charRange[0]) continue;
      boundaries.add(Math.max(block.charRange[0], hit.range[0]));
      boundaries.add(Math.min(block.charRange[1], hit.range[1]));
    }
    const validations = lookups.flatMap((lookup) =>
      lookup.unit.document!.ruby_validations.map((validation) => ({
        ...validation,
        char_range: [
          validation.char_range[0] + lookup.contextOffset,
          validation.char_range[1] + lookup.contextOffset,
        ] as [number, number],
        candidate_char_range: [
          validation.candidate_char_range[0] + lookup.contextOffset,
          validation.candidate_char_range[1] + lookup.contextOffset,
        ] as [number, number],
      })),
    );
    const rubyMode = params.appearance.value.rubyMode;
    const rawAnnotations = params.paragraphAnnotationsMap.value.get(row.key) ?? [];
    const authorAnnotations = rubyMode === "none"
      ? []
      : rawAnnotations.length
        ? readerRubyAnnotations(rawAnnotations, validations).filter(
            (annotation) =>
              annotation.char_range[0] >= block.charRange[0] && annotation.char_range[1] <= block.charRange[1],
          )
        : [];
    const annotations = [...authorAnnotations];
    if (rubyMode === "all") {
      const KANJI_RE = /[\u3400-\u4dbf\u4e00-\u9fff\uf900-\ufaff々〇]/;
      for (const lookup of lookups) {
        const ctx = lookup.contextOffset;
        const [uStart, uEnd] = lookup.range;
        for (const tok of lookup.unit.document?.morphemes ?? []) {
          if (!tok.reading || tok.reading === tok.surface || !KANJI_RE.test(tok.surface)) continue;
          const absRange: [number, number] = [tok.char_range[0] + ctx, tok.char_range[1] + ctx];
          if (absRange[0] < uStart || absRange[1] > uEnd) continue;
          if (absRange[0] < block.charRange[0] || absRange[1] > block.charRange[1]) continue;
          if (authorAnnotations.some((a) => a.char_range[0] < absRange[1] && a.char_range[1] > absRange[0])) continue;
          for (const seg of kanjiRubySegments({ base: tok.surface, reading: tok.reading, char_range: absRange })) {
            if (!annotations.some((a) => a.char_range[0] < seg.char_range[1] && a.char_range[1] > seg.char_range[0])) {
              annotations.push(seg);
            }
          }
        }
      }
      annotations.sort((a, b) => a.char_range[0] - b.char_range[0]);
    }
    for (const annotation of annotations) {
      boundaries.add(annotation.char_range[0]);
      boundaries.add(annotation.char_range[1]);
    }
    const points = [...boundaries].sort((left, right) => left - right);
    return points
      .slice(0, -1)
      .map((start, index) => {
        const end = points[index + 1];
        const detail = details.find((candidate) => candidate.range[0] <= start && end <= candidate.range[1]);
        const candidateHit =
          selection && selection.range[0] <= start && end <= selection.range[1]
            ? selection
            : (detail?.hit ?? hits.find((candidate) => candidate.range[0] <= start && end <= candidate.range[1]) ?? null);
        const hit =
          candidateHit?.target.decision === "grammar" && !detail && !builtinParticleForHit(candidateHit)
            ? null
            : candidateHit;
        const annotation = annotations.find((a) => a.char_range[0] <= start && end <= a.char_range[1]);
        const capsule = capsules.find((c) => c.range[0] <= start && end <= c.range[1]);
        return {
          key: `${block.id}:${start}`,
          text: params.preparedCharacters.value.slice(start, end).join(""),
          annotation,
          range: [start, end] as [number, number],
          hit,
          detail: detail?.detail ?? null,
          detailRole: detail?.role,
          detailRange: detail?.range,
          capsuleKey: capsule?.key ?? null,
        };
      })
      .filter((part) => part.text.length > 0);
  }

  let rowProjectionCache = new Map<
    ReaderTextRow,
    {
      lookups: UnitLookup[];
      preparedText: string;
      selection: TargetHit | null;
      highlight: string;
      findKey: string;
      rubyMode: ReaderAppearance["rubyMode"];
      capsules: TextCapsule[];
    }
  >();
  let lastVisibleCapsulesResult = new Map<string, TextCapsule[]>();

  const visibleCapsules = computed(() => {
    const lookups = unitLookups();
    const matches = params.findMatches.value;
    const rubyMode = params.appearance.value.rubyMode;
    const next: typeof rowProjectionCache = new Map();
    const result = new Map<string, TextCapsule[]>();
    for (const { row } of params.visibleRows.value) {
      if (row.kind !== "text") continue;
      const relevant = lookups.filter(
        (lookup) => lookup.range[0] < row.paragraph.charRange[1] && lookup.range[1] > row.paragraph.charRange[0],
      );
      const selection =
        params.mergedHit.value
        && params.mergedHit.value.range[0] < row.paragraph.charRange[1]
        && params.mergedHit.value.range[1] > row.paragraph.charRange[0]
          ? params.mergedHit.value
          : null;
      const range = params.highlightedRange.value;
      const highlight =
        range && range[0] < row.paragraph.charRange[1] && range[1] > row.paragraph.charRange[0]
          ? range.join(":")
          : "";
      let findKey = "";
      if (matches.length) {
        for (const m of matches) {
          if (m.start < row.paragraph.charRange[1] && m.end > row.paragraph.charRange[0]) {
            findKey += `${m.start}-${m.end},`;
          }
        }
      }
      let entry = rowProjectionCache.get(row);
      if (
        !entry
        || entry.preparedText !== params.preparedText.value
        || entry.selection !== selection
        || entry.highlight !== highlight
        || entry.findKey !== findKey
        || entry.rubyMode !== rubyMode
        || entry.lookups.length !== relevant.length
        || entry.lookups.some((lookup, index) => lookup !== relevant[index])
      ) {
        entry = {
          lookups: relevant,
          preparedText: params.preparedText.value,
          selection,
          highlight,
          findKey,
          rubyMode,
          capsules: capsulesForParts(partsFor(row, relevant)),
        };
      }
      next.set(row, entry);
      result.set(row.key, entry.capsules);
    }
    rowProjectionCache = next;
    if (result.size === lastVisibleCapsulesResult.size) {
      let identical = true;
      for (const [key, capsules] of result) {
        if (lastVisibleCapsulesResult.get(key) !== capsules) {
          identical = false;
          break;
        }
      }
      if (identical) return lastVisibleCapsulesResult;
    }
    lastVisibleCapsulesResult = result;
    return result;
  });

  const visibleParts = computed(() => {
    const map = new Map(
      [...visibleCapsules.value.values()]
        .flatMap((capsules) => capsules.flatMap((capsule) => capsule.parts))
        .map((part) => [part.key, part]),
    );
    if (params.activeDiagramSplit.value) {
      for (const capsule of [...params.activeDiagramSplit.value.before, ...params.activeDiagramSplit.value.after]) {
        for (const part of capsule.parts) map.set(part.key, part);
      }
    }
    return map;
  });

  function rowBeforeCapsules(row: ReaderTextRow): TextCapsule[] {
    return params.activeDiagramSplit.value?.rowKey === row.key
      ? params.activeDiagramSplit.value.before
      : (visibleCapsules.value.get(row.key) ?? []);
  }

  function rowAfterCapsules(row: ReaderTextRow): TextCapsule[] {
    return params.activeDiagramSplit.value?.rowKey === row.key ? params.activeDiagramSplit.value.after : [];
  }

  function rowOverlayParaRange(row: ReaderTextRow): CharRange {
    return params.activeDiagramSplit.value?.rowKey === row.key
      ? params.activeDiagramSplit.value.paraBeforeRange
      : row.paragraph.charRange;
  }

  const visibleSyntaxSlices = computed(() => {
    void params.syntaxIndexVersion.value;
    const result = new Map<string, ParagraphL7Slice>();
    if (!params.syntaxCorpus.value) return result;
    for (const { row } of params.visibleRows.value) {
      if (row.kind !== "text") continue;
      const slice = params.syntaxIndex.sliceParagraph(row.paragraph.charRange);
      if (slice) result.set(row.key, slice);
    }
    return result;
  });

  function paragraphNeedsSyntaxOverlay(row: ReaderTextRow): boolean {
    if (!params.syntaxCorpus.value) return false;
    const paraRange = row.paragraph.charRange;
    const hl = params.activeConstructionHighlight.value;
    if (
      hl
      && (hl.skeletonRanges.some((r) => r[0] < paraRange[1] && r[1] > paraRange[0])
        || hl.argumentRanges.some((r) => r[0] < paraRange[1] && r[1] > paraRange[0]))
    ) {
      return true;
    }
    if (params.hoveredSyntaxRanges.value?.some((r) => r[0] < paraRange[1] && r[1] > paraRange[0])) return true;
    if (!hasActiveSyntaxDecoration(params.syntaxOptions.value)) {
      if (!params.syntaxOptions.value.showGrammarHints) return false;
      const slice = visibleSyntaxSlices.value.get(row.key);
      if (!slice) return false;
      return Boolean(
        slice.constructions?.some((c) => !c.supersededByGlobalKey)
        || slice.relationExplanations?.some((r) => r.particleStack.length >= 2)
        || slice.morphologyGroups?.some((g) => g.enclosesOperatorIds.length >= 2),
      );
    }
    const focus = params.activeSyntaxFocus.value;
    if (!focus) return false;
    const sentRange = focus.logicalSentence?.globalRange ?? focus.range;
    return sentRange[0] < paraRange[1] && sentRange[1] > paraRange[0];
  }

  function clearRangeTimer() {
    clearTimeout(rangeTimer);
  }

  return {
    groups,
    targetErrors,
    targetError,
    readyUnitIds,
    visibleRowStates,
    visibleCapsules,
    visibleParts,
    visibleSyntaxSlices,
    resolveImage,
    documentUnit,
    rowAnalysisState,
    retryFailedRow,
    syncTargets,
    requestVisibleUnits,
    unitLookups,
    lookupIsCurrent,
    hitsForBlock,
    partsFor,
    rowBeforeCapsules,
    rowAfterCapsules,
    rowOverlayParaRange,
    paragraphNeedsSyntaxOverlay,
    clearRangeTimer,
  };
}
