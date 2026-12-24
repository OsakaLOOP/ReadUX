import type { DictEntry, DictionaryLookup, DictionaryLookupRequest, DictionarySense, PosTag } from "../types";
import type { MorphemeToken, RelationExplanation, UnifiedDocument } from "../types/nlp";
import { readerCapsuleRanges } from "../reader/lookupPresentation.ts";
import { getConstructionEntry } from "../reader/construction/config.ts";

export type ParticleResource = {
  entries: {
    id: string; headword: string; reading: string; pronunciation: string;
    variants: { surface: string; subtype: string; note: string }[];
    senses: { id: string; subtype: string; title: string; meaning: string; connection: string; examples: { ja: string; zh: string }[] }[];
  }[];
  rules?: {
    rule_id: string; kind: string; label: string; representation: string; component: string;
    connector: string; variants: { surface: string; subtype: string; note: string }[];
    senses: { id: string; subtype: string; title: string; meaning: string; connection: string; examples: { ja: string; zh: string }[] }[];
  }[];
};
export type TeMigration = {
  mappings: {
    legacy_id: string; kind: "component" | "operator"; headword?: string;
    canonical_operator?: string; representation?: string; component?: string;
    connector?: string; canonical_concept_id: string;
  }[];
};

type TeRule = NonNullable<ParticleResource["rules"]>[number];
let data: ParticleResource = { entries: [] };
let auxiliaryData: ParticleResource = { entries: [] };
let teComponentByHeadword = new Map<string, TeMigration["mappings"][number]>();
let teConstructionsByKind: Record<string, { form: string; component: string }> = {};
let teConstructionRules = new Map<string, TeRule>();
const fallbackPos: PosTag = { major: "助詞", sub1: "*", sub2: "*", sub3: "*" };

/** 由宿主注入助词、助动词、て形迁移映射表与语法概念解说（替代静态 JSON 打包）。 */
export function hydrateParticleEntries(
  particles: ParticleResource | undefined,
  auxiliaries: ParticleResource | undefined,
  teMigration: TeMigration | undefined,
  explanations?: {
    concept_id: string;
    compact_summary?: string;
    function_summary?: string;
    connection?: string;
  }[],
): void {
  data = particles ?? { entries: [] };
  auxiliaryData = { entries: auxiliaries?.entries ?? [] };
  const explanationByConcept = new Map(
    (explanations ?? []).map((item) => [item.concept_id, item]),
  );
  const mappings = teMigration?.mappings ?? [];
  teComponentByHeadword = new Map(
    mappings
      .filter((item) => item.kind === "component" && item.headword)
      .map((item) => [item.headword!, item]),
  );
  const teRules: TeRule[] = mappings
    .filter((item) => item.kind === "operator" && item.canonical_operator && item.representation && item.component)
    .map((item) => {
      const exp = explanationByConcept.get(item.canonical_concept_id);
      return {
        rule_id: item.legacy_id,
        kind: item.canonical_operator!,
        label: item.canonical_operator!,
        representation: item.representation!,
        component: item.component!,
        connector: item.connector ?? "te_connection",
        variants: [],
        senses: [{
          id: `${item.legacy_id}:migration`,
          subtype: "补助动词",
          title: item.representation!,
          meaning: exp?.compact_summary || exp?.function_summary || `接在动词て形后构成补助表达「${item.representation!}」。`,
          connection: exp?.connection || `动词て形 ＋ ${item.component!}`,
          examples: [],
        }],
      };
    });
  teConstructionsByKind = Object.fromEntries(
    teRules.map((rule) => [rule.kind, { form: rule.representation, component: rule.component }]),
  );
  teConstructionRules = new Map(teRules.map((rule) => [rule.kind, rule]));
}

function politeNegativeLookup(document: UnifiedDocument, range: [number, number]): DictionaryLookup | null {
  const occurrence = document.morphology.occurrences.find((item) => item.kind === "polite_negative"
    && range[0] < item.char_range[1] && item.char_range[0] < range[1]);
  if (!occurrence) return null;
  return particleLookup({ word: "ません", observedForm: "ません", reading: "ません",
    pos: { major: "助動詞", sub1: "助動詞", sub2: "*", sub3: "*" },
  }, "ません");
}

function makeSense(item: ParticleResource["entries"][number]["senses"][number]): DictionarySense {
  return {
    sense_id: item.id, marker: null, heading: item.title,
    glosses: [{ lang: "zh", html: item.meaning }], gloss_groups: [], definitions: [],
    tags: [],
    examples: item.examples.map((example) => ({ source: { lang: "ja", html: example.ja }, translation: { lang: "zh", html: example.zh }, note: null })),
    notes: [{ lang: "zh", html: `接续：${item.connection}` }], relations: [], children: [],
  };
}

