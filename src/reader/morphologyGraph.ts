import { hierarchy, tree } from "d3-hierarchy";
import type { ConnectionDiagram, ConnectionGroupView, SentenceChainPart } from "./morphologyBubble.ts";

export interface GraphLine {
  text: string; kind: "main" | "secondary" | "actual";
  runs?: { text: string; lang: "zh-CN" | "ja"; role: "label" | "form" | "arrow" }[];
}
export interface GraphNode {
  id: string; mergeId?: string; x: number; y: number; width: number; height: number; lines: GraphLine[];
  kind: "group" | "connector" | "target" | "predecessor" | "sentence";
  matched: boolean; inserted?: boolean; opacity: number;
  compact?: boolean;
  compactPathId?: string;
  range?: [number, number];
  stackedLabel?: string;
  toggleWidth?: number;
  action?: { key: string; expanded: boolean; count: number; matchedCount: number };
  list?: { id: string; label: string; condition: string; actual?: string; examples?: string[]; matched: boolean; height: number }[];
}
export interface GraphLink {
  id: string; source: string; target: string; vertical?: boolean; matched: boolean;
  label?: string; arrow?: boolean; opacity?: number;
}
export interface GraphRowGroup {
  id: string;
  entryId: string;
  label: string;
  surface: string;
  range?: [number, number];
  x: number;
  y: number;
  width: number;
  height: number;
  matched: boolean;
}
export interface MorphologyGraphLayout {
  width: number;
  height: number;
  nodes: GraphNode[];
  links: GraphLink[];
  rowGroups?: GraphRowGroup[];
}
interface RuleNode {
  id: string; mergeId?: string; label: string; kind: GraphNode["kind"]; width: number; height: number;
  matched: boolean; compact?: boolean; compactPathId?: string; children?: RuleNode[]; group?: ConnectionGroupView; list?: GraphNode["list"];
  hidden?: boolean; toggleWidth?: number;
}

const MAX_RULE_CARD_WIDTH = 248;
const MIN_RULE_CARD_WIDTH = 148;
const MIN_COMPACT_RULE_CARD_WIDTH = 112;

// 优先用 canvas 实际测量；节点测试环境无 canvas 时回退到按字符宽度的估算。
let context: CanvasRenderingContext2D | null | undefined;
try {
  context ??= typeof document !== "undefined" ? document.createElement("canvas").getContext("2d") : null;
} catch { context = null; }
function textWidth(text: string, size = 12, font: "ui" | "ja" = "ja", weight = "") {
  const fallback = () => Array.from(text).reduce((width, character) => width + (character.codePointAt(0)! > 0x2ff ? size : size * .57), 0);
  if (!context) return fallback();
  const ui = getComputedStyle(document.documentElement).getPropertyValue("--font-ui").trim() || "sans-serif";
  const ja = getComputedStyle(document.documentElement).getPropertyValue("--font-ja").trim() || ui;
  context.font = `${weight ? `${weight} ` : ""}${size}px ${font === "ui" ? ui : ja}`;
  return context.measureText(text).width;
}

