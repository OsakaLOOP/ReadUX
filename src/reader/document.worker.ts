import { resolveRichBookAst } from "./ast/fromMarkdown";
import type { RichBookAst } from "./ast/types";
import { compileReaderDocument } from "./document";

type CompileRequest =
  | string
  | {
      markdown: string;
      richAst?: RichBookAst | null;
      bookId?: string;
    };

self.onmessage = (event: MessageEvent<CompileRequest>) => {
  try {
    const payload = event.data;
    const markdown = typeof payload === "string" ? payload : payload.markdown;
    const candidateAst = typeof payload === "string" ? undefined : payload.richAst;
    const bookId = typeof payload === "string" ? undefined : payload.bookId;
    const document = compileReaderDocument(markdown);
    document.richAst = resolveRichBookAst(document, candidateAst, bookId);
    self.postMessage({ document });
  } catch (error) {
    self.postMessage({ error: error instanceof Error ? error.message : String(error) });
  }
};
