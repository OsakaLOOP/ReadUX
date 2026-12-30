/**
 * 轻量纯 Node `.rkpack` 标准 ZIP 解析辅助模块（零第三方依赖）。
 *
 * 读取 `process.env.READUX_KNOWLEDGE_PACK` 或默认 `packs/free.rkpack`，
 * 解压并组装 `readux.frontend-knowledge-pack.v1` 水合对象供 Node 单测与 Vite 开发/构建插件共用。
 */
import { existsSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import { inflateRawSync } from "node:zlib";

const ROOT = resolve(import.meta.dirname, "..");

export function resolveDefaultRkpackPath(root = ROOT) {
  const envPath = process.env.READUX_KNOWLEDGE_PACK?.trim();
  if (envPath) {
    const abs = resolve(envPath);
    if (!existsSync(abs)) {
      throw new Error(`环境变量 READUX_KNOWLEDGE_PACK 指向的文件不存在：${abs}`);
    }
    return { path: abs, origin: "env_override" };
  }
  const freePath = resolve(root, "packs/free.rkpack");
  if (!existsSync(freePath)) {
    throw new Error(`默认基线知识包不存在：${freePath}`);
  }
  return { path: freePath, origin: "embedded_baseline" };
}

/**
 * 解析标准 ZIP 中央目录并提取全部条目（支持 Stored=0 与 Deflate=8）。
 */
export function readZipEntries(buffer) {
  const buf = Buffer.isBuffer(buffer) ? buffer : Buffer.from(buffer);
  // 从末尾向前定位 End of Central Directory (0x06054b50)
  const minOffset = Math.max(0, buf.length - 65557);
  let eocdOffset = -1;
  for (let i = buf.length - 22; i >= minOffset; i -= 1) {
    if (buf.readUInt32LE(i) === 0x06054b50) {
      eocdOffset = i;
      break;
    }
  }
  if (eocdOffset < 0) {
    throw new Error("无效的 ZIP/.rkpack 文件：未找到中央目录结束记录");
  }

  const totalEntries = buf.readUInt16LE(eocdOffset + 10);
  const cdOffset = buf.readUInt32LE(eocdOffset + 16);
  const entries = new Map();

  let cursor = cdOffset;
  for (let i = 0; i < totalEntries; i += 1) {
    if (buf.readUInt32LE(cursor) !== 0x02014b50) {
      throw new Error("无效的 ZIP/.rkpack 文件：中央目录头损坏");
    }
    const method = buf.readUInt16LE(cursor + 10);
    const compSize = buf.readUInt32LE(cursor + 20);
    const nameLen = buf.readUInt16LE(cursor + 28);
    const extraLen = buf.readUInt16LE(cursor + 30);
    const commentLen = buf.readUInt16LE(cursor + 32);
    const localHeaderOffset = buf.readUInt32LE(cursor + 42);
    const name = buf.subarray(cursor + 46, cursor + 46 + nameLen).toString("utf8");
    cursor += 46 + nameLen + extraLen + commentLen;

    if (buf.readUInt32LE(localHeaderOffset) !== 0x04034b50) {
      throw new Error(`无效的 ZIP/.rkpack 文件：条目 ${name} 本地头损坏`);
    }
    const localNameLen = buf.readUInt16LE(localHeaderOffset + 26);
    const localExtraLen = buf.readUInt16LE(localHeaderOffset + 28);
    const dataStart = localHeaderOffset + 30 + localNameLen + localExtraLen;
    const rawSlice = buf.subarray(dataStart, dataStart + compSize);

    let data;
    if (method === 0) {
      data = Buffer.from(rawSlice);
    } else if (method === 8) {
      data = inflateRawSync(rawSlice);
    } else {
      throw new Error(`不支持的 ZIP 压缩算法 method=${method} (${name})`);
    }
    entries.set(name, data);
  }
  return entries;
}

function readJsonEntry(entries, name, required = true) {
  const raw = entries.get(name);
  if (!raw) {
    if (required) throw new Error(`.rkpack 缺少必需段：${name}`);
    return null;
  }
  return JSON.parse(raw.toString("utf8"));
}

export function extractFrontendBundleFromRkpack(packPath, origin = "embedded_baseline") {
  const packBytes = readFileSync(packPath);
  const entries = readZipEntries(packBytes);
  const manifest = readJsonEntry(entries, "manifest.json", true);
  const l9Entries = readJsonEntry(entries, "sections/l9_entries.json", true);
  const morphFront = readJsonEntry(entries, "sections/morphology_frontend.json", false);
  const grammarFront = readJsonEntry(entries, "sections/grammar_frontend.json", false);

  return {
    schema: "readux.frontend-knowledge-pack.v1",
    origin,
    pack_summary: {
      pack_id: manifest.pack_id,
      kind: manifest.kind,
      tier: manifest.tier,
      pack_version: manifest.pack_version,
      generated_at: manifest.generated_at,
      signature_status: entries.has("manifest.sig") ? "present" : "unsigned",
      section_digests: manifest.section_digests ?? {},
    },
    section_digests: manifest.section_digests ?? {},
    construction_entries: l9Entries,
    morphology_frontend: morphFront,
    grammar_frontend: grammarFront,
  };
}
