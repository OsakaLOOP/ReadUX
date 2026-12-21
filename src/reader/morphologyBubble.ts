import { configuredPrototype, isIntrinsicFeature, morphologyCategoryLabel, morphologyConnectionRules, morphologyConnectionType, morphologyFormLabel, morphologyPresentation, morphologyPrototype, morphologyRuleForOperator, morphologyTags, morphologyUsage, operatorDefinitions, type ConnectionPathDefinition } from "./morphologyConfig.ts";
import type { ParticleResource } from "../grammar/particleEntries.ts";
import type { MorphologyChain, MorphologyOperator, MorphologyState, UnifiedDocument } from "../types/nlp";
import { adverbChainAt, adverbStemLabel } from "./adverbCapabilities.ts";
import { getConstructionEntry } from "./construction/config.ts";
import type { MorphologyGroupExplanation } from "../types/nlp";

export interface MorphologyEntryContent {
  headword: string;
  identity: string;
  conjugation: string;
  usage: string;
  transition: string;
  summary: string;
  examples: { ja: string; zh: string }[];
}
export interface ConnectionPathView {
  id: string;
  label: string;
  condition: string;
  matched: boolean;
  actual?: string;
  examples?: string[];
}
export interface ConnectionGroupView { id: string; label: string; paths: ConnectionPathView[] }

const CONNECTION_GROUP_ORDER = [
  "动词／助动词",
  "イ形容词",
  "ナ形容词",
  "名词",
  "副词",
  "文言用言",
];

function connectionGroupOrderIndex(label: string): number {
  const exact = CONNECTION_GROUP_ORDER.indexOf(label);
  if (exact !== -1) return exact;
  if (/^(?:动词|動詞)/.test(label)) return 0;
  if (/い形容|イ形容/.test(label)) return 1;
  if (/な形容|ナ形容|形状詞|形容動詞/.test(label)) return 2;
  if (/名词|名詞|体言|代词|代名詞/.test(label)) return 3;
  if (/副词|副詞/.test(label)) return 4;
  if (/文言|古典/.test(label)) return 5;
  return 6;
}

/** 去重同组等价路径，并将同一分支下路径集合完全一致的词性分组合并为单张卡片。 */
export function mergeConnectionGroups(groups: ConnectionGroupView[], branchId: string): ConnectionGroupView[] {
  const dedupedGroups = groups
    .map((group) => {
      const seen = new Map<string, ConnectionPathView>();
      for (const path of group.paths) {
        const exKey = path.examples?.join("\0") ?? "";
        const key = `${path.label}\0${path.condition}\0${exKey}`;
        const existing = seen.get(key);
        if (!existing) {
          seen.set(key, { ...path });
        } else {
          if (path.matched && !existing.matched) {
            existing.id = path.id;
          }
          existing.matched = existing.matched || path.matched;
          if (!existing.actual && path.actual) {
            existing.actual = path.actual;
          }
        }
      }
      return { ...group, paths: [...seen.values()] };
    })
    .sort((a, b) => connectionGroupOrderIndex(a.label) - connectionGroupOrderIndex(b.label));

  const buckets = new Map<string, ConnectionGroupView[]>();
  for (const group of dedupedGroups) {
    const signature = group.paths.map((path) => `${path.label}\0${path.condition}\0${path.examples?.join("\0") ?? ""}`).join("\n");
    const list = buckets.get(signature);
    if (list) list.push(group);
    else buckets.set(signature, [group]);
  }

  return [...buckets.values()].map((bucket) => {
    if (bucket.length === 1) return bucket[0];
    const mergedLabel = bucket.map((group) => group.label).join("・");
    const mergedPaths = bucket[0].paths.map((template, index) => {
      const candidates = bucket.map((group) => group.paths[index]);
      const matchedCandidate = candidates.find((item) => item.matched);
      return {
        id: matchedCandidate?.id ?? template.id,
        label: template.label,
        condition: template.condition,
        matched: candidates.some((item) => item.matched),
        actual: candidates.find((item) => item.matched && item.actual)?.actual
          ?? candidates.find((item) => item.actual)?.actual,
        ...(template.examples?.length ? { examples: template.examples } : {}),
      };
    });
    return {
      id: `${branchId}:${mergedLabel}`,
      label: mergedLabel,
      paths: mergedPaths,
    };
  });
}
export interface SentenceChainPart {
  id: string;
  range?: [number, number];
  surface: string;
  caption: string;
  label?: string;
  form: string;
  breakBefore: boolean;
  relation: string;
  inserted: boolean;
  selected: boolean;
  unit: string;
  groupId?: string;
  groupEntryId?: string;
  groupLabel?: string;
  groupSurface?: string;
  groupRange?: [number, number];
  groupIsStart?: boolean;
}
export interface SentenceRowGroupView {
  id: string;
  entryId: string;
  rowLabel: string;
  surface: string;
  range: [number, number];
  operatorIds: string[];
  functionTitle: string;
  canonicalForm: string;
  summaryText: string;
  active: boolean;
}
export interface ConnectionDiagram {
  id: string;
  target: string | null;
  targetNodeId?: string;
  predecessor?: { id: string; surface: string };
  status: string;
  diagnostics: string[];
  branches: { id: string; nodeId?: string; mergeId?: string; label: string; matched: boolean; groups: ConnectionGroupView[] }[];
  sentence: SentenceChainPart[];
  morphologyGroups?: SentenceRowGroupView[];
}
function sentenceNodeId(part: SentenceChainPart) {
  return part.range ? `sentence:${part.range[0]}:${part.range[1]}` : part.id;
}