/** 按浏览器换行语义切分片段，保留连续 ASCII 词及行尾禁则标点并预留子像素容差。 */
function wrap(text: string, width: number, size = 11, font: "ui" | "ja" = "ui"): string[] {
  if (!text) return [];
  const safeWidth = Math.max(24, width - 4);
  const rawTokens = text.match(/[A-Za-z0-9_+-]+|\s+|./gu) ?? Array.from(text);
  const tokens: string[] = [];
  for (const token of rawTokens) {
    if (tokens.length && /^[）)」』】、。，．・·：；!?！？]$/u.test(token)) {
      tokens[tokens.length - 1] += token;
    } else if (tokens.length && /^[（(「『【]$/u.test(tokens[tokens.length - 1])) {
      tokens[tokens.length - 1] += token;
    } else {
      tokens.push(token);
    }
  }
  const lines: string[] = [];
  let line = "";
  for (const token of tokens) {
    if (line && textWidth(line + token, size, font) > safeWidth) {
      lines.push(line.trimEnd());
      line = token.trimStart();
    } else {
      line += token;
    }
    while (textWidth(line, size, font) > safeWidth && Array.from(line).length > 1) {
      const chars = Array.from(line);
      let cut = chars.length - 1;
      while (cut > 1 && textWidth(chars.slice(0, cut).join(""), size, font) > safeWidth) cut--;
      lines.push(chars.slice(0, cut).join(""));
      line = chars.slice(cut).join("");
    }
  }
  if (line.trim()) lines.push(line.trimEnd());
  return lines;
}
function categoryOrder(label: string) {
  if (/动词／助动词|^动词|^動詞/.test(label)) return 0;
  if (/形容|形状詞|形容動詞/.test(label)) return 1;
  if (/名词|名詞|体言|代词|代名詞/.test(label)) return 2;
  if (/副词|副詞/.test(label)) return 3;
  if (/助动词|助動詞/.test(label)) return 4;
  if (/文言|古典/.test(label)) return 5;
  return 6;
}
function adjectiveOrder(label: string) {
  if (/い形容|イ形容/.test(label)) return 0;
  if (/な形容|ナ形容|形状詞|形容動詞/.test(label)) return 1;
  return 2;
}
/** 用 D3 的树布局计算分类卡片间距，连接方向从前项指向右侧词条。 */
export function layoutConnectionRules(diagram: ConnectionDiagram, expanded: string | null): MorphologyGraphLayout {
  if (!diagram.branches.length) return { width: 0, height: 0, nodes: [], links: [] };
  const categories = diagram.branches.flatMap((branch) => branch.groups);
  const groupToggleWidth = (group: ConnectionGroupView) => {
    if (!group.paths.some((path) => !path.matched)) return 0;
    const matchedCount = group.paths.filter((path) => path.matched).length;
    const badgeText = `${matchedCount}/${group.paths.length}`;
    return Math.ceil(8 + 12 + textWidth(badgeText, 11, "ui") + 8);
  };
  const formatExamples = (path: { examples?: string[] }) => (path.examples?.length ? `例：${path.examples.join(" / ")}` : "");
  const hasExamples = categories.some((group) => group.paths.some((path) => Boolean(path.examples?.length)));
  const maxRuleCardWidth = hasExamples ? 304 : MAX_RULE_CARD_WIDTH;
  const isCompactGroup = (group: ConnectionGroupView) => {
    if (group.paths.some((path) => !path.matched) || group.paths.length !== 1) return false;
    const path = group.paths[0];
    const condition = path.condition === path.label ? "" : path.condition;
    return !condition && !path.actual && !path.examples?.length;
  };
  const minRuleWidth = categories.every(isCompactGroup) ? MIN_COMPACT_RULE_CARD_WIDTH : MIN_RULE_CARD_WIDTH;
  const groupWidth = Math.ceil(Math.max(minRuleWidth, ...categories.map((group) => {
    if (isCompactGroup(group)) {
      return Math.max(
        textWidth(group.label, 11, "ui", "500") + 24,
        textWidth(group.paths[0].label, 12, "ui", "500") + 24,
      );
    }
    const toggleW = groupToggleWidth(group);
    const labelW = textWidth(group.label, 12, "ui", "500");
    // 保证左侧折叠计数徽章与标题在最窄情况下也不重叠。
    const headerMin = toggleW ? Math.max(labelW + toggleW + 14, labelW + 24) : labelW + 24;
    return Math.max(
      headerMin,
      ...group.paths.flatMap((path) => {
        const exampleText = formatExamples(path);
        return [
          textWidth(path.label, 12, "ui") + (path.actual ? textWidth(path.actual, 12, "ui", "500") + 10 : 0) + 40,
          Math.min(maxRuleCardWidth, textWidth(path.condition, 11, "ui") + 40),
          ...(exampleText ? [Math.min(maxRuleCardWidth, textWidth(exampleText, 11, "ja") + 40)] : []),
        ];
      }),
    );
  })));
  const groupNode = (group: ConnectionGroupView): RuleNode => {
    const paths = group.paths.filter((path) => path.matched || expanded === group.id);
    const width = groupWidth;
    const toggleWidth = groupToggleWidth(group);
    const list = paths.map((path) => {
      const condition = path.condition === path.label ? "" : path.condition;
      const lineCount = wrap(condition, width - 36, 11, "ui").length;
      const exampleText = formatExamples(path);
      const exampleLineCount = wrap(exampleText, width - 36, 11, "ja").length;
      return { ...path, condition, height: 24 + lineCount * 15 + (exampleLineCount ? exampleLineCount * 15 + 2 : 0) };
    });
    const compact = !toggleWidth && list.length === 1 && !list[0].condition && !list[0].actual && !list[0].examples?.length;
    const height = compact ? 44 : 28 + (list.length ? 7 + list.reduce((sum, path) => sum + path.height, 0) + 4 : 0);
    const matched = group.paths.some((path) => path.matched);
    return { id: `group:${group.id}`, label: group.label, kind: "group", width, height,
      matched, compact, compactPathId: compact ? list[0].id : undefined, group, list: compact ? undefined : list, toggleWidth };
  };
  const hasConnectors = diagram.branches.some((branch) => branch.label);
  const root: RuleNode = {
    id: diagram.targetNodeId ?? "target", label: diagram.target ?? "", kind: "target", width: diagram.target ? Math.ceil(textWidth(diagram.target, 15, "ja", "600")) + 24 : 0,
    height: 32, matched: true, hidden: !diagram.target,
    children: diagram.branches.map((branch) => branch.label ? {
      id: branch.nodeId ?? `connector:${branch.id}`, mergeId: branch.mergeId, label: branch.label, kind: "connector" as const, width: Math.ceil(textWidth(branch.label, 15, "ja", "600")) + 24, height: 32, matched: branch.matched,
      children: [...branch.groups].sort((left, right) => categoryOrder(left.label) - categoryOrder(right.label)
        || adjectiveOrder(left.label) - adjectiveOrder(right.label) || left.label.localeCompare(right.label)).map(groupNode),
    } : hasConnectors ? {
      // 直接路径预留连接器列，全部词类参与同一层的间距计算。
      id: `direct:${branch.id}`, label: "", kind: "connector" as const, width: 0, height: 0,
      matched: branch.matched, hidden: true, children: [...branch.groups].sort((left, right) => categoryOrder(left.label) - categoryOrder(right.label)
        || adjectiveOrder(left.label) - adjectiveOrder(right.label) || left.label.localeCompare(right.label)).map(groupNode),
    } : [...branch.groups].sort((left, right) => categoryOrder(left.label) - categoryOrder(right.label)
      || adjectiveOrder(left.label) - adjectiveOrder(right.label) || left.label.localeCompare(right.label)).map(groupNode)).flat(),
  };
  const hierarchyRoot = hierarchy(root);
  const positioned = tree<RuleNode>().nodeSize([1, 1]).separation((a, b) => (a.data.height + b.data.height) / 2 + 6)(hierarchyRoot);
  positioned.eachAfter((node) => {
    if (!node.children?.length) return;
    const children = node.children.flatMap((child) => child.data.hidden ? child.children ?? [] : [child]);
    const first = children[0];
    const last = children[children.length - 1];
    const top = first.x - first.data.height / 2;
    const bottom = last.x - last.data.height / 2 + (last.data.kind === "group" && !last.data.compact ? 28 : last.data.height);
    node.x = (top + bottom) / 2;
  });
  const depthWidths: number[] = [];
  for (const node of positioned.descendants()) depthWidths[node.depth] = Math.max(depthWidths[node.depth] ?? 0, node.data.width);
  const depthX: number[] = [];
  const hasMatchedGroup = categories.some((group) => group.paths.some((path) => path.matched));
  const predecessorWidth = diagram.predecessor && hasMatchedGroup ? Math.ceil(textWidth(diagram.predecessor.surface, 15, "ja", "600")) + 24 : 0;
  let width = 4 + (predecessorWidth ? predecessorWidth + 28 : 0);
  for (let depth = depthWidths.length - 1; depth >= 0; depth--) {
    depthX[depth] = width + depthWidths[depth] / 2;
    width += depthWidths[depth] + (depthWidths[depth] ? 28 : 0);
  }
  const minY = Math.min(...positioned.descendants().filter((node) => !node.data.hidden).map((node) => node.x - node.data.height / 2));
  const nodes: GraphNode[] = [];
  const links: GraphLink[] = [];
  let height = 0;
  for (const node of positioned.descendants()) {
    const data = node.data;
    if (data.hidden) continue;
    const x = depthX[node.depth] - data.width / 2;
    const y = node.x - data.height / 2 - minY + 4;
    const lines: GraphLine[] = data.compact && data.group
      ? [{ text: data.label, kind: "secondary" }, { text: data.group.paths[0].label, kind: "main" }]
      : [{ text: data.label, kind: "main" }];
    const matchedCount = data.group ? data.group.paths.filter((path) => path.matched).length : 0;
    nodes.push({ id: data.id, mergeId: data.mergeId, x, y, width: data.width, height: data.height,
      lines, kind: data.kind, matched: data.matched, opacity: 1,
      compact: data.compact,
      compactPathId: data.compactPathId,
      toggleWidth: data.toggleWidth,
      list: data.list,
      action: data.group?.paths.some((path) => !path.matched)
        ? { key: data.group.id, expanded: expanded === data.group.id, count: data.group.paths.length, matchedCount } : undefined });
    let parent = node.parent;
    while (parent?.data.hidden) parent = parent.parent;
    if (parent) links.push({ id: `${data.id}:${parent.data.id}`, source: data.id, target: parent.data.id, matched: data.matched, opacity: 1 });
    height = Math.max(height, y + data.height + 4);
  }
  // 前接词与词性标题对齐，仅占用横向空间，保持规则树原有高度。
  const currentGroup = nodes.find((node) => node.kind === "group" && node.matched);
  if (diagram.predecessor && currentGroup) {
    const predecessor = diagram.predecessor;
    const predecessorY = currentGroup.compact ? currentGroup.y + (currentGroup.height - 28) / 2 : currentGroup.y;
    nodes.push({ id: predecessor.id, x: 4, y: predecessorY, width: predecessorWidth, height: 28,
      lines: [{ text: predecessor.surface, kind: "main" }], kind: "predecessor", matched: true, opacity: 1 });
    links.push({ id: `${predecessor.id}:${currentGroup.id}`, source: predecessor.id, target: currentGroup.id, matched: true, arrow: false, opacity: 1 });
  }
  return { width: Math.max(0, width - 24), height, nodes, links };
}

