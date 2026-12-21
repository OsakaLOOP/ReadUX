import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import test from "node:test";
import { mergeConnectionGroups, morphologyConnectionDiagram, morphologyEntry, morphologyLocalTransition } from "./morphologyBubble.ts";
import { particleLookup } from "../grammar/particleEntries.ts";
import { layoutConnectionRules, layoutSentenceChain, morphologyGraphLink } from "./morphologyGraph.ts";
import { readerMorphologyHits } from "./lookupPresentation.ts";
import { isFullTierKnowledgePack } from "./knowledgePack.ts";

function loadStage11Snapshots() {
  const candidates = [];
  if (process.env.READUX_GUIDE_DIR?.trim()) {
    candidates.push(resolve(process.env.READUX_GUIDE_DIR.trim(), "lesson-stage11-analysis.json"));
  }
  candidates.push(new URL("../grammar-guide/lesson-stage11-analysis.json", import.meta.url));
  for (const path of candidates) {
    if (existsSync(path)) {
      return JSON.parse(readFileSync(path, "utf8")).examples;
    }
  }
  return null;
}

const snapshots = loadStage11Snapshots();
const hasFullSnapshots = Boolean(snapshots) && isFullTierKnowledgePack();

function diagramFor(id, kind) {
  const document = snapshots[id].document;
  const owner = document.morphology.chains.find((chain) => chain.operators.some((operator) => operator.kind === kind));
  const operator = owner.operators.find((operator) => operator.kind === kind);
  return morphologyConnectionDiagram(operator, owner, document, owner.status);
}

test("词干保留辞典形到实际词形，后接成分采用局部变化", () => {
  assert.equal(morphologyLocalTransition("高い → 高かっ（い→かっ）", true), "高い → 高かっ");
  assert.equal(morphologyLocalTransition("読まない → 読まなかった（ない→なかった）"), "ない → なかった");
});

test("活用词条按成分范围展示首个完整变化与后续局部变化", { skip: !hasFullSnapshots }, () => {
  for (const [id, expected] of [
    ["M11-01", { desire: "読み → 読みたい" }],
    ["M-regression-028", { mitai_modality: "夢 → 夢みたい", copula: "みたい → みたいだ" }],
    ["M-regression-126", { sou_modality: "読め → 読めそう", copula: "そう → そうだ" }],
    ["M-synthetic-298", { obligation: "読む → 読むべき", copula: "べき → べきだ" }],
    ["M-regression-134", { contracted_te_shimau: "読ん → 読んじゃう", past: "じゃう → じゃった" }],
    ["M-complex-003", {
      volitional: "作る → 作ろう", volitional_to_connection: "作ろう → 作ろうと",
      volitional_to_suru: "と → とする", te_connection: "する → して", kara_connection: "いる → いるから",
    }],
    ["M-complex-004", {
      te_connection: "達成し → 達成して", koto_nominalization: "いく → いくこと",
      nominal_change_ni: "こと → ことに", ni_naru: "に → になる",
    }],
    ["M-complex-011", {
      enumerative: "いる → いたり", exemplification: "たり → たりとか",
      tari_suru: "とか → とかする", negative: "いる → いない",
    }],
    ["M11-39", {
      te_connection: ["読ん → 読んて", "しまう → しまって"],
      te_shimau: "て → でしまう", te_iru: "て → ている", past: "いる → いた",
    }],
  ]) {
    const { document, group } = snapshots[id];
    const hits = readerMorphologyHits(group.outer_targets, document);
    for (const [kind, transitions] of Object.entries(expected)) {
      const operators = document.morphology.chains.flatMap((chain) => chain.operators).filter((op) => op.kind === kind);
      const actual = [...new Set(operators.flatMap((operator) => hits
        .filter((hit) => hit.detail.id === `occurrence:${operator.operator_id}`)
        .map((hit) => hit.detail.entry.transition)))];
      assert.deepEqual(actual, [transitions].flat(), `${id}: ${kind}`);
    }
    for (const hit of hits) assert.ok(!hit.detail.description.includes("とようとする")
      && !hit.detail.description.includes("とかたりする"), `${id}: ${hit.detail.description}`);
  }
});

test("新增活用类型沿用相同的范围投影与独立连接器拼接", { skip: !hasFullSnapshots }, () => {
  for (const [id, kinds] of [
    ["M-complex-003", ["volitional_to_connection", "volitional_to_suru", "kara_connection"]],
    ["M-complex-004", ["koto_nominalization", "nominal_change_ni", "ni_naru"]],
    ["M-complex-011", ["exemplification", "tari_suru", "negative"]],
    ["M-regression-028", ["mitai_modality", "copula"]],
    ["M-synthetic-298", ["obligation", "copula"]],
  ]) {
    const { document, group } = snapshots[id];
    const updated = structuredClone(document);
    for (const chain of updated.morphology.chains) {
      for (const operator of chain.operators) if (kinds.includes(operator.kind)) operator.kind = `new_${operator.kind}`;
    }
    const project = (source) => readerMorphologyHits(group.outer_targets, source)
      .filter((hit) => hit.detail.entry).map((hit) => hit.detail.entry.transition);
    assert.deepEqual(project(updated), project(document), id);
  }
});

