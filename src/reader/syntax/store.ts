import type { DocumentSession, UnitUpdate } from "../session.ts";
import {
  assembleL7CorpusIndex,
  projectUnitL7,
  sliceParagraphL7,
  type CharRange,
  type L7CorpusIndex,
  type L7UnitProjection,
  type ParagraphL7Slice,
} from "./model.ts";

/** 前端 L7 单元投影缓存版本号，投影逻辑变动时递增以避免复用旧结构。 */
export const L7_PROJECTION_VERSION = 1;

export interface L7SessionIndexOptions {
  /** 是否构建 8 类观察现象索引（主阅读器默认关闭以减少整书遍历开销）。 */
  includePhenomena?: boolean;
}

export interface L7SessionIndexStats {
  sessionKey: string;
  cachedUnits: number;
  projectedCount: number;
  cacheHitCount: number;
  version: number;
}

/**
 * 面向整书与异步 DocumentSession 的增量 L7 投影索引缓存：
 * - 按 `sessionId:generation:unitId:artifactRevision:phraseSchema:v{N}` 缓存单单元全局投影；
 * - 单元新增或 revision 更新时仅投影变更单元；
 * - 按索引版本号缓存段落级 L7 切片，避免虚拟滚动时重复全量扫描。
 */
export class L7SessionIndex {
  private readonly includePhenomena: boolean;
  private sessionKey = "";
  private preparedText = "";
  private preparedChars: string[] = [];
  private unitCache = new Map<string, { unitKey: string; range: CharRange; projection: L7UnitProjection }>();
  private indexVersion = 0;
  private lastCorpus: L7CorpusIndex | null = null;
  private paragraphCache = new Map<string, { range: CharRange; version: number; slice: ParagraphL7Slice }>();
  private static readonly MAX_PARAGRAPH_CACHE = 256;
  private projectedCount = 0;
  private cacheHitCount = 0;

  constructor(options: L7SessionIndexOptions = {}) {
    this.includePhenomena = options.includePhenomena ?? false;
  }

  private unitCacheKey(session: DocumentSession, unit: UnitUpdate): string {
    const phraseSchema = unit.document?.phrase?.schema ?? "none";
    return `${session.session_id}:${session.generation}:${unit.unit_id}:${unit.artifact_revision}:${phraseSchema}:v${L7_PROJECTION_VERSION}`;
  }

  /** 清空全部单元与段落缓存（用于切换书籍或销毁视图）。 */
  clear(): void {
    this.sessionKey = "";
    this.preparedText = "";
    this.preparedChars = [];
    this.unitCache.clear();
    this.paragraphCache.clear();
    this.lastCorpus = null;
    this.indexVersion += 1;
  }

  /** 增量同步当前 DocumentSession，仅对新增或变更单元重新投影。 */
  syncSession(session: DocumentSession): L7CorpusIndex {
    const nextSessionKey = `${session.session_id}:${session.generation}:${session.text_version}`;
    let changed = false;

    if (nextSessionKey !== this.sessionKey || session.plan.prepared.text !== this.preparedText) {
      this.sessionKey = nextSessionKey;
      this.preparedText = session.plan.prepared.text;
      this.preparedChars = Array.from(this.preparedText);
      this.unitCache.clear();
      this.paragraphCache.clear();
      this.lastCorpus = null;
      changed = true;
    }

    const activeUnitIds = new Set<string>();
    const orderedProjections: L7UnitProjection[] = [];
    const dirtyRanges: CharRange[] = [];

    session.plan.units.forEach((unitPlan, unitIndex) => {
      const update = session.units[unitPlan.id];
      if (!update || update.stage !== "complete" || !update.document?.phrase) return;
      activeUnitIds.add(unitPlan.id);
      const cacheKey = this.unitCacheKey(session, update);
      const existing = this.unitCache.get(unitPlan.id);
      if (existing && existing.unitKey === cacheKey) {
        this.cacheHitCount += 1;
        orderedProjections.push(existing.projection);
        return;
      }
      const projection = projectUnitL7(this.preparedChars, unitPlan, update, unitIndex);
      this.unitCache.set(unitPlan.id, {
        unitKey: cacheKey,
        range: unitPlan.anchor.char_range,
        projection,
      });
      this.projectedCount += 1;
      orderedProjections.push(projection);
      dirtyRanges.push(unitPlan.anchor.char_range);
      changed = true;
    });

    for (const cachedId of [...this.unitCache.keys()]) {
      if (!activeUnitIds.has(cachedId)) {
        const removed = this.unitCache.get(cachedId);
        if (removed) dirtyRanges.push(removed.range);
        this.unitCache.delete(cachedId);
        changed = true;
      }
    }

    if (!changed && this.lastCorpus) {
      return this.lastCorpus;
    }

    this.indexVersion += 1;
    // 增量失效：仅清除与本次新增或变动单元重叠的段落 L7 切片，避免远端后台单元到达时清空当前视口缓存。
    if (dirtyRanges.length) {
      for (const [key, entry] of this.paragraphCache) {
        const overlapsDirty = dirtyRanges.some(
          (r) => entry.range[0] < r[1] && entry.range[1] > r[0],
        );
        if (overlapsDirty) {
          this.paragraphCache.delete(key);
        } else {
          entry.version = this.indexVersion;
        }
      }
    } else {
      this.paragraphCache.clear();
    }
    this.lastCorpus = assembleL7CorpusIndex(orderedProjections, {
      includePhenomena: this.includePhenomena,
    });
    return this.lastCorpus;
  }

  /** 读取当前聚合索引。 */
  get corpus(): L7CorpusIndex | null {
    return this.lastCorpus;
  }

  /** 当前索引递增版本号，可用于响应式缓存校验。 */
  get version(): number {
    return this.indexVersion;
  }

  /** 按字符区间获取带缓存的段落 L7 切片（有界 LRU，仅失效受变更单元影响的段落）。 */
  sliceParagraph(paraRange: CharRange): ParagraphL7Slice | null {
    if (!this.lastCorpus) return null;
    const key = `${paraRange[0]}:${paraRange[1]}`;
    const cached = this.paragraphCache.get(key);
    if (cached && cached.version === this.indexVersion) {
      this.paragraphCache.delete(key);
      this.paragraphCache.set(key, cached);
      return cached.slice;
    }
    const slice = sliceParagraphL7(this.lastCorpus, paraRange);
    this.paragraphCache.set(key, {
      range: paraRange,
      version: this.indexVersion,
      slice,
    });
    while (this.paragraphCache.size > L7SessionIndex.MAX_PARAGRAPH_CACHE) {
      const oldest = this.paragraphCache.keys().next().value;
      if (oldest === undefined) break;
      this.paragraphCache.delete(oldest);
    }
    return slice;
  }

  /** 读取单测与诊断用的缓存统计。 */
  stats(): L7SessionIndexStats {
    return {
      sessionKey: this.sessionKey,
      cachedUnits: this.unitCache.size,
      projectedCount: this.projectedCount,
      cacheHitCount: this.cacheHitCount,
      version: this.indexVersion,
    };
  }
}