export interface MorphologyExplanationItem {
  explanation_id?: string;
  concept_id: string;
  title?: string;
  compact_summary?: string;
  function_summary?: string;
  connection?: string;
  formation?: string;
  usage_notes?: string[];
  examples?: string[];
  body_blocks?: Array<{ kind: string; label?: string | null; text: string }>;
}

const explanationByConcept = new Map<string, MorphologyExplanationItem>();
let auxiliaries: ParticleResource = { entries: [] };
let particles: ParticleResource = { entries: [] };

/** 由宿主注入活用气泡所需的语法讲解与内置词条映射。 */
export function hydrateMorphologyBubble(
  explanationsList: MorphologyExplanationItem[] | undefined,
  auxiliariesResource: ParticleResource | undefined,
  particlesResource: ParticleResource | undefined,
): void {
  explanationByConcept.clear();
  for (const item of explanationsList ?? []) {
    if (item?.concept_id) {
      explanationByConcept.set(item.concept_id, item);
    }
  }
  auxiliaries = auxiliariesResource ?? { entries: [] };
  particles = particlesResource ?? { entries: [] };
}

function formLabel(state: MorphologyState | undefined, kind = "", evidence: string[] = [], rawForm = "") {
  const observed = rawForm || state?.conjugation_form || "";
  const form = morphologyFormLabel(observed, state?.form);
  const phenomena = morphologyTags(kind, observed, evidence).filter((tag) => tag !== "插入语");
  return [form, ...phenomena].join(" · ");
}

/** 每个元素采用自身词形的活用信息，复合接续规则分别读取各成员。 */
function elementForm(document: UnifiedDocument, index: number, state?: MorphologyState, kind = "", evidence: string[] = []) {
  const token = document.morphemes[index];
  if (!token) return formLabel(state, kind, evidence);
  if (kind === "desire_ge" || kind === "ge_appearance"
    || token.pos?.[0] === "接尾辞" && token.pos?.[1] === "形状詞的") return "词干";
  if (kind === "adverbial_ni" || kind === "copula_de") {
    const source = document.source.tokens.find((item) => item.index === token.source_index);
    const rawForm = source?.fields.find((field) => field.name === "cForm")?.value || "";
    return formLabel(state, kind, evidence, rawForm || "");
  }
  const source = document.source.tokens.find((item) => item.index === token.source_index);
  const rawForm = evidence.includes("unidic_recovery:desire_stem") || state?.conjugation_form === "語幹-一般"
    ? (state?.conjugation_form || "")
    : (source?.fields.find((field) => field.name === "cForm")?.value || "");
  const inflecting = ["動詞", "形容詞", "助動詞"].includes(token.pos?.[0] ?? "")
    || token.pos?.[0] === "接尾辞" && ["動詞的", "形容詞的"].includes(token.pos?.[1] ?? "")
    || state?.conjugation_form === "語幹-一般";
  if (!inflecting) {
    const chain = adverbChainAt(document, index);
    if (token.pos?.[0] === "副詞" && chain) return adverbStemLabel(chain);
    return token.pos?.[0] === "形状詞" || token.pos?.[1] === "助動詞語幹" ? "词干" : "无活用";
  }
  return formLabel(state, kind, evidence, rawForm);
}