test("缩约节点和词条变化保留连接器、清浊及实际活用", { skip: !hasFullSnapshots }, () => {
  for (const [id, kind, expanded, surface, usage] of [
    ["M-complex-001", "contracted_te_shimau", "てしまう", "ちゃう", "完成／遗憾／感慨"],
    ["M-regression-134", "contracted_te_shimau", "でしまう", "じゃっ", "完成／遗憾／感慨"],
    ["M-regression-099", "contracted_te_iru", "ている", "てる", "进行／状态持续"],
    ["M-regression-162", "contracted_te_oku", "でおく", "どく", "预先处置／保持"],
  ]) {
    const diagram = diagramFor(id, kind);
    const part = diagram.sentence.find((part) => part.selected);
    assert.equal(part.caption, expanded);
    assert.equal(part.surface, surface);
    assert.ok(part.form.includes("缩略形式"));
    const node = layoutSentenceChain(diagram.sentence).nodes.find((node) => node.matched);
    assert.equal(node.lines[0].text, `${usage} ${expanded} → ${surface}`);
    const document = snapshots[id].document;
    const operator = document.morphology.chains.flatMap((chain) => chain.operators).find((op) => op.kind === kind);
    assert.equal(morphologyEntry(operator, document).transition, `${expanded} → ${surface}`);
  }
});

test("名词性变化经实际连接器进入なる，形容词连用形直接接なる", { skip: !hasFullSnapshots }, () => {
  const connectorRules = new Set();
  let directCount = 0;
  for (const { document } of Object.values(snapshots)) {
    for (const owner of document.morphology.chains) {
      for (const operator of owner.operators.filter((op) => ["ni_naru", "adjectival_naru"].includes(op.kind))) {
        const diagram = morphologyConnectionDiagram(operator, owner, document, owner.status);
        assert.equal(diagram.target, "なる");
        const layout = layoutConnectionRules(diagram, null);
        if (operator.kind === "ni_naru") {
          connectorRules.add(operator.connection.rule);
          assert.deepEqual(diagram.branches.map((branch) => branch.label), ["に"]);
          const connector = layout.nodes.find((node) => node.kind === "connector");
          assert.equal(connector.lines[0].text, "に");
          assert.ok(connector.matched);
          assert.ok(layout.links.some((link) => link.source === connector.id && link.target === diagram.targetNodeId && link.matched));
          for (const group of layout.nodes.filter((node) => node.kind === "group")) {
            assert.ok(layout.links.some((link) => link.source === group.id && link.target === connector.id));
          }
          assert.equal(diagram.predecessor.surface, operator.connection.predecessor_surface);
        } else {
          directCount++;
          assert.deepEqual(diagram.branches.map((branch) => branch.label), [""]);
          assert.ok(layout.nodes.every((node) => node.kind !== "connector"));
          assert.ok(layout.links.some((link) => link.target === diagram.targetNodeId && link.matched));
        }
      }
    }
  }
  assert.deepEqual([...connectorRules].sort(), ["ni_naru"]);
  assert.ok(directCount > 0);
});

test("分词与单体とか均显示一个完整插入单元", { skip: !hasFullSnapshots }, () => {
  for (const id of ["M-complex-010", "M-complex-011", "M-regression-034"]) {
    const document = snapshots[id].document;
    for (const owner of document.morphology.chains) {
      for (const operator of owner.operators.filter((op) => op.kind === "exemplification")) {
        const diagram = morphologyConnectionDiagram(operator, owner, document, owner.status);
        const inserted = diagram.sentence.filter((part) => part.unit === operator.operator_id);
        assert.equal(inserted.length, 1);
        assert.equal(inserted[0].surface, "とか");
        assert.equal(inserted[0].caption, "とか");
        assert.equal(inserted[0].form, "无活用");
        assert.deepEqual(inserted[0].range, operator.char_range);
        const single = structuredClone(document);
        const [start, end] = operator.source_morpheme_range;
        single.morphemes[start].surface = "とか";
        single.morphemes[start].char_range = operator.char_range;
        single.morphemes.splice(start + 1, end - start - 1);
        for (const chain of single.morphology.chains) {
          const shift = (index) => index > start ? index - (end - start - 1) : index;
          chain.morpheme_range = chain.morpheme_range.map(shift);
          chain.anchor_morpheme = shift(chain.anchor_morpheme);
          for (const op of chain.operators) op.source_morpheme_range = op.source_morpheme_range.map(shift);
        }
        const singleOwner = single.morphology.chains.find((chain) => chain.chain_id === owner.chain_id);
        const singleOperator = singleOwner.operators.find((op) => op.operator_id === operator.operator_id);
        const singleDiagram = morphologyConnectionDiagram(singleOperator, singleOwner, single, singleOwner.status);
        const content = (parts) => parts.map(({ id, ...part }) => part);
        assert.deepEqual(content(singleDiagram.sentence), content(diagram.sentence));
        const ordered = [...diagram.sentence].sort((a, b) => a.range[0] - b.range[0]);
        for (let index = 1; index < ordered.length; index++) assert.equal(ordered[index - 1].range[1], ordered[index].range[0]);
      }
    }
  }
});