/** 横坐标从 1 计数；达到 2 时向左下折行，水平位移为垂直间距的两倍。 */
export function layoutSentenceChain(parts: SentenceChainPart[]): MorphologyGraphLayout {
  const nodes: GraphNode[] = [];
  const links: GraphLink[] = [];
  let x = 0;
  let y = 4;
  let rowHeight = 0;
  let rowStart = 0;
  const rowGap = 26;
  let column = 1;
  const alignRow = (endIndex: number) => {
    for (let i = rowStart; i < endIndex; i++) {
      nodes[i].y = y + (rowHeight - nodes[i].height) / 2;
    }
  };
  for (const [index, part] of parts.entries()) {
    const original = part.caption || part.surface;
    const form = original !== part.surface ? `${original} → ${part.surface}` : part.surface;
    const primary = [part.label, form].filter(Boolean).join(' ');
    const runs: NonNullable<GraphLine['runs']> = [];
    if (part.label) runs.push({ text: `${part.label} `, lang: 'zh-CN', role: 'label' });
    runs.push({ text: original, lang: 'ja', role: 'form' });
    if (original !== part.surface) runs.push({ text: ' → ', lang: 'zh-CN', role: 'arrow' }, { text: part.surface, lang: 'ja', role: 'form' });
    const lines: GraphLine[] = [{ text: primary, kind: "main", runs }, { text: part.form || "无活用", kind: "secondary" }];
    // 功能标签独立置于上方，避免横向撑宽节点，提升信息密度与可读性。
    const formWidth = runs
      .filter((run) => run.role !== "label")
      .reduce((sum, run) => sum + textWidth(run.text, run.role === "arrow" ? 13 : 15, run.role === "form" ? "ja" : "ui", run.role === "form" ? "600" : ""), 0);
    const labelWidth = part.label ? textWidth(part.label, 10.5, "ui", "500") : 0;
    const secondaryWidth = textWidth(part.form || "无活用", 11, "ui");
    const width = Math.ceil(Math.max(formWidth, labelWidth, secondaryWidth)) + 18;
    const height = part.label ? 54 : 44;
    const previous = nodes[index - 1];
    if (part.breakBefore && previous) {
      alignRow(index);
      const diagonal = column >= 2;
      y += rowHeight + rowGap;
      x = previous.x + previous.width / 2 - width / 2 - (diagonal ? rowGap * 2 : 0);
      if (diagonal) column--;
      rowHeight = 0;
      rowStart = index;
    } else if (previous) {
      x = previous.x + previous.width + 14;
      column++;
    }
    const node: GraphNode = {
      id: part.id, x, y, width, height, lines, kind: "sentence",
      matched: part.selected, inserted: part.inserted, opacity: 1,
      range: part.range, stackedLabel: part.label || undefined,
    };
    nodes.push(node);
    rowHeight = Math.max(rowHeight, height);
    if (previous) links.push({
      id: `${previous.id}:${node.id}`, source: previous.id, target: node.id, vertical: part.breakBefore,
      matched: part.selected, label: part.relation, opacity: 1,
    });
  }
  alignRow(nodes.length);
  const minX = Math.min(0, ...nodes.map((node) => node.x));
  nodes.forEach((node) => { node.x += 4 - minX; });
  const nodeById = new Map(nodes.map((node) => [node.id, node]));

  // 计算连续活用整行分组包围盒（仅对包含同组节点的连续片段生成行级外框）。
  const groupedNodes = new Map<string, { part: SentenceChainPart; items: GraphNode[] }>();
  for (let i = 0; i < parts.length; i++) {
    const part = parts[i];
    if (!part.groupId) continue;
    const entry = groupedNodes.get(part.groupId);
    if (entry) {
      entry.items.push(nodes[i]);
    } else {
      groupedNodes.set(part.groupId, { part, items: [nodes[i]] });
    }
  }
  const rowGroups: GraphRowGroup[] = [];
  for (const [gid, { part, items }] of groupedNodes) {
    if (!items.length) continue;
    const gx = Math.min(...items.map((n) => n.x)) - 4;
    const gy = Math.min(...items.map((n) => n.y)) - 4;
    const gRight = Math.max(...items.map((n) => n.x + n.width)) + 4;
    const gBottom = Math.max(...items.map((n) => n.y + n.height)) + 4;
    rowGroups.push({
      id: gid,
      entryId: part.groupEntryId ?? "",
      label: part.groupLabel ?? "",
      surface: part.groupSurface ?? "",
      range: part.groupRange,
      x: Math.max(1, gx),
      y: Math.max(1, gy),
      width: gRight - Math.max(1, gx),
      height: gBottom - Math.max(1, gy),
      matched: items.some((n) => n.matched),
    });
  }

  const labelRight = links.map((link) => {
    if (!link.label) return 0;
    const source = nodeById.get(link.source);
    const target = nodeById.get(link.target);
    if (!source || !target) return 0;
    const anchorX = (source.x + source.width / 2 + target.x + target.width / 2) / 2 + 9;
    return anchorX + textWidth(link.label, 10, "ui") + 8;
  });
  const groupRight = rowGroups.map((g) => g.x + g.width);
  const groupBottom = rowGroups.map((g) => g.y + g.height);
  return {
    width: Math.ceil(Math.max(0, ...nodes.map((node) => node.x + node.width), ...labelRight, ...groupRight)) + 4,
    height: Math.ceil(Math.max(0, ...nodes.map((node) => node.y + node.height), ...groupBottom)) + 4,
    nodes,
    links,
    ...(rowGroups.length ? { rowGroups } : {}),
  };
}

