import { grammarMorphemeLookup } from "../grammar/particleEntries";
import { capsulesForParts, type LookupGroup, type LookupTarget } from "../reader/capsuleProjection";
import { compileReaderDocumentAsync, type ReaderDocument, type ReaderTextBlock } from "../reader/document";
import type { LibraryBook, LibraryBookSummary } from "../reader/library";
import {
  readerCapsuleRanges,
  readerMorphologyHits,
  readerRubyAnnotations,
  type ReaderMorphologyDetail,
  type ReaderMorphologyHit,
} from "../reader/lookupPresentation";
import type { DocumentPlan, DocumentUpdate, PreparedAnnotation, UnitUpdate } from "../reader/session";
import {
  buildL7CorpusIndex,
  sliceParagraphL7,
  type CharRange,
  type L7CorpusIndex,
  type ParagraphL7Slice,
} from "../reader/syntax";
import { isWebWasmMode } from "../services/runtime";
import { nlpRequest } from "../services/nlp";
import { readerRequest } from "../services/reader";
import { staticNlpRequest } from "../services/staticAnalysis";
import { staticCatalog, staticReaderRequest } from "../services/staticLibrary";
import type { UnifiedDocument } from "../types/nlp";

export const INSPECTOR_MAX_UNITS = 10;

export interface UnitLookup {
  sessionId: string;
  generation: number;
  unit: UnitUpdate;
  contextOffset: number;
  group: LookupGroup;
  range: CharRange;
  capsules: { key: string; range: CharRange }[];
  morphology: ReaderMorphologyHit[];
}

export interface TargetHit {
  key: string;
  unit: UnitLookup;
  target: LookupTarget;
  range: CharRange;
  children: LookupTarget[];
  selectionDocument?: UnifiedDocument;
}

export interface TextPart {
  key: string;
  text: string;
  annotation?: { char_range: CharRange; reading: string };
  range: CharRange;
  hit: TargetHit | null;
  detail: ReaderMorphologyDetail | null;
  detailRole?: "stem" | "grammar";
  detailRange?: CharRange;
  capsuleKey: string | null;
}

export interface TextCapsule {
  key: string;
  capsuleKey: string | null;
  parts: TextPart[];
  runs: { key: string; reading?: string; parts: TextPart[] }[];
}

export interface RenderParagraph {
  block: ReaderTextBlock;
  unitIndex: number;
  startsUnit: boolean;
  capsules: TextCapsule[];
  l7Slice: ParagraphL7Slice;
}

export type ParagraphVm = RenderParagraph;

export function builtinParticle(hit: TargetHit) {
  const morpheme = hit.unit.unit.document?.morphemes.find(
    (item) =>
      hit.target.morpheme_ids.includes(item.id)
      && ["助詞", "助動詞"].includes(item.pos[0] ?? "")
      && item.surface === hit.target.surface,
  );
  return morpheme ? grammarMorphemeLookup(morpheme, hit.unit.unit.document ?? undefined) : null;
}

export function hitsForBlock(block: ReaderTextBlock, lookups: UnitLookup[]): TargetHit[] {
  const hits: TargetHit[] = [];
  for (const lookup of lookups) {
    for (const target of lookup.group.outer_targets) {
      const range: CharRange = [
        target.char_range[0] + lookup.contextOffset,
        target.char_range[1] + lookup.contextOffset,
      ];
      if (range[1] <= block.charRange[0] || range[0] >= block.charRange[1]) continue;
      if (range[0] < lookup.range[0] || range[0] >= lookup.range[1]) continue;
      const children = lookup.group.inner_targets
        .filter((child) => child.parent_outer_id === target.id)
        .map((child) => ({
          ...child,
          char_range: [
            child.char_range[0] + lookup.contextOffset,
            child.char_range[1] + lookup.contextOffset,
          ] as CharRange,
        }));
      hits.push({
        key: `${lookup.unit.unit_id}:${target.id}`,
        unit: lookup,
        target,
        range,
        children,
      });
    }
    for (const grammar of lookup.group.grammar_targets) {
      const range: CharRange = [
        grammar.char_range[0] + lookup.contextOffset,
        grammar.char_range[1] + lookup.contextOffset,
      ];
      if (range[1] <= block.charRange[0] || range[0] >= block.charRange[1]) continue;
      if (range[0] < lookup.range[0] || range[0] >= lookup.range[1]) continue;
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
      hits.push({
        key: `${lookup.unit.unit_id}:${target.id}`,
        unit: lookup,
        target,
        range,
        children: [],
      });
    }
  }
  return hits.sort((a, b) => a.range[0] - b.range[0] || b.range[1] - a.range[1]);
}