test("词内意向形采用词汇辞典形，独立词尾采用自身原型", { skip: !hasFullSnapshots }, () => {
  const diagram = diagramFor("M-complex-003", "volitional");
  const part = diagram.sentence.find((part) => part.selected);
  assert.equal(part.caption, "作る");
  assert.equal(part.surface, "作ろう");
  assert.deepEqual(part.range, [3, 6]);
  const node = layoutSentenceChain(diagram.sentence).nodes.find((node) => node.matched);
  assert.equal(node.lines[0].text, "意向形 作る → 作ろう");
  const document = structuredClone(snapshots["M-complex-003"].document);
  const owner = document.morphology.chains.find((chain) => chain.operators.some((op) => op.kind === "volitional"));
  const operator = owner.operators.find((op) => op.kind === "volitional");
  const [start] = operator.source_morpheme_range;
  // 用相同的句中范围验证词干与独立词尾分词时的展示身份。
  document.morphemes.splice(start, 1,
    { ...document.morphemes[start], surface: "作ろ", char_range: [3, 5] },
    { ...document.morphemes[start], surface: "う", lemma: "う", pos: ["助動詞"], char_range: [5, 6] });
  for (const chain of document.morphology.chains) {
    const shift = (index) => index > start ? index + 1 : index;
    chain.morpheme_range = chain.morpheme_range.map(shift);
    chain.anchor_morpheme = shift(chain.anchor_morpheme);
    for (const op of chain.operators) op.source_morpheme_range = op.source_morpheme_range.map(shift);
  }
  operator.source_morpheme_range = [start + 1, start + 2];
  operator.char_range = [5, 6];
  const split = morphologyConnectionDiagram(operator, owner, document, owner.status);
  assert.equal(split.sentence.find((part) => part.selected).caption, "う");
  assert.equal(split.sentence.map((part) => part.surface).join(""), diagram.sentence.map((part) => part.surface).join(""));
});

test("实际递归链的节点内部固定两行，每次折行后从左向右连接", { skip: !hasFullSnapshots }, () => {
  const diagram = diagramFor("M11-39", "te_iru");
  assert.equal(diagram.sentence.map((part) => part.surface).join(""), "読んでしまっていた");
  const layout = layoutSentenceChain(diagram.sentence);
  const nodes = new Map(layout.nodes.map((node) => [node.id, node]));
  for (const node of layout.nodes) assert.equal(node.lines.length, 2);
  for (const link of layout.links) {
    const source = nodes.get(link.source);
    const target = nodes.get(link.target);
    if (link.vertical) {
      const centerOffset = target.x + target.width / 2 - source.x - source.width / 2;
      assert.ok(Math.abs(centerOffset) < 0.01 || Math.abs(centerOffset + 52) < 0.01);
      assert.ok(target.y > source.y);
    } else {
      assert.ok(target.x >= source.x + source.width);
    }
  }
  const first = layout.nodes[0].lines[0];
  assert.equal(first.runs.find((run) => run.role === "form").lang, "ja");
  const support = layout.nodes.find((node) => node.lines[0].text.startsWith("完成／遗憾／感慨"));
  assert.equal(support.lines[0].runs[0].lang, "zh-CN");
  assert.equal(support.lines[0].text, "完成／遗憾／感慨 しまう → しまっ");
  assert.equal(first.text, "読む → 読ん");
});

function sentenceRows(parts) {
  const rows = [];
  for (const part of parts) {
    if (part.breakBefore || !rows.length) rows.push("");
    rows[rows.length - 1] += part.surface;
  }
  return rows;
}