function makeEntry(entry: ParticleResource["entries"][number], request: DictionaryLookupRequest, subtype: string): DictEntry {
  const key = `ReadUX内置语法词条\u001f${entry.id}`;
  const selected = entry.senses.filter((item) => item.subtype === subtype);
  return {
    entry_key: key, dict_name: "ReadUX 内置语法词条", headword: entry.headword, reading: entry.reading, is_preferred: true,
    definition_html: `<p>${request.word}（${entry.pronunciation}）</p>`, style_profile: "grammar", content_blocks: [],
    match_type: "exact_form", links: [], occurrence_id: key, source_record_index: 0, entry_kind: request.pos?.major === "助動詞" ? "grammar_auxiliary" : "grammar_particle",
    header: { display_form: entry.headword, canonical_form: entry.headword, reading: entry.reading, pronunciations: [],
      scoped_forms: entry.variants.map((item) => ({ form: item.surface, kind: item.subtype, reading: item.surface })),
      pos_tags: [{ kind: "pos", label: request.pos?.major ?? "助詞" }], usage_tags: [], origin: "readux-authored-grammar", short_note: null },
    senses: (selected.length ? selected : entry.senses).map(makeSense), sections: [],
    adapter_diagnostics: { coverage: "authored", warnings: [], omitted: [] },
    match_evidence: { kind: "builtin_particle", query_form: request.word, matched_form: request.word, requested_reading: request.reading ?? null,
      reading_match: "exact", pos_match: "exact", dictionary_local: true, penalties: [], score: 1 },
    raw_definition: null, content_loaded: true, has_definition: true,
  };
}

function constructionLookup(rule: NonNullable<ParticleResource["rules"]>[number], request: DictionaryLookupRequest): DictionaryLookup {
  const entry: ParticleResource["entries"][number] = {
    id: rule.rule_id, headword: rule.representation, reading: rule.representation, pronunciation: rule.representation,
    variants: rule.variants, senses: rule.senses,
  };
  return {
    query: request.word, observed_form: request.observedForm ?? request.word, reading: request.reading ?? rule.representation,
    pos: { ...fallbackPos, ...request.pos, major: "助動詞", sub1: "补助动词" }, mode: "builtin-grammar-rule",
    forms: [{ form_id: `rule:${rule.rule_id}`, display_form: rule.representation, normalized_form: rule.representation, readings: [rule.representation],
      evidence: ["builtin-grammar-rule", `component:${rule.component}`], score: 2, variants: [], dictionaries: [{ dictionary_name: "ReadUX 内置语法规则", available: true }] }],
    dictionary_names: ["ReadUX 内置语法规则"], entries: [makeEntry(entry, request, "补助动词")],
  };
}

export function particleLookup(request: DictionaryLookupRequest, lemma = request.word): DictionaryLookup | null {
  if (!["助詞", "助動詞"].includes(request.pos?.major ?? "")) return null;
  const library = request.pos?.major === "助動詞" ? auxiliaryData : data;
  let entry = library.entries.find((entry) => entry.headword === lemma
    && request.pos?.major === "助動詞") ?? library.entries.find((entry) => entry.headword === request.word
    && entry.senses.some((sense) => sense.subtype === request.pos?.sub1))
    ?? library.entries.find((entry) => entry.variants.some((variant) => variant.surface === request.word && variant.subtype === request.pos?.sub1))
    ?? (lemma !== request.word
      ? library.entries.find((entry) => entry.headword === lemma && entry.senses.some((sense) => sense.subtype === request.pos?.sub1))
      : undefined)
    ?? (request.pos?.sub1 === "*"
      ? library.entries.find((entry) => entry.headword === lemma || entry.headword === request.word)
      : undefined);
  if (!entry && request.pos?.major === "助動詞") {
    const component = teComponentByHeadword.get(lemma);
    if (component) {
      const matchedRule = [...teConstructionRules.values()].find(
        (rule) => rule.component === component.headword,
      );
      const firstSense = matchedRule?.senses[0];
      entry = {
        id: component.legacy_id,
        headword: component.headword!, reading: component.headword!, pronunciation: component.headword!,
        variants: [], senses: [{
          id: `${component.legacy_id}:migration`,
          subtype: "助動詞",
          title: component.headword!,
          meaning: firstSense?.meaning || `接在动词て形后的补助动词「${component.headword!}」。`,
          connection: firstSense?.connection || `动词て形 ＋ ${component.headword!}`,
          examples: firstSense?.examples ?? [],
        }],
      };
    }
  }
  if (!entry) return null;
  const subtype = request.pos?.major === "助動詞" ? "助動詞" : request.pos?.sub1 ?? "*";
  return {
    query: request.word, observed_form: request.observedForm ?? request.word, reading: request.reading ?? entry.reading,
    pos: { ...fallbackPos, ...request.pos, sub1: subtype }, mode: "builtin-grammar",
    forms: [{ form_id: `particle:${entry.id}`, display_form: entry.headword, normalized_form: entry.headword, readings: [entry.reading],
      evidence: ["builtin-grammar-entry"], score: 1, variants: [], dictionaries: [{ dictionary_name: "ReadUX 内置语法词条", available: true }] }],
    dictionary_names: ["ReadUX 内置语法词条"], entries: [makeEntry(entry, request, subtype)],
  };
}