/** 复用推导步骤提供的局部变化，保留最后一组箭头。 */
export function morphologyLocalTransition(description: string, lexical = false) {
  const start = description.lastIndexOf("（");
  const local = start >= 0 && description.endsWith("）")
    ? lexical ? description.slice(0, start) : description.slice(start + 1, -1) : description;
  return local.includes("→") ? local.split("→").map((part) => part.trim()).join(" → ") : "";
}

/** 优先从路径声明与后接表面形识别 て／で 分支，不再依赖 steps 末项文本。 */
function teBranchForPath(path: ConnectionPathDefinition | undefined): "て" | "で" | "" {
  if (!path) return "";
  if (path.branch === "て" || path.branch === "で") return path.branch;
  const nextSurfaces = [
    ...(path.next?.equals?.surface ?? []),
    ...(path.next?.starts_with?.surface ?? []),
  ];
  if (nextSurfaces.some((surface) => surface === "で" || surface.startsWith("じゃ"))) return "で";
  if (nextSurfaces.some((surface) => surface === "て" || surface.startsWith("ちゃ"))) return "て";
  const tail = path.steps[path.steps.length - 1];
  return tail === "て" || tail === "で" ? tail : "";
}

/** 缩约形式保留连接器与补助本体，并沿命中路径恢复清浊形式。 */
function contractionForm(operator: MorphologyOperator) {
  if (operatorDefinitions[operator.kind]?.support?.group !== "contracted") return "";
  const connection = operator.connection;
  const path = connection && morphologyConnectionRules[connection.rule as keyof typeof morphologyConnectionRules]?.paths
    .find((path) => connection.matched_paths.includes(path.id));
  const prototype = configuredPrototype(operator.kind);
  return teBranchForPath(path ?? undefined) === "で" ? prototype.replace(/^て/u, "で") : prototype;
}

