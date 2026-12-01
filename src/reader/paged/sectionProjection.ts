import type { InlineMark, RichInlineNode, RichSectionNode } from "../ast/types.ts";
import { capsuleRenderBlocks } from "../capsuleRuns.ts";
import {
  displayReading,
  readerCapsuleRanges,
  readerMorphologyHits,
  type ReaderMorphologyDetail,
} from "../lookupPresentation.ts";
import type { DocumentSession, UnitUpdate } from "../session.ts";
import type { LookupGroup, LookupTarget } from "../capsuleProjection.ts";
import type { BookPaginationIndex, PageSlice } from "./paginator.ts";

export interface PagedTargetHit {
  key: string;
  unitId: string;
  artifactRevision: number;
  contextOffset: number;
  target: LookupTarget;
  range: [number, number];
  children: LookupTarget[];
  document: NonNullable<UnitUpdate["document"]>;
}

export interface SectionUnitLookup {
  unitId: string;
  artifactRevision: number;
  contextOffset: number;
  range: [number, number];
  document: NonNullable<UnitUpdate["document"]>;
  group: LookupGroup;
  capsules: Array<{ id: string; range: [number, number] }>;
  morphology: Array<{
    targetId: string;
    range: [number, number];
    role: "stem" | "grammar";
    detail: ReaderMorphologyDetail;
  }>;
  kanjiReadings: Array<{ range: [number, number]; reading: string }>;
}

export interface PagedCapsulePart {
  key: string;
  text: string;
  range: [number, number];
  capsuleKey: string | null;
  hit: PagedTargetHit | null;
  detail: ReaderMorphologyDetail | null;
  detailRole?: "stem" | "grammar";
  detailRange?: [number, number];
  reading?: string;
  rubySource?: "author" | "analysis";
  rubyGroupKey?: string;
}

export interface PagedCapsuleRun {
  key: string;
  reading?: string;
  rubySource?: "author" | "analysis";
  parts: PagedCapsulePart[];
}

export interface PagedCapsule {
  key: string;
  capsuleKey: string | null;
  grouped: boolean;
  merged: boolean;
  range: [number, number];
  parts: PagedCapsulePart[];
  runs: PagedCapsuleRun[];
}

export type ProjectedInlineSegment =
  | {
      kind: "capsules";
      key: string;
      capsules: PagedCapsule[];
    }
  | {
      kind: "mark";
      key: string;
      marks: InlineMark[];
      charRange: [number, number];
      children: ProjectedInlineSegment[];
    }
  | {
      kind: "link";
      key: string;
      targetSectionId?: string;
      targetAnchorId?: string;
      isFootnoteRef?: boolean;
      charRange: [number, number];
      children: ProjectedInlineSegment[];
    }
  | {
      kind: "lineBreak";
      key: string;
      charOffset: number;
    }
  | {
      kind: "inlineImage";
      key: string;
      src: string;
      alt: string;
      width?: number;
      height?: number;
      charOffset: number;
    };

const KANJI_RE = /[\u3400-\u4dbf\u4e00-\u9fff\uf900-\ufaff々〇]/;

function emptyLookupGroup(): LookupGroup {
  return {
    outer_targets: [],
    inner_targets: [],
    grammar_targets: [],
    coverage_status: "empty",
  };
}

/**
 * 为当前分节收集已完成分析单元的查词目标、胶囊范围、活用细粒度切片与分析注音。
 * 单元内部坐标以 `planUnit.context_range[0]` 为基准，并裁剪至 `planUnit.anchor.char_range`
 * 归属区间，避免相邻单元的上下文重叠区产生偏移或重复边界。
 */
