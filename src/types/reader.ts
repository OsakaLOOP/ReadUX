export type HighlightColor = "yellow" | "green" | "blue" | "pink";
export type SelectionKind = "excerpt" | "highlight";

export interface SavedSelection {
  book_id: string;
  text_version: string;
  start: number;
  end: number;
  surface: string;
  base_form: string;
  reading: string;
  note: string;
  color?: HighlightColor;
  kind?: SelectionKind;
  created_at?: string;
}

export interface ReaderBookmark {
  id: string;
  bookId: string;
  textVersion: string;
  charOffset: number;
  sectionId: string;
  chapterTitle: string;
  excerpt: string;
  createdAt: string;
}

export interface ReadingStatsRecord {
  date: string;
  bookId: string;
  activeSeconds: number;
  charsRead: number;
  pagesRead: number;
  speedChars: number;
  speedSeconds: number;
}

export interface ReadingStatsSummary {
  bookTotalSeconds: number;
  bookTotalPagesRead: number;
  todayBookSeconds: number;
  todayAllBooksSeconds: number;
  todayPagesRead: number;
  speedChars: number;
  speedSeconds: number;
  calibratedCharsPerMinute: number;
}
