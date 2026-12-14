export interface CapsuleActiveRange {
  range: [number, number];
  tone: "blue" | "grammar";
  group?: string;
}

export interface CapsuleFocusInput {
  isSelection?: boolean;
  range: [number, number];
  partRange?: [number, number];
  detailRange?: [number, number];
  contextOffset?: number;
  targetDecision?: string;
  targetId?: string;
  targetKey?: string;
  detailRole?: "stem" | "grammar";
  detail?: {
    id: string;
    highlight?: {
      unit: string;
      range: [number, number];
      segments: { range: [number, number]; tone: "blue" | "grammar" }[];
    };
  } | null;
  component?: {
    key: string;
    range: [number, number];
    decision?: string;
  } | null;
}

/**
 * 根据当前查词会话、细粒度活用切片与组分命中解析胶囊内的高亮分段。
 * 优先采用形态细节自带的 `highlight.segments`（词干蓝 + 活用尾黄，或独立语法算子区间），
 * 其次收敛到局部组分或点选片段，避免点击后半片段时误将整词前半转为黄色。
 */
export function resolveCapsuleFocusRanges(input: CapsuleFocusInput | null | undefined): CapsuleActiveRange[] | undefined {
  if (!input) return undefined;
  if (input.isSelection) {
    if (input.detail?.highlight?.segments.length) {
      const offset = input.range[0];
      return input.detail.highlight.segments.map((segment) => ({
        ...segment,
        range: [segment.range[0] + offset, segment.range[1] + offset] as [number, number],
        group: input.detail!.highlight!.unit,
      }));
    }
    return [
      {
        range: input.range,
        tone: input.detailRole === "grammar" ? "grammar" : "blue",
        group: input.targetKey ?? input.targetId,
      },
    ];
  }
  if (input.detail) {
    if (input.detail.highlight?.segments.length) {
      const offset = input.contextOffset ?? 0;
      return input.detail.highlight.segments.map((segment) => ({
        ...segment,
        range: [segment.range[0] + offset, segment.range[1] + offset] as [number, number],
        group: input.detail!.highlight!.unit,
      }));
    }
    const range = input.detailRange ?? input.partRange ?? input.range;
    return [
      {
        range,
        tone: input.detailRole === "stem" ? "blue" : "grammar",
        group: input.detail.id,
      },
    ];
  }
  if (input.component) {
    return [
      {
        range: input.component.range,
        tone: input.component.decision === "grammar" ? "grammar" : "blue",
        group: input.component.key,
      },
    ];
  }
  if (input.targetDecision === "grammar") {
    return [
      {
        range: input.partRange ?? input.range,
        tone: "grammar",
        group: input.targetId ?? input.targetKey,
      },
    ];
  }
  return [
    {
      range: input.detailRole === "grammar" && input.partRange ? input.partRange : input.range,
      tone: input.detailRole === "grammar" ? "grammar" : "blue",
      group: input.targetKey ?? input.targetId,
    },
  ];
}

export function stemEndingHighlights(
  parts: { range: [number, number]; role?: "stem" | "grammar" }[],
  endingRange: [number, number],
): CapsuleActiveRange[] | null {
  const ordered = [...parts].sort((left, right) => left.range[0] - right.range[0]);
  const stem = ordered.filter((part) => part.role === "stem" && part.range[1] <= endingRange[0])
    .sort((left, right) => right.range[1] - left.range[1])[0];
  if (!stem) return null;
  let stemStart = stem.range[0];
  const stemEnd = stem.range[1];
  for (const part of [...ordered].reverse()) {
    if (part.range[1] === stemStart && part.role === "stem") stemStart = part.range[0];
  }
  const result: CapsuleActiveRange[] = [{ range: [stemStart, stemEnd], tone: "blue" }];
  let end = stemEnd;
  for (const part of ordered) {
    if (part.range[1] <= end) continue;
    if (part.range[0] !== end || part.role !== "grammar") break;
    result.push({ range: part.range, tone: "grammar" });
    end = part.range[1];
    if (end >= endingRange[1]) return result;
  }
  return null;
}

export interface CapsuleGroupRun<T> {
  key: string;
  reading?: string;
  rubySource?: "author" | "analysis";
  parts: T[];
}

export interface CapsuleHighlightSlice<T> {
  key: string;
  active: boolean;
  activeGroup?: string;
  spanRange?: [number, number];
  parts: T[];
}

