import assert from "node:assert/strict";
import { test } from "node:test";
import {
  getActiveKnowledgePackOrigin,
  getActiveKnowledgePackSummary,
  getKnowledgeAnalysisCacheSignature,
  getKnowledgePackSectionDigests,
  hydrateFrontendKnowledgePack,
  isFullTierKnowledgePack,
} from "./knowledgePack.ts";

test("运行期知识包水合更新摘要、来源与正交分析缓存签名", () => {
  const prevOrigin = getActiveKnowledgePackOrigin();
  const prevSummary = getActiveKnowledgePackSummary();
  const prevDigests = getKnowledgePackSectionDigests();

  try {
    hydrateFrontendKnowledgePack({
      schema: "readux.frontend-knowledge-pack.v1",
      origin: "online_update",
      pack_summary: {
        kind: "knowledge",
        pack_id: "readux.core.full",
        tier: "full",
        pack_version: "2026.12.0",
        generated_at: "2026-12-22T00:00:00Z",
        signature_status: "verified_official",
        section_digests: {},
      },
      section_digests: {
        l4_morphology: "aaaa1111bbbb2222cccc3333dddd4444",
        l7_lexicon: "1111aaaa2222bbbb3333cccc4444dddd",
        l9_matcher: "9999eeee8888ffff7777aaaa6666bbbb",
        l9_entries: "00001111222233334444555566667777",
        grammar_catalog: "77776666555544443333222211110000",
      },
    });

    assert.equal(getActiveKnowledgePackOrigin(), "online_update");
    assert.equal(getActiveKnowledgePackSummary()?.pack_id, "readux.core.full");
    assert.equal(isFullTierKnowledgePack(), true);
    const sig1 = getKnowledgeAnalysisCacheSignature();
    assert.equal(sig1, "aaaa1111bbbb:1111aaaa2222:9999eeee8888");

    // 仅替换展示段（l9_entries / grammar_catalog）时，分析缓存签名应保持不变
    hydrateFrontendKnowledgePack({
      schema: "readux.frontend-knowledge-pack.v1",
      origin: "user_selected",
      pack_summary: {
        kind: "knowledge",
        pack_id: "readux.core.full",
        tier: "full",
        pack_version: "2026.12.1",
        generated_at: "2026-12-22T01:00:00Z",
        signature_status: "verified_official",
        section_digests: {},
      },
      section_digests: {
        l4_morphology: "aaaa1111bbbb2222cccc3333dddd4444",
        l7_lexicon: "1111aaaa2222bbbb3333cccc4444dddd",
        l9_matcher: "9999eeee8888ffff7777aaaa6666bbbb",
        l9_entries: "ffffffffffffffffffffffffffffffff",
        grammar_catalog: "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee",
      },
    });

    assert.equal(getKnowledgeAnalysisCacheSignature(), sig1);
    assert.equal(getKnowledgePackSectionDigests().l9_entries, "ffffffffffffffffffffffffffffffff");
  } finally {
    hydrateFrontendKnowledgePack({
      schema: "readux.frontend-knowledge-pack.v1",
      origin: prevOrigin,
      pack_summary: prevSummary,
      section_digests: prevDigests,
    });
  }
});