test("て形在连接器后折行，其余补助连接器与本体同行，普通活用和认识单元内部连续排列", { skip: !hasFullSnapshots }, () => {
  for (const [id, kind, rows] of [
    ["M-complex-001", "ni_naru", ["ファン", "になっ", "ちゃうしかなくない"]],
    ["M-complex-003", "te_iru", ["作ろう", "として", "いるから"]],
    ["M-complex-004", "te_iku", ["達成して", "いくこと", "になる"]],
    ["M-complex-005", "te_iku", ["置いて", "いかれない", "ように"]],
    ["M-complex-008", "te_iru", ["舐めて", "かかって", "いた", "だろう"]],
    ["M-complex-010", "ni_naru", ["帰ること", "になっ", "ちゃったとか", "だろうか"]],
    ["M-complex-012", "ni_naru", ["キャンセル", "になる", "かもしれなく", "なって", "しまった"]],
    ["M11-39", "te_iru", ["読んで", "しまって", "いた"]],
    ["M11-33", "negative", ["読まなかった"]],
    ["M-E002", "desire", ["読みたくなかった"]],
    ["M11-20", "te_connection", ["寒くて"]],
    ["M11-21", "desire", ["読みたくて"]],
    ["M-regression-126", "sou_modality", ["読めそうだ"]],
  ]) {
    const diagram = diagramFor(id, kind);
    assert.deepEqual(sentenceRows(diagram.sentence), rows, id);
    const layout = layoutSentenceChain(diagram.sentence);
    assert.equal(layout.links.filter((link) => link.vertical).length, rows.length - 1, id);
    for (const part of diagram.sentence) if (!part.breakBefore) assert.equal(part.relation, "", id);
  }
});

test("かもしれない合并为完整节点，承接补助层时折行并保留末尾活用", { skip: !hasFullSnapshots }, () => {
  const parts = diagramFor("M-complex-012", "kamoshirenai").sentence;
  const first = parts.find((part) => part.surface === "かもしれなく");
  assert.ok(first.breakBefore);
  assert.equal(first.caption, "かもしれない");
  assert.equal(first.form, "连用形");
  assert.equal(first.label, "可能性");
  assert.equal(parts.filter((part) => part.unit === first.unit).length, 1);
  const document = snapshots["M-complex-012"].document;
  const operator = document.morphology.chains.flatMap((chain) => chain.operators).find((op) => op.kind === "kamoshirenai");
  assert.deepEqual(first.range, operator.char_range);
  assert.equal(parts[parts.indexOf(first) + 1].surface, "なっ");
  assert.ok(parts[parts.indexOf(first) + 1].breakBefore);
  const node = layoutSentenceChain(parts).nodes.find((node) => node.id === first.id);
  assert.equal(node.lines[0].text, "可能性 かもしれない → かもしれなく");
});

test("使役被动、否定和时态同行，认识单元后接过去与推量时连续排列", { skip: !hasFullSnapshots }, () => {
  const surfaces = ["読ま", "せ", "られ", "なかっ", "た", "よう", "だっ", "た", "らしい"];
  let end = 0;
  const morphemes = surfaces.map((surface, index) => {
    const start = end;
    end += surface.length;
    return { surface, source_index: index, char_range: [start, end], pos: [index ? "助動詞" : "動詞"] };
  });
  const operators = [
    ["causative", 1, 2], ["passive_potential", 2, 3], ["negative", 3, 4], ["past", 4, 5],
    ["you_modality", 5, 6], ["copula_past", 6, 8], ["rashii_modality", 8, 9],
  ].map(([kind, start, finish]) => ({
    operator_id: kind, kind, evidence: [], source_morpheme_range: [start, finish],
    char_range: [morphemes[start].char_range[0], morphemes[finish - 1].char_range[1]],
  }));
  const chain = { chain_id: "core", lookup_form: "読む", anchor_morpheme: 0, morpheme_range: [0, morphemes.length], operators };
  const document = { text: surfaces.join(""), morphemes, source: { tokens: [] }, morphology: { chains: [chain] } };
  const diagram = morphologyConnectionDiagram(operators[4], chain, document, "observed");
  assert.deepEqual(sentenceRows(diagram.sentence), ["読ませられなかった", "ようだったらしい"]);
});

test("前接只连接词性节点，未显示的单条条件可展开，完整显示的当前路径无重复入口", { skip: !hasFullSnapshots }, () => {
  const diagram = diagramFor("M11-39", "te_iru");
  const initial = layoutConnectionRules(diagram, null);
  assert.equal(new Set(initial.nodes.filter((node) => node.kind === 'group').map((node) => node.width)).size, 1);
  for (const link of initial.links) {
    assert.ok(!link.source.startsWith("path:"));
    assert.ok(!link.target.startsWith("path:"));
  }
  const groups = diagram.branches.flatMap((branch) => branch.groups);
  for (const group of groups) {
    const node = initial.nodes.find((node) => node.id === `group:${group.id}`);
    assert.equal(Boolean(node.action), group.paths.some((path) => !path.matched));
  }
  const multi = initial.nodes.filter((node) => node.action);
  for (const node of multi) {
    const expanded = layoutConnectionRules(diagram, node.action.key);
    assert.equal(expanded.width, initial.width);
    assert.equal(expanded.nodes.filter((node) => node.action?.expanded).length, 1);
    assert.ok(expanded.nodes.every((node) => !node.action || node.action.count >= 1));
    const current = expanded.nodes.flatMap((node) => node.list ?? []).filter((row) => row.matched);
    assert.equal(current.length, 1);
  }
});