export function morphologyEntry(operator: MorphologyOperator, document: UnifiedDocument, transition = "", fullTransition = false): MorphologyEntryContent {
  const definition = operatorDefinitions[operator.kind];
  const token = document.morphemes?.[operator.source_morpheme_range?.[0]];
  const prototype = morphologyPrototype(operator);
  const support = definition?.support;
  const headword = support?.expanded?.[0] ?? (support?.group === "te" || support?.group === "contracted"
    ? prototype.replace(/^(?:て|で)/u, "") : support && ["enumerative", "volitional", "nominal_change"].includes(support.group)
      ? support.bases[0] : prototype);
  const explanation = explanationByConcept.get(operator.concept_id);
  const usage = morphologyUsage(operator);
  const usageSummary = operator.kind === "sou_modality" ? (explanation?.body_blocks ?? [])
    .find((block) => block.kind === "definition_list" && block.label === usage)?.text : undefined;
  const builtin = auxiliaries.entries.find((entry) => entry.headword === headword);
  const particleSubtype = token?.pos?.[1];
  const builtinParticle = (token?.pos?.[0] === "助詞" || operator.executor === "insertion")
    ? particles.entries.find((entry) =>
        entry.headword === headword
        && (!particleSubtype || entry.senses.some((sense) => sense.subtype === particleSubtype)))
      ?? particles.entries.find((entry) => entry.headword === headword)
    : undefined;
  const pairs = (explanation?.body_blocks ?? []).filter((block) => block.kind === "example_pair")
    .map((block) => ({ ja: block.label ?? "", zh: block.text }));
  const examples = pairs.length ? pairs : builtin?.senses[0]?.examples ?? builtinParticle?.senses[0]?.examples
    ?? (explanation?.examples ?? []).map((ja) => ({ ja, zh: "" }));
  const particle = token?.pos?.[0] === "助詞";
  const expanded = contractionForm(operator);
  const structure = morphologyConnectionType(operator.kind);
  const classicalNominal = operator.evidence.some((evidence) =>
    evidence.startsWith("classical_paradigm:ナリ活用") || evidence.startsWith("classical_paradigm:タリ活用"));
  const identity = support ? token?.pos?.[0] === "形容詞" ? "补助形容词"
    : token?.pos?.[0] === "名詞" ? "补助表达" : "补助动词"
    : operator.executor === "adverbial_predicate" ? particle ? "状态修饰助词" : "サ变接续"
    : operator.executor === "insertion" ? "插入成分"
    : structure === "predicate" ? "谓语构式"
    : operator.kind === "desire_ge" ? "复合语法形式"
    : structure === "sequence" && operator.source_morpheme_range[1] - operator.source_morpheme_range[0] > 1 ? "复合语法形式"
    : operator.executor === "classical_conjugation" ? operator.kind === "classical_adjective"
      ? classicalNominal ? "文言形容动词" : "文言形容词" : "文言助动词"
    : operator.kind === "adverbial_ni" || operator.kind === "copula_de" ? "助动词"
    : operator.kind === "sou_modality" && token?.pos?.[0] === "名詞" && token?.pos?.[1] === "助動詞語幹" ? "助动词"
    : operator.kind === "nominalization" && operator.concept_id === "grammar.functional.sa" ? "接尾辞"
    : particle ? ({ 接続助詞: "接续助词", 準体助詞: "准体助词", 終助詞: "终助词",
      格助詞: "格助词", 副助詞: "副助词", 係助詞: "提示助词" } as Record<string, string>)[token?.pos?.[1] ?? ""] || "助词"
    : token?.pos?.[0] === "接尾辞" ? "接尾辞" : morphologyCategoryLabel(token?.pos?.[0] ?? "") || "语法成分";
  return {
    headword: headword || token?.surface || operator.normalized_form || "",
    identity,
    conjugation: elementForm(document, operator.source_morpheme_range[1] - 1, operator.state_after, operator.kind, operator.evidence),
    usage,
    transition: fullTransition && transition ? morphologyLocalTransition(transition, true)
      : expanded ? `${expanded} → ${document.morphemes.slice(...operator.source_morpheme_range).map((item) => item.surface).join("")}`
      : morphologyLocalTransition(transition),
    summary: operator.kind === "polite_negative" ? builtin?.senses[0]?.meaning || "礼貌地否定动作或状态。"
      : usageSummary || explanation?.function_summary || builtin?.senses[0]?.meaning || builtinParticle?.senses[0]?.meaning || usage || operator.description,
    examples: examples.slice(0, 2),
  };
}

/** 按实际父子链收集整个谓词家族。 */
function chainFamily(owner: MorphologyChain | undefined, chains: MorphologyChain[]) {
  let root = owner;
  const visited = new Set<string>();
  while (root?.parent_chain_id && !visited.has(root.chain_id)) {
    visited.add(root.chain_id);
    root = chains.find((chain) => chain.chain_id === root!.parent_chain_id) ?? root;
  }
  const family = root ? [root] : [];
  for (let index = 0; index < family.length; index++) {
    family.push(...chains.filter((chain) => chain.parent_chain_id === family[index].chain_id
      && !family.some((included) => included.chain_id === chain.chain_id)));
  }
  return family.sort((a, b) => (a.char_range?.[0] ?? 0) - (b.char_range?.[0] ?? 0));
}

function category(state: MorphologyState | undefined, fallback: string) {
  return state?.category === "文語用言" ? fallback : state?.category ?? fallback;
}

/** 判断词尾承接前项谓语身份；词尾自身的词性单独用于词条说明。 */
const predicateEndings = new Set([
  "copula", "copula_de", "copula_past", "copula_aru", "politeness_desu",
  "darou_modality", "deshou_modality", "nara_condition", "attributive_na", "adverbial_ni",
]);

