import type { DictEntry, DictionaryLookup } from "../types";
import { loadGuideJson } from "./loadJson";

type GuideDictionaryPackage = { schema: string; entries: Record<string, DictEntry> };
const dictionaryLoads = new Map<string, Promise<GuideDictionaryPackage>>();

function guideDictionaryUrl(lessonId: string): string {
  const base = (import.meta.env?.BASE_URL ?? "/").replace(/\/?$/, "/");
  const file =
    lessonId === "grammar-stage11"
      ? "lesson-stage11-dictionary.json"
      : lessonId === "grammar-2.1"
        ? "lesson-2-1-dictionary.json"
        : "lesson-1-1-dictionary.json";
  return `${base}guides/${file}`;
}

async function loadPackage(lessonId: string) {
  const url = guideDictionaryUrl(lessonId);
  let pending = dictionaryLoads.get(lessonId);
  if (!pending) {
    pending = loadGuideJson<GuideDictionaryPackage>(url).then((value) => {
      if (value.schema !== "readux.grammar-guide-dictionary.v1") throw new Error("语法指南词典快照版本无效");
      return value;
    }).catch((error: unknown) => { dictionaryLoads.delete(lessonId); throw error; });
    dictionaryLoads.set(lessonId, pending);
  }
  return pending;
}

export async function hydrateGuideLookup(lookup: DictionaryLookup, entryKeys: string[], lessonId: string) {
  const dictionary = await loadPackage(lessonId);
  return {
    ...lookup,
    entries: entryKeys.map((key) => dictionary.entries[key]).filter((entry): entry is DictEntry => Boolean(entry)),
  };
}

export async function guideLinkedLookup(target: string, lessonId: string): Promise<DictionaryLookup | null> {
  const dictionary = await loadPackage(lessonId);
  const entries = Object.values(dictionary.entries).filter((entry) => entry.entry_key === target || entry.headword === target);
  if (!entries.length) return null;
  return { query: entries[0].headword, reading: entries[0].reading, mode: "static-link", forms: [], dictionary_names: [...new Set(entries.map((entry) => entry.dict_name))], entries };
}