/** 优先消费 L9 RelationExplanation 生成结合本句格框与助词叠加栈的词条视图，无句法分析时再回退至静态 particles.json。 */
export function l9RelationParticleLookup(
  morpheme: MorphemeToken,
  document?: UnifiedDocument,
): DictionaryLookup | null {
  const relations: RelationExplanation[] = document?.construction?.relation_explanations ?? [];
  if (!relations.length) return null;
  const [ms, me] = morpheme.char_range;
  const matched = relations
    .filter(
      (rel) =>
        rel.representative_range[1] > rel.representative_range[0]
        && ms < rel.representative_range[1]
        && rel.representative_range[0] < me
        && (rel.representative_range[0] !== rel.source_range[0] || rel.representative_range[1] !== rel.source_range[1]),
    )
    .sort((a, b) => ((b.particle_stack?.length ?? 0) - (a.particle_stack?.length ?? 0))
      || ((b.representative_range[1] - b.representative_range[0]) - (a.representative_range[1] - a.representative_range[0])))[0];
  if (!matched) return null;
  const entry = getConstructionEntry(matched.entry_id);
  if (!entry) return null;

  const vars: Record<string, string> = {
    source: matched.source_surface,
    marker: matched.representative_surface,
    target: matched.target_surface,
    stack: (matched.particle_stack ?? []).map((l) => l.surface).join(" ＋ "),
  };
  const render = (tpl: string) => tpl.replace(/\{([a-zA-Z0-9_]+)\}/g, (_, k: string) => vars[k] ?? "");
  const resolvedSense = matched.resolved_sense_id
    ? entry.senses.find((s) => s.id === matched.resolved_sense_id)
    : undefined;
  const meaning = resolvedSense
    ? (render(resolvedSense.contextual_template).trim() || resolvedSense.generic)
    : (render(entry.summary.contextual_template).trim() || entry.summary.generic);
  const stackNote = (matched.particle_stack?.length ?? 0) >= 2
    ? `叠加层次：${matched.particle_stack!.map((l) => `${l.surface}（${l.role_label}）`).join(" ＋ ")}`
    : "";
  const senses: DictionarySense[] = [{
    sense_id: `${entry.id}:${resolvedSense?.id ?? "primary"}`,
    marker: null,
    heading: resolvedSense?.title ?? entry.function_title,
    glosses: [{ lang: "zh", html: meaning }],
    gloss_groups: [],
    definitions: [],
    tags: [],
    examples: entry.examples.slice(0, 2).map((ex) => ({
      source: { lang: "ja", html: ex.ja },
      translation: { lang: "zh", html: ex.zh },
      note: null,
    })),
    notes: [
      ...(stackNote ? [{ lang: "zh", html: stackNote }] : []),
      ...entry.connections.slice(0, 2).map((c) => ({ lang: "zh", html: `接续：${c.text}` })),
    ],
    relations: [],
    children: [],
  }];
  const key = `ReadUX内置语法词条\u001f${entry.id}`;
  const displaySurface = matched.representative_surface || morpheme.surface;
  return {
    query: displaySurface,
    observed_form: displaySurface,
    reading: morpheme.reading ?? displaySurface,
    pos: { major: morpheme.pos[0] ?? "助詞", sub1: morpheme.pos[1] ?? "*", sub2: "*", sub3: "*" },
    mode: "l9-relation-grammar",
    forms: [{
      form_id: `l9:${entry.id}`,
      display_form: displaySurface,
      normalized_form: entry.canonical_form,
      readings: [displaySurface],
      evidence: ["l9-relation-explanation"],
      score: 2,
      variants: [],
      dictionaries: [{ dictionary_name: "ReadUX 句级语法词条", available: true }],
    }],
    dictionary_names: ["ReadUX 句级语法词条"],
    entries: [{
      entry_key: key,
      dict_name: "ReadUX 句级语法词条",
      headword: displaySurface,
      reading: displaySurface,
      is_preferred: true,
      definition_html: `<p>${meaning}</p>`,
      style_profile: "grammar",
      content_blocks: [],
      match_type: "exact_form",
      links: [],
      occurrence_id: key,
      source_record_index: 0,
      entry_kind: "grammar_particle",
      header: {
        display_form: displaySurface,
        canonical_form: entry.canonical_form,
        reading: displaySurface,
        pronunciations: [],
        scoped_forms: [],
        pos_tags: [{ kind: "pos", label: entry.category_label_override || "句法关系" }],
        usage_tags: [],
        origin: "readux-authored-grammar",
        short_note: matched.refined_role_title,
      },
      senses,
      sections: [],
      adapter_diagnostics: { coverage: "authored", warnings: [], omitted: [] },
      match_evidence: {
        kind: "l9_relation",
        query_form: displaySurface,
        matched_form: displaySurface,
        requested_reading: morpheme.reading ?? null,
        reading_match: "exact",
        pos_match: "exact",
        dictionary_local: true,
        penalties: [],
        score: 2,
      },
      raw_definition: null,
      content_loaded: true,
      has_definition: true,
    }],
  };
}