test("前接图各父节点按子节点范围自然居中，末个分类只计算标题", { skip: !hasFullSnapshots }, () => {
  const path = (id, matched) => ({ id, label: id, condition: `${id}接续条件`, matched });
  const diagram = {
    target: "ません",
    branches: [
      { id: "te", label: "て", matched: true, groups: [
        { id: "verbs", label: "动词", paths: [path("当前路径", true), path("展开路径", false)] },
        { id: "adjectives", label: "形容词", paths: [path("形容词路径", true)] },
      ] },
      { id: "de", label: "で", matched: false, groups: [
        { id: "nouns", label: "名词", paths: [path("名词路径", true)] },
      ] },
    ],
  };
  const layout = layoutConnectionRules(diagram, "verbs");
  const categories = layout.nodes.filter((node) => node.kind === "group").sort((a, b) => a.y - b.y);
  assert.ok(categories[0].height > 28);
  for (const parent of layout.nodes.filter((node) => node.kind !== "group")) {
    const children = layout.links.filter((link) => link.target === parent.id)
      .map((link) => layout.nodes.find((node) => node.id === link.source)).sort((a, b) => a.y - b.y);
    const first = children[0];
    const last = children.at(-1);
    const bottom = last.y + (last.kind === "group" ? 28 : last.height);
    assert.equal(parent.y + parent.height / 2, (first.y + bottom) / 2);
  }
});

test("切换连续活用词时沿用句中节点身份作为前接词，并以无箭头高亮线连接词性", { skip: !hasFullSnapshots }, () => {
  const document = snapshots["M11-39"].document;
  const owner = document.morphology.chains.find((chain) => chain.operators.some((operator) => operator.kind === "past"));
  const previous = owner.operators.find((operator) => operator.kind === "te_iru");
  const selected = owner.operators.find((operator) => operator.kind === "past");
  const before = morphologyConnectionDiagram(previous, owner, document, owner.status);
  const after = morphologyConnectionDiagram(selected, owner, document, owner.status);
  assert.equal(before.targetNodeId, after.predecessor.id);
  assert.ok(after.sentence.some((part) => part.range && `sentence:${part.range[0]}:${part.range[1]}` === after.predecessor.id
    && part.surface === after.predecessor.surface));

  const beforeLayout = layoutConnectionRules(before, null);
  const afterLayout = layoutConnectionRules(after, null);
  const oldTarget = beforeLayout.nodes.find((node) => node.id === before.targetNodeId);
  const movedPredecessor = afterLayout.nodes.find((node) => node.id === after.predecessor.id);
  const category = afterLayout.nodes.find((node) => node.id.startsWith("group:") && node.matched);
  const link = afterLayout.links.find((item) => item.source === movedPredecessor.id && item.target === category.id);
  assert.equal(oldTarget.kind, "target");
  assert.equal(movedPredecessor.kind, "predecessor");
  assert.ok(oldTarget.x > movedPredecessor.x);
  assert.ok(movedPredecessor.x < category.x);
  assert.equal(link.matched, true);
  assert.equal(link.arrow, false);
  assert.equal(morphologyGraphLink(link, new Map(afterLayout.nodes.map((node) => [node.id, node]))),
    `M${movedPredecessor.x + movedPredecessor.width},${movedPredecessor.y + 14}L${category.x},${category.y + 14}`);
  assert.equal(movedPredecessor.width, Array.from(after.predecessor.surface).length * 15 + 24);
  assert.deepEqual(movedPredecessor.lines, [{ text: after.predecessor.surface, kind: "main" }]);
  assert.equal(movedPredecessor.height, 28);
  assert.equal(oldTarget.height, 32);
  assert.equal(afterLayout.height, layoutConnectionRules({ ...after, predecessor: undefined }, null).height);
  const expandedLayout = layoutConnectionRules(after, category.action?.key ?? category.id.slice(6));
  assert.equal(expandedLayout.height, layoutConnectionRules({ ...after, predecessor: undefined }, category.action?.key ?? category.id.slice(6)).height);
  const afterTargetLabel = after.target ?? after.branches.find((branch) => branch.matched)?.label ?? "";
  assert.equal(afterLayout.nodes.find((node) => node.id === after.targetNodeId).width, Array.from(afterTargetLabel).length * 15 + 24);
  assert.ok(category.list.some((row) => row.matched && (row.label.includes("连用形") || row.condition.includes("去る"))));

  const operators = document.morphology.chains.flatMap((chain) => chain.operators);
  const connector = operators.find((operator) => operator.kind === "te_connection");
  const connectorOwner = document.morphology.chains.find((chain) => chain.operators.includes(connector));
  const connectorDiagram = morphologyConnectionDiagram(connector, connectorOwner, document, owner.status);
  const matchedBranch = connectorDiagram.branches.find((branch) => branch.matched);
  assert.equal(connectorDiagram.target, null);
  const connectorPart = connectorDiagram.sentence.find((part) => part.unit === connector.operator_id);
  assert.equal(`sentence:${connectorPart.range[0]}:${connectorPart.range[1]}`, matchedBranch.nodeId);
  assert.equal(layoutConnectionRules(connectorDiagram, null).nodes.find((node) => node.id === matchedBranch.nodeId).kind, "connector");
  assert.equal(layoutConnectionRules(connectorDiagram, null).nodes.find((node) => node.id === matchedBranch.nodeId).height, 32);
  assert.equal(connectorDiagram.branches.flatMap((branch) => branch.groups.flatMap((group) => group.paths)).find((path) => path.matched).actual, "撥音便");
});