export function collectSectionUnitLookups(
  session: DocumentSession,
  sectionRange: [number, number],
  unitCache?: Map<string, SectionUnitLookup>,
): SectionUnitLookup[] {
  const [secStart, secEnd] = sectionRange;
  const result: SectionUnitLookup[] = [];

  for (const planUnit of session.plan.units) {
    const uRange = planUnit.anchor.char_range;
    if (uRange[1] <= secStart || uRange[0] >= secEnd) continue;
    const update = session.units[planUnit.id];
    if (!update || update.stage !== "complete" || !update.document) continue;

    const contextOffset = planUnit.context_range[0];
    const cacheKey = `${session.session_id}:${session.generation}:${update.unit_id}:${update.artifact_revision}:${contextOffset}`;
    const cached = unitCache?.get(cacheKey);
    if (cached) {
      result.push(cached);
      continue;
    }

    const doc = update.document;
    const localStart = Math.max(0, uRange[0] - contextOffset);
    const localEnd = Math.min(doc.characters ?? Number.POSITIVE_INFINITY, uRange[1] - contextOffset);
    const group = (update.lookup as LookupGroup | undefined) ?? emptyLookupGroup();
    const capsules = readerCapsuleRanges(group.outer_targets, doc)
      .filter((cap) => cap.range[0] >= localStart && cap.range[1] <= localEnd)
      .map((cap) => ({
        id: `${update.unit_id}:${cap.id}`,
        range: [cap.range[0] + contextOffset, cap.range[1] + contextOffset] as [number, number],
      }));
    const morphology = readerMorphologyHits(
      [
        ...group.inner_targets.filter((target) => target.decision === "queryable"),
        ...group.outer_targets,
      ],
      doc,
    )
      .filter((hit) => hit.range[0] >= localStart && hit.range[1] <= localEnd)
      .map((hit) => ({
        ...hit,
        range: [hit.range[0] + contextOffset, hit.range[1] + contextOffset] as [number, number],
      }));

    const kanjiReadings: Array<{ range: [number, number]; reading: string }> = [];
    for (const tok of doc.morphemes ?? []) {
      if (!tok.reading || tok.reading === tok.surface || !KANJI_RE.test(tok.surface)) continue;
      if (tok.char_range[0] < localStart || tok.char_range[1] > localEnd) continue;
      kanjiReadings.push({
        range: [tok.char_range[0] + contextOffset, tok.char_range[1] + contextOffset],
        reading: displayReading(tok.reading),
      });
    }

    const entry: SectionUnitLookup = {
      unitId: update.unit_id,
      artifactRevision: update.artifact_revision,
      contextOffset,
      range: uRange,
      document: doc,
      group,
      capsules,
      morphology,
      kanjiReadings,
    };
    unitCache?.set(cacheKey, entry);
    result.push(entry);
  }

  return result;
}