export function morphologyGraphLink(link: GraphLink, nodes: ReadonlyMap<string, GraphNode>) {
  const source = nodes.get(link.source);
  const target = nodes.get(link.target);
  if (!source || !target) return "";
  if (link.vertical) {
    const startX = source.x + source.width / 2;
    const startY = source.y + source.height;
    const endX = target.x + target.width / 2;
    const dx = endX - startX;
    const dy = target.y - startY;
    const gap = Math.min(5, Math.hypot(dx, dy));
    const length = Math.hypot(dx, dy) || 1;
    return `M${startX},${startY}L${endX - dx / length * gap},${target.y - dy / length * gap}`;
  }
  const forward = target.x > source.x;
  const start: [number, number] = [forward ? source.x + source.width : source.x, source.y + (source.kind === 'group' && !source.compact ? 14 : source.height / 2)];
  const end: [number, number] = [forward ? target.x - (link.arrow === false ? 0 : 5) : target.x + target.width + (link.arrow === false ? 0 : 5), target.y + (target.kind === 'group' && !target.compact ? 14 : target.height / 2)];
  if (Math.abs(start[1] - end[1]) < 1) return `M${start[0]},${start[1]}L${end[0]},${end[1]}`;
  // 所有路径采用相同的短直线与不对称控制柄，保持重叠处的曲线走向一致。
  const tail = Math.min(14, Math.max(0, Math.abs(end[0] - start[0]) - 4)) / 3;
  const bend: [number, number] = [end[0] - (forward ? tail : -tail), end[1]];
  const dx = bend[0] - start[0];
  const controlStart = start[0] + dx * .25;
  const controlEnd = bend[0] - dx * .7;
  return `M${start[0]},${start[1]}C${controlStart},${start[1]},${controlEnd},${bend[1]},${bend[0]},${bend[1]}L${end[0]},${end[1]}`;
}
