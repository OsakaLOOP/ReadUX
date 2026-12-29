import type { DictionaryLookup, PosTag } from "../types";
import { isIntrinsicFeature, morphologyCategoryLabel, morphologyFormLabel, morphologyPresentation, morphologyPrototype, morphologyRuleTree, morphologyTags, morphologyUsage, operatorDefinitions } from "./morphologyConfig.ts";
import type { MorphologyChain, MorphologyOperator, MorphologyState, QueryOutput, UnifiedDocument } from "../types/nlp";
import { morphologyConnectionDiagram, morphologyEntry, morphologyStemDiagram, type ConnectionDiagram, type MorphologyEntryContent } from "./morphologyBubble.ts";
import { classifyInflection, type InflectionSplit } from "./japaneseInflectionRanges.ts";
import { adverbCapabilityLabel, adverbInflecting, adverbStemLabel } from "./adverbCapabilities.ts";

export interface ReaderTargetPresentation {
  inflectionCapability?: string;
  pos: PosTag;
  conjugationType: string;
  observedForm: string;
  lookupForm: string;
}

export function readerTargetPresentation(
  target: { char_range: [number, number]; surface: string; morpheme_ids: string[]; lexical_core_ids: string[]; lookup_forms: { form: string }[] },
  document: UnifiedDocument,
): ReaderTargetPresentation | null {
  const targetIds = new Set(target.morpheme_ids ?? []);
  const chains = document.morphology?.chains ?? [];
  const anchors = (target.lexical_core_ids ?? []).flatMap((chainId) => {
    const chain = chains.find((item) => item.chain_id === chainId);
    const anchor = chain && document.morphemes[chain.anchor_morpheme];
    const belongsToTarget = anchor && (
      targetIds.has(anchor.id)
      || anchor.char_range[0] < target.char_range[1] && anchor.char_range[1] > target.char_range[0]
    );
    return belongsToTarget ? [chain.anchor_morpheme] : [];
  });
  const candidates = [
    ...anchors,
    ...document.morphemes
      .map((morpheme, index) => ({ morpheme, index }))
      .filter(({ morpheme }) => targetIds.has(morpheme.id)
        || (morpheme.char_range[0] < target.char_range[1] && morpheme.char_range[1] > target.char_range[0]))
      .sort((left, right) => {
        const lexical = (major: string | null) => ["動詞", "形容詞", "形状詞", "形容動詞", "名詞", "代名詞", "数詞"].includes(major ?? "") ? 0 : 1;
        return lexical(left.morpheme.pos[0]) - lexical(right.morpheme.pos[0]);
      })
      .map(({ index }) => index),
  ];
  const morpheme = [...new Set(candidates)]
    .map((index) => document.morphemes[index])
    .find((item) => item?.pos?.[0]);
  if (!morpheme?.pos?.[0]) return null;
  const source = document.source.tokens.find((token) => token.index === morpheme.source_index);
  const chain = chains.find((item) => document.morphemes[item.anchor_morpheme]?.id === morpheme.id);
  return {
    inflectionCapability: chain ? adverbCapabilityLabel(chain) : '',
    pos: {
      major: morpheme.pos[0],
      sub1: morpheme.pos[1] ?? "",
      sub2: morpheme.pos[2] ?? "",
      sub3: morpheme.pos[3] ?? "",
    },
    conjugationType: source?.fields.find((field) => field.name === "cType")?.value ?? "",
    observedForm: target.surface,
    lookupForm: target.lookup_forms?.[0]?.form || morpheme.lemma || target.surface,
  };
}

export interface ReaderChainSummary {
  id: string;
  role: string;
  surface: string;
  lemma: string;
  lookupForm: string;
  conjugation: string;
  formName: string;
  connections: string[];
  members: { surface: string; role: string }[];
  steps: { label: string; description: string; normalizedForm?: string | null }[];
}

export interface ReaderMorphologyDetail {
  entry?: MorphologyEntryContent;
  entryVisible?: boolean;
  connection?: ConnectionDiagram | null;
  status?: string;
  id: string;
  title: string;
  surface: string;
  conjugation?: string;
  description: string;
  tags: string[];
  candidates: string[];
  entityClass?: string;
  connectionTree?: { label: string; summary?: string; inputExamples?: string[]; output?: string; terminal?: boolean; children?: { label: string; summary?: string; inputExamples?: string[]; output?: string; stage?: string }[] } | null;
  ruleMetadata?: { stage?: string; executor?: string; ruleGroup?: string; inputCategory?: string; outputCategory?: string; terminalMode?: string; orderRank?: number } | null;
  /** 正文命中对象在接续图中的唯一节点及其完整显示范围。 */
  highlight?: MorphologyHighlightObject;
}

export interface MorphologyHighlightObject {
  unit: string;
  range: [number, number];
  segments: { range: [number, number]; tone: "blue" | "grammar" }[];
}

/** 将正文 token 范围同步路由到接续图的唯一句中节点。 */
export function morphologyHighlightForToken(
  diagram: ConnectionDiagram | null | undefined,
  tokenRange: [number, number],
  fallbackUnit: string,
): MorphologyHighlightObject {
  const exact = diagram?.sentence.filter((part) => part.range
    && part.range[0] < tokenRange[1] && tokenRange[0] < part.range[1]) ?? [];
  const selected = exact.find((part) => part.range?.[0] === tokenRange[0] && part.range?.[1] === tokenRange[1])
    ?? exact.find((part) => part.selected)
    ?? exact[0];
  const range = selected?.range ?? tokenRange;
  return {
    unit: selected?.unit ?? fallbackUnit,
    range: [range[0], range[1]],
    segments: [{ range: [range[0], range[1]], tone: "grammar" }],
  };
}

export interface ReaderMorphologyHit {
  range: [number, number];
  targetId: string;
  detail: ReaderMorphologyDetail;
  role: "stem" | "grammar";
}

export interface ReaderCapsuleRange { id: string; range: [number, number] }

