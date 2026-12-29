import assert from "node:assert/strict";
import { closeSync, existsSync, openSync, readSync, statSync, readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { performance } from "node:perf_hooks";
import { resolve } from "node:path";

import { resolveCargoTargetDir } from "./cargo_target.mjs";

const require = createRequire(import.meta.url);
const ROOT = resolve(import.meta.dirname, "..");
const TARGET_DIR = resolveCargoTargetDir(ROOT);
const wasmPkgPath = resolve(TARGET_DIR, "wasm-pkg-node/readux_wasm.js");

if (!existsSync(wasmPkgPath)) {
  throw new Error(`未找到 WASM Node 包，请先运行 node scripts/build_wasm.mjs (${wasmPkgPath})`);
}

const { ReaduxWasm } = require(wasmPkgPath);

function percentile(sorted, p) {
  if (!sorted.length) return 0;
  const idx = Math.min(sorted.length - 1, Math.floor((sorted.length - 1) * p));
  return sorted[idx];
}

function mountOpfsSimulated(wasm, filePath, deferRebuild = true) {
  const fd = openSync(filePath, "r");
  const size = statSync(filePath).size;
  const readSlice = (offset, length) => {
    const buf = Buffer.allocUnsafe(length);
    const n = readSync(fd, buf, 0, length, offset);
    return new Uint8Array(buf.buffer, buf.byteOffset, n);
  };
  const readBlock = (_bundleId, offset, length) => readSlice(offset, length);
  const t0 = performance.now();
  const infoJson = wasm.mount_kdict_opfs(size, readSlice, readBlock, null, deferRebuild);
  const elapsedMs = performance.now() - t0;
  return { info: JSON.parse(infoJson), elapsedMs, close: () => closeSync(fd) };
}

function hammingHex(aHex, bHex) {
  const a = BigInt(`0x${aHex}`);
  const b = BigInt(`0x${bHex}`);
  let x = a ^ b;
  let count = 0;
  while (x > 0n) {
    count += Number(x & 1n);
    x >>= 1n;
  }
  return count;
}

const tInit0 = performance.now();
const wasm = new ReaduxWasm();
const initMs = performance.now() - tInit0;
console.log(`[Init] ReaduxWasm 实例化耗时: ${initMs.toFixed(2)} ms`);

// 1. 测试编译分析文本与段落指纹一致性（忽略注音、HTML、全角空白）
const mdA = "# 第一章\n\n　｜王塚真唯《おうつかまい》とだけは　目を合わせない。\n\n本を読む。\n";
const mdB = "# 第一章\n\n王塚真唯《おうつかまい》とだけは目を合わせない。\n\n本を読む。\n";
const compiledA = wasm.compile_analysis_text(mdA);
const compiledB = wasm.compile_analysis_text(mdB);

const fpsA = JSON.parse(wasm.compute_paragraph_fingerprints(compiledA));
const fpsB = JSON.parse(wasm.compute_paragraph_fingerprints(compiledB));
assert.equal(fpsA.length, 3);
assert.equal(fpsA[1].para_sha256, fpsB[1].para_sha256, "忽略注音与空白后 para_sha256 必须一致");
assert.equal(fpsA[1].para_simhash_hex, fpsB[1].para_simhash_hex, "para_simhash 必须一致");
assert.equal(
  wasm.normalize_paragraph("<p>　<ruby>王塚真唯<rt>おうつかまい</rt></ruby>とだけは　目を合わせない。</p>"),
  wasm.normalize_paragraph("王塚真唯《おうつかまい》とだけは目を合わせない。"),
);

const fpDiffA = JSON.parse(
  wasm.compute_paragraph_fingerprints("放課後の踊り場で、彼女は静かに窓の外を見つめながら長い息を吐いた。"),
)[0];
const fpDiffB = JSON.parse(
  wasm.compute_paragraph_fingerprints("放課後の踊り場で、彼女は静かに窓の外を見つめながら深い息を吐いた。"),
)[0];
assert.notEqual(fpDiffA.para_sha256, fpDiffB.para_sha256);
const hDist = hammingHex(fpDiffA.para_simhash_hex, fpDiffB.para_simhash_hex);
assert.ok(hDist <= 12, `SimHash 汉明距离过远: ${hDist}`);
console.log(`[Fingerprint] 排版去重与 SimHash 验证通过 (微调段落汉明距离=${hDist})`);

// 2. 挂载词典（测试 starter.kdict 与本地权威 .kdict 的模拟 OPFS 切片挂载与查询）
const handles = [];
const starterPath = resolve(ROOT, "data/dict-sources/starter.kdict");
const starterMount = mountOpfsSimulated(wasm, starterPath);
handles.push(starterMount.close);
console.log(
  `[Dict OPFS] starter.kdict 挂载完成: ${starterMount.info.canonical_count} 词条, 耗时 ${starterMount.elapsedMs.toFixed(2)} ms`,
);

for (const dictFile of ["daijirin.kdict", "shogakukan.kdict", "crown.kdict"]) {
  const fullPath = resolve(ROOT, "data/dict-sources", dictFile);
  if (existsSync(fullPath)) {
    const mounted = mountOpfsSimulated(wasm, fullPath, true);
    handles.push(mounted.close);
    console.log(
      `[Dict OPFS] ${dictFile} (${(statSync(fullPath).size / 1024 / 1024).toFixed(1)} MiB) 零整包拷贝切片挂载耗时: ${mounted.elapsedMs.toFixed(2)} ms (${mounted.info.canonical_count} 词条)`,
    );
  }
}
const tIdx0 = performance.now();
wasm.finalize_dict_mounts();
for (const dictInfo of [starterMount.info]) {
  wasm.extract_or_build_kdict_meta(dictInfo.bundle_id);
}
console.log(
  `[Dict OPFS] 单本 DictMetaIndex (RDXKMT01) 挂载完成: ready=${wasm.ready_meta_count()}, 耗时 ${(performance.now() - tIdx0).toFixed(2)} ms`,
);

const FIELD_NAMES = [
  "pos1", "pos2", "pos3", "pos4", "cType", "cForm", "lForm", "lemma", "orth", "pron", "orthBase",
  "pronBase", "goshu", "iType", "iForm", "fType", "fForm", "iConType", "fConType", "type",
  "kana", "kanaBase", "form", "formBase", "aType", "aConType", "aModType", "lid", "lemma_id",
];
function makeToken(index, surface, charRange, byteRange, rawFeature) {
  const cols = rawFeature.split(",");
  return {
    index,
    surface,
    char_range: charRange,
    byte_range: byteRange,
    lexicon_type: "User",
    left_id: 0,
    right_id: 0,
    word_cost: 0,
    total_cost: 0,
    raw_feature: rawFeature,
    fields: FIELD_NAMES.map((name, i) => ({
      index: i,
      name,
      label: name,
      raw: cols[i] ?? null,
      value: cols[i] && cols[i] !== "*" ? cols[i] : null,
    })),
  };
}

// 3. 测试 frozen UniDic + frozen external (SourceArtifact) 端到端 WASM 后处理与词典目标构建
const sampleSentence = "煙草を食べる。";
const syntheticSource = {
  runs: [
    {
      provider: {
        id: "unidic-cwj-202512",
        version: "2025.12",
        dictionary_sha256: "test",
        field_schema: "unidic-node-29.v1",
        max_grouping_length: 10,
        ignore_space: true,
      },
      char_range: [0, 7],
      token_range: [0, 4],
    },
  ],
  tokens: [
    makeToken(0, "煙草", [0, 2], [0, 6], "名詞,普通名詞,一般,*,*,*,タバコ,煙草,煙草,タバコ,煙草,タバコ,外,*,*,*,*,*,*,体,タバコ,タバコ,タバコ,タバコ,0,*,*,*,*"),
    makeToken(1, "を", [2, 3], [6, 9], "助詞,格助詞,*,*,*,*,ヲ,を,を,オ,を,オ,和,*,*,*,*,*,*,格,ヲ,ヲ,ヲ,ヲ,*,*,*,*,*"),
    makeToken(2, "食べる", [3, 6], [9, 18], "動詞,一般,*,*,下一段-バ行,終止形-一般,タベル,食べる,食べる,タベル,食べる,タベル,和,*,*,*,*,*,*,用,タベル,タベル,タベル,タベル,2,*,*,*,*"),
    makeToken(3, "。", [6, 7], [18, 21], "補助記号,句点,*,*,*,*,*,。,。,*,。,*,記号,*,*,*,*,*,*,補助,*,*,*,*,*,*,*,*,*"),
  ],
};

const analyzed = JSON.parse(
  wasm.analyze_unit(sampleSentence, null, JSON.stringify(syntheticSource), null, null, null),
);
assert.equal(analyzed.used_frozen_unidic, true);
assert.equal(analyzed.document.morphemes.length, 4);
assert.ok(analyzed.lookup.outer_targets.length >= 2, "应生成外层词汇查询目标");
const readTarget = analyzed.lookup.outer_targets.find((t) => t.surface === "食べる");
assert.ok(readTarget, "应识别『食べる』目标");

const lookupResult = JSON.parse(
  wasm.query_lookup_group(JSON.stringify(analyzed.lookup), readTarget.id, null),
);
assert.ok(lookupResult.entries.length >= 1, "应从 OPFS .kdict 返回至少一条释义");

// 3b. 测试 open_plan + analyze_plan_unit_skeleton + resolve_skeletons_batch + query_target_spec
const openedPlan = JSON.parse(wasm.open_plan("parity-doc", sampleSentence, null));
const skelRaw = wasm.analyze_plan_unit_skeleton(
  openedPlan.plan_handle,
  0,
  null,
  null,
  JSON.stringify(syntheticSource),
);
const skelUnit = JSON.parse(skelRaw);
assert.equal(skelUnit.document.structure_graph.entities.length, 0, "裁剪投影应清理 structure_graph");
assert.equal(skelUnit.skeleton.schema, "readux.lookup-skeleton.v1", "骨架 schema 应匹配");
assert.ok(skelUnit.skeleton.candidates.length > 0, "骨架应包含候选集");

const tResolve0 = performance.now();
const resolvedGroups = JSON.parse(
  wasm.resolve_skeletons_batch(
    JSON.stringify([{ skeleton: skelUnit.skeleton, anchor_range: [0, sampleSentence.length] }]),
  ),
);
const resolveMs = performance.now() - tResolve0;
const resolvedGroup = resolvedGroups[0];
assert.equal(resolvedGroup.candidate_targets, undefined, "生产路径不应携带 candidate_targets");
const slimReadTarget = resolvedGroup.outer_targets.find((t) => t.surface === "食べる");
assert.ok(slimReadTarget, "精简目标仍应保留『食べる』");
assert.equal(slimReadTarget.matrix_request, undefined, "生产路径不应携带 matrix_request");
assert.equal(slimReadTarget.queryable, true, "实词目标 queryable 应为 true");
wasm.close_plan(openedPlan.plan_handle);

const specLookupResult = JSON.parse(
  wasm.query_target_spec(
    JSON.stringify({
      observed_form: slimReadTarget.surface,
      lookup_forms: slimReadTarget.lookup_forms,
      pos: slimReadTarget.pos ?? null,
    }),
    null,
    null,
  ),
);
assert.equal(
  specLookupResult.entries.length,
  lookupResult.entries.length,
  "无状态 query_target_spec 结果条目数应与完整查询一致",
);

console.log(
  `[WASM Analysis & Dict] 命中词典: ${lookupResult.dictionary_names.join(", ")}; 返回条目数=${lookupResult.entries.length}; 闭包载荷=${skelRaw.length} B; Stage2合并=${resolveMs.toFixed(2)} ms`,
);

// 4. 性能基准测试
// 4a. 约 5 万字长篇规划与段落指纹性能
const longPara = "放課後の踊り場で、王塚真唯は静かに窓の外を見つめながら「今日は少し風が冷たいね」と呟いた。\n";
const longText = longPara.repeat(1000); // ~50,000 chars, 1000 paragraphs
const tPlan0 = performance.now();
const plan = JSON.parse(wasm.plan_document("bench-book", longText, null));
const planMs = performance.now() - tPlan0;

const tFp0 = performance.now();
const longFps = JSON.parse(wasm.compute_paragraph_fingerprints(longText));
const fpMs = performance.now() - tFp0;
console.log(
  `[Bench 50k chars / 1000 paras] plan_document=${planMs.toFixed(2)} ms (${plan.units.length} units), paragraph_fingerprints=${fpMs.toFixed(2)} ms (${longFps.length} paras)`,
);

// 4b. search 与 analyze_unit 延迟采样
const searchSamples = [];
for (const word of ["読む", "静か", "本", "読む", "静か", "学校", "時間", "言葉", "世界", "彼女"]) {
  const t0 = performance.now();
  JSON.parse(wasm.search(word, null, null));
  searchSamples.push(performance.now() - t0);
}
searchSamples.sort((a, b) => a - b);

const unitSamples = [];
for (let i = 0; i < 30; i++) {
  const t0 = performance.now();
  wasm.analyze_unit(sampleSentence, null, JSON.stringify(syntheticSource), null, null, null);
  unitSamples.push(performance.now() - t0);
}
unitSamples.sort((a, b) => a - b);

console.log(
  `[Bench Query] search p50=${percentile(searchSamples, 0.5).toFixed(2)} ms, p95=${percentile(searchSamples, 0.95).toFixed(2)} ms`,
);
console.log(
  `[Bench Unit] analyze_unit p50=${percentile(unitSamples, 0.5).toFixed(2)} ms, p95=${percentile(unitSamples, 0.95).toFixed(2)} ms`,
);

for (const close of handles) close();
console.log("ALL WASM PARITY & BENCHMARK CHECKS PASSED.");
