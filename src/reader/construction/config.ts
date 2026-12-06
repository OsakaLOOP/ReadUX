import compiledEntries from "../../../configs/unidic-nlp/constructions/compiled/construction_entries.json" with { type: "json" };
import type { ClauseRelationKind, ConstructionCategory } from "../../types/nlp.ts";

export interface ConstructionSenseEntry {
  id: string;
  title: string;
  generic: string;
  contextual_template: string;
}

export interface ConstructionConnectionEntry {
  id: string;
  text: string;
}

export interface ConstructionExampleEntry {
  ja: string;
  zh: string;
}

export interface ConstructionStaticEntry {
  id: string;
  canonical_form: string;
  function_title: string;
  category_label_override: string | null;
  register: string;
  jlpt: string;
  composition_pattern: string;
  summary: {
    generic: string;
    contextual_template: string;
  };
  senses: ConstructionSenseEntry[];
  connections: ConstructionConnectionEntry[];
  usage_notes: string[];
  contrast_notes: string[];
  examples: ConstructionExampleEntry[];
}

interface CompiledEntriesBundle {
  schema: string;
  catalog_revision: string;
  category_labels: Record<string, string>;
  variant_labels: Record<string, string>;
  clause_relation_labels?: Record<string, string>;
  entries: Record<string, ConstructionStaticEntry>;
}

const bundle = compiledEntries as CompiledEntriesBundle;

if (bundle.schema !== "readux.construction-entries.v2") {
  throw new Error(`构式词条配置版本不匹配：${bundle.schema}`);
}

export const CONSTRUCTION_ENTRIES_SCHEMA = bundle.schema;
export const CONSTRUCTION_CATALOG_REVISION = bundle.catalog_revision;

export function getConstructionEntry(entryId: string): ConstructionStaticEntry | null {
  return bundle.entries[entryId] ?? null;
}

export function getCategoryUserLabel(
  category: ConstructionCategory,
  override?: string | null,
): string {
  if (override) return override;
  return bundle.category_labels[category] ?? "固定构式";
}

export function getVariantLabel(variantId: string): string {
  return bundle.variant_labels[variantId] ?? "";
}

export function getClauseRelationLabel(kind: ClauseRelationKind): string {
  return bundle.clause_relation_labels?.[kind] ?? "从句关系";
}

export function listAllConstructionEntries(): ConstructionStaticEntry[] {
  return Object.values(bundle.entries);
}