export function projectBlockCapsules(
  block: ReaderTextBlock,
  lookups: UnitLookup[],
  preparedAnnotations: PreparedAnnotation[],
  preparedCharacters: string[],
): TextCapsule[] {
  const hits = hitsForBlock(block, lookups);
  const details = lookups
    .flatMap((lookup) => lookup.morphology.map((hit) => ({ ...hit, lookup })))
    .filter((item) => item.range[0] < block.charRange[1] && item.range[1] > block.charRange[0])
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
    .filter((item): item is typeof item & { hit: TargetHit } => Boolean(item.hit))
    .sort((a, b) => (a.range[1] - a.range[0]) - (b.range[1] - b.range[0]));

  const boundaries = new Set<number>([block.charRange[0], block.charRange[1]]);
  const capsules = lookups
    .flatMap((lookup) => lookup.capsules)
    .filter((c) => c.range[0] < block.charRange[1] && c.range[1] > block.charRange[0]);
  const componentRanges = hits.flatMap((outer) => outer.children.map((child) => ({ range: child.char_range })));

  for (const item of [...hits, ...componentRanges, ...details, ...capsules]) {
    if (item.range[0] >= block.charRange[1] || item.range[1] <= block.charRange[0]) continue;
    boundaries.add(Math.max(block.charRange[0], item.range[0]));
    boundaries.add(Math.min(block.charRange[1], item.range[1]));
  }
  const validations = lookups.flatMap((lookup) =>
    (lookup.unit.document?.ruby_validations ?? []).map((validation) => ({
      ...validation,
      char_range: [
        validation.char_range[0] + lookup.contextOffset,
        validation.char_range[1] + lookup.contextOffset,
      ] as CharRange,
      candidate_char_range: [
        validation.candidate_char_range[0] + lookup.contextOffset,
        validation.candidate_char_range[1] + lookup.contextOffset,
      ] as CharRange,
    })),
  );
  const annotations = readerRubyAnnotations(preparedAnnotations, validations).filter(
    (ann) => ann.char_range[0] >= block.charRange[0] && ann.char_range[1] <= block.charRange[1],
  );
  for (const ann of annotations) {
    boundaries.add(ann.char_range[0]);
    boundaries.add(ann.char_range[1]);
  }

  const points = [...boundaries].sort((a, b) => a - b);
  const parts: TextPart[] = points
    .slice(0, -1)
    .map((start, idx) => {
      const end = points[idx + 1];
      const detail = details.find((c) => c.range[0] <= start && end <= c.range[1]);
      const candidateHit =
        detail?.hit
        ?? hits.find((c) => c.range[0] <= start && end <= c.range[1])
        ?? null;
      const hit =
        candidateHit?.target.decision === "grammar" && !detail && !builtinParticle(candidateHit)
          ? null
          : candidateHit;
      const annotation = annotations.find((a) => a.char_range[0] <= start && end <= a.char_range[1]);
      const capsule = capsules.find((c) => c.range[0] <= start && end <= c.range[1]);
      return {
        key: `${block.id}:${start}`,
        text: preparedCharacters.slice(start, end).join(""),
        annotation,
        range: [start, end] as CharRange,
        hit,
        detail: detail?.detail ?? null,
        detailRole: detail?.role,
        detailRange: detail?.range,
        capsuleKey: capsule?.key ?? null,
      };
    })
    .filter((part) => part.text.length > 0);

  return capsulesForParts(parts);
}

export function buildInspectorParagraphs(
  readerDoc: ReaderDocument,
  corpus: L7CorpusIndex,
  unitLookups: UnitLookup[],
  preparedAnnotations: PreparedAnnotation[],
  preparedCharacters: string[],
): RenderParagraph[] {
  const endOffset = corpus.endOffset;
  const textBlocks = readerDoc.blocks.filter(
    (b): b is ReaderTextBlock => b.kind !== "image" && b.charRange[0] < endOffset,
  );
  let lastUnit = -1;
  return textBlocks.map((block) => {
    const clippedBlock: ReaderTextBlock = block.charRange[1] > endOffset
      ? { ...block, charRange: [block.charRange[0], endOffset] }
      : block;
    const unitIndex = Math.max(
      0,
      corpus.units.findIndex(
        (u) => clippedBlock.charRange[0] >= u.anchorRange[0] && clippedBlock.charRange[0] < u.anchorRange[1],
      ),
    );
    const startsUnit = unitIndex !== lastUnit;
    lastUnit = unitIndex;
    return {
      block: clippedBlock,
      unitIndex,
      startsUnit,
      capsules: projectBlockCapsules(clippedBlock, unitLookups, preparedAnnotations, preparedCharacters),
      l7Slice: sliceParagraphL7(corpus, clippedBlock.charRange),
    };
  });
}

