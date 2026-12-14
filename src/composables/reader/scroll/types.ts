// 连续阅读器视图共用的胶囊投影、单元查找命中与文本选择类型定义。

import type { ReaderMorphologyDetail, ReaderMorphologyHit } from "../../../reader/lookupPresentation";
import type { ReaderTextBlock } from "../../../reader/document";
import type { UnitUpdate } from "../../../reader/session";
import type { UnifiedDocument } from "../../../types/nlp";

export interface LookupTarget {
  id: string;
  parent_outer_id: string | null;
  char_range: [number, number];
  surface: string;
  morpheme_ids: string[];
  lexical_core_ids: string[];
  source_formation_ids: string[];
  lookup_forms: { kind: string; form: string; reading: string | null }[];
  reading_evidence: string[];
  decision: string;
  reason: string;
}

export interface LookupGroup {
  outer_targets: LookupTarget[];
  inner_targets: LookupTarget[];
  grammar_targets: {
    char_range: [number, number];
    display_form: string;
    normalized_form: string;
  }[];
  coverage_status: string;
}

export interface UnitLookup {
  sessionId: string;
  generation: number;
  unit: UnitUpdate;
  contextOffset: number;
  group: LookupGroup;
  range: [number, number];
  capsules: { key: string; range: [number, number] }[];
  morphology: ReaderMorphologyHit[];
}

export interface TargetHit {
  key: string;
  unit: UnitLookup;
  target: LookupTarget;
  range: [number, number];
  children: LookupTarget[];
  selectionDocument?: UnifiedDocument;
}

export interface TextPart {
  key: string;
  text: string;
  annotation?: { char_range: [number, number]; reading: string };
  range: [number, number];
  hit: TargetHit | null;
  detail: ReaderMorphologyDetail | null;
  detailRole?: "stem" | "grammar";
  detailRange?: [number, number];
  capsuleKey: string | null;
}

export interface TextCapsule {
  key: string;
  capsuleKey: string | null;
  parts: TextPart[];
  runs: TextRun[];
}

export interface TextRun {
  key: string;
  reading?: string;
  parts: TextPart[];
}

export interface MergeDrag {
  pointerId: number;
  source: HTMLElement;
  block: ReaderTextBlock;
  start: TextPart;
  end: TextPart;
  x: number;
  y: number;
  moved: boolean;
  unit: UnitLookup;
  free: boolean;
  anchor: number;
  focus: number;
}

export interface SelectionDraft {
  start: number;
  end: number;
  surface: string;
  baseForm: string;
  reading: string;
}
