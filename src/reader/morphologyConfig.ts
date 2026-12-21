import type { MorphologyOperator } from "../types/nlp";

export interface OperatorDefinition {
  label: string;
  title: string;
  prototype: string;
  normalized?: string;
  support?: { group: string; bases: string[]; expanded?: string[] };
  connector?: string;
  connector_alternatives?: string[];
}

export interface RuleTreeNode {
  id: string;
  label: string;
  summary?: string;
  input_examples?: string[];
  output?: string;
  children?: RuleTreeNode[];
}

export interface ConnectionPathDefinition {
  id: string;
  group: string;
  label: string;
  steps: string[];
  branch?: string;
  capabilities?: number;
  internal?: boolean;
  examples?: string[];
  connector?: string;
  connector_paths?: string[];
  next?: {
    equals?: Record<string, string[] | undefined>;
    starts_with?: Record<string, string[] | undefined>;
    contains?: Record<string, string[] | undefined>;
  };
}

export interface ConnectionRuleDefinition {
  label: string;
  operators: string[];
  paths: ConnectionPathDefinition[];
}

export interface MorphologyPresentationConfig {
  contraction_label: string;
  phenomena: Array<{ evidence?: string; cform_contains: string[]; label: string }>;
  raw_form_labels: Array<{ prefix: string; label: string }>;
  form_labels: Record<string, string>;
  families: Array<{ prefix: string; label: string }>;
  category_labels: Record<string, string>;
  observed_steps: string[];
  label_aliases: Record<string, string>;
  sentence_compounds: string[];
  sentence_layers: {
    predicate: string[];
    [key: string]: string[];
  };
  [key: string]: unknown;
}

export interface MorphologyFrontendConfig {
  schema: string;
  intrinsic_features?: string[];
  presentation?: Partial<MorphologyPresentationConfig>;
  operators?: Record<string, OperatorDefinition>;
  entity_classes?: Record<string, { label: string; executor: string; summary?: string }>;
  rule_tree?: RuleTreeNode[];
  connection_rules?: Record<string, ConnectionRuleDefinition>;
  connection_types?: Record<string, string[]>;
}

// 保持对象与数组引用恒定，运行期通过 hydrateMorphologyConfig 原地更新，保证所有已有导入方零改动。
export const morphologyPresentation: MorphologyPresentationConfig = {
  contraction_label: "口语缩约",
  phenomena: [],
  raw_form_labels: [],
  form_labels: {},
  families: [],
  category_labels: {},
  observed_steps: [],
  label_aliases: {},
  sentence_compounds: [],
  sentence_layers: { predicate: [] },
};
export const operatorDefinitions: Record<string, OperatorDefinition> = {};
export const morphologyEntityClasses: Record<
  string,
  { label: string; executor: string; summary?: string }
> = {};
export const morphologyRuleTree: RuleTreeNode[] = [];
export const morphologyConnectionRules: Record<string, ConnectionRuleDefinition> = {};
export const morphologyConnectionTypes: Record<string, string[]> = {};

let intrinsicFeatures: string[] = [];
const ruleByOperator = new Map<string, ConnectionRuleDefinition>();
const typeByOperator = new Map<string, string>();

function replaceRecord<T>(target: Record<string, T>, source: Record<string, T> | undefined): void {
  for (const key of Object.keys(target)) {
    delete target[key];
  }
  if (source) {
    Object.assign(target, source);
  }
}

/** 由宿主（Tauri IPC / WASM Worker / 测试预加载）注入 L4 活用前端展示投影。 */
export function hydrateMorphologyConfig(next: MorphologyFrontendConfig): void {
  if (next.schema !== "readux.morphology-config.v1") {
    throw new Error(`活用配置版本不匹配：${next.schema}`);
  }
  intrinsicFeatures = [...(next.intrinsic_features ?? [])];

  for (const key of Object.keys(morphologyPresentation)) {
    delete morphologyPresentation[key];
  }
  Object.assign(morphologyPresentation, {
    contraction_label: "口语缩约",
    phenomena: [],
    raw_form_labels: [],
    form_labels: {},
    families: [],
    category_labels: {},
    observed_steps: [],
    label_aliases: {},
    sentence_compounds: [],
    sentence_layers: { predicate: [] },
    ...(next.presentation ?? {}),
  });

  replaceRecord(operatorDefinitions, next.operators);
  replaceRecord(morphologyEntityClasses, next.entity_classes);
  morphologyRuleTree.splice(0, morphologyRuleTree.length, ...(next.rule_tree ?? []));
  replaceRecord(morphologyConnectionRules, next.connection_rules);
  replaceRecord(morphologyConnectionTypes, next.connection_types);

  ruleByOperator.clear();
  for (const rule of Object.values(morphologyConnectionRules)) {
    for (const kind of rule.operators) {
      ruleByOperator.set(kind, rule);
    }
  }
  typeByOperator.clear();
  for (const [type, kinds] of Object.entries(morphologyConnectionTypes)) {
    for (const kind of kinds) {
      typeByOperator.set(kind, type);
    }
  }
}