function hitsForRange(
  range: [number, number],
  lookups: SectionUnitLookup[],
): PagedTargetHit[] {
  const hits: PagedTargetHit[] = [];
  for (const lookup of lookups) {
    if (lookup.range[1] <= range[0] || lookup.range[0] >= range[1]) continue;
    for (const target of lookup.group.outer_targets) {
      const absRange: [number, number] = [
        target.char_range[0] + lookup.contextOffset,
        target.char_range[1] + lookup.contextOffset,
      ];
      if (absRange[0] < lookup.range[0] || absRange[1] > lookup.range[1]) continue;
      if (absRange[1] <= range[0] || absRange[0] >= range[1]) continue;
      const children = lookup.group.inner_targets
        .filter((child) => child.parent_outer_id === target.id)
        .map((child) => ({
          ...child,
          char_range: [
            child.char_range[0] + lookup.contextOffset,
            child.char_range[1] + lookup.contextOffset,
          ] as [number, number],
        }));
      hits.push({
        key: `${lookup.unitId}:${target.id}`,
        unitId: lookup.unitId,
        artifactRevision: lookup.artifactRevision,
        contextOffset: lookup.contextOffset,
        target,
        range: absRange,
        children,
        document: lookup.document,
      });
    }
    for (const grammar of lookup.group.grammar_targets) {
      const absRange: [number, number] = [
        grammar.char_range[0] + lookup.contextOffset,
        grammar.char_range[1] + lookup.contextOffset,
      ];
      if (absRange[0] < lookup.range[0] || absRange[1] > lookup.range[1]) continue;
      if (absRange[1] <= range[0] || absRange[0] >= range[1]) continue;
      const target: LookupTarget = {
        id: `grammar:${lookup.unitId}:${grammar.char_range[0]}:${grammar.char_range[1]}`,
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
      hits.push({
        key: `${lookup.unitId}:${target.id}`,
        unitId: lookup.unitId,
        artifactRevision: lookup.artifactRevision,
        contextOffset: lookup.contextOffset,
        target,
        range: absRange,
        children: [],
        document: lookup.document,
      });
    }
  }
  return hits.sort((a, b) => a.range[0] - b.range[0] || b.range[1] - a.range[1]);
}

function projectTextSpanToParts(
  text: string,
  spanRange: [number, number],
  lookups: SectionUnitLookup[],
  authorRuby?: { reading: string; groupKey: string },
  mergedRange?: [number, number] | null,
): PagedCapsulePart[] {
  const chars = Array.from(text);
  const [startOffset, endOffset] = spanRange;
  if (chars.length === 0 || endOffset <= startOffset) return [];

  const relevantLookups = lookups.filter(
    (l) => l.range[0] < endOffset && l.range[1] > startOffset,
  );
  const hits = hitsForRange(spanRange, relevantLookups);
  const details = relevantLookups
    .flatMap((lookup) => lookup.morphology.map((m) => ({ ...m, lookup })))
    .filter((m) => m.range[0] < endOffset && m.range[1] > startOffset)
    .map((m) => ({
      ...m,
      hit:
        hits.find((h) => h.unitId === m.lookup.unitId && h.target.id === m.targetId)
        ?? hits.find(
          (h) =>
            h.unitId === m.lookup.unitId
            && h.target.decision === "grammar"
            && h.range[0] < m.range[1]
            && h.range[1] > m.range[0],
        )
        ?? null,
    }))
    .filter((m) => m.hit)
    .sort((a, b) => (a.range[1] - a.range[0]) - (b.range[1] - b.range[0]));

  const capsules = relevantLookups
    .flatMap((l) => l.capsules)
    .filter((c) => c.range[0] < endOffset && c.range[1] > startOffset);

  const analysisReadings = authorRuby
    ? []
    : relevantLookups
        .flatMap((l) => l.kanjiReadings)
        .filter((r) => r.range[0] < endOffset && r.range[1] > startOffset);

  const boundaries = new Set<number>([startOffset, endOffset]);
  const addClamped = (r: [number, number]) => {
    if (r[0] >= endOffset || r[1] <= startOffset) return;
    boundaries.add(Math.max(startOffset, r[0]));
    boundaries.add(Math.min(endOffset, r[1]));
  };

  if (mergedRange) addClamped(mergedRange);
  for (const h of hits) {
    addClamped(h.range);
    for (const child of h.children) addClamped(child.char_range);
  }
  for (const d of details) addClamped(d.range);
  for (const c of capsules) addClamped(c.range);
  for (const r of analysisReadings) addClamped(r.range);

  const points = [...boundaries].sort((a, b) => a - b);
  const parts: PagedCapsulePart[] = [];

  for (let i = 0; i < points.length - 1; i++) {
    const s = points[i];
    const e = points[i + 1];
    if (e <= s) continue;
    const localStart = s - startOffset;
    const localEnd = e - startOffset;
    const segText = chars.slice(localStart, localEnd).join("");
    if (!segText) continue;

    const detail = details.find((d) => d.range[0] <= s && e <= d.range[1]);
    const hit =
      detail?.hit
      ?? hits.find((h) => h.range[0] <= s && e <= h.range[1])
      ?? null;
    const capsule = capsules.find((c) => c.range[0] <= s && e <= c.range[1]);
    const analysisRuby = authorRuby
      ? undefined
      : analysisReadings.find((r) => r.range[0] <= s && e <= r.range[1]);

    parts.push({
      key: `${s}:${e}`,
      text: segText,
      range: [s, e],
      capsuleKey: capsule?.id ?? (hit ? hit.key : null),
      hit,
      detail: detail?.detail ?? null,
      detailRole: detail?.role,
      detailRange: detail?.range,
      reading: authorRuby?.reading ?? analysisRuby?.reading,
      rubySource: authorRuby ? "author" : analysisRuby ? "analysis" : undefined,
      rubyGroupKey: authorRuby
        ? authorRuby.groupKey
        : analysisRuby
          ? `ana:${analysisRuby.range[0]}:${analysisRuby.range[1]}`
          : undefined,
    });
  }

  return parts;
}

function groupPartsIntoCapsules(
  parts: PagedCapsulePart[],
  mergedRange?: [number, number] | null,
): PagedCapsule[] {
  const capsules: PagedCapsule[] = [];
  for (const part of parts) {
    const prev = capsules[capsules.length - 1];
    const last = prev?.parts[prev.parts.length - 1];
    const sameMerged = Boolean(
      mergedRange
      && prev
      && last
      && last.range[0] >= mergedRange[0]
      && last.range[1] <= mergedRange[1]
      && part.range[0] >= mergedRange[0]
      && part.range[1] <= mergedRange[1],
    );
    const sameRubyGroup = Boolean(part.rubyGroupKey && last?.rubyGroupKey === part.rubyGroupKey);
    const sameCapsule = Boolean(part.capsuleKey && last?.capsuleKey === part.capsuleKey);

    if (prev && last && last.range[1] === part.range[0] && (sameMerged || sameCapsule || sameRubyGroup)) {
      prev.parts.push(part);
      prev.range = [prev.range[0], part.range[1]];
      if (part.capsuleKey) prev.capsuleKey ??= part.capsuleKey;
      if (sameMerged) prev.merged = true;
    } else {
      const inMerged = Boolean(
        mergedRange && part.range[0] >= mergedRange[0] && part.range[1] <= mergedRange[1],
      );
      capsules.push({
        key: part.key,
        capsuleKey: part.capsuleKey,
        grouped: Boolean(part.capsuleKey || part.hit),
        merged: inMerged,
        range: [part.range[0], part.range[1]],
        parts: [part],
        runs: [],
      });
    }
  }

  for (const cap of capsules) {
    const runBuckets: PagedCapsulePart[][] = [];
    for (const part of cap.parts) {
      const prevBucket = runBuckets[runBuckets.length - 1];
      const prevFirst = prevBucket?.[0];
      if (
        prevFirst
        && prevFirst.rubyGroupKey
        && prevFirst.rubyGroupKey === part.rubyGroupKey
      ) {
        prevBucket.push(part);
      } else if (
        prevFirst
        && !prevFirst.rubyGroupKey
        && !part.rubyGroupKey
      ) {
        prevBucket.push(part);
      } else {
        runBuckets.push([part]);
      }
    }
    cap.runs = runBuckets.map((bucket) => ({
      key: bucket[0].key,
      reading: bucket[0].reading,
      rubySource: bucket[0].rubySource,
      parts: bucket,
    }));
    cap.grouped = cap.parts.some((p) => Boolean(p.hit && (p.hit.target.decision !== "grammar" || p.detail)));
  }

  return capsules;
}

/**
 * 将 `RichInlineNode[]` 递归投影为保留行内语义标签（着重号、纵中横、链接、作者注音）
 * 与精确准备后字符坐标的胶囊渲染序列。
 */
export function projectBlockInlines(
  inlines: RichInlineNode[],
  lookups: SectionUnitLookup[],
  keyPrefix = "blk",
  mergedRange?: [number, number] | null,
): ProjectedInlineSegment[] {
  const segments: ProjectedInlineSegment[] = [];
  let pendingParts: PagedCapsulePart[] = [];
  let segSeq = 0;

  const flushCapsules = () => {
    if (pendingParts.length === 0) return;
    segments.push({
      kind: "capsules",
      key: `${keyPrefix}:cap:${segSeq++}`,
      capsules: groupPartsIntoCapsules(pendingParts, mergedRange),
    });
    pendingParts = [];
  };

  for (let i = 0; i < inlines.length; i++) {
    const node = inlines[i];
    if (node.kind === "text") {
      pendingParts.push(
        ...projectTextSpanToParts(node.text, node.charRange, lookups, undefined, mergedRange),
      );
      continue;
    }
    if (node.kind === "ruby") {
      for (let rIdx = 0; rIdx < node.runs.length; rIdx++) {
        const run = node.runs[rIdx];
        pendingParts.push(
          ...projectTextSpanToParts(
            run.base,
            run.charRange,
            lookups,
            {
              reading: run.reading,
              groupKey: `auth:${run.charRange[0]}:${run.charRange[1]}:${rIdx}`,
            },
            mergedRange,
          ),
        );
      }
      continue;
    }

    flushCapsules();
    if (node.kind === "mark") {
      segments.push({
        kind: "mark",
        key: `${keyPrefix}:mark:${i}`,
        marks: node.marks,
        charRange: node.charRange,
        children: projectBlockInlines(node.children, lookups, `${keyPrefix}:m${i}`, mergedRange),
      });
    } else if (node.kind === "link") {
      segments.push({
        kind: "link",
        key: `${keyPrefix}:link:${i}`,
        targetSectionId: node.targetSectionId,
        targetAnchorId: node.targetAnchorId,
        isFootnoteRef: node.isFootnoteRef,
        charRange: node.charRange,
        children: projectBlockInlines(node.children, lookups, `${keyPrefix}:l${i}`, mergedRange),
      });
    } else if (node.kind === "lineBreak") {
      segments.push({
        kind: "lineBreak",
        key: `${keyPrefix}:br:${i}`,
        charOffset: node.charOffset,
      });
    } else if (node.kind === "inlineImage") {
      segments.push({
        kind: "inlineImage",
        key: `${keyPrefix}:img:${i}`,
        src: node.src,
        alt: node.alt,
        width: node.width,
        height: node.height,
        charOffset: node.charOffset,
      });
    }
  }

  flushCapsules();
  return segments;
}

/**
 * 竖排模式下识别连续 2 位半角数字或 `!!`/`!?`/`?!` 标点组合以启用纵中横。
 */
export function splitTextForAutoTcy(text: string): Array<{ text: string; tcy: boolean }> {
  const result: Array<{ text: string; tcy: boolean }> = [];
  const pattern = /(?<![0-9A-Za-z])[0-9]{2}(?![0-9A-Za-z])|[!?]{2}/g;
  let lastIndex = 0;
  let match: RegExpExecArray | null;
  while ((match = pattern.exec(text)) !== null) {
    if (match.index > lastIndex) {
      result.push({ text: text.slice(lastIndex, match.index), tcy: false });
    }
    result.push({ text: match[0], tcy: true });
    lastIndex = match.index + match[0].length;
  }
  if (lastIndex < text.length) {
    result.push({ text: text.slice(lastIndex), tcy: false });
  }
  return result.length ? result : [{ text, tcy: false }];
}

/**
 * 按设计文档 5.1 节计算分页模式预取字符区间：当前页前后各 2 页，跨章时延伸至相邻章节起止 2 页。
 */
export function computeCrossSectionPrefetchRange(
  sections: RichSectionNode[],
  sectionIndex: number,
  currentPages: PageSlice[],
  currentPageIndex: number,
  paginationIndex: BookPaginationIndex,
  fallbackCharsPerPage = 650,
): [number, number] {
  if (currentPages.length === 0) return [0, 1];
  const loIdx = currentPageIndex - 2;
  const hiIdx = currentPageIndex + 2;

  let start = currentPages[Math.max(0, loIdx)].charRange[0];
  let end = currentPages[Math.min(currentPages.length - 1, hiIdx)].charRange[1];

  if (loIdx < 0 && sectionIndex > 0) {
    const prevSec = sections[sectionIndex - 1];
    const prevMap = paginationIndex.getSectionMap(prevSec.id);
    if (prevMap && prevMap.pages.length > 0) {
      const needFromEnd = Math.min(prevMap.pages.length, Math.abs(loIdx));
      const pIdx = prevMap.pages.length - needFromEnd;
      start = Math.min(start, prevMap.pages[pIdx].charRange[0]);
    } else {
      const estPages = Math.abs(loIdx);
      start = Math.min(start, Math.max(prevSec.charRange[0], prevSec.charRange[1] - estPages * fallbackCharsPerPage));
    }
  }

  if (hiIdx >= currentPages.length && sectionIndex + 1 < sections.length) {
    const nextSec = sections[sectionIndex + 1];
    const nextMap = paginationIndex.getSectionMap(nextSec.id);
    const overflow = hiIdx - (currentPages.length - 1);
    if (nextMap && nextMap.pages.length > 0) {
      const pIdx = Math.min(nextMap.pages.length - 1, overflow - 1);
      end = Math.max(end, nextMap.pages[pIdx].charRange[1]);
    } else {
      end = Math.max(end, Math.min(nextSec.charRange[1], nextSec.charRange[0] + overflow * fallbackCharsPerPage));
    }
  }

  return [start, Math.max(end, start + 1)];
}

export { capsuleRenderBlocks };