export function readerCapsuleRanges(
  targets: ReadonlyArray<{ id: string; char_range: [number, number]; lexical_core_ids: string[]; source_formation_ids: string[] }>,
  document: UnifiedDocument,
): ReaderCapsuleRange[] {
  const chains = document.morphology?.chains ?? [];
  const chainById = new Map<string, MorphologyChain>();
  const childrenByParent = new Map<string, MorphologyChain[]>();
  const chainsByMorpheme = new Map<number, MorphologyChain[]>();
  for (const chain of chains) {
    chainById.set(chain.chain_id, chain);
    if (chain.parent_chain_id) {
      let children = childrenByParent.get(chain.parent_chain_id);
      if (!children) {
        children = [];
        childrenByParent.set(chain.parent_chain_id, children);
      }
      children.push(chain);
    }
    for (const index of chain.core_morpheme_indices ?? []) {
      let list = chainsByMorpheme.get(index);
      if (!list) {
        list = [];
        chainsByMorpheme.set(index, list);
      }
      list.push(chain);
    }
  }
  const formationChainIdsById = new Map<string, string[]>();
  for (const node of document.formation?.nodes ?? []) {
    if (node.word?.chain_ids?.length) {
      formationChainIdsById.set(node.id, node.word.chain_ids);
    }
  }
  const morphemes = document.morphemes ?? [];
  const projected = targets.map((target) => {
    const tStart = target.char_range?.[0] ?? 0;
    const tEnd = target.char_range?.[1] ?? 0;
    const rootIds: string[] = [...(target.lexical_core_ids ?? [])];
    for (const id of target.source_formation_ids ?? []) {
      const ids = formationChainIdsById.get(id);
      if (ids) rootIds.push(...ids);
    }
    // 二分定位与 target.char_range 重叠的 morphemes（morphemes 按 char_range[0] 升序排列）
    let lo = 0;
    let hi = morphemes.length;
    while (lo < hi) {
      const mid = (lo + hi) >>> 1;
      if ((morphemes[mid].char_range?.[1] ?? 0) <= tStart) lo = mid + 1;
      else hi = mid;
    }
    for (let idx = lo; idx < morphemes.length; idx += 1) {
      const token = morphemes[idx];
      if (!token.char_range || token.char_range[0] >= tEnd) break;
      const linked = chainsByMorpheme.get(idx);
      if (linked) {
        for (const chain of linked) rootIds.push(chain.chain_id);
      }
    }
    const included = new Set<string>();
    const queue: MorphologyChain[] = [];
    let start = tStart;
    let end = tEnd;
    for (const id of rootIds) {
      let chain = chainById.get(id);
      if (!chain) continue;
      while (chain.parent_chain_id) {
        const parent = chainById.get(chain.parent_chain_id);
        if (!parent) break;
        chain = parent;
      }
      if (!included.has(chain.chain_id)) {
        included.add(chain.chain_id);
        queue.push(chain);
      }
    }
    for (let head = 0; head < queue.length; head += 1) {
      const chain = queue[head];
      const chainRange = chain.char_range ?? chain.anchor_range;
      if (chainRange) {
        if (chainRange[0] < start) start = chainRange[0];
        if (chainRange[1] > end) end = chainRange[1];
      }
      const children = childrenByParent.get(chain.chain_id);
      if (children) {
        for (const child of children) {
          if (!included.has(child.chain_id)) {
            included.add(child.chain_id);
            queue.push(child);
          }
        }
      }
    }
    return { id: target.id, range: [start, end] as [number, number] };
  });
  // 同一条活用链中的词典目标共用胶囊，查询目标身份继续保留。
  const result: ReaderCapsuleRange[] = [];
  for (const capsule of projected.sort((left, right) => left.range[0] - right.range[0] || right.range[1] - left.range[1])) {
    const previous = result[result.length - 1];
    if (previous && capsule.range[0] < previous.range[1]) previous.range[1] = Math.max(previous.range[1], capsule.range[1]);
    else result.push(capsule);
  }
  return result;
}

export function readerRubyAnnotations(
  annotations: ReadonlyArray<{ base: string; reading: string; char_range: [number, number] }>,
  validations: ReadonlyArray<{ base: string; ruby_reading: string; char_range: [number, number]; candidate_char_range: [number, number] }>,
) {
  const resolved = [...new Map(validations.map((validation) => {
    const annotation = {
      base: validation.base,
      reading: validation.ruby_reading,
      char_range: validation.char_range,
    };
    return [`${annotation.char_range[0]}:${annotation.char_range[1]}:${annotation.reading}`, annotation] as const;
  })).values()];
  const covered = validations.map((validation) => validation.candidate_char_range);
  const unresolved = annotations.filter((annotation) =>
    !covered.some((range) => range[0] <= annotation.char_range[0] && annotation.char_range[1] <= range[1]));
  return [...resolved, ...unresolved].sort((left, right) => left.char_range[0] - right.char_range[0]);
}

export function displayReading(reading: string) {
  return Array.from(reading, (character) => {
    const code = character.codePointAt(0)!;
    return code >= 0x30a1 && code <= 0x30f6 ? String.fromCodePoint(code - 0x60) : character;
  }).join("");
}

function isKanji(character: string) {
  return /[\p{Script=Han}〆々]/u.test(character);
}

function isKana(character: string) {
  // ヶ/ヵ 虽属片假名区块但常作助数词汉字（か/が/け）使用，不作为假名锚点拆词
  if (character === "ヶ" || character === "ヵ") return false;
  return /[\p{Script=Hiragana}\p{Script=Katakana}ー]/u.test(character);
}

/** 将整词读音按前缀假名与送假名定位剥离，返回仅覆盖汉字部分的 ruby 范围，去除与表层假名重复的部分。 */
export function kanjiRubySegments(annotation: { base: string; reading: string; char_range: [number, number] }) {
  const surface = Array.from(annotation.base);
  const reading = displayReading(annotation.reading);
  const readingChars = Array.from(reading);
  if (!surface.length || !readingChars.length) return [];

  let start = 0;
  let end = surface.length;
  let rStart = 0;
  let rEnd = readingChars.length;

  // 1. 优先剥离首部与读音一致的假名前缀（如「お母さん」中的「お」）
  while (start < end && isKana(surface[start])) {
    const kana = displayReading(surface[start]);
    const kanaChars = Array.from(kana);
    if (
      rStart + kanaChars.length <= rEnd
      && readingChars.slice(rStart, rStart + kanaChars.length).join("") === kana
    ) {
      start += 1;
      rStart += kanaChars.length;
    } else {
      break;
    }
  }

  // 2. 优先从末尾剥离送假名后缀（避免如「親しい(したしい)」中内层「し」误匹配首音）
  while (end > start && isKana(surface[end - 1])) {
    const kana = displayReading(surface[end - 1]);
    const kanaChars = Array.from(kana);
    if (
      rEnd - kanaChars.length >= rStart
      && readingChars.slice(rEnd - kanaChars.length, rEnd).join("") === kana
    ) {
      end -= 1;
      rEnd -= kanaChars.length;
    } else {
      break;
    }
  }

  if (start >= end || rStart >= rEnd) return [];
  const trimmedSurface = surface.slice(start, end);
  if (!trimmedSurface.some(isKanji)) return [];

  // 若剥离首尾假名后已无内嵌假名，直接返回单一汉字片段
  if (!trimmedSurface.some(isKana)) {
    return [{
      base: trimmedSurface.join(""),
      reading: readingChars.slice(rStart, rEnd).join(""),
      char_range: [annotation.char_range[0] + start, annotation.char_range[0] + end] as [number, number],
    }];
  }

  // 3. 对剩余混合串按内嵌假名分段锚定；若锚定失败则整体回退至已剥离首尾的片段
  const subReading = readingChars.slice(rStart, rEnd).join("");
  const segments: { base: string; reading: string; char_range: [number, number] }[] = [];
  let readingOffset = 0;
  let kanjiStart = -1;
  let alignmentFailed = false;

  const addKanji = (segEnd: number, readingSegEnd: number) => {
    if (kanjiStart < 0) return;
    const rubyReading = Array.from(subReading).slice(readingOffset, readingSegEnd).join("");
    if (!rubyReading) {
      alignmentFailed = true;
      return;
    }
    segments.push({
      base: trimmedSurface.slice(kanjiStart, segEnd).join(""),
      reading: rubyReading,
      char_range: [
        annotation.char_range[0] + start + kanjiStart,
        annotation.char_range[0] + start + segEnd,
      ],
    });
    readingOffset = readingSegEnd;
    kanjiStart = -1;
  };

  for (let index = 0; index < trimmedSurface.length; index += 1) {
    const character = trimmedSurface[index];
    if (isKanji(character)) {
      if (kanjiStart < 0) kanjiStart = index;
      continue;
    }
    if (isKana(character)) {
      const anchor = displayReading(character);
      const anchorOffset = subReading.indexOf(anchor, readingOffset);
      if (anchorOffset < 0) {
        alignmentFailed = true;
        break;
      }
      if (kanjiStart >= 0) addKanji(index, anchorOffset);
      readingOffset = anchorOffset + Array.from(anchor).length;
    } else if (kanjiStart >= 0) {
      addKanji(index, readingOffset);
    }
  }
  if (!alignmentFailed) {
    addKanji(trimmedSurface.length, Array.from(subReading).length);
  }

  if (alignmentFailed || segments.length === 0) {
    return [{
      base: trimmedSurface.join(""),
      reading: subReading,
      char_range: [annotation.char_range[0] + start, annotation.char_range[0] + end] as [number, number],
    }];
  }
  return segments;
}