export type CapsuleRenderBlock<T> =
  | {
      kind: "group";
      key: string;
      active: boolean;
      activeGroup?: string;
      spanRange?: [number, number];
      runs: CapsuleGroupRun<T>[];
    }
  | {
      kind: "ruby";
      key: string;
      reading: string;
      rubySource?: "author" | "analysis";
      slices: CapsuleHighlightSlice<T>[];
    };

function matchActiveRange(
  range: [number, number] | undefined,
  activeRanges: CapsuleActiveRange[],
) {
  if (!range) return undefined;
  return activeRanges.find((candidate) => range[0] < candidate.range[1] && range[1] > candidate.range[0]);
}

function spanForParts<T extends { range?: [number, number] }>(parts: T[]): [number, number] | undefined {
  let start = Infinity;
  let end = -Infinity;
  for (const part of parts) {
    if (!part.range) continue;
    start = Math.min(start, part.range[0]);
    end = Math.max(end, part.range[1]);
  }
  return start < end ? [start, end] : undefined;
}

function mergeSpan(left: [number, number] | undefined, right: [number, number] | undefined): [number, number] | undefined {
  if (!left) return right;
  if (!right) return left;
  return [Math.min(left[0], right[0]), Math.max(left[1], right[1])];
}

export function groupCapsuleRuns<T extends { key: string; text: string; range?: [number, number] }>(
  runs: { key: string; reading?: string; parts: T[] }[],
  activeRanges: CapsuleActiveRange[] = [],
) {
  type Atom = { part: T; run: (typeof runs)[number]; active: boolean; activeGroup?: string };
  const atoms: Atom[] = runs.flatMap((run) => run.parts.map((part) => {
    const active = matchActiveRange(part.range, activeRanges);
    return { part, run, active: Boolean(active), activeGroup: active ? active.group ?? `${active.range[0]}:${active.range[1]}` : undefined };
  }));
  const result: { key: string; active: boolean; activeGroup?: string; runs: CapsuleGroupRun<T>[] }[] = [];
  for (const [index, atom] of atoms.entries()) {
    let group = result[result.length - 1];
    const previous = atoms[index - 1];
    const separated = atom.active && previous?.active && atom.part.range && previous.part.range
      && atom.part.range[0] !== previous.part.range[1];
    if (!group || group.active !== atom.active || group.activeGroup !== atom.activeGroup || separated) {
      group = { key: atom.part.key, active: atom.active, activeGroup: atom.activeGroup, runs: [] };
      result.push(group);
    }
    let run = group.runs[group.runs.length - 1];
    if (!run || run.key !== atom.run.key) {
      run = { key: atom.run.key, reading: atom.run.reading, parts: [] };
      group.runs.push(run);
    }
    run.parts.push(atom.part);
  }
  return result;
}

/**
 * 构建胶囊渲染块，保持跨高亮边界的单个 ruby run 不被拆分为多个带重复 rt 的元素。
 */
