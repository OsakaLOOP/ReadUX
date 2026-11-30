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