function conjugationFamilyLabel(type = "", category = "") {
  return morphologyPresentation.families.find(({ prefix }) => type.startsWith(prefix))?.label
    ?? (morphologyPresentation.category_labels as Record<string, string>)[category] ?? "";
}

function conjugationLabel(type = "", form = "", category = "", stateForm = "") {
  return [conjugationFamilyLabel(type, category), conjugationFormLabel(form, stateForm, "")].filter(Boolean).join(" - ");
}

function stemConjugationTitle(chain: MorphologyChain, state: MorphologyState | undefined, document: UnifiedDocument) {
  const rawCategory = document.morphemes?.[chain.anchor_morpheme]?.pos?.[0] || "";
  const recoveredVerb = state?.category === "動詞" && (
    chain.evidence?.includes("unidic_recovery:renyoukei_nominal")
    || chain.operators?.some((op) => op.evidence?.includes("unidic_recovery:renyoukei_nominal"))
    || rawCategory === "名詞" && /^(五段|上一段|下一段|サ行|カ行)/.test(state?.conjugation_type || "")
  );
  const category = recoveredVerb
    ? "動詞"
    : (rawCategory || state?.category || chain.final_state?.category || "");
  const pos = morphologyCategoryLabel(category);
  if (category === "副詞" && adverbCapabilityLabel(chain)) return `${pos}・${adverbCapabilityLabel(chain)}`;
  const family = conjugationFamilyLabel(state?.conjugation_type || chain.final_state?.conjugation_type, category);
  return family.startsWith(pos) ? family : [pos, family].filter(Boolean).join("・");
}

function conjugationFormLabel(form = "", stateForm = "", fallback = "活用") {
  return morphologyFormLabel(form, stateForm, fallback);
}

function operatorDisplayTitle(operator: MorphologyOperator) {
  return morphologyUsage(operator);
}

function chainRoot(chains: ReadonlyArray<MorphologyChain>, chain: MorphologyChain) {
  let root = chain;
  while (root.parent_chain_id) {
    const parent = chains.find((item) => item.chain_id === root.parent_chain_id);
    if (!parent) break;
    root = parent;
  }
  return root;
}

function transitionDescription(
  input: string, output: string,
  preceding: ReadonlyArray<MorphologyOperator> = [], rootStart = 0,
) {
  if (!input || !output) return output || input || "";
  if (input === output) return output;
  const before = Array.from(input);
  const after = Array.from(output);
  let prefixLength = 0;
  while (prefixLength < before.length && prefixLength < after.length && before[prefixLength] === after[prefixLength]) prefixLength += 1;
  // 从差异位置回溯至最近成分的起点；纯追加时保留上一个完整成分。
  // 前一步的原型可能长于实际表记，如いる→い，范围终点以输入词形为准。
  const changed = [...preceding].reverse().find((step) => step.char_range
    && step.char_range[0] - rootStart <= prefixLength && step.char_range[0] - rootStart < before.length);
  if (changed?.char_range) prefixLength = changed.char_range[0] - rootStart;
  else if (prefixLength === before.length && prefixLength > 0) prefixLength -= 1;
  if (prefixLength === 0) return `${input} → ${output}`;
  const localInput = before.slice(prefixLength).join("") || "∅";
  const localOutput = after.slice(prefixLength).join("") || "∅";
  return `${input} → ${output}（${localInput}→${localOutput}）`;
}

function ruleTreeForChain(entityClass: string | undefined, chain: MorphologyChain | undefined) {
  if (!entityClass) return null;
  const root = morphologyRuleTree.find((node) => node.label === entityClass);
  if (!root) return null;
  const operators = (chain?.operators ?? []).filter((operator) => operator.kind !== "conjugation");
  const matched = operators.map((operator) => ({
    label: morphologyUsage(operator),
    summary: ((operator.state_before?.category || operator.input_category) + " "
      + (operator.state_before?.form || "") + " → "
      + (operator.state_after?.category || operator.output_category) + " "
      + (operator.state_after?.form || "")).trim(),
    inputExamples: [operator.input_state],
    output: operator.output_state,
    stage: operator.stage,
  }));
  return {
    label: root.label,
    summary: operators.length ? chain?.surface_form + " 的实际命中规则" : root.summary,
    inputExamples: root.input_examples,
    output: chain ? chain.final_state.category + " " + chain.final_state.form : root.output,
    terminal: chain?.terminal ?? false,
    children: matched.length ? matched : (root.children ?? []).slice(0, 3).map((child) => ({
      label: child.label, summary: child.summary, inputExamples: child.input_examples, output: child.output,
    })),
  };
}

export function grammaticalConceptTitle(operator: MorphologyOperator): string {
  return operatorDisplayTitle(operator);
}

export function operatorPrototypeForm(
  operator: MorphologyOperator,
  morphemes?: ReadonlyArray<{ surface: string; lemma?: string | null; pos?: (string | null)[] }>,
): string {
  const token = morphemes && operator.source_morpheme_range ? morphemes[operator.source_morpheme_range[0]] : undefined;
  return morphologyPrototype(operator) || token?.surface || morphologyUsage(operator) || "活用";
}

// 兼容已有导出的别名
export const operatorPrototypeTitle = operatorPrototypeForm;

function combinePrototype(prefix: string, prototype: string, operator: MorphologyOperator, document: UnifiedDocument): string {
  // 独立连接器已属于前项，后项只采用自身成员的原型。
  const members = operator.connection?.connector_operator_id && operator.source_morpheme_range
    ? document.morphemes.slice(...operator.source_morpheme_range) : [];
  const localPrototype = members.map((token, index) => index === members.length - 1
    ? token.query_forms?.find((form) => form.kind === "base")?.form || token.surface : token.surface).join("");
  return prefix + (localPrototype || prototype);
}