test("接续规则词性列按照固定词类顺序排列", { skip: !hasFullSnapshots }, () => {
  const labels = ["文言", "名词", "名词 / ナ形容词", "い形容词", "动词"];
  const diagram = { target: "ない", branches: [{ id: "direct", label: "", matched: true, groups: labels.map((label) => ({
    id: label, label, paths: [{ id: label, label: `${label}路径`, condition: "接续条件", matched: false }],
  })) }] };
  const categories = layoutConnectionRules(diagram, null).nodes.filter((node) => node.kind === "group").sort((a, b) => a.y - b.y);
  assert.deepEqual(categories.map((node) => node.lines[0].text), ["动词", "い形容词", "名词 / ナ形容词", "名词", "文言"]);
  const reduced = { ...diagram, branches: [{ ...diagram.branches[0], groups: diagram.branches[0].groups.filter((group) => ["动词", "名词", "文言"].includes(group.label)) }] };
  assert.deepEqual(layoutConnectionRules(reduced, null).nodes.filter((node) => node.kind === "group").sort((a, b) => a.y - b.y).map((node) => node.lines[0].text),
    ["动词", "名词", "文言"]);
});

test("て补助与缩约补助在规则树中保持节点ID唯一、连线完整且保留合体动画目标", { skip: !hasFullSnapshots }, () => {
  for (const [id, { document }] of Object.entries(snapshots)) {
    for (const owner of document.morphology.chains) {
      for (const operator of owner.operators) {
        if (!operator.connection) continue;
        const diagram = morphologyConnectionDiagram(operator, owner, document, owner.status);
        if (!diagram) continue;
        const layout = layoutConnectionRules(diagram, null);
        const ids = layout.nodes.map((node) => node.id);
        assert.equal(new Set(ids).size, ids.length, `${id}: ${operator.operator_id}`);
        for (const link of layout.links) {
          assert.notEqual(link.source, link.target, `${id}: ${operator.operator_id} ${link.id}`);
          assert.ok(ids.includes(link.source) && ids.includes(link.target), `${id}: ${operator.operator_id} ${link.id}`);
        }
      }
    }
  }

  const shimau = diagramFor("M11-39", "te_shimau");
  const shimauLayout = layoutConnectionRules(shimau, null);
  const deBranch = shimau.branches.find((branch) => branch.matched);
  assert.equal(deBranch.label, "で");
  assert.equal(deBranch.mergeId, undefined);
  assert.notEqual(deBranch.nodeId, shimau.targetNodeId);
  assert.equal(deBranch.nodeId, diagramFor("M11-39", "te_connection").branches.find((branch) => branch.matched).nodeId);
  assert.ok(shimauLayout.links.some((link) => link.source === deBranch.nodeId && link.target === shimau.targetNodeId && link.matched));
  assert.ok(shimauLayout.links.some((link) => link.source === "connector:て" && link.target === shimau.targetNodeId && !link.matched));

  const chau = diagramFor("M-complex-001", "contracted_te_shimau");
  const chauLayout = layoutConnectionRules(chau, null);
  const teBranch = chau.branches.find((branch) => branch.matched);
  assert.equal(teBranch.label, "て");
  assert.equal(teBranch.nodeId, undefined);
  assert.equal(teBranch.mergeId, chau.targetNodeId);
  const teNode = chauLayout.nodes.find((node) => node.id === "connector:て");
  assert.equal(teNode.kind, "connector");
  assert.equal(teNode.mergeId, chau.targetNodeId);
  assert.ok(chauLayout.links.some((link) => link.source === "connector:て" && link.target === chau.targetNodeId && link.matched));
  assert.ok(chauLayout.links.some((link) => link.source === "connector:で" && link.target === chau.targetNodeId && !link.matched));
  assert.equal(diagramFor("M-complex-001", "shika_nai").predecessor.id, chau.targetNodeId);
});