export function grammarMorphemeLookup(morpheme: MorphemeToken, document?: UnifiedDocument): DictionaryLookup | null {
  const combined = document && politeNegativeLookup(document, morpheme.char_range);
  if (combined) return combined;
  const fromL9 = l9RelationParticleLookup(morpheme, document);
  if (fromL9) return fromL9;
  const aspectualIru = document?.morphology.chains.some((chain) => chain.role === "functional"
    && chain.operators.some((operator) => ["te_iru", "contracted_te_iru"].includes(operator.kind)
      && operator.char_range[0] <= morpheme.char_range[0] && morpheme.char_range[1] <= operator.char_range[1]));
  if (aspectualIru && morpheme.pos[0] === "動詞" && morpheme.lemma === "居る") {
    return particleLookup({ word: "いる", observedForm: morpheme.surface, reading: morpheme.reading ?? undefined,
      pos: { major: "助動詞", sub1: "助動詞", sub2: "*", sub3: "*" },
    }, "いる");
  }
  return particleLookup({ word: morpheme.surface, observedForm: morpheme.surface, reading: morpheme.reading ?? undefined,
    pos: { major: morpheme.pos[0] ?? "*", sub1: morpheme.pos[1] ?? "*", sub2: morpheme.pos[2] ?? "*", sub3: morpheme.pos[3] ?? "*" },
  }, morpheme.lemma ?? morpheme.surface);
}

function selectedMorpheme(morphemes: MorphemeToken[], selectedRange: [number, number]) {
  const overlapping = morphemes.filter((item) => selectedRange[0] < item.char_range[1]
    && selectedRange[1] > item.char_range[0]);
  return overlapping.find((item) => item.char_range[0] === selectedRange[0]
    && item.char_range[1] === selectedRange[1])
    ?? overlapping.find((item) => selectedRange[0] >= item.char_range[0]
      && selectedRange[1] <= item.char_range[1])
    ?? overlapping[overlapping.length - 1];
}

function selectedOccurrence(document: UnifiedDocument, selectedRange: [number, number], detailId?: string) {
  const occurrences = document.morphology.occurrences;
  return occurrences.find((item) => item.id === detailId || item.operator_ids.includes(detailId ?? ""))
    ?? occurrences.find((item) => (teConstructionsByKind[item.kind] || item.kind === "volitional")
      && selectedRange[0] < item.char_range[1] && selectedRange[1] > item.char_range[0]);
}

function teConstructionLookups(document: UnifiedDocument, selectedRange: [number, number], detailId?: string): DictionaryLookup[] | null {
  const occurrence = selectedOccurrence(document, selectedRange, detailId);
  const construction = occurrence && teConstructionsByKind[occurrence.kind];
  if (!occurrence || !construction) return null;
  const rule = teConstructionRules.get(occurrence.kind);
  const combined = rule
    ? constructionLookup(rule, { word: construction.form, observedForm: construction.form, reading: construction.form, pos: { major: "助動詞", sub1: "补助动词", sub2: "*", sub3: "*" } })
    : particleLookup({ word: construction.form, observedForm: construction.form, reading: construction.form,
    pos: { major: "助動詞", sub1: "助動詞", sub2: "*", sub3: "*" },
  }, construction.form);
  if (!combined) return null;

  const parts = occurrence.hit_ranges.map((range) => document.morphemes.find((item) =>
    item.char_range[0] === range[0] && item.char_range[1] === range[1])).filter((item): item is MorphemeToken => Boolean(item));
  const selected = selectedMorpheme(parts, selectedRange);
  const component = selected && ["て", "で"].includes(selected.surface)
    ? grammarMorphemeLookup(selected, document)
    : particleLookup({ word: construction.component, observedForm: selected?.surface ?? construction.component,
      reading: selected?.reading ?? undefined,
      pos: { major: "助動詞", sub1: "助動詞", sub2: "*", sub3: "*" },
    }, construction.component);
  return [combined, ...(component ? [component] : [])];
}