function contractedStepOutput(operator: MorphologyOperator, document: UnifiedDocument, rootStart: number, currentSlice: string): string | null {
  const tags = morphologyTags(operator.kind, operator.state_after?.conjugation_form, operator.evidence);
  if (!currentSlice || !tags.includes(morphologyPresentation.contraction_label)) return null;
  const range = operator.source_morpheme_range;
  const last = range ? document.morphemes?.[range[1] - 1] : undefined;
  const restoreTail = operatorDefinitions[operator.kind]?.support?.group === "contracted"
    || Boolean(range && range[1] - range[0] > 1);
  const base = restoreTail ? last?.query_forms?.find((form) => form.kind === "base")?.form : undefined;
  // 缩略身份保留在本步骤；后续有屈折时，用末词元的基本表记承接，如じゃっ→じゃう。
  return base && last?.char_range
    ? Array.from(document.text ?? "").slice(rootStart, last.char_range[0]).join("") + base
    : currentSlice;
}

export interface DerivedStepInfo {
  operatorId: string;
  kind: string;
  conceptTitle: string;
  prototypeForm: string;
  surface: string;
  input: string;
  output: string;
  description: string;
  normalizedForm: string | null;
  fullTransition: boolean;
}

function collectChainFamily(chains: ReadonlyArray<MorphologyChain>, targetChain: MorphologyChain) {
  const root = chainRoot(chains, targetChain);
  const family = [root];
  const seen = new Set([root.chain_id]);
  for (let i = 0; i < family.length; i++) {
    const parent = family[i];
    for (const item of chains) {
      if (item.parent_chain_id === parent.chain_id && !seen.has(item.chain_id)) {
        seen.add(item.chain_id);
        family.push(item);
      }
    }
  }
  return { root, family };
}

function buildChainStepMap(
  root: MorphologyChain,
  familyChains: ReadonlyArray<MorphologyChain>,
  document: UnifiedDocument,
): Map<string, DerivedStepInfo> {
  const characters = Array.from(document.text ?? "");
  const result = new Map<string, DerivedStepInfo>();

  const nonInflectionOperators = familyChains
    .flatMap((c) => (c.operators ?? []).map((op) => ({ op, chain: c })))
    .filter(({ op }) => !isIntrinsicFeature(op.kind))
    .sort((a, b) => {
      const aStart = a.op.char_range ? a.op.char_range[0] : 0;
      const bStart = b.op.char_range ? b.op.char_range[0] : 0;
      return aStart - bStart;
    });

  const rootStart = root.char_range ? root.char_range[0] : 0;
  const rootLemma = root.lookup_form || root.lemma_form || root.dictionary_form || root.surface_form || "";

  // 检查核心词本身是否存在独立的屈折步骤（如 未然形: 読む -> 読ま）
  const synthetic = syntheticConjugationStep(root, root.char_range?.[1] ?? Number.POSITIVE_INFINITY, document, root.operators ?? []);
  const hasCoreInflection = Boolean(synthetic) || (root.operators ?? []).some((op) => op.kind === "conjugation");

  let coreBase = rootLemma;
  if (nonInflectionOperators.length > 0) {
    const firstOp = nonInflectionOperators[0].op;
    if (firstOp.char_range && root.char_range) {
      coreBase = characters.slice(rootStart, firstOp.char_range[0]).join("");
    }
  } else if (root.char_range) {
    coreBase = characters.slice(rootStart, root.char_range[1]).join("") || root.surface_form || rootLemma;
  }
  if (!coreBase) coreBase = root.surface_form || rootLemma;

  // 若核心词未单独作为屈折步骤展示（例如サ变力説して），首个变形的起点承接辞书原形
  const initialBase = hasCoreInflection ? coreBase : (rootLemma || coreBase);
  let currentForm = initialBase;
  const firstSuffix = nonInflectionOperators.findIndex(({ op }) => !op.char_range || !root.anchor_range
    || op.char_range[0] !== root.anchor_range[0] || op.char_range[1] > root.anchor_range[1]);

  for (let i = 0; i < nonInflectionOperators.length; i++) {
    const { op, chain } = nonInflectionOperators[i];
    const conceptTitle = grammaticalConceptTitle(op);
    const prototypeForm = operatorPrototypeForm(op, document.morphemes);
    const opSurface = op.char_range
      ? characters.slice(op.char_range[0], op.char_range[1]).join("")
      : (op.output_state || chain.surface_form);

    const precedingSlice = op.char_range
      ? characters.slice(rootStart, op.char_range[0]).join("")
      : "";
    const currentSlice = op.char_range
      ? characters.slice(rootStart, op.char_range[1]).join("")
      : "";

    // 起点承接上一步实际显示的结果，包括该步骤已经完成的缩略。
    const coreInflection = Boolean(op.char_range && root.anchor_range
      && op.char_range[0] === root.anchor_range[0] && op.char_range[1] <= root.anchor_range[1]);
    const input = coreInflection ? rootLemma : currentForm;

    // 当前算子的现实原型形式（以该算子的现实原型结束，如 読まない、読み始める、読んでおく）
    const stepPrototype = combinePrototype(precedingSlice || coreBase, prototypeForm, op, document);

    // 终点：后续还有算子时以原型结束；末尾算子输出当前实际完整呈现形式
    const isLast = i === nonInflectionOperators.length - 1;
    let output = isLast ? (currentSlice || stepPrototype) : stepPrototype;
    if (coreInflection && currentSlice) output = currentSlice;
    const enclosing = nonInflectionOperators.find(({ op: other }) => other.char_range && op.char_range
      && other.char_range[0] < op.char_range[0] && op.char_range[1] <= other.char_range[1]);
    if (enclosing?.op.char_range) output = characters.slice(rootStart, enclosing.op.char_range[1]).join("");
    const observedStep = morphologyPresentation.observed_steps.includes(op.kind);
    // 词干状态保留当前成员，如みたい、そう、べき；判断词尾由后续步骤生成。
    if ((observedStep || op.state_after?.form === "stem") && currentSlice) output = currentSlice;
    const contractedOutput = contractedStepOutput(op, document, rootStart, currentSlice);
    if (!isLast && contractedOutput) output = contractedOutput;
    if (!output) output = currentSlice || op.output_state || chain.surface_form;

    let desc = op.description || "";
    const voice = op.kind === "passive_potential" && op.evidence?.some((item) => item.startsWith("sys1:"));
    if (op.char_range && !voice) {
      desc = input === output
        ? (output || op.description || "")
        : hasCoreInflection && (coreInflection || i === firstSuffix)
          ? `${input} → ${output}`
          : transitionDescription(input, output, nonInflectionOperators.slice(0, i).map(({ op }) => op), rootStart);
    }

    result.set(op.operator_id, {
      operatorId: op.operator_id,
      kind: op.kind,
      conceptTitle,
      prototypeForm,
      surface: opSurface,
      input,
      output,
      description: desc,
      normalizedForm: op.normalized_form ?? null,
      fullTransition: coreInflection || i === firstSuffix,
    });

    currentForm = output;
  }

  return result;
}