test("接续规则卡片限制最大条件宽、统计命中比且无命中时不留空白前接列", { skip: !hasFullSnapshots }, () => {
  const longCondition = "五段动词未然形（あ段）或サ变动词未然形（せ／さ）或一段动词未然形直接接续并伴随音便变化";
  const diagram = {
    target: "ない",
    predecessor: { id: "pred:1", surface: "読ま" },
    branches: [{
      id: "direct",
      label: "",
      matched: true,
      groups: [
        {
          id: "verbs",
          label: "名词 / ナ形容词",
          paths: [
            { id: "p1", label: "主要路径", condition: longCondition, matched: true },
            { id: "p2", label: "次要路径", condition: "其他条件", matched: false },
          ],
        },
      ],
    }],
  };
  const layout = layoutConnectionRules(diagram, null);
  const group = layout.nodes.find((node) => node.kind === "group");
  assert.ok(group.width <= 260, `group.width=${group.width}`);
  assert.ok(group.height > 28 + 39, "长条件折行后应增加列表高度");
  assert.equal(group.action.matchedCount, 1);
  assert.equal(group.action.count, 2);
  assert.ok(group.toggleWidth > 20);

  const unmatchedDiagram = {
    ...diagram,
    branches: [{
      id: "direct",
      label: "",
      matched: false,
      groups: [{ id: "verbs", label: "动词", paths: [{ id: "p2", label: "次要路径", condition: "条件", matched: false }] }],
    }],
  };
  const unmatchedLayout = layoutConnectionRules(unmatchedDiagram, null);
  assert.equal(unmatchedLayout.nodes.some((node) => node.kind === "predecessor"), false);
  const firstGroup = unmatchedLayout.nodes.find((node) => node.kind === "group");
  assert.equal(firstGroup.x, 4);
});

test("活用链叠放功能标签、对齐同行中轴并将折行标签计入总宽", () => {
  const layout = layoutSentenceChain([
    { id: "stem", range: [0, 2], surface: "読ん", caption: "読む", form: "连用形 · 拨音便", breakBefore: false, relation: "", inserted: false, selected: false, unit: "core" },
    { id: "aux", range: [2, 5], surface: "しまっ", caption: "しまう", label: "完成／遗憾／感慨", form: "连用形 · 促音便", breakBefore: false, relation: "", inserted: false, selected: true, unit: "te_shimau" },
    { id: "end", range: [5, 7], surface: "いた", caption: "いる", label: "状态持续", form: "连用形", breakBefore: true, relation: "补助接续与极长关系说明标签", inserted: false, selected: false, unit: "te_iru" },
  ]);
  const [stem, aux, end] = layout.nodes;
  assert.equal(stem.height, 44);
  assert.equal(aux.height, 54);
  assert.equal(aux.stackedLabel, "完成／遗憾／感慨");
  assert.deepEqual(aux.range, [2, 5]);
  assert.equal(stem.y + stem.height / 2, aux.y + aux.height / 2);
  assert.ok(aux.width < 180, `stacked aux.width=${aux.width}`);
  const verticalLink = layout.links.find((link) => link.vertical);
  assert.ok(verticalLink);
  assert.ok(layout.width >= (aux.x + aux.width / 2 + end.x + end.width / 2) / 2 + 9 + 100);
});

test("同分支同构词性分组与同组等价路径自动合并，且不跨越非同构分组", () => {
  const merged = mergeConnectionGroups([
    { id: "noun", label: "名词", paths: [{ id: "n1", label: "词干＋だ", condition: "", matched: false }] },
    { id: "adj", label: "イ形容词", paths: [{ id: "a1", label: "终止形／连体形", condition: "", matched: false }] },
    { id: "na", label: "ナ形容词", paths: [{ id: "na1", label: "词干＋だ", condition: "", matched: true, actual: "判断" }] },
    {
      id: "verb",
      label: "动词／助动词",
      paths: [
        { id: "v1", label: "终止形／连体形", condition: "", matched: false },
        { id: "v2", label: "终止形／连体形", condition: "", matched: false },
      ],
    },
    {
      id: "classical",
      label: "文言用言",
      paths: [{ id: "c1", label: "连体形", condition: "", matched: false }],
    },
  ], "branch:default");

  assert.deepEqual(merged.map((g) => g.label), ["动词／助动词・イ形容词", "ナ形容词・名词", "文言用言"]);
  assert.equal(merged[0].paths.length, 1);
  assert.equal(merged[1].paths.length, 1);
  assert.equal(merged[1].paths[0].matched, true);
  assert.equal(merged[1].paths[0].actual, "判断");
  assert.equal(merged[2].paths[0].label, "连体形");
});

