use readux_nlp::prepare::prepare_text;
use serde::{Deserialize, Serialize};

pub const RICH_AST_SCHEMA: &str = "readux.rich-ast.v1";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum PageProgression {
    Rtl,
    Ltr,
    #[default]
    Default,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum BookWritingMode {
    VerticalRl,
    #[default]
    HorizontalTb,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum RenditionLayout {
    #[default]
    Reflowable,
    PrePaginated,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RichPublicationMeta {
    pub title: String,
    pub author: String,
    pub language: String,
    pub page_progression: PageProgression,
    pub default_writing_mode: BookWritingMode,
    pub rendition_layout: RenditionLayout,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RichBookAst {
    pub schema: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub book_id: Option<String>,
    pub publication: RichPublicationMeta,
    pub total_prepared_chars: usize,
    pub toc: Vec<RichTocNode>,
    pub sections: Vec<RichSectionNode>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RichTocNode {
    pub id: String,
    pub title: String,
    pub level: u8,
    pub section_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_block_id: Option<String>,
    pub char_offset: usize,
    #[serde(default)]
    pub children: Vec<RichTocNode>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum RichSectionRole {
    Cover,
    Titlepage,
    Toc,
    Illustration,
    #[default]
    Content,
    Backmatter,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RichSectionNode {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spine_path: Option<String>,
    pub role: RichSectionRole,
    pub char_range: [usize; 2],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub writing_mode_override: Option<BookWritingMode>,
    pub blocks: Vec<RichBlockNode>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BlockAlign {
    Start,
    Center,
    End,
    Justify,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BlockIndent {
    Auto,
    None,
    Hanging,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BlockVariant {
    Normal,
    Epigraph,
    Letter,
    Verse,
    Note,
    Caption,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct BlockStyleHint {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub align: Option<BlockAlign>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub indent: Option<BlockIndent>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub variant: Option<BlockVariant>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_break_before: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_break_after: Option<bool>,
}

impl BlockStyleHint {
    pub fn is_empty(&self) -> bool {
        self.align.is_none()
            && self.indent.is_none()
            && self.variant.is_none()
            && self.page_break_before.is_none()
            && self.page_break_after.is_none()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FigureLayout {
    Single,
    Pair,
    Symbols,
    FullPage,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RichImageRef {
    pub id: String,
    pub src: String,
    pub alt: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RichCaption {
    pub char_range: [usize; 2],
    pub inlines: Vec<RichInlineNode>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RichListItem {
    pub id: String,
    pub char_range: [usize; 2],
    pub blocks: Vec<RichBlockNode>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RichTableCell {
    pub char_range: [usize; 2],
    pub inlines: Vec<RichInlineNode>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RichTableRow {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_header: Option<bool>,
    pub cells: Vec<RichTableCell>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum RichBlockNode {
    #[serde(rename_all = "camelCase")]
    Heading {
        id: String,
        level: u8,
        char_range: [usize; 2],
        inlines: Vec<RichInlineNode>,
        #[serde(skip_serializing_if = "Option::is_none")]
        style: Option<BlockStyleHint>,
        #[serde(skip_serializing_if = "Option::is_none")]
        anchor_ids: Option<Vec<String>>,
    },
    #[serde(rename_all = "camelCase")]
    Paragraph {
        id: String,
        char_range: [usize; 2],
        inlines: Vec<RichInlineNode>,
        #[serde(skip_serializing_if = "Option::is_none")]
        style: Option<BlockStyleHint>,
        #[serde(skip_serializing_if = "Option::is_none")]
        anchor_ids: Option<Vec<String>>,
    },
    #[serde(rename_all = "camelCase")]
    Blockquote {
        id: String,
        char_range: [usize; 2],
        children: Vec<RichBlockNode>,
        #[serde(skip_serializing_if = "Option::is_none")]
        style: Option<BlockStyleHint>,
        #[serde(skip_serializing_if = "Option::is_none")]
        anchor_ids: Option<Vec<String>>,
    },
    #[serde(rename_all = "camelCase")]
    Aside {
        id: String,
        char_range: [usize; 2],
        children: Vec<RichBlockNode>,
        #[serde(skip_serializing_if = "Option::is_none")]
        style: Option<BlockStyleHint>,
        #[serde(skip_serializing_if = "Option::is_none")]
        anchor_ids: Option<Vec<String>>,
    },
    #[serde(rename_all = "camelCase")]
    List {
        id: String,
        ordered: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        start: Option<u32>,
        char_range: [usize; 2],
        items: Vec<RichListItem>,
    },
    #[serde(rename_all = "camelCase")]
    Figure {
        id: String,
        char_offset: usize,
        layout: FigureLayout,
        images: Vec<RichImageRef>,
        #[serde(skip_serializing_if = "Option::is_none")]
        caption: Option<RichCaption>,
    },
    #[serde(rename_all = "camelCase")]
    ThematicBreak {
        id: String,
        char_offset: usize,
        #[serde(skip_serializing_if = "Option::is_none")]
        symbol: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    PageBreak {
        id: String,
        char_offset: usize,
        #[serde(skip_serializing_if = "Option::is_none")]
        symbol: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    Preformatted {
        id: String,
        char_range: [usize; 2],
        text: String,
    },
    #[serde(rename_all = "camelCase")]
    Table {
        id: String,
        char_range: [usize; 2],
        rows: Vec<RichTableRow>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InlineMark {
    Em,
    Strong,
    Bouten,
    Tcy,
    Sup,
    Sub,
    Underline,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RichRubyRun {
    pub base: String,
    pub reading: String,
    pub char_range: [usize; 2],
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum RichInlineNode {
    #[serde(rename_all = "camelCase")]
    Text {
        text: String,
        char_range: [usize; 2],
    },
    #[serde(rename_all = "camelCase")]
    Ruby {
        runs: Vec<RichRubyRun>,
        char_range: [usize; 2],
    },
    #[serde(rename_all = "camelCase")]
    Mark {
        marks: Vec<InlineMark>,
        children: Vec<RichInlineNode>,
        char_range: [usize; 2],
    },
    #[serde(rename_all = "camelCase")]
    Link {
        #[serde(skip_serializing_if = "Option::is_none")]
        target_section_id: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        target_anchor_id: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        is_footnote_ref: Option<bool>,
        children: Vec<RichInlineNode>,
        char_range: [usize; 2],
    },
    #[serde(rename_all = "camelCase")]
    LineBreak { char_offset: usize },
    #[serde(rename_all = "camelCase")]
    InlineImage {
        src: String,
        alt: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        width: Option<u32>,
        #[serde(skip_serializing_if = "Option::is_none")]
        height: Option<u32>,
        char_offset: usize,
    },
}

/// 字符游标累加器：与 `readux_nlp::prepare::prepare_text` 保持完全一致的准备后字符坐标。
#[derive(Debug, Default)]
pub struct RichAstCursor {
    cursor: usize,
    has_text_block: bool,
    analysis_parts: Vec<String>,
}

impl RichAstCursor {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn offset(&self) -> usize {
        self.cursor
    }

    pub fn into_analysis_text(self) -> String {
        self.analysis_parts.join("\n\n")
    }

    /// 在新的参与分析的文本块开始前推进块间分隔符 `\n\n`（2 个 Unicode scalar）。
    pub fn begin_text_block(&mut self) -> usize {
        if self.has_text_block {
            self.cursor += 2;
        }
        self.has_text_block = true;
        self.cursor
    }

    /// 为一组行内节点分配精确准备后字符区间，同时返回该块的 `analysisText` 片段。
    pub fn assign_inlines(&mut self, inlines: &mut [RichInlineNode]) -> ([usize; 2], String) {
        let block_start = self.cursor;
        let mut raw = String::new();
        self.assign_inlines_inner(inlines, &mut raw);
        let block_end = self.cursor;
        ([block_start, block_end], raw)
    }

    fn assign_inlines_inner(&mut self, inlines: &mut [RichInlineNode], raw_out: &mut String) {
        for inline in inlines {
            match inline {
                RichInlineNode::Text { text, char_range } => {
                    let start = self.cursor;
                    let prepared_len = prepare_text(text).text.chars().count();
                    raw_out.push_str(text);
                    self.cursor += prepared_len;
                    *char_range = [start, self.cursor];
                }
                RichInlineNode::Ruby { runs, char_range } => {
                    let ruby_start = self.cursor;
                    for run in runs.iter_mut() {
                        let run_start = self.cursor;
                        let mut segment = String::new();
                        segment.push_str(&run.base);
                        if !run.reading.is_empty() {
                            segment.push('《');
                            segment.push_str(&run.reading);
                            segment.push('》');
                        }
                        let prepared_len = prepare_text(&segment).text.chars().count();
                        raw_out.push_str(&segment);
                        self.cursor += prepared_len;
                        run.char_range = [run_start, self.cursor];
                    }
                    *char_range = [ruby_start, self.cursor];
                }
                RichInlineNode::Mark {
                    children,
                    char_range,
                    ..
                }
                | RichInlineNode::Link {
                    children,
                    char_range,
                    ..
                } => {
                    let start = self.cursor;
                    self.assign_inlines_inner(children, raw_out);
                    *char_range = [start, self.cursor];
                }
                RichInlineNode::LineBreak { char_offset } => {
                    *char_offset = self.cursor;
                }
                RichInlineNode::InlineImage { char_offset, .. } => {
                    *char_offset = self.cursor;
                }
            }
        }
    }

    /// 递归为所有分节与块级节点分配 `charRange` / `charOffset`，返回同源 `analysisText`。
    pub fn assign_sections(&mut self, sections: &mut [RichSectionNode]) -> String {
        for section in sections.iter_mut() {
            let mut sec_start: Option<usize> = None;
            let mut sec_end = self.cursor;
            for block in section.blocks.iter_mut() {
                self.assign_block(block);
                if let Some(range) = block_char_range(block) {
                    if sec_start.is_none() {
                        sec_start = Some(range[0]);
                    }
                    sec_end = range[1];
                }
            }
            section.char_range = match sec_start {
                Some(start) => [start, sec_end],
                None => [self.cursor, self.cursor],
            };
        }
        self.analysis_parts.join("\n\n")
    }

    fn assign_block(&mut self, block: &mut RichBlockNode) {
        match block {
            RichBlockNode::Heading {
                char_range,
                inlines,
                ..
            }
            | RichBlockNode::Paragraph {
                char_range,
                inlines,
                ..
            } => {
                if inlines_have_visible_text(inlines) {
                    self.begin_text_block();
                    let (range, raw) = self.assign_inlines(inlines);
                    *char_range = range;
                    self.analysis_parts.push(raw);
                } else {
                    let (range, _) = self.assign_inlines(inlines);
                    *char_range = range;
                }
            }
            RichBlockNode::Blockquote {
                char_range,
                children,
                ..
            }
            | RichBlockNode::Aside {
                char_range,
                children,
                ..
            } => {
                let mut start: Option<usize> = None;
                let mut end = self.cursor;
                for child in children.iter_mut() {
                    self.assign_block(child);
                    if let Some(r) = block_char_range(child) {
                        if start.is_none() {
                            start = Some(r[0]);
                        }
                        end = r[1];
                    }
                }
                *char_range = match start {
                    Some(s) => [s, end],
                    None => [self.cursor, self.cursor],
                };
            }
            RichBlockNode::List {
                char_range, items, ..
            } => {
                let mut list_start: Option<usize> = None;
                let mut list_end = self.cursor;
                for item in items.iter_mut() {
                    let mut item_start: Option<usize> = None;
                    let mut item_end = self.cursor;
                    for child in item.blocks.iter_mut() {
                        self.assign_block(child);
                        if let Some(r) = block_char_range(child) {
                            if item_start.is_none() {
                                item_start = Some(r[0]);
                            }
                            item_end = r[1];
                        }
                    }
                    item.char_range = match item_start {
                        Some(s) => [s, item_end],
                        None => [self.cursor, self.cursor],
                    };
                    if list_start.is_none() && item.char_range[1] > item.char_range[0] {
                        list_start = Some(item.char_range[0]);
                    }
                    list_end = item.char_range[1];
                }
                *char_range = match list_start {
                    Some(s) => [s, list_end],
                    None => [self.cursor, self.cursor],
                };
            }
            RichBlockNode::Figure {
                char_offset,
                caption,
                ..
            } => {
                *char_offset = self.cursor;
                if let Some(cap) = caption {
                    if inlines_have_visible_text(&cap.inlines) {
                        self.begin_text_block();
                        let (range, raw) = self.assign_inlines(&mut cap.inlines);
                        cap.char_range = range;
                        self.analysis_parts.push(raw);
                    } else {
                        cap.char_range = [self.cursor, self.cursor];
                    }
                }
            }
            RichBlockNode::ThematicBreak { char_offset, .. }
            | RichBlockNode::PageBreak { char_offset, .. } => {
                *char_offset = self.cursor;
            }
            RichBlockNode::Preformatted {
                char_range, text, ..
            } => {
                if !text.is_empty() {
                    let start = self.begin_text_block();
                    let prepared_len = prepare_text(text).text.chars().count();
                    self.cursor += prepared_len;
                    *char_range = [start, self.cursor];
                    self.analysis_parts.push(text.clone());
                } else {
                    *char_range = [self.cursor, self.cursor];
                }
            }
            RichBlockNode::Table {
                char_range, rows, ..
            } => {
                let mut tbl_start: Option<usize> = None;
                let mut tbl_end = self.cursor;
                for row in rows.iter_mut() {
                    for cell in row.cells.iter_mut() {
                        if inlines_have_visible_text(&cell.inlines) {
                            self.begin_text_block();
                            let (range, raw) = self.assign_inlines(&mut cell.inlines);
                            cell.char_range = range;
                            self.analysis_parts.push(raw);
                            if tbl_start.is_none() {
                                tbl_start = Some(range[0]);
                            }
                            tbl_end = range[1];
                        } else {
                            cell.char_range = [self.cursor, self.cursor];
                        }
                    }
                }
                *char_range = match tbl_start {
                    Some(s) => [s, tbl_end],
                    None => [self.cursor, self.cursor],
                };
            }
        }
    }
}

pub fn block_char_range(block: &RichBlockNode) -> Option<[usize; 2]> {
    match block {
        RichBlockNode::Heading { char_range, .. }
        | RichBlockNode::Paragraph { char_range, .. }
        | RichBlockNode::Blockquote { char_range, .. }
        | RichBlockNode::Aside { char_range, .. }
        | RichBlockNode::List { char_range, .. }
        | RichBlockNode::Preformatted { char_range, .. }
        | RichBlockNode::Table { char_range, .. } => {
            if char_range[1] > char_range[0] {
                Some(*char_range)
            } else {
                None
            }
        }
        RichBlockNode::Figure {
            caption: Some(cap), ..
        } if cap.char_range[1] > cap.char_range[0] => Some(cap.char_range),
        RichBlockNode::Figure { .. }
        | RichBlockNode::ThematicBreak { .. }
        | RichBlockNode::PageBreak { .. } => None,
    }
}

pub fn inlines_have_visible_text(inlines: &[RichInlineNode]) -> bool {
    inlines.iter().any(|node| match node {
        RichInlineNode::Text { text, .. } => !text.is_empty(),
        RichInlineNode::Ruby { runs, .. } => runs.iter().any(|run| !run.base.is_empty()),
        RichInlineNode::Mark { children, .. } | RichInlineNode::Link { children, .. } => {
            inlines_have_visible_text(children)
        }
        RichInlineNode::LineBreak { .. } | RichInlineNode::InlineImage { .. } => false,
    })
}

/// 校验 `RichBookAst` 的 4 项坐标约束条件（与 `prepare_text(analysis_text)` 逐字符一致）。
pub fn validate_ast_coordinates(ast: &RichBookAst, analysis_text: &str) -> Result<(), String> {
    let prepared = prepare_text(analysis_text);
    let prepared_chars: Vec<char> = prepared.text.chars().collect();
    if ast.total_prepared_chars != prepared_chars.len() {
        return Err(format!(
            "total_prepared_chars ({}) != prepared analysis_text len ({})",
            ast.total_prepared_chars,
            prepared_chars.len()
        ));
    }

    let mut leaf_ranges: Vec<([usize; 2], String)> = Vec::new();
    for section in &ast.sections {
        for block in &section.blocks {
            collect_block_leaves(block, &mut leaf_ranges);
        }
    }

    let mut prev_end = 0usize;
    for (range, expected_raw) in &leaf_ranges {
        if range[0] > range[1] {
            return Err(format!("无效区间：{range:?}"));
        }
        if range[0] < prev_end {
            return Err(format!("区间重叠或逆序：前一项结束于 {prev_end}，当前 {range:?}"));
        }
        if range[1] > ast.total_prepared_chars {
            return Err(format!(
                "区间越界：{range:?} > total_prepared_chars ({})",
                ast.total_prepared_chars
            ));
        }
        let actual: String = prepared_chars[range[0]..range[1]].iter().collect();
        let expected_prepared = prepare_text(expected_raw).text;
        if actual != expected_prepared {
            return Err(format!(
                "字符内容不匹配（range={range:?}）：期望 {expected_prepared:?}，实际 {actual:?}"
            ));
        }
        prev_end = range[1];
    }
    Ok(())
}

fn collect_block_leaves(block: &RichBlockNode, out: &mut Vec<([usize; 2], String)>) {
    match block {
        RichBlockNode::Heading { inlines, .. } | RichBlockNode::Paragraph { inlines, .. } => {
            collect_inline_leaves(inlines, out);
        }
        RichBlockNode::Blockquote { children, .. } | RichBlockNode::Aside { children, .. } => {
            for child in children {
                collect_block_leaves(child, out);
            }
        }
        RichBlockNode::List { items, .. } => {
            for item in items {
                for child in &item.blocks {
                    collect_block_leaves(child, out);
                }
            }
        }
        RichBlockNode::Figure {
            caption: Some(cap), ..
        } => {
            collect_inline_leaves(&cap.inlines, out);
        }
        RichBlockNode::Preformatted {
            char_range, text, ..
        } => {
            if !text.is_empty() {
                out.push((*char_range, text.clone()));
            }
        }
        RichBlockNode::Table { rows, .. } => {
            for row in rows {
                for cell in &row.cells {
                    collect_inline_leaves(&cell.inlines, out);
                }
            }
        }
        RichBlockNode::Figure { caption: None, .. }
        | RichBlockNode::ThematicBreak { .. }
        | RichBlockNode::PageBreak { .. } => {}
    }
}

fn collect_inline_leaves(inlines: &[RichInlineNode], out: &mut Vec<([usize; 2], String)>) {
    for inline in inlines {
        match inline {
            RichInlineNode::Text { text, char_range } => {
                out.push((*char_range, text.clone()));
            }
            RichInlineNode::Ruby { runs, .. } => {
                for run in runs {
                    let mut raw = run.base.clone();
                    if !run.reading.is_empty() {
                        raw.push('《');
                        raw.push_str(&run.reading);
                        raw.push('》');
                    }
                    out.push((run.char_range, raw));
                }
            }
            RichInlineNode::Mark { children, .. } | RichInlineNode::Link { children, .. } => {
                collect_inline_leaves(children, out);
            }
            RichInlineNode::LineBreak { .. } | RichInlineNode::InlineImage { .. } => {}
        }
    }
}

/// 将 `base《reading》` 格式的纯文本拆分为 `RichInlineNode::Text` 与 `RichInlineNode::Ruby` 列表。
pub fn parse_inline_ruby_runs(text: &str) -> Vec<RichInlineNode> {
    let chars: Vec<char> = text.chars().collect();
    let mut nodes: Vec<RichInlineNode> = Vec::new();
    let mut plain = String::new();
    let mut index = 0usize;

    let flush_plain = |plain: &mut String, nodes: &mut Vec<RichInlineNode>| {
        if !plain.is_empty() {
            nodes.push(RichInlineNode::Text {
                text: std::mem::take(plain),
                char_range: [0, 0],
            });
        }
    };

    while index < chars.len() {
        if chars[index] != '《' {
            plain.push(chars[index]);
            index += 1;
            continue;
        }
        let Some(rel_end) = chars[index + 1..].iter().position(|&c| c == '》') else {
            plain.push(chars[index]);
            index += 1;
            continue;
        };
        let end = index + 1 + rel_end;
        let reading: String = chars[index + 1..end].iter().collect();
        let valid_reading = !reading.is_empty() && reading.chars().all(is_kana_char);

        let plain_chars: Vec<char> = plain.chars().collect();
        let include_kana = plain_chars.last().copied().is_some_and(is_kana_char);
        let mut base_start = plain_chars.len();
        while base_start > 0
            && (is_kanji_char(plain_chars[base_start - 1])
                || (include_kana && is_kana_char(plain_chars[base_start - 1])))
        {
            base_start -= 1;
        }
        let has_kanji = plain_chars[base_start..].iter().copied().any(is_kanji_char);

        if valid_reading && base_start < plain_chars.len() && has_kanji {
            let prefix: String = plain_chars[..base_start].iter().collect();
            let base: String = plain_chars[base_start..].iter().collect();
            plain = prefix;
            flush_plain(&mut plain, &mut nodes);
            let run = RichRubyRun {
                base,
                reading,
                char_range: [0, 0],
            };
            if let Some(RichInlineNode::Ruby { runs, .. }) = nodes.last_mut() {
                runs.push(run);
            } else {
                nodes.push(RichInlineNode::Ruby {
                    runs: vec![run],
                    char_range: [0, 0],
                });
            }
            index = end + 1;
        } else {
            for &ch in &chars[index..=end] {
                plain.push(ch);
            }
            index = end + 1;
        }
    }
    flush_plain(&mut plain, &mut nodes);
    nodes
}

fn is_kanji_char(character: char) -> bool {
    matches!(
        character,
        '\u{3400}'..='\u{4dbf}'
            | '\u{4e00}'..='\u{9fff}'
            | '\u{f900}'..='\u{faff}'
            | '\u{20000}'..='\u{2fa1f}'
    ) || matches!(character, '々' | '〇')
}

fn is_kana_char(character: char) -> bool {
    matches!(
        character,
        '\u{3041}'..='\u{3096}'
            | '\u{309d}'..='\u{309f}'
            | '\u{30a1}'..='\u{30fa}'
            | '\u{30fd}'..='\u{30ff}'
            | 'ー'
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_assigns_coordinates_matching_prepare_text_with_ruby_and_surrogates() {
        let mut sections = vec![RichSectionNode {
            id: "sec-1".into(),
            spine_path: Some("text/ch1.xhtml".into()),
            role: RichSectionRole::Content,
            char_range: [0, 0],
            writing_mode_override: None,
            blocks: vec![
                RichBlockNode::Heading {
                    id: "blk-1".into(),
                    level: 2,
                    char_range: [0, 0],
                    inlines: parse_inline_ruby_runs("第一章 煙草《たばこ》"),
                    style: None,
                    anchor_ids: None,
                },
                RichBlockNode::Figure {
                    id: "fig-1".into(),
                    char_offset: 0,
                    layout: FigureLayout::Single,
                    images: vec![RichImageRef {
                        id: "img-1".into(),
                        src: "images/01.jpg".into(),
                        alt: "挿絵".into(),
                        width: Some(800),
                        height: Some(1200),
                    }],
                    caption: None,
                },
                RichBlockNode::Paragraph {
                    id: "blk-2".into(),
                    char_range: [0, 0],
                    inlines: vec![
                        RichInlineNode::Text {
                            text: "𠮷野の".into(),
                            char_range: [0, 0],
                        },
                        RichInlineNode::Ruby {
                            runs: vec![
                                RichRubyRun {
                                    base: "古".into(),
                                    reading: "ふる".into(),
                                    char_range: [0, 0],
                                },
                                RichRubyRun {
                                    base: "川".into(),
                                    reading: "かわ".into(),
                                    char_range: [0, 0],
                                },
                            ],
                            char_range: [0, 0],
                        },
                        RichInlineNode::Mark {
                            marks: vec![InlineMark::Tcy],
                            children: vec![RichInlineNode::Text {
                                text: "12".into(),
                                char_range: [0, 0],
                            }],
                            char_range: [0, 0],
                        },
                        RichInlineNode::Text {
                            text: "日。".into(),
                            char_range: [0, 0],
                        },
                    ],
                    style: None,
                    anchor_ids: Some(vec!["p1".into()]),
                },
            ],
        }];

        let mut cursor = RichAstCursor::new();
        let analysis_text = cursor.assign_sections(&mut sections);
        let ast = RichBookAst {
            schema: RICH_AST_SCHEMA.into(),
            book_id: None,
            publication: RichPublicationMeta {
                title: "テスト".into(),
                author: "著者".into(),
                language: "ja".into(),
                page_progression: PageProgression::Rtl,
                default_writing_mode: BookWritingMode::VerticalRl,
                rendition_layout: RenditionLayout::Reflowable,
            },
            total_prepared_chars: cursor.offset(),
            toc: vec![],
            sections,
        };

        validate_ast_coordinates(&ast, &analysis_text).expect("coordinates should match");
        // "第一章 煙草" (6 chars) + "\n\n" (2 chars) + "𠮷野の古川12日。" (9 chars) = 17
        assert_eq!(ast.total_prepared_chars, 17);
        if let RichBlockNode::Figure { char_offset, .. } = &ast.sections[0].blocks[1] {
            assert_eq!(*char_offset, 6);
        } else {
            panic!("expected figure");
        }
    }
}