function resolveOperatorStep(
  chain: MorphologyChain,
  operator: MorphologyOperator,
  document: UnifiedDocument,
  chains: ReadonlyArray<MorphologyChain>,
): DerivedStepInfo {
  if (isIntrinsicFeature(operator.kind)) {
    const characters = Array.from(document.text ?? "");
    const charRange = operator.char_range || chain.char_range;
    const output = charRange
      ? characters.slice(charRange[0], charRange[1]).join("")
      : (operator.output_state || chain.surface_form);
    const input = operator.input_state || chain.lookup_form || chain.lemma_form || chain.dictionary_form || chain.surface_form || "";
    const label = conjugationLabel(
      operator.state_after?.conjugation_type || chain.final_state?.conjugation_type,
      operator.state_after?.conjugation_form || chain.final_state?.conjugation_form,
      operator.state_after?.category || chain.final_state?.category,
      operator.state_after?.form || chain.final_state?.form,
    ) || conjugationFormLabel(
      operator.state_after?.conjugation_form || chain.final_state?.conjugation_form,
      operator.state_after?.form || chain.final_state?.form,
    );
    return {
      operatorId: operator.operator_id,
      kind: operator.kind,
      conceptTitle: operator.evidence?.includes("unidic:potential")
        ? [conjugationFormLabel(operator.state_before?.conjugation_form, operator.state_before?.form, ""), "可能形"].filter(Boolean).join(" - ")
        : label,
      prototypeForm: output,
      surface: output,
      input,
      output,
      description: transitionDescription(input, output),
      normalizedForm: operator.normalized_form ?? null,
      fullTransition: true,
    };
  }

  const { root, family } = collectChainFamily(chains, chain);
  const stepMap = buildChainStepMap(root, family, document);
  const step = stepMap.get(operator.operator_id);
  if (step) return step;

  const characters = Array.from(document.text ?? "");
  const rootRange = root.char_range ?? chain.char_range;
  const origin = rootRange ? rootRange[0] : 0;
  const output = operator.char_range
    ? characters.slice(origin, operator.char_range[1]).join("")
    : (operator.output_state || chain.surface_form);
  const preceding = operator.char_range
    ? characters.slice(origin, operator.char_range[0]).join("")
    : "";
  const input = preceding || operator.input_state || chain.lookup_form;
  const conceptTitle = grammaticalConceptTitle(operator);
  const prototypeForm = operatorPrototypeForm(operator, document.morphemes);
  const surface = operator.char_range
    ? characters.slice(operator.char_range[0], operator.char_range[1]).join("")
    : (operator.output_state || chain.surface_form);
  return {
    operatorId: operator.operator_id,
    kind: operator.kind,
    conceptTitle,
    prototypeForm,
    surface,
    input,
    output: output || operator.output_state || chain.surface_form,
    description: operator.char_range ? transitionDescription(input, output) : (operator.description || ""),
    normalizedForm: operator.normalized_form ?? null,
    fullTransition: false,
  };
}

function visibleState(chain: MorphologyChain, targetEnd: number) {
  const visible = [...(chain.operators ?? [])].reverse().find((operator) =>
    operator.char_range ? operator.char_range[1] <= targetEnd : true);
  if (visible) return visible.state_after ?? chain.final_state;
  const pending = (chain.operators ?? []).find((operator) =>
    operator.char_range
      ? (operator.char_range[0] >= targetEnd || (operator.char_range[0] < targetEnd && targetEnd <= operator.char_range[1]))
      : false);
  return pending?.state_before ?? chain.final_state;
}

function syntheticConjugationStep(
  chain: MorphologyChain,
  targetEnd: number,
  document: UnifiedDocument,
  visibleOperators: ReadonlyArray<MorphologyOperator>,
) {
  if (visibleOperators.some((operator) => isIntrinsicFeature(operator.kind))) return null;
  const next = (chain.operators ?? []).find((operator) => operator.char_range ? operator.char_range[0] >= targetEnd : false)
    ?? visibleOperators[0];
  const state = next?.state_before;
  if (!next || !state?.conjugation_form || !next.char_range || !chain.char_range) return null;
  const characters = Array.from(document.text ?? "");
  const outputEnd = Math.min(targetEnd, next.char_range[0], chain.char_range[1]);
  if (chain.char_range[0] >= outputEnd) return null;
  const output = characters.slice(chain.char_range[0], outputEnd).join("");
  if (!output || output === chain.lookup_form) return null;
  return {
    label: conjugationFormLabel(state.conjugation_form, state.form),
    description: transitionDescription(chain.lookup_form, output),
    normalizedForm: null,
    tags: morphologyTags("conjugation", state.conjugation_form),
  };
}

export function readerChains(
  target: { lexical_core_ids: string[]; source_formation_ids: string[]; morpheme_ids: string[]; char_range?: [number, number] },
  document: UnifiedDocument | null | undefined,
): ReaderChainSummary[] {
  if (!document) return [];
  const chainIds = new Set(target.lexical_core_ids ?? []);
  for (const node of document.formation?.nodes ?? []) {
    if ((target.source_formation_ids ?? []).includes(node.id)) {
      for (const id of node.word?.chain_ids ?? []) chainIds.add(id);
    }
  }
  let chains = (document.morphology?.chains ?? []).filter((chain) => chainIds.has(chain.chain_id));
  if (!chains.length) {
    const members = new Set(target.morpheme_ids ?? []);
    chains = (document.morphology?.chains ?? []).filter((chain) =>
      chain.role === "lexical" && (chain.core_morpheme_indices ?? []).some((index) => members.has(document.morphemes?.[index]?.id)));
  }
  for (const chain of chains) chainIds.add(chain.chain_id);
  for (let index = 0; index < chains.length; index++) {
    chains.push(...(document.morphology?.chains ?? []).filter((chain) => chain.parent_chain_id === chains[index].chain_id && !chainIds.has(chain.chain_id)));
    for (const chain of chains) chainIds.add(chain.chain_id);
  }
  const targetEnd = target.char_range?.[1] ?? Number.POSITIVE_INFINITY;
  chains = chains.filter((chain) =>
    chain.char_range ? (chain.char_range[0] < targetEnd && chain.char_range[1] > (target.char_range?.[0] ?? 0)) : true);
  const visibleOperators = (chain: MorphologyChain) =>
    (chain.operators ?? []).filter((operator) => operator.char_range ? operator.char_range[1] <= targetEnd : true);

  return chains.map((chain) => ({
    id: chain.chain_id,
    role: chain.role === "functional" ? "补助成分" : "词汇核心",
    surface: (() => {
      if (!chain.char_range) return chain.surface_form;
      const end = Math.min(targetEnd, chain.char_range[1]);
      const visible = Array.from(document.text ?? "").slice(chain.char_range[0], end).join("");
      return visible || chain.surface_form;
    })(),
    lemma: chain.lemma_form || chain.dictionary_form || chain.base_lexeme,
    lookupForm: chain.lookup_form,
    conjugation: (() => {
      const state = visibleState(chain, targetEnd);
      return conjugationLabel(state?.conjugation_type, state?.conjugation_form, state?.category, state?.form);
    })(),
    formName: [...new Set(visibleOperators(chain).filter((operator) => !isIntrinsicFeature(operator.kind))
      .map((operator) => morphologyUsage(operator)).filter(Boolean))].join(" · "),
    connections: (chain.connection_forms ?? []).filter((value) => value && value !== "*"),
    members: (chain.morpheme_indices ?? []).filter((index) => (document.morphemes?.[index]?.char_range?.[1] ?? 0) <= targetEnd).flatMap((index) => {
      const morpheme = document.morphemes?.[index];
      return morpheme ? [{ surface: morpheme.surface, role: (chain.core_morpheme_indices ?? []).includes(index) ? "核心" : morpheme.pos?.[0] || "连接" }] : [];
    }),
    steps: (() => {
      const operators = visibleOperators(chain);
      const synthetic = syntheticConjugationStep(chain, targetEnd, document, operators);
      return [
        ...(synthetic ? [synthetic] : []),
        ...operators.flatMap((operator) => {
          const step = resolveOperatorStep(chain, operator, document, document.morphology?.chains ?? []);
          if (isIntrinsicFeature(operator.kind) && step.input === step.output) return [];
          return [{
            label: step.conceptTitle,
            description: step.description,
            normalizedForm: step.normalizedForm ?? undefined,
          }];
        }),
      ];
    })(),
  }));
}