test("单行无条件且无折叠项的分组采用 44px 紧凑卡片并与前接词中线对齐", () => {
  const diagram = {
    target: "と",
    predecessor: { id: "pred:1", surface: "静か" },
    branches: [{
      id: "direct",
      label: "",
      matched: true,
      groups: [
        { id: "g1", label: "动词／助动词・イ形容词", paths: [{ id: "p1", label: "终止形／连体形", condition: "", matched: true }] },
        { id: "g2", label: "ナ形容词・名词", paths: [{ id: "p2", label: "词干＋だ", condition: "", matched: true }] },
      ],
    }],
  };
  const layout = layoutConnectionRules(diagram, null);
  const groups = layout.nodes.filter((node) => node.kind === "group");
  assert.equal(groups.length, 2);
  for (const group of groups) {
    assert.equal(group.compact, true);
    assert.equal(group.height, 44);
    assert.equal(group.list, undefined);
    assert.deepEqual(group.lines.map((line) => line.kind), ["secondary", "main"]);
  }
  const pred = layout.nodes.find((node) => node.kind === "predecessor");
  assert.equal(pred.y, groups[0].y + (groups[0].height - pred.height) / 2);
  const link = layout.links.find((item) => item.source === pred.id && item.target === groups[0].id);
  const pathStr = morphologyGraphLink(link, new Map(layout.nodes.map((node) => [node.id, node])));
  assert.equal(pathStr, `M${pred.x + pred.width},${pred.y + 14}L${groups[0].x},${groups[0].y + 22}`);
});

test("插入成分的全部声明助词均具备独立词条解释、中文功能名与双语例句", { skip: !isFullTierKnowledgePack() }, () => {
  const cases = [
    ["は", "係助詞", "grammar.particle.wa", "提示／对比"],
    ["も", "係助詞", "grammar.particle.mo", "追加／强调"],
    ["さえ", "副助詞", "grammar.particle.sae", "极端例示"],
    ["こそ", "係助詞", "grammar.particle.koso", "强调特指"],
    ["だけ", "副助詞", "grammar.particle.dake", "限定"],
    ["まで", "副助詞", "grammar.particle.made", "终点／扩展"],
    ["しか", "副助詞", "grammar.particle.shika", "排他限定"],
    ["すら", "副助詞", "grammar.particle.sura", "极端举出"],
    ["なんて", "副助詞", "grammar.particle.nante", "例示／评价"],
    ["など", "副助詞", "grammar.particle.nado", "非穷尽列举"],
    ["とか", "副助詞", "grammar.particle.toka", "举例／引述"],
  ];

  const summaries = new Set();
  for (const [word, sub1, conceptId, expectedUsage] of cases) {
    const document = {
      text: `暇${word}`,
      source: { tokens: [{ index: 0, fields: [] }, { index: 1, fields: [{ name: "cForm", value: "" }] }] },
      morphemes: [
        { id: "m0", source_index: 0, surface: "暇", lemma: "暇", pos: ["名詞", "普通名詞", "形状詞可能", null], char_range: [0, 1] },
        { id: "m1", source_index: 1, surface: word, lemma: word, pos: ["助詞", sub1, null, null], char_range: [1, 1 + word.length] },
      ],
      morphology: { chains: [], occurrences: [] },
    };
    const operator = {
      operator_id: `morphology:1:insertion`,
      kind: "insertion",
      executor: "insertion",
      stage: "insertion",
      concept_id: conceptId,
      normalized_form: word,
      label: "插入成分",
      description: `插入成分：${word}`,
      char_range: [1, 1 + word.length],
      source_morpheme_range: [1, 2],
      evidence: ["phenomenon:insertion"],
      candidates: [],
      state_before: { category: "名詞", form: "stem", conjugation_type: "", conjugation_form: "", entity_class: "" },
      state_after: { category: "名詞", form: "stem", conjugation_type: "", conjugation_form: "", entity_class: "" },
    };
    const entry = morphologyEntry(operator, document, `暇 → 暇${word}`);
    assert.equal(entry.headword, word, word);
    assert.equal(entry.identity, "插入成分", word);
    assert.equal(entry.conjugation, "无活用", word);
    assert.equal(entry.usage, expectedUsage, word);
    assert.equal(entry.transition, `暇 → 暇${word}`, word);
    assert.ok(entry.summary && !entry.summary.includes("在保持原有前后语法关系的前提下"), `${word}: ${entry.summary}`);
    assert.equal(entry.examples.length, 2, `${word} examples`);
    for (const ex of entry.examples) {
      assert.ok(ex.ja && ex.zh, `${word} example missing ja/zh: ${JSON.stringify(ex)}`);
    }
    summaries.add(entry.summary);

    const lookup = particleLookup({
      word,
      observedForm: word,
      reading: word,
      pos: { major: "助詞", sub1, sub2: "*", sub3: "*" },
    }, word);
    assert.ok(lookup && lookup.entries.length > 0, `particleLookup missing ${word}`);
    assert.ok(lookup.entries[0].senses.every((s) => s.examples.length > 0 && s.examples[0].translation?.html), `particleLookup examples missing ${word}`);
  }
  assert.equal(summaries.size, cases.length);

  const kanjiNado = particleLookup({
    word: "等",
    observedForm: "等",
    pos: { major: "助詞", sub1: "副助詞", sub2: "*", sub3: "*" },
  }, "など");
  assert.equal(kanjiNado?.entries[0]?.headword, "など");
});