export interface InspectorLoadedSession {
  book: LibraryBook;
  readerDoc: ReaderDocument;
  plan: DocumentPlan;
  sessionId: string;
  unitLookups: UnitLookup[];
  corpus: L7CorpusIndex;
}

export async function loadInspectorBook(paramBookId: string | null): Promise<InspectorLoadedSession> {
  let openedBook: LibraryBook;
  let compiled: ReaderDocument;
  let openedSession: { plan: DocumentPlan; update: DocumentUpdate };

  if (isWebWasmMode) {
    const lib = await readerRequest<{ books: LibraryBookSummary[] }>("reader_library");
    const targetBook = (paramBookId ? lib.books.find((b) => b.id === paramBookId) : null) ?? lib.books[0];
    if (!targetBook) throw new Error("浏览器本地书库为空，请先在主应用导入 EPUB 或 Markdown");
    openedBook = await readerRequest<LibraryBook>("reader_open_book", { id: targetBook.id });
    compiled = await compileReaderDocumentAsync(openedBook.markdown);
    openedSession = await nlpRequest<{ plan: DocumentPlan; update: DocumentUpdate }>({
      command: "open_document",
      document_id: openedBook.id,
      text: compiled.analysisText,
      policy: "auto",
      initial_offset: 0,
    });
  } else {
    const catalog = await staticCatalog();
    const targetBook = (paramBookId ? catalog.books.find((b) => b.id === paramBookId) : null) ?? catalog.books[0];
    if (!targetBook) throw new Error("静态书库 catalog.json 中没有已发布书籍");
    openedBook = await staticReaderRequest("reader_open_book", { id: targetBook.id }) as LibraryBook;
    compiled = await compileReaderDocumentAsync(openedBook.markdown);
    openedSession = await staticNlpRequest({
      command: "open_document",
      document_id: openedBook.id,
      initial_offset: 0,
    }) as { plan: DocumentPlan; update: DocumentUpdate };
  }

  const sessionId = openedSession.update.session_id;
  const firstUnits = openedSession.plan.units.slice(0, INSPECTOR_MAX_UNITS);
  if (!firstUnits.length) throw new Error("文档计划中无可用分析单元");
  const endOffset = firstUnits[firstUnits.length - 1].anchor.char_range[1];

  const rangeUpdate = await (isWebWasmMode
    ? nlpRequest<DocumentUpdate>({
        command: "request_range",
        session_id: sessionId,
        range: [0, endOffset],
      })
    : staticNlpRequest({
        command: "request_range",
        session_id: sessionId,
        range: [0, endOffset],
      })) as DocumentUpdate;

  const updateById = new Map(rangeUpdate.changes.map((u) => [u.unit_id, u]));
  const loadedEntries = firstUnits
    .map((uPlan) => ({ plan: uPlan, update: updateById.get(uPlan.id) }))
    .filter((entry): entry is { plan: (typeof firstUnits)[number]; update: UnitUpdate } =>
      Boolean(entry.update?.document),
    );

  const unitLookups: UnitLookup[] = loadedEntries.map(({ plan: uPlan, update }) => {
    const doc = update.document!;
    const group = update.lookup as LookupGroup;
    const offset = uPlan.context_range[0];
    const localStart = Math.max(0, uPlan.anchor.char_range[0] - offset);
    const localEnd = Math.min(doc.characters, uPlan.anchor.char_range[1] - offset);
    const toGlobal = (r: CharRange): CharRange => [r[0] + offset, r[1] + offset];
    return {
      sessionId,
      generation: 1,
      unit: update,
      contextOffset: offset,
      range: uPlan.anchor.char_range,
      capsules: readerCapsuleRanges(group.outer_targets, doc)
        .filter((c) => c.range[0] >= localStart && c.range[1] <= localEnd)
        .map((c) => ({ key: `${update.unit_id}:${c.id}`, range: toGlobal(c.range) })),
      morphology: readerMorphologyHits(
        [
          ...group.inner_targets.filter((t) => t.decision === "queryable"),
          ...group.outer_targets,
        ],
        doc,
      )
        .filter((h) => h.range[0] >= localStart && h.range[1] <= localEnd)
        .map((h) => ({ ...h, range: toGlobal(h.range) })),
    };
  });

  const corpus = buildL7CorpusIndex(openedSession.plan.prepared.text, loadedEntries);
  return { book: openedBook, readerDoc: compiled, plan: openedSession.plan, sessionId, unitLookups, corpus };
}