function hitsCoverRange(hits: ReadonlyArray<ReaderMorphologyHit>, anchor: [number, number]) {
  const ordered = hits
    .filter((hit) => hit.range[0] < anchor[1] && hit.range[1] > anchor[0])
    .sort((left, right) => left.range[0] - right.range[0] || left.range[1] - right.range[1]);
  let covered = anchor[0];
  for (const hit of ordered) {
    if (hit.range[0] > covered) return false;
    covered = Math.max(covered, hit.range[1]);
    if (covered >= anchor[1]) return true;
  }
  return false;
}

function splitHitsForDetail(
  split: InflectionSplit | null,
  fullRange: [number, number],
  targetId: string,
  detail: ReaderMorphologyDetail,
): ReaderMorphologyHit[] {
  if (split?.stem && split.ending) {
    const groupedDetail: ReaderMorphologyDetail = {
      ...detail,
      highlight: {
        unit: detail.highlight?.unit ?? detail.id,
        range: [split.stem[0], split.ending[1]],
        segments: [
          { range: split.stem, tone: "blue" },
          { range: split.ending, tone: "grammar" },
        ],
      },
    };
    return [
      { range: split.stem, targetId, role: "stem", detail: groupedDetail },
      { range: split.ending, targetId, role: "grammar", detail: groupedDetail },
    ];
  }
  if (split?.stem) {
    return [{
      range: fullRange,
      targetId,
      role: "stem",
      detail: {
        ...detail,
        highlight: {
          unit: detail.highlight?.unit ?? detail.id,
          range: fullRange,
          segments: [{ range: fullRange, tone: "blue" }],
        },
      },
    }];
  }
  return [{
    range: fullRange,
    targetId,
    role: "grammar",
    detail: {
      ...detail,
      highlight: {
        unit: detail.highlight?.unit ?? detail.id,
        range: fullRange,
        segments: [{ range: fullRange, tone: "grammar" }],
      },
    },
  }];
}