function predecessorCategory(operator: MorphologyOperator, chain: MorphologyChain, document: UnifiedDocument) {
  if (!predicateEndings.has(operator.kind)) return category(operator.state_before, "動詞");
  const position = chain.operators.findIndex((item) => item.operator_id === operator.operator_id);
  const previous = chain.operators.slice(0, Math.max(0, position)).reverse()
    .find((item) => !predicateEndings.has(item.kind) && item.executor !== "insertion");
  return previous?.state_after?.category
    || document.morphemes[chain.anchor_morpheme]?.pos?.[0]
    || category(operator.state_before, "名詞");
}

function connectionFunction(operator: MorphologyOperator, before: string, surface: string) {
  const kind = operator.kind;
  if (predicateEndings.has(kind)) {
    if (kind === "adverbial_ni") return "连用修饰";
    if (kind === "attributive_na") return "连体修饰";
    if (kind === "nara_condition") return "条件接续";
    if (kind === "darou_modality" || kind === "deshou_modality") return kind === "deshou_modality" ? "推量（敬体）" : "推量（简体）";
    const polite = kind === "politeness_desu" || surface.startsWith("でし");
    const identity = ["名詞", "代名詞"].includes(before) ? "名词谓语"
      : before === "形状詞" ? "ナ形容词谓语" : "谓语";
    const form = kind === "copula_de" ? "连用" : polite ? "敬体" : "简体";
    const past = kind === "copula_past" ? "·过去" : "";
    return `${identity}（${form}${past}）· 判断`;
  }
  return morphologyUsage(operator);
}