export function morphologyRuleForOperator(kind: string) {
  return ruleByOperator.get(kind);
}

export function morphologyConnectionType(kind: string): string {
  return typeByOperator.get(kind) ?? "direct";
}

export function isIntrinsicFeature(kind: string): boolean {
  return intrinsicFeatures.includes(kind);
}

export function morphologyTags(kind: string, cform = "", evidence: string[] = []): string[] {
  const labels = operatorDefinitions[kind]?.support?.group === "contracted"
    ? [morphologyPresentation.contraction_label]
    : [];
  for (const rule of morphologyPresentation.phenomena) {
    const marked = rule.evidence !== undefined && evidence.includes(rule.evidence);
    const observed = rule.cform_contains.some((value) => cform.includes(value));
    if (marked || observed) labels.push(rule.label);
  }
  return [...new Set(labels)];
}

export function configuredPrototype(kind: string): string {
  const entry = operatorDefinitions[kind];
  if (!entry) return "";
  return entry.normalized || entry.prototype;
}

/** 本句原型由分析阶段根据完整 UniDic 字段确定。 */
export function morphologyPrototype(
  operator: Pick<MorphologyOperator, "kind" | "normalized_form">,
): string {
  return operator.normalized_form || configuredPrototype(operator.kind);
}

const INSERTION_USAGE_BY_CONCEPT: Record<string, string> = {
  "grammar.particle.wa": "提示／对比",
  "grammar.particle.mo": "追加／强调",
  "grammar.particle.sae": "极端例示",
  "grammar.particle.koso": "强调特指",
  "grammar.particle.dake": "限定",
  "grammar.particle.made": "终点／扩展",
  "grammar.particle.shika": "排他限定",
  "grammar.particle.sura": "极端举出",
  "grammar.particle.nante": "例示／评价",
  "grammar.particle.nado": "非穷尽列举",
  "grammar.particle.toka": "举例／引述",
};

export function morphologyUsage(
  operator: Pick<MorphologyOperator, "kind" | "concept_id" | "evidence" | "label">,
): string {
  if (operator.kind === "nominalization") {
    if (operator.concept_id === "grammar.nominalization.no") return "准体名词化";
    if (operator.concept_id === "grammar.functional.sa") return "性质名词化";
  }
  if (operator.kind === "sou_modality") {
    if (operator.evidence?.includes("judgement_usage:appearance")) return "样态";
    if (operator.evidence?.includes("judgement_usage:hearsay")) return "传闻";
  }
  if (operator.kind === "insertion" && INSERTION_USAGE_BY_CONCEPT[operator.concept_id]) {
    return INSERTION_USAGE_BY_CONCEPT[operator.concept_id];
  }
  if (operator.kind === "passive_potential" && operator.evidence?.some((item) => item.startsWith("sys1:"))) {
    return operator.label;
  }
  return operatorDefinitions[operator.kind]?.title || operator.label || "活用";
}

export function morphologyFormLabel(rawForm = "", stateForm = "", fallback = "无活用"): string {
  return morphologyPresentation.raw_form_labels.find(({ prefix }) => rawForm.trim().startsWith(prefix))?.label
    || (rawForm.startsWith("意向形") ? "意向形" : "")
    || (morphologyPresentation.form_labels as Record<string, string>)[stateForm]
    || fallback;
}

export function morphologyCategoryLabel(category: string): string {
  return ({
    動詞: "动词",
    形容詞: "イ形容词",
    形状詞: "ナ形容词",
    名詞: "名词",
    代名詞: "代词",
    副詞: "副词",
    助詞: "助词",
    助動詞: "助动词",
    文語用言: "文言用言",
  } as Record<string, string>)[category] || category;
}