export function readerMorphologyHits(
  targets: { id: string; char_range: [number, number]; lexical_core_ids: string[]; source_formation_ids: string[] }[],
  document: UnifiedDocument | null | undefined,
): ReaderMorphologyHit[] {
  if (!document) return [];
  const source = document;
  const allChains = document.morphology?.chains ?? [];
  const chains = new Map(allChains.map((chain) => [chain.chain_id, chain]));
  const operatorLookup = new Map<string, { operator: MorphologyOperator; owner: MorphologyChain }>();
  for (const chain of allChains) {
    for (const op of chain.operators ?? []) {
      if (!operatorLookup.has(op.operator_id)) {
        operatorLookup.set(op.operator_id, { operator: op, owner: chain });
      }
    }
  }
  const targetById = new Map(targets.map((item) => [item.id, item]));
  const targetByCoreId = new Map<string, (typeof targets)[number]>();
  const targetByFormationChainId = new Map<string, (typeof targets)[number]>();
  const formationNodesById = new Map(
    (source.formation?.nodes ?? []).map((node) => [node.id, node]),
  );
  for (const item of targets) {
    for (const cid of item.lexical_core_ids ?? []) {
      if (!targetByCoreId.has(cid)) targetByCoreId.set(cid, item);
    }
    for (const fid of item.source_formation_ids ?? []) {
      const fnode = formationNodesById.get(fid);
      for (const cid of fnode?.word?.chain_ids ?? []) {
        if (!targetByFormationChainId.has(cid)) targetByFormationChainId.set(cid, item);
      }
    }
  }
  const sourceTokenByIndex = new Map(
    (document.source?.tokens ?? []).map((t) => [t.index, t]),
  );
  const phraseIdentityByMorpheme = new Map(
    (document.phrase?.token_identities ?? []).map((ti) => [ti.morpheme_index, ti.identity]),
  );
  const characters = Array.from(document.text ?? "");
  function rootChain(chainId: string) {
    let root = chains.get(chainId);
    if (!root) return undefined;
    while (root.parent_chain_id && chains.has(root.parent_chain_id)) root = chains.get(root.parent_chain_id)!;
    return root;
  }
  function targetForChain(chainId: string) {
    const root = rootChain(chainId);
    if (!root) return undefined;
    const target = targetByCoreId.get(root.chain_id)
      ?? targetByFormationChainId.get(root.chain_id)
      ?? targets.find((item) => root.anchor_range && item.char_range && item.char_range[0] <= root.anchor_range[0] && root.anchor_range[1] <= item.char_range[1]);
    // 正文悬浮入口关联外层目标；最小内部对象仍由阅读器在当前位置选择。
    const parentId = (target as { parent_outer_id?: string | null } | undefined)?.parent_outer_id;
    return (parentId ? targetById.get(parentId) : undefined) || target;
  }
  function defineLazyProp<T extends object, K extends keyof T>(targetObj: T, key: K, compute: () => T[K]) {
    let computed = false;
    let value: T[K];
    Object.defineProperty(targetObj, key, {
      enumerable: true,
      configurable: true,
      get() {
        if (!computed) {
          value = compute();
          computed = true;
        }
        return value;
      },
      set(next: T[K]) {
        value = next;
        computed = true;
      },
    });
  }

  const shadowedOperatorIds = new Set(document.construction?.shadowed_l4_operator_ids ?? []);

  const occurrences = (document.morphology?.occurrences ?? []).flatMap((occurrence) => {
    const target = targetForChain(occurrence.chain_id);
    if (!target) return [];
    const foundOps = (occurrence.operator_ids ?? [])
      .filter((id) => !shadowedOperatorIds.has(id))
      .map((id) => operatorLookup.get(id))
      .filter((item): item is { operator: MorphologyOperator; owner: MorphologyChain } => Boolean(item));
    const chosen = foundOps.find((item) => item.operator.kind === occurrence.kind)
      ?? foundOps[foundOps.length - 1];
    if (!chosen) return [];
    const { operator, owner } = chosen;
    // 惰性按需计算并缓存昂贵的 step、connection、entry 与 connectionTree（仅用户实际悬浮/点击该词时求值）。
    let cachedStep: ReturnType<typeof resolveOperatorStep> | undefined;
    let stepComputed = false;
    const getStep = () => {
      if (!stepComputed) {
        cachedStep = resolveOperatorStep(owner, operator, document, allChains);
        stepComputed = true;
      }
      return cachedStep;
    };
    let cachedRawConn: ReturnType<typeof morphologyConnectionDiagram> | undefined;
    let rawConnComputed = false;
    const getRawConn = () => {
      if (!rawConnComputed) {
        cachedRawConn = morphologyConnectionDiagram(operator, owner, document, occurrence.status);
        rawConnComputed = true;
      }
      return cachedRawConn;
    };
    const getVisibleConn = () => {
      const c = getRawConn();
      return c && (c.sentence.length >= 2 || c.branches.length > 0) ? c : null;
    };
    let cachedEntry: MorphologyEntryContent | undefined;
    let entryComputed = false;
    let cachedTree: ReaderMorphologyDetail["connectionTree"] | undefined;
    let treeComputed = false;
    const entityClass = owner.final_state?.entity_class || operator.state_after?.entity_class;
    const baseTags = morphologyTags(operator.kind, operator.state_after?.conjugation_form, operator.evidence);
    const connectorTags = morphologyTags(operator.kind, "", []);
    const baseCandidates = (occurrence.candidates ?? []).map((value) =>
      (morphologyPresentation.label_aliases as Record<string, string>)[value] || value);
    const baseRuleMetadata = {
      stage: operator.stage, executor: operator.executor, ruleGroup: operator.rule_group,
      inputCategory: operator.input_category, outputCategory: operator.output_category,
      terminalMode: operator.terminal_mode, orderRank: operator.order_rank,
    };
    return (occurrence.hit_ranges ?? []).map((range) => {
      const overlapsOperator = !operator.char_range
        || !(range[1] <= operator.char_range[0] || range[0] >= operator.char_range[1]);
      const detail = {
        id: occurrence.id,
        status: occurrence.status,
        tags: overlapsOperator ? baseTags : connectorTags,
        candidates: baseCandidates,
        entityClass,
        ruleMetadata: baseRuleMetadata,
      } as ReaderMorphologyDetail;
      defineLazyProp(detail, "connection", getVisibleConn);
      defineLazyProp(detail, "title", () => {
        const step = getStep();
        return step ? step.conceptTitle : grammaticalConceptTitle(operator);
      });
      defineLazyProp(detail, "surface", () => {
        const step = getStep();
        return step ? step.prototypeForm : operatorPrototypeForm(operator, document.morphemes);
      });
      defineLazyProp(detail, "description", () => {
        const step = getStep();
        return step ? step.description : (operator.description || "");
      });
      defineLazyProp(detail, "highlight", () =>
        morphologyHighlightForToken(getRawConn(), range, operator.operator_id));
      defineLazyProp(detail, "entry", () => {
        if (!entryComputed) {
          const step = getStep();
          cachedEntry = morphologyEntry(operator, document, step?.description, step?.fullTransition);
          entryComputed = true;
        }
        return cachedEntry;
      });
      defineLazyProp(detail, "connectionTree", () => {
        if (!treeComputed) {
          cachedTree = ruleTreeForChain(entityClass, owner);
          treeComputed = true;
        }
        return cachedTree;
      });
      return {
        range,
        targetId: target.id,
        detail,
        role: "grammar" as const,
      };
    });
  });
  const conjugations = (document.morphology?.chains ?? []).flatMap((chain) => {
    const target = targetForChain(chain.chain_id);
    const chainRange = chain.char_range ?? chain.anchor_range;
    if (!target || !chainRange) return [];
    const synthetic = syntheticConjugationStep(chain, chainRange[1], document, chain.operators ?? []);
    const firstOperator = (chain.operators ?? [])[0];
    const syntheticRange: [number, number] = [chainRange[0], firstOperator?.char_range ? firstOperator.char_range[0] : chainRange[0]];
    const syntheticHits: ReaderMorphologyHit[] = synthetic && syntheticRange[0] < syntheticRange[1]
      ? (() => {
        const syntheticSurface = characters.slice(...syntheticRange).join("");
        let cachedSynthDiag: ReturnType<typeof morphologyStemDiagram> | undefined;
        let synthDiagComputed = false;
        const getSynthDiag = () => {
          if (!synthDiagComputed) {
            const raw = morphologyStemDiagram(chain, document, syntheticRange);
            cachedSynthDiag = raw && raw.sentence.length >= 2 ? raw : null;
            synthDiagComputed = true;
          }
          return cachedSynthDiag;
        };
        const makeSyntheticDetail = (tone: "blue" | "grammar"): ReaderMorphologyDetail => {
          const d = {
            id: `${chain.chain_id}:core-conjugation`,
            highlight: {
              unit: `${chain.chain_id}:core`,
              range: syntheticRange,
              segments: [{ range: syntheticRange, tone }],
            },
            status: chain.status,
            title: stemConjugationTitle(chain, firstOperator?.state_before, document),
            surface: syntheticSurface,
            conjugation: synthetic.label,
            description: synthetic.description,
            tags: synthetic.tags,
            candidates: [],
          } as ReaderMorphologyDetail;
          defineLazyProp(d, "connection", getSynthDiag);
          return d;
        };
        if (chain.parent_chain_id !== null) {
          return [{ range: syntheticRange, targetId: target.id, role: "grammar" as const, detail: makeSyntheticDetail("grammar") }];
        }
        const split = classifyInflection(syntheticSurface, syntheticRange, {
          conjugationType: firstOperator?.state_before?.conjugation_type || chain.final_state?.conjugation_type || "",
          conjugationForm: firstOperator?.state_before?.conjugation_form || chain.final_state?.conjugation_form || "",
          lookupForm: chain.lookup_form,
          dictionaryForm: chain.dictionary_form,
          evidence: [],
        });
        const syntheticDetail = makeSyntheticDetail("blue");
        return split
          ? splitHitsForDetail(split, syntheticRange, target.id, syntheticDetail)
          : [{ range: syntheticRange, targetId: target.id, role: "stem" as const, detail: syntheticDetail }];
      })()
      : [];
    const operatorHits = (chain.operators ?? [])
      .filter((operator) => !shadowedOperatorIds.has(operator.operator_id) && operator.kind === "conjugation" && operator.char_range && operator.char_range[0] < operator.char_range[1])
      .flatMap((operator) => {
        const step = resolveOperatorStep(chain, operator, document, document.morphology?.chains ?? []);
        if (step.input === step.output) return [];
        let cachedRawDiag: ReturnType<typeof morphologyStemDiagram> | undefined;
        let rawDiagComputed = false;
        const getRawDiag = () => {
          if (!rawDiagComputed) {
            cachedRawDiag = morphologyStemDiagram(chain, document, operator.char_range);
            rawDiagComputed = true;
          }
          return cachedRawDiag;
        };
        const detail = {
          id: operator.operator_id,
          status: chain.status,
          title: stemConjugationTitle(chain, operator.state_after ?? chain.final_state, document),
          surface: step.prototypeForm || characters.slice(operator.char_range[0], operator.char_range[1]).join(""),
          conjugation: operator.evidence?.includes("unidic:potential") ? step.conceptTitle
            : conjugationFormLabel(operator.state_after?.conjugation_form || chain.final_state?.conjugation_form,
              operator.state_after?.form || chain.final_state?.form),
          description: step.description,
          tags: morphologyTags(operator.kind, operator.state_after?.conjugation_form, operator.evidence),
          candidates: [],
        } as ReaderMorphologyDetail;
        defineLazyProp(detail, "connection", () => {
          const d = getRawDiag();
          return d && d.sentence.length >= 2 ? d : null;
        });
        defineLazyProp(detail, "highlight", () =>
          morphologyHighlightForToken(getRawDiag(), operator.char_range, operator.operator_id));
        if (chain.parent_chain_id !== null) {
          return [{ range: operator.char_range, targetId: target.id, role: "grammar" as const, detail }];
        }
        const surface = characters.slice(operator.char_range[0], operator.char_range[1]).join("");
        const sourceToken = document.morphemes[operator.source_morpheme_range[0]];
        const sourceFields = (sourceToken ? sourceTokenByIndex.get(sourceToken.source_index)?.fields : undefined) ?? [];
        const conjugationType = sourceFields.find((field) => field.name === "cType")?.value
          || operator.state_after?.conjugation_type
          || chain.final_state?.conjugation_type
          || "";
        const conjugationForm = sourceFields.find((field) => field.name === "cForm")?.value
          || operator.state_after?.conjugation_form
          || chain.final_state?.conjugation_form
          || "";
        const splitOptions = {
          conjugationType,
          conjugationForm,
          lookupForm: chain.lookup_form,
          dictionaryForm: chain.dictionary_form,
          evidence: operator.evidence ?? [],
        };
        let split: InflectionSplit | null = null;
        if (
          sourceToken?.char_range
          && operator.char_range[0] < sourceToken.char_range[0]
          && sourceToken.char_range[1] === operator.char_range[1]
        ) {
          // 复合活用词元（如サ变「検索し」）：先拆分末尾活用语素，再将前缀并入不变词干。
          const tokenSplit = classifyInflection(sourceToken.surface, sourceToken.char_range, splitOptions);
          if (tokenSplit?.ending) {
            split = { stem: [operator.char_range[0], tokenSplit.ending[0]], ending: tokenSplit.ending };
          } else if (tokenSplit?.stem) {
            split = { stem: operator.char_range, ending: null };
          }
        } else {
          split = classifyInflection(surface, operator.char_range, splitOptions);
        }
        return splitHitsForDetail(split, operator.char_range, target.id, detail);
      });
    const hits: ReaderMorphologyHit[] = [...syntheticHits, ...operatorHits];
    const sahenVerb = chain.lookup_form?.endsWith("する")
      && document.morphemes?.[chain.anchor_morpheme]?.pos?.[0] === "名詞";
    const phraseFormation = document.phrase?.word_formations?.find((wf) =>
      wf.char_range[0] <= (chain.anchor_range?.[0] ?? -1)
      && (chain.anchor_range?.[1] ?? -1) <= wf.char_range[1]);
    const phraseIdentity = phraseFormation?.overall_identity
      ?? phraseIdentityByMorpheme.get(chain.anchor_morpheme);
    const phraseNonInflecting = phraseIdentity != null
      && ['NOUN', 'PROPN', 'PRON', 'NUM', 'ADP', 'SCONJ', 'CCONJ', 'PUNCT', 'SYM', 'DET', 'INTJ'].includes(phraseIdentity.ud_pos);
    const phraseInflecting = phraseIdentity != null
      && (phraseIdentity.ud_pos === 'VERB' || phraseIdentity.ud_pos === 'ADJ' || phraseIdentity.ud_pos === 'AUX');
    const rawAnchorPos = document.morphemes?.[chain.anchor_morpheme]?.pos?.[0]
      || firstOperator?.state_before?.category || chain.final_state?.category || '';
    const recoveredVerb = Boolean(
      chain.evidence?.includes("unidic_recovery:renyoukei_nominal")
      || chain.operators?.some((op) => op.evidence?.includes("unidic_recovery:renyoukei_nominal"))
    );
    const entryVisible = sahenVerb || recoveredVerb || adverbInflecting(chain)
      || (phraseIdentity != null ? phraseInflecting : !['名詞', '代名詞', '副詞', '接頭辞', '接続詞', '助詞'].includes(rawAnchorPos));
    for (const hit of hits) hit.detail.entryVisible = entryVisible;
    const anchor = chain.anchor_range;
    if (!anchor || hitsCoverRange(hits, anchor)) return hits;
    // 同形词干与无活用词干沿用完整接续图，使链内悬浮保持连续。
    const diagram = morphologyStemDiagram(chain, document, anchor);
    const stem = diagram?.sentence.find((part) => part.unit === `${chain.chain_id}:core` && part.selected);
    if (!stem?.range) return hits;
    const token = document.morphemes[chain.anchor_morpheme];
    const state = (chain.operators ?? []).find((operator) => !isIntrinsicFeature(operator.kind))?.state_before
      ?? chain.final_state;
    const category = token?.pos?.[0] || state?.category || '';
    const inflecting = adverbInflecting(chain)
      || (phraseIdentity != null
        ? phraseInflecting
        : (['動詞', '形容詞', '形状詞', '形容動詞', '助動詞'].includes(category)
          || category === '接尾辞' && ['動詞的', '形容詞的', '形状詞的'].includes(token?.pos?.[1] ?? '')));
    // 非活用词类（含接头辞构词、无后续活用变化的派生名词）且无句中接续连接时，不生成活用卡片。
    if (phraseNonInflecting && !sahenVerb && !adverbInflecting(chain) && (!diagram || diagram.sentence.length < 2)) {
      return hits;
    }
    const surface = characters.slice(...stem.range).join('');
    const prototype = chain.lookup_form || stem.caption || surface;
    return [...hits, {
      range: stem.range,
      targetId: target.id,
      role: "stem" as const,
      detail: {
        id: `${chain.chain_id}:core-conjugation`,
        entryVisible,
        connection: diagram,
        highlight: {
          unit: stem.unit,
          range: stem.range,
          segments: [{ range: stem.range, tone: "blue" as const }],
        },
        status: chain.status,
        title: stemConjugationTitle(chain, state, document),
        surface,
        conjugation: category === '副詞' ? adverbStemLabel(chain)
          : inflecting ? state?.form === 'stem' ? '词干' : conjugationFormLabel(state?.conjugation_form, state?.form, stem.form) : '无活用',
        description: prototype === surface ? '' : transitionDescription(prototype, surface),
        tags: inflecting ? morphologyTags('conjugation', state?.conjugation_form) : [],
        candidates: [],
      },
    }];
  });
  // 接续气泡显示句中实际存在的连接；独立的无活用词沿用词典查询。
  // 对惰性 getter 仅在 entryVisible === false 时才读取 connection 以决定是否过滤，避免全量急切求值。
  return [...occurrences, ...conjugations].flatMap((hit) => {
    if (hit.detail.entryVisible === false) {
      const conn = hit.detail.connection;
      if (conn && conn.sentence.length < 2) hit.detail.connection = null;
      return !hit.detail.connection ? [] : [hit];
    }
    return [hit];
  });
}

export function dictionaryLookupFromSearch(output: QueryOutput, word: string, formId = output.selected_form_id): DictionaryLookup {
  const group = output.groups.find((item) => item.form_id === formId) ?? output.groups[0];
  return {
    query: word,
    observed_form: word,
    reading: output.reading ?? null,
    mode: output.mode || "search",
    forms: output.forms,
    selected_form_id: formId ?? output.forms[0]?.form_id ?? null,
    dictionary_names: output.dictionary_names,
    entries: group?.entries ?? [],
  };
}
