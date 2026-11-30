import type { UnifiedDocument } from '../types/nlp';

export interface AnalysisUnit {
  id: string;
  anchor: { document_id: string; text_version: string; char_range: [number, number]; text_sha256: string };
  context_range: [number, number]; source_range: [number, number];
}
export interface DocumentPlan {
  schema: string; id: string; text_version: string;
  prepared: { text: string; annotations: UnifiedDocument['author_ruby']; mapping: UnifiedDocument['preparation'] };
  routing: UnifiedDocument['routing']; units: AnalysisUnit[];
}
export interface UnitUpdate {
  unit_id: string; stage: 'pending' | 'processing' | 'complete' | 'failed';
  analysis_complete: boolean;
  analysis_runs: number; cache_reads: number;
  artifact_revision: number; document: UnifiedDocument | null;
  lookup: unknown | null;
  cache_hit: boolean;
  providers: { id: string; status: string; error?: string; cache_hit?: boolean }[];
  timing: { elapsed_ms: number; generated_ms: number; stages: { stage: string; elapsed_ms: number }[]; cache_hit: boolean } | null;
  error: string | null;
}
export interface DocumentUpdate {
  schema: string; session_id: string; document_id: string; text_version: string; generation: number;
  base_revision: number | null; revision: number; snapshot: boolean; paused: boolean;
  progress: { total: number; basic: number; complete: number; failed: number; pending: number;
    analysis: { complete: number; total: number }; cache: { complete: number; total: number } };
  changes: UnitUpdate[];
}
export interface DocumentSession {
  plan: DocumentPlan; session_id: string; text_version: string; generation: number; revision: number;
  paused: boolean; progress: DocumentUpdate['progress']; units: Record<string, UnitUpdate>;
}

export function matchesSessionGeneration(
  session: Pick<DocumentSession, 'session_id' | 'generation'>,
  sessionId: string,
  generation: number,
) {
  return session.session_id === sessionId && session.generation === generation;
}

export function isSessionGenerationError(error: unknown): boolean {
  return (error instanceof Error ? error.message : String(error)) === '文档任务代次已改变，请同步会话';
}

export type DocumentControlCommand = 'request_range' | 'continue_document' | 'cancel_document' | 'retry_document';

export function documentControlRequest(session: DocumentSession, command: DocumentControlCommand, payload: Record<string, unknown> = {}) {
  return { command, ...payload, session_id: session.session_id, text_version: session.text_version,
    generation: session.generation,
    ...(command === 'request_range' || command === 'continue_document' ? { after_revision: session.revision } : {}) };
}

export function openSession(plan: DocumentPlan, update: DocumentUpdate): DocumentSession {
  return { plan, session_id: update.session_id, text_version: update.text_version, generation: update.generation,
    revision: update.revision, paused: update.paused, progress: update.progress,
    units: Object.fromEntries(update.changes.map(unit => [unit.unit_id, unit])) };
}

/** 返回 null 时请求完整快照；迟到响应保持现有对象。 */
export function mergeSession(state: DocumentSession, update: DocumentUpdate): DocumentSession | null {
  if (update.session_id !== state.session_id || update.text_version !== state.text_version || update.generation < state.generation) return state;
  if (update.revision < state.revision) return state;
  if (!update.snapshot && (update.generation !== state.generation || update.base_revision === null || update.base_revision > state.revision)) return null;
  if (update.revision === state.revision && update.generation === state.generation) return state;
  const nextUnits: Record<string, UnitUpdate> = update.snapshot ? {} : { ...state.units };
  for (const unit of update.changes) {
    const prev = state.units[unit.unit_id];
    const sameArtifact =
      unit.stage === 'complete'
      && prev?.stage === 'complete'
      && prev.artifact_revision === unit.artifact_revision;
    if (sameArtifact && !unit.document && prev.document) {
      nextUnits[unit.unit_id] = { ...unit, document: prev.document, lookup: unit.lookup ?? prev.lookup };
    } else if (sameArtifact && unit.document && !unit.lookup && prev.lookup) {
      nextUnits[unit.unit_id] = { ...unit, lookup: prev.lookup };
    } else {
      nextUnits[unit.unit_id] = unit;
    }
  }
  return { ...state, generation: update.generation, revision: update.revision, paused: update.paused, progress: update.progress,
    units: nextUnits };
}

/** 将同一帧内到达的多个有序会话增量合并为单次状态提交，减少 Vue 响应式重算。 */
export function mergeSessionBatch(state: DocumentSession, updates: readonly DocumentUpdate[]): DocumentSession | null {
  let current = state;
  for (const update of updates) {
    const next = mergeSession(current, update);
    if (!next) return null;
    current = next;
  }
  return current;
}
