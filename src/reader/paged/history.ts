export interface ReadingHistoryEntry {
  charOffset: number;
  sectionId?: string;
  label?: string;
  timestamp: number;
}

/**
 * 阅读跳转历史栈（前进与后退），用于目录、书内链接、全文搜索与滑块跳转后的快速返回。
 */
export class ReadingHistoryStack {
  private backStack: ReadingHistoryEntry[] = [];
  private forwardStack: ReadingHistoryEntry[] = [];
  private readonly maxDepth: number;
  private readonly minOffsetDelta: number;

  constructor(maxDepth = 50, minOffsetDelta = 20) {
    this.maxDepth = maxDepth;
    this.minOffsetDelta = minOffsetDelta;
  }

  get canBack(): boolean {
    return this.backStack.length > 0;
  }

  get canForward(): boolean {
    return this.forwardStack.length > 0;
  }

  get lastBackEntry(): ReadingHistoryEntry | undefined {
    return this.backStack[this.backStack.length - 1];
  }

  get lastForwardEntry(): ReadingHistoryEntry | undefined {
    return this.forwardStack[this.forwardStack.length - 1];
  }

  push(entry: Omit<ReadingHistoryEntry, "timestamp"> & { timestamp?: number }) {
    const normalized: ReadingHistoryEntry = {
      ...entry,
      charOffset: Math.max(0, Math.floor(entry.charOffset)),
      timestamp: entry.timestamp ?? Date.now(),
    };
    const top = this.backStack[this.backStack.length - 1];
    if (top && Math.abs(top.charOffset - normalized.charOffset) <= this.minOffsetDelta) {
      return;
    }
    this.backStack.push(normalized);
    if (this.backStack.length > this.maxDepth) {
      this.backStack.shift();
    }
    this.forwardStack = [];
  }

  back(current: Omit<ReadingHistoryEntry, "timestamp">): ReadingHistoryEntry | null {
    const target = this.backStack.pop();
    if (!target) return null;
    this.forwardStack.push({
      ...current,
      charOffset: Math.max(0, Math.floor(current.charOffset)),
      timestamp: Date.now(),
    });
    return target;
  }

  forward(current: Omit<ReadingHistoryEntry, "timestamp">): ReadingHistoryEntry | null {
    const target = this.forwardStack.pop();
    if (!target) return null;
    this.backStack.push({
      ...current,
      charOffset: Math.max(0, Math.floor(current.charOffset)),
      timestamp: Date.now(),
    });
    return target;
  }

  clear() {
    this.backStack = [];
    this.forwardStack = [];
  }
}