function volitionalLookup(document: UnifiedDocument, selectedRange: [number, number], detailId?: string): DictionaryLookup | null {
  const occurrence = selectedOccurrence(document, selectedRange, detailId);
  if (occurrence?.kind !== "volitional") return null;
  const selected = document.morphemes.find((item) => selectedRange[0] < item.char_range[1]
    && selectedRange[1] > item.char_range[0]);
  return particleLookup({ word: "う", observedForm: selected?.surface ?? "う", reading: selected?.reading ?? undefined,
    pos: { major: "助動詞", sub1: "助動詞", sub2: "*", sub3: "*" },
  }, "う");
}

function nodeLookups(document: UnifiedDocument, selectedRange: [number, number]): DictionaryLookup[] | null {
  const morphemes = document.morphemes;
  for (let index = 0; index < morphemes.length - 1; index += 1) {
    const no = morphemes[index];
    const de = morphemes[index + 1];
    if (no.surface !== "の" || de.surface !== "で" || no.char_range[1] !== de.char_range[0]) continue;
    if (selectedRange[0] >= de.char_range[1] || selectedRange[1] <= no.char_range[0]) continue;
    const combined = particleLookup({ word: "ので", observedForm: "ので", reading: "ので",
      pos: { major: "助詞", sub1: "接続助詞", sub2: "*", sub3: "*" },
    });
    const selected = selectedMorpheme([no, de], selectedRange);
    const component = selected === no
      ? particleLookup({ word: "の", observedForm: no.surface, reading: no.reading ?? "の",
        pos: { major: "助詞", sub1: "準体助詞", sub2: "*", sub3: "*" },
      })
      : particleLookup({ word: "で", observedForm: de.surface, reading: de.reading ?? "で",
        pos: { major: "助詞", sub1: "接続助詞", sub2: "*", sub3: "*" },
      });
    return combined ? [combined, ...(component ? [component] : [])] : null;
  }
  return null;
}

/** 复合语法链先显示整体表达，再显示当前选中的组成项。 */
export function chainGrammarLookups(
  target: { id: string; char_range: [number, number]; lexical_core_ids: string[]; source_formation_ids: string[] },
  document: UnifiedDocument,
  selection?: { detailId?: string; range?: [number, number] },
): DictionaryLookup[] {
  const detailRange = selection?.detailId
    ? document.morphology.occurrences.find((item) => item.id === selection.detailId)?.hit_ranges[0]
      ?? document.morphology.chains.flatMap((chain) => chain.operators)
        .find((operator) => operator.operator_id === selection.detailId)?.char_range
    : undefined;
  const selectedRange = selection?.range ?? detailRange ?? target.char_range;
  const politeNegative = politeNegativeLookup(document, selectedRange);
  if (politeNegative) return [politeNegative];
  const teConstruction = teConstructionLookups(document, selectedRange, selection?.detailId);
  if (teConstruction) return teConstruction;
  const volitional = volitionalLookup(document, selectedRange, selection?.detailId);
  if (volitional) return [volitional];
  const node = nodeLookups(document, selectedRange);
  if (node) return node;

  const selected = document.morphemes.find((item) => selectedRange[0] <= item.char_range[0]
    && item.char_range[1] <= selectedRange[1]);
  const lookup = selected ? grammarMorphemeLookup(selected, document) : null;
  if (lookup) return [lookup];

  const capsuleRange = readerCapsuleRanges([target], document)[0]?.range ?? target.char_range;
  const related = document.morphemes.filter((item) => capsuleRange[0] <= item.char_range[0]
    && item.char_range[1] <= capsuleRange[1] && selectedRange[0] <= item.char_range[0]
    && item.char_range[1] <= selectedRange[1]).map((item) => grammarMorphemeLookup(item, document))
    .find((item): item is DictionaryLookup => Boolean(item));
  return related ? [related] : [];
}