/** 节点覆盖原文的互斥分段；多语素规则保持一个接续单元。 */
export function morphologySentenceParts(operator: MorphologyOperator | null, owner: MorphologyChain | undefined, document: UnifiedDocument): SentenceChainPart[] {
  const parts: SentenceChainPart[] = [];
  const family = chainFamily(owner, document.morphology?.chains ?? []);
  for (const chain of family) {
    if (!chain.morpheme_range) continue;
    const operators = (chain.operators ?? []).filter((op) => operatorDefinitions[op.kind]
      && !isIntrinsicFeature(op.kind) && op.char_range);
    // 复合规则拥有完整范围，同一范围仅显示一个语法身份。
    const owners: MorphologyOperator[] = [];
    for (const op of [...operators].sort((a, b) => (b.char_range[1] - b.char_range[0]) - (a.char_range[1] - a.char_range[0]))) {
      if (!owners.some((other) => op.char_range[0] < other.char_range[1] && other.char_range[0] < op.char_range[1])) owners.push(op);
    }
    let index = chain.morpheme_range[0];
    while (index < chain.morpheme_range[1]) {
      const token = document.morphemes?.[index];
      if (!token) { index++; continue; }
      const op = owners.find((item) => item.source_morpheme_range[0] <= index && index < item.source_morpheme_range[1]);
      if (!op) {
        const start = index;
        while (index + 1 < chain.morpheme_range[1] && !owners.some((item) => item.source_morpheme_range[0] <= index + 1 && index + 1 < item.source_morpheme_range[1])) index++;
        const surface = (document.morphemes ?? []).slice(start, index + 1).map((item) => item.surface).join("");
        const next = owners.find((item) => item.source_morpheme_range[0] === index + 1);
        const state = next?.state_before ?? chain.final_state;
        const caption = chain.lookup_form || chain.dictionary_form || token.lemma || "";
        parts.push({ id: `${chain.chain_id}:core:${start}`, surface, caption,
          range: token.char_range && document.morphemes[index].char_range ? [token.char_range[0], document.morphemes[index].char_range[1]] : undefined,
          form: elementForm(document, index, state), breakBefore: false, relation: "", inserted: false,
          selected: false, unit: `${chain.chain_id}:core` });
      } else {
        const definition = operatorDefinitions[op.kind];
        const first = index === op.source_morpheme_range[0];
        const inserted = op.executor === "insertion";
        const combined = inserted || morphologyPresentation.sentence_compounds.includes(op.kind);
        const support = definition?.support;
        const before = predecessorCategory(op, chain, document);
        const entry = morphologyEntry(op, document);
        const multi = op.source_morpheme_range[1] - op.source_morpheme_range[0] > 1;
        const end = combined ? op.source_morpheme_range[1] : index + 1;
        const members = document.morphemes.slice(index, end);
        const surface = members.map((item) => item.surface).join("");
        const lexicalInflection = morphologyConnectionType(op.kind) === "inflection" && index === chain.anchor_morpheme;
        const caption = contractionForm(op)
          || (lexicalInflection ? chain.lookup_form || chain.dictionary_form || token.lemma || entry.headword
            : inserted ? surface : combined ? entry.headword
              : multi ? token.query_forms?.find((form) => form.kind === "base")?.form || token.surface : entry.headword);
        const label = !first && multi ? "" : entry.usage;
        parts.push({ id: `${op.operator_id}:${index}`, surface, caption, label,
          range: combined ? op.char_range : token.char_range,
          form: elementForm(document, end - 1, op.state_after, op.kind, op.evidence), breakBefore: false,
          relation: support ? "补助接续" : connectionFunction(op, before,
            document.morphemes.slice(...op.source_morpheme_range).map((item) => item.surface).join("")),
          inserted, selected: op.operator_id === operator?.operator_id, unit: op.operator_id });
        index = end - 1;
      }
      index++;
    }
  }
  // て形补助在て／で之后折行，其余补助层从连接器开始；认识单元承接谓语或补助层时只折行一次。
  const operators = new Map(family.flatMap((chain) => chain.operators.map((op) => [op.operator_id, op] as const)));
  const layers = morphologyPresentation.sentence_layers;
  let previous: MorphologyOperator | undefined;
  let inModality = false;
  for (const [index, part] of parts.entries()) {
    const op = operators.get(part.unit);
    if (!op || part.inserted || op.operator_id === previous?.operator_id) continue;
    if (operatorDefinitions[op.kind]?.support) {
      const connector = op.connection?.connector_operator_id ? operators.get(op.connection.connector_operator_id) : undefined;
      const connectorIndex = connector && connector.kind !== "te_connection"
        ? parts.findIndex((item) => item.unit === connector.operator_id) : -1;
      const start = connectorIndex >= 0 ? connectorIndex : index;
      parts[start].breakBefore = start > 0;
      inModality = false;
    } else if (layers.modality.includes(op.kind)) {
      part.breakBefore = !inModality && Boolean(previous
        && (layers.predicate.includes(previous.kind) || operatorDefinitions[previous.kind]?.support));
      inModality = true;
    }
    previous = op;
  }
  // 消费 L9 连续活用整行分组（morphology_groups）：使同一连续活用组合处于同一行，保留全部单步节点。
  const familyChainIds = new Set(family.map((chain) => chain.chain_id));
  const chainGroups = (document.construction?.morphology_groups ?? []).filter(
    (group) => familyChainIds.has(group.chain_id) && group.encloses_operator_ids.length > 0,
  );
  if (chainGroups.length) {
    const opToGroup = new Map<string, MorphologyGroupExplanation>();
    for (const group of chainGroups) {
      for (const opId of group.encloses_operator_ids) {
        opToGroup.set(opId, group);
      }
    }
    const groupPartIndices = new Map<string, number[]>();
    for (const [index, part] of parts.entries()) {
      const group = opToGroup.get(part.unit);
      if (!group) continue;
      part.groupId = group.id;
      part.groupEntryId = group.entry_id;
      part.groupLabel = group.row_label;
      part.groupSurface = group.surface;
      part.groupRange = group.char_range;
      const list = groupPartIndices.get(group.id) ?? [];
      list.push(index);
      groupPartIndices.set(group.id, list);
    }
    for (const group of chainGroups) {
      const indices = groupPartIndices.get(group.id);
      if (!indices || indices.length === 0) continue;
      const firstIdx = indices[0];
      const lastIdx = indices[indices.length - 1];
      parts[firstIdx].groupIsStart = true;
      // 多节点连续活用组合在首节点处折行（若前项不属同组），并将内部节点维持在同一行。
      if (indices.length >= 2 && firstIdx > 0 && parts[firstIdx - 1].groupId !== group.id) {
        parts[firstIdx].breakBefore = true;
        parts[firstIdx].relation = group.row_label || parts[firstIdx].relation;
      }
      for (let i = firstIdx + 1; i <= lastIdx; i++) {
        if (parts[i].groupId === group.id) {
          parts[i].breakBefore = false;
        }
      }
    }
  }
  for (const part of parts) if (!part.breakBefore) part.relation = "";
  return parts;
}

