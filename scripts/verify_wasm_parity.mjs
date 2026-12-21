import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { closeSync, existsSync, openSync, readSync, statSync, readFileSync, rmSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { performance } from "node:perf_hooks";
import { join, resolve } from "node:path";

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
console.log(`[Dict OPFS] 联合 ExactExistenceIndex (RDXEX001) 构建耗时: ${(performance.now() - tIdx0).toFixed(2)} ms`);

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

// 3b. 测试 open_plan + analyze_plan_unit 裁剪投影与 Worker 内查词缓存（query_plan_unit_lookup）
const openedPlan = JSON.parse(wasm.open_plan("parity-doc", sampleSentence, null));
const slimUnitRaw = wasm.analyze_plan_unit(
  openedPlan.plan_handle,
  0,
  null,
  null,
  JSON.stringify(syntheticSource),
);
const slimUnit = JSON.parse(slimUnitRaw);
assert.equal(slimUnit.document.structure_graph.entities.length, 0, "裁剪投影应清理 structure_graph");
assert.equal(slimUnit.lookup.candidate_targets.length, 0, "裁剪投影应清理 candidate_targets");
const slimReadTarget = slimUnit.lookup.outer_targets.find((t) => t.surface === "食べる");
assert.ok(slimReadTarget, "裁剪后仍应保留『食べる』目标");
assert.equal(slimReadTarget.matrix_request.lookup_forms.length, 0, "裁剪后应清理 matrix_request.lookup_forms");
const cachedLookupResult = JSON.parse(
  wasm.query_plan_unit_lookup(openedPlan.plan_handle, 0, slimReadTarget.id, null, null),
);
assert.equal(
  cachedLookupResult.entries.length,
  lookupResult.entries.length,
  "Worker 内缓存查词结果条目数应与完整查询一致",
);
wasm.close_plan(openedPlan.plan_handle);

const targetFallbackResult = JSON.parse(
  wasm.query_target_lookup(JSON.stringify(slimReadTarget), null, null),
);
assert.equal(
  targetFallbackResult.entries.length,
  lookupResult.entries.length,
  "缓存单元水合后单目标重建查词结果应与完整查询一致",
);

console.log(
  `[WASM Analysis & Dict] 命中词典: ${lookupResult.dictionary_names.join(", ")}; 返回条目数=${lookupResult.entries.length}; 裁剪单单元载荷=${slimUnitRaw.length} B`,
);

// 3b. 验证 WASM 加载标准 ZIP `.rkpack`、前端展示段导出与前后分析等价性
const tempPackPath = join(tmpdir(), `readux-wasm-parity-${process.pid}.rkpack`);
const packBuild = spawnSync(
  "python",
  ["-X", "utf8", resolve(ROOT, "scripts/build_knowledge_pack.py"), "--tier", "full", "--out", tempPackPath],
  { cwd: ROOT, encoding: "utf8" },
);
assert.equal(packBuild.status, 0, `生成 WASM 测试 .rkpack 失败: ${packBuild.stderr || packBuild.stdout}`);
const packBytes = readFileSync(tempPackPath);
const beforePackUnit = JSON.parse(
  wasm.analyze_unit(sampleSentence, null, JSON.stringify(syntheticSource), null, null, null),
);
const tPack0 = performance.now();
const loadedPackInfo = JSON.parse(wasm.load_knowledge_pack(new Uint8Array(packBytes)));
const packLoadMs = performance.now() - tPack0;
assert.equal(loadedPackInfo.summary.pack_id, "readux.core.full");
assert.equal(loadedPackInfo.section_digests.l4_morphology.length, 64);
const frontBundle = JSON.parse(wasm.export_frontend_knowledge_bundle());
assert.equal(frontBundle.schema, "readux.frontend-knowledge-pack.v1");
assert.ok(Object.keys(frontBundle.construction_entries.entries).length > 0);
assert.ok(Object.keys(frontBundle.morphology_frontend.operators).length > 0);
const afterPackUnit = JSON.parse(
  wasm.analyze_unit(sampleSentence, null, JSON.stringify(syntheticSource), null, null, null),
);
assert.deepEqual(
  afterPackUnit.document.morphology,
  beforePackUnit.document.morphology,
  "WASM 装载 .rkpack 后 L4 活用分析结果应与改造前一致",
);
assert.deepEqual(
  afterPackUnit.document.phrase,
  beforePackUnit.document.phrase,
  "WASM 装载 .rkpack 后 L7 句法分析结果应与改造前一致",
);
assert.deepEqual(
  afterPackUnit.document.construction,
  beforePackUnit.document.construction,
  "WASM 装载 .rkpack 后 L9 构式分析结果应与改造前一致",
);
rmSync(tempPackPath, { force: true });
console.log(
  `[WASM KnowledgePack] .rkpack (${(packBytes.byteLength / 1024).toFixed(1)} KB) 装载耗时 ${packLoadMs.toFixed(2)} ms，前后分析输出完全一致`,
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
