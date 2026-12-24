import type { ClauseRelationKind, ConstructionCategory } from "../../types/nlp.ts";

export interface ConstructionSenseEntry {
  id: string;
  title: string;
  generic: string;
  contextual_template: string;
  connection?: string;
  examples?: ConstructionExampleEntry[];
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
  reading?: string | null;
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

export interface CompiledEntriesBundle {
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

let bundle: CompiledEntriesBundle = {
  schema: "readux.construction-entries.v3",
  catalog_revision: "",
  category_labels: {},
  variant_labels: {},
  clause_relation_labels: {},
  short_labels: {},
  case_subtypes: {},
  particle_layer_roles: {},
  morphology_group_kinds: {},
  construction_pos_types: {},
  inflection_form_keys: {},
  entries: {},
};
let hydrated = false;

export let CONSTRUCTION_ENTRIES_SCHEMA = bundle.schema;
export let CONSTRUCTION_CATALOG_REVISION = bundle.catalog_revision;

/** 由宿主（Tauri IPC / WASM Worker / 测试预加载）注入 L9 构式词条展示段。 */
export function hydrateConstructionEntries(next: CompiledEntriesBundle): void {
  if (
    next.schema !== "readux.construction-entries.v3"
    && next.schema !== "readux.construction-entries.v2"
  ) {
    throw new Error(`构式词条配置版本不匹配：${next.schema}`);
  }
  bundle = next;
  CONSTRUCTION_ENTRIES_SCHEMA = next.schema;
  CONSTRUCTION_CATALOG_REVISION = next.catalog_revision;
  hydrated = true;
}

export function isConstructionEntriesHydrated(): boolean {
  return hydrated;
}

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