function buildSentenceRowGroups(
  owner: MorphologyChain | undefined,
  document: UnifiedDocument,
  activeOperatorId?: string | null,
): SentenceRowGroupView[] {
  const family = chainFamily(owner, document.morphology?.chains ?? []);
  const familyChainIds = new Set(family.map((chain) => chain.chain_id));
  const groups = (document.construction?.morphology_groups ?? []).filter(
    (group) => familyChainIds.has(group.chain_id) && group.encloses_operator_ids.length > 0,
  );
  if (!groups.length) return [];
  const stemText = owner?.base_lexeme || owner?.dictionary_form || owner?.surface_form || "";
  return groups.map((group) => {
    const entry = getConstructionEntry(group.entry_id);
    const tpl = entry?.summary?.contextual_template || entry?.summary?.generic || "";
    const summaryText = tpl
      .replace(/\{stem\}/g, stemText)
      .replace(/\{group\}/g, group.surface);
    return {
      id: group.id,
      entryId: group.entry_id,
      rowLabel: group.row_label,
      surface: group.surface,
      range: group.char_range,
      operatorIds: [...group.encloses_operator_ids],
      functionTitle: entry?.function_title ?? group.row_label,
      canonicalForm: entry?.canonical_form ?? group.surface,
      summaryText,
      active: Boolean(activeOperatorId && group.encloses_operator_ids.includes(activeOperatorId)),
    };
  });
}

/** 词干查询沿用完整父子链，仅高亮其原文范围并显示句中关系。 */
export function morphologyStemDiagram(owner: MorphologyChain, document: UnifiedDocument, range: [number, number]): ConnectionDiagram | null {
  const sentence = morphologySentenceParts(null, owner, document);
  if (!sentence.length) return null;
  for (const part of sentence) {
    part.selected = Boolean(part.range && part.range[0] < range[1] && range[0] < part.range[1]);
  }
  const morphologyGroups = buildSentenceRowGroups(owner, document, null);
  return { id: `${owner.chain_id}:stem:${range[0]}:${range[1]}`,
    target: null, status: owner.status, diagnostics: [], branches: [], sentence,
    ...(morphologyGroups.length ? { morphologyGroups } : {}) };
}

