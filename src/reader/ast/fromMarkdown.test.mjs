import assert from "node:assert/strict";
import test from "node:test";

import { compileReaderDocument } from "../document.ts";
import { parseInlineNodes, resolveRichBookAst, richAstFromReaderDocument } from "./fromMarkdown.ts";
import { RICH_AST_SCHEMA } from "./types.ts";

test("parseInlineNodes 保留复合 ruby、代理对字符与无效注音的准备后字符坐标", () => {
  const { inlines, endOffset } = parseInlineNodes("𠮷野の煙草《たばこ》と古《ふる》川《かわ》語《abc》", 10);
  assert.equal(inlines.length, 5);
  assert.deepEqual(inlines[0], { kind: "text", text: "𠮷野の", charRange: [10, 13] });
  assert.deepEqual(inlines[1], {
    kind: "ruby",
    runs: [{ base: "煙草", reading: "たばこ", charRange: [13, 15] }],
    charRange: [13, 15],
  });
  assert.deepEqual(inlines[2], { kind: "text", text: "と", charRange: [15, 16] });
  assert.deepEqual(inlines[3], {
    kind: "ruby",
    runs: [
      { base: "古", reading: "ふる", charRange: [16, 17] },
      { base: "川", reading: "かわ", charRange: [17, 18] },
    ],
    charRange: [16, 18],
  });
  assert.deepEqual(inlines[4], { kind: "text", text: "語《abc》", charRange: [18, 24] });
  assert.equal(endOffset, 24);
});

test("richAstFromReaderDocument 按章节切分并保持与 ReaderDocument 逐字符同源", () => {
  const md = `---
title: "テスト小説"
author: "著者"
language: "ja"
---

## 第一章

煙草《たばこ》を吸う。

![挿絵](img/01.jpg)

### 第一節

𠮷野の古《ふる》川《かわ》。

## 第二章

終わり。
`;
  const doc = compileReaderDocument(md);
  const ast = richAstFromReaderDocument(doc, { bookId: "book-1" });

  assert.equal(ast.schema, RICH_AST_SCHEMA);
  assert.equal(ast.bookId, "book-1");
  assert.equal(ast.publication.title, "テスト小説");
  assert.equal(ast.sections.length, 2);
  assert.equal(ast.toc.length, 2);
  assert.equal(ast.toc[0].title, "第一章");
  assert.equal(ast.toc[0].children.length, 1);
  assert.equal(ast.toc[0].children[0].title, "第一節");
  assert.equal(ast.toc[1].title, "第二章");

  // 验证所有文本块的 charRange 与 ReaderDocument 一一对应
  const textBlocks = doc.blocks.filter((b) => b.kind !== "image");
  const lastBlock = textBlocks[textBlocks.length - 1];
  assert.equal(ast.totalPreparedChars, lastBlock.charRange[1]);

  // 验证插图不消耗字符游标
  const fig = ast.sections[0].blocks.find((b) => b.kind === "figure");
  assert.ok(fig && fig.kind === "figure");
  const imgBlock = doc.blocks.find((b) => b.kind === "image");
  assert.equal(fig.charOffset, imgBlock.charOffset);
});

test("resolveRichBookAst 在总字符数不匹配时安全回退到 Markdown 转换", () => {
  const doc = compileReaderDocument("## 章\n\n本文。");
  const staleCandidate = {
    ...richAstFromReaderDocument(doc),
    totalPreparedChars: 999,
  };
  const resolved = resolveRichBookAst(doc, staleCandidate, "b1");
  assert.notEqual(resolved.totalPreparedChars, 999);
  assert.equal(resolved.bookId, "b1");
});