export function capsuleRenderBlocks<T extends { key: string; text: string; range?: [number, number] }>(
  runs: { key: string; reading?: string; rubySource?: "author" | "analysis"; parts: T[] }[],
  activeRanges: CapsuleActiveRange[] = [],
): CapsuleRenderBlock<T>[] {
  const blocks: CapsuleRenderBlock<T>[] = [];
  let lastAtomPart: T | undefined;
  let lastAtomActive = false;

  for (const run of runs) {
    const slices: CapsuleHighlightSlice<T>[] = [];
    for (const part of run.parts) {
      const matched = matchActiveRange(part.range, activeRanges);
      const active = Boolean(matched);
      const activeGroup = matched ? matched.group ?? `${matched.range[0]}:${matched.range[1]}` : undefined;
      const separated = active && lastAtomActive && part.range && lastAtomPart?.range
        && part.range[0] !== lastAtomPart.range[1];
      const prevSlice = slices[slices.length - 1];
      if (!prevSlice || prevSlice.active !== active || prevSlice.activeGroup !== activeGroup || separated) {
        slices.push({ key: part.key, active, activeGroup, parts: [part] });
      } else {
        prevSlice.parts.push(part);
      }
      lastAtomPart = part;
      lastAtomActive = active;
    }
    for (const slice of slices) {
      slice.spanRange = spanForParts(slice.parts);
    }

    // 同一注音块内部跨越多个高亮状态时，保持单个 <ruby> 容器避免重复渲染 <rt>
    if (run.reading && slices.length > 1) {
      blocks.push({
        kind: "ruby",
        key: run.key,
        reading: run.reading,
        rubySource: run.rubySource,
        slices,
      });
      continue;
    }

    for (const slice of slices) {
      const prevBlock = blocks[blocks.length - 1];
      const prevRun = prevBlock?.kind === "group" ? prevBlock.runs[prevBlock.runs.length - 1] : undefined;
      const prevPart = prevRun?.parts[prevRun.parts.length - 1];
      const firstPart = slice.parts[0];
      const separated = slice.active && prevBlock?.kind === "group" && prevBlock.active
        && firstPart?.range && prevPart?.range && firstPart.range[0] !== prevPart.range[1];

      if (
        prevBlock?.kind === "group"
        && prevBlock.active === slice.active
        && prevBlock.activeGroup === slice.activeGroup
        && !separated
      ) {
        prevBlock.spanRange = mergeSpan(prevBlock.spanRange, slice.spanRange);
        if (prevRun && prevRun.key === run.key) {
          prevRun.parts.push(...slice.parts);
        } else {
          prevBlock.runs.push({ key: run.key, reading: run.reading, rubySource: run.rubySource, parts: slice.parts });
        }
      } else {
        blocks.push({
          kind: "group",
          key: slice.key,
          active: slice.active,
          activeGroup: slice.activeGroup,
          spanRange: slice.spanRange,
          runs: [{ key: run.key, reading: run.reading, rubySource: run.rubySource, parts: slice.parts }],
        });
      }
    }
  }

  return blocks;
}

/**
 * 在指定字符偏移（例如逻辑句末）将段落胶囊列表拆分为前后两段，
 * 用于在段内句子末尾直接断行插入全宽结构图而不影响其余语句排版与字符坐标。
 */
export function splitCapsulesAtOffset<
  T extends { key: string; text: string; range: [number, number] },
  C extends { key: string; capsuleKey: string | null; parts: T[]; runs: CapsuleGroupRun<T>[] },
>(capsules: C[], offset: number): { before: C[]; after: C[] } {
  const before: C[] = [];
  const after: C[] = [];

  for (const capsule of capsules) {
    const firstPart = capsule.parts[0];
    const lastPart = capsule.parts[capsule.parts.length - 1];
    if (!firstPart || !lastPart) continue;
    if (lastPart.range[1] <= offset) {
      before.push(capsule);
      continue;
    }
    if (firstPart.range[0] >= offset) {
      after.push(capsule);
      continue;
    }

    const leftRuns: CapsuleGroupRun<T>[] = [];
    const rightRuns: CapsuleGroupRun<T>[] = [];
    const leftAllParts: T[] = [];
    const rightAllParts: T[] = [];

    for (const run of capsule.runs) {
      const leftRunParts: T[] = [];
      const rightRunParts: T[] = [];
      for (const part of run.parts) {
        if (part.range[1] <= offset) {
          leftRunParts.push(part);
        } else if (part.range[0] >= offset) {
          rightRunParts.push(part);
        } else {
          const chars = Array.from(part.text);
          const cut = Math.max(0, Math.min(chars.length, offset - part.range[0]));
          if (cut > 0) {
            leftRunParts.push({
              ...part,
              key: `${part.key}:L`,
              text: chars.slice(0, cut).join(""),
              range: [part.range[0], offset] as [number, number],
            });
          }
          if (cut < chars.length) {
            rightRunParts.push({
              ...part,
              key: `${part.key}:R`,
              text: chars.slice(cut).join(""),
              range: [offset, part.range[1]] as [number, number],
            });
          }
        }
      }
      if (leftRunParts.length) {
        leftRuns.push({ ...run, parts: leftRunParts });
        leftAllParts.push(...leftRunParts);
      }
      if (rightRunParts.length) {
        rightRuns.push({ ...run, key: `${run.key}:R`, parts: rightRunParts });
        rightAllParts.push(...rightRunParts);
      }
    }

    if (leftAllParts.length) {
      before.push({
        ...capsule,
        parts: leftAllParts,
        runs: leftRuns,
      });
    }
    if (rightAllParts.length) {
      after.push({
        ...capsule,
        key: `${capsule.key}:splitR`,
        parts: rightAllParts,
        runs: rightRuns,
      });
    }
  }

  return { before, after };
}