export function morphologyConnectionDiagram(
  operator: MorphologyOperator, owner: MorphologyChain | undefined, document: UnifiedDocument, status: string,
): ConnectionDiagram | null {
  const connection = operator.connection;
  const rules = morphologyConnectionRules;
  const rule = connection && rules[connection.rule];
  const sentence = morphologySentenceParts(operator, owner, document);
  if (!rule && !sentence.length) return null;
  const targetPart = sentence.find((part) => part.unit === operator.operator_id);
  const predecessorRange = connection?.predecessor_range;
  const predecessorPart = predecessorRange && sentence
    .filter((part) => part.range && part.range[0] < predecessorRange[1] && predecessorRange[0] < part.range[1] && part.range[1] === predecessorRange[1])
    .sort((left, right) => right.range![0] - left.range![0])[0];
  const predecessor = predecessorPart && targetPart && sentenceNodeId(predecessorPart) !== sentenceNodeId(targetPart) && connection?.predecessor_surface
    ? { id: sentenceNodeId(predecessorPart), surface: connection.predecessor_surface }
    : undefined;
  const connector = connection?.connector_operator_id
    ? document.morphology.chains.flatMap((chain) => chain.operators).find((op) => op.operator_id === connection.connector_operator_id) : operator;
  const hasExplicitBranch = (rule?.paths ?? []).some((path) => Boolean(path.branch));
  const separateTe = ["te", "te_iru", "contracted_te", "contracted_te_iru", "contracted_te_iku", "contracted_te_oku", "contracted_te_shimau"].includes(connection?.rule ?? "");
  const hasBranches = hasExplicitBranch || separateTe;
  const target = hasBranches && !operatorDefinitions[operator.kind]?.support ? null : morphologyEntry(operator, document).headword;
  const targetNodeId = targetPart ? sentenceNodeId(targetPart) : undefined;
  const connectorPart = connection?.connector_operator_id && connector
    ? sentence.find((part) => part.unit === connector.operator_id) : undefined;
  const connectorNodeId = connectorPart ? sentenceNodeId(connectorPart) : undefined;
  const connectorLabel = connection?.connector_operator_id && connector
    ? document.morphemes.slice(...connector.source_morpheme_range).map((item) => item.surface).join("") : "";
  // 路径引用展开为共享前接规则，连接器保留独立节点；未命中的内部兜底路径不进入学习者规则树。
  const inputs = (rule?.paths ?? []).flatMap((path) => {
    const matched = connection?.matched_paths.includes(path.id) ?? false;
    if (path.internal && !matched) return [];
    if (!path.connector) return [{ path, id: path.id, branch: operatorDefinitions[operator.kind]?.connector ? connectorLabel : "", matched }];
    const shared = morphologyRuleForOperator(path.connector);
    return (shared?.paths ?? []).filter((input) => path.connector_paths?.includes(input.id)).map((input) => ({
      path: input, id: `${path.id}:${input.id}`, branch: operatorDefinitions[path.connector!]?.prototype ?? "",
      matched: matched && connector?.kind === path.connector && Boolean(connector?.connection?.matched_paths.includes(input.id)),
    }));
  });
  const branchForInput = (input: { path: ConnectionPathDefinition; branch: string }) => {
    if (input.path.branch) return input.path.branch;
    if (separateTe) return teBranchForPath(input.path);
    return input.branch;
  };
  const branchLabels = separateTe && !hasExplicitBranch
    ? ["て", "で"]
    : [...new Set(inputs.map(branchForInput))];
  const branches = branchLabels.map((label) => {
    const groups: ConnectionGroupView[] = [];
    const paths = inputs.filter((input) => branchForInput(input) === label);
    for (const { path, id, matched } of paths) {
      let group = groups.find((item) => item.label === path.group);
      if (!group) { group = { id: `${label}:${path.group}`, label: path.group, paths: [] }; groups.push(group); }
      const steps = path.steps.filter((step) => !separateTe || step !== label);
      // 词条自身的组成由目标节点说明，前接卡片仅保留输入条件。
      const conditions = connection?.rule === "zuni" ? steps.filter((step) => !["ず", "に", "に（接续用法）"].includes(step)) : steps;
      group.paths.push({ id, label: path.label.replace(" · 分词恢复", ""), condition: conditions.join(" · "), matched,
        actual: matched ? morphologyTags("", connector?.state_before?.conjugation_form).join(" · ") : undefined });
    }
    const mergedGroups = mergeConnectionGroups(groups, label || connection?.rule || "default");
    const matched = mergedGroups.some((group) => group.paths.some((path) => path.matched));
    // 独立连接器复用自身句中节点 ID；缩约形式保留独立连接器 ID 并记录合体后的句中目标供动画衔接。
    const distinctConnectorId = connectorNodeId && connectorNodeId !== targetNodeId && connectorNodeId !== predecessor?.id
      ? connectorNodeId : undefined;
    const nodeId = matched ? (distinctConnectorId ?? (hasBranches && !target ? targetNodeId : undefined)) : undefined;
    const mergeId = matched && hasBranches && target && !distinctConnectorId ? targetNodeId : undefined;
    return { id: label || connection?.rule || "", nodeId, mergeId, label, groups: mergedGroups, matched };
  }).filter((branch) => branch.groups.length);
  const morphologyGroups = buildSentenceRowGroups(owner, document, operator.operator_id);
  return { id: operator.operator_id, target,
    targetNodeId,
    predecessor,
    status, diagnostics: connection?.diagnostics ?? [], branches, sentence,
    ...(morphologyGroups.length ? { morphologyGroups } : {}) };
}
