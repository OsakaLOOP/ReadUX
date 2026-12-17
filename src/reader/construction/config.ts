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

export interface ConstructionInflectionVariantEntry {
  id: string;
  form_title?: string;
  syntax_role?: string;
  contextual_usage?: string;
  connection_id?: string;
}

export interface ConstructionStaticEntry {
  sense_display_mode?: "resolved" | "parallel";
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
  inflection_variants?: ConstructionInflectionVariantEntry[];
}

interface CompiledEntriesBundle {
  schema: string;
  catalog_revision: string;
  category_labels: Record<string, string>;
  variant_labels: Record<string, string>;
  clause_relation_labels?: Record<string, string>;
  short_labels?: Record<string, string[]>;
  case_subtypes?: Record<string, string>;
  particle_layer_roles?: Record<string, string>;
  morphology_group_kinds?: Record<string, string>;
  construction_pos_types?: Record<string, string>;
  inflection_form_keys?: Record<string, string>;
  entries: Record<string, ConstructionStaticEntry>;
}

const bundle = compiledEntries as CompiledEntriesBundle;

if (
  bundle.schema !== "readux.construction-entries.v3"
  && bundle.schema !== "readux.construction-entries.v2"
) {
  throw new Error(`构式词条配置版本不匹配：${bundle.schema}`);
}

export const CONSTRUCTION_ENTRIES_SCHEMA = bundle.schema;
export const CONSTRUCTION_CATALOG_REVISION = bundle.catalog_revision;

export function getConstructionEntry(entryId: string): ConstructionStaticEntry | null {
  return bundle.entries[entryId] ?? null;
}

export function getCategoryUserLabel(
  category: ConstructionCategory | string,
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

export function getCaseSubtypeLabel(subtype: string): string {
  return bundle.case_subtypes?.[subtype] ?? "";
}

export function getParticleLayerRoleLabel(role: string): string {
  return bundle.particle_layer_roles?.[role] ?? role;
}

export function getMorphologyGroupKindLabel(groupKind: string): string {
  return bundle.morphology_group_kinds?.[groupKind] ?? "连续活用";
}

export function getConstructionPosLabel(pos: string): string {
  return bundle.construction_pos_types?.[pos] ?? pos;
}

export function getInflectionFormLabel(formKey: string): string {
  return bundle.inflection_form_keys?.[formKey] ?? formKey;
}

export function getPreservedL7ShortLabels(): ReadonlySet<string> {
  return new Set(bundle.short_labels?.preserved_l7 ?? []);
}

export function listAllConstructionEntries(): ConstructionStaticEntry[] {
  return Object.values(bundle.entries);
}
