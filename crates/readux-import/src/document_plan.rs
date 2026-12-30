//! 文档坐标、分析窗口与出现锚点。规划阶段处理全文，模型按窗口执行。
use readux_nlp::{
    external::{text_digest, FastHasher128},
    model::RegisterRouting,
    prepare::{prepare_text, PreparationMap, PreparedText},
    routing::{self, RegisterPolicy},
};
use serde::{Deserialize, Serialize};
use unicode_segmentation::UnicodeSegmentation;

pub const VERSION: &str = "readux.document-plan.v1";
pub const UNIT_CHARACTERS: usize = 768;
pub const CONTEXT_CHARACTERS: usize = 192;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct OccurrenceAnchor {
    pub document_id: String,
    pub text_version: String,
    pub char_range: [usize; 2],
    pub text_sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnalysisUnit {
    pub id: String,
    pub anchor: OccurrenceAnchor,
    pub context_range: [usize; 2],
    pub source_range: [usize; 2],
    #[serde(default)]
    pub boundary_diagnostics: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DocumentPlan {
    pub schema: String,
    pub id: String,
    pub text_version: String,
    pub prepared: PreparedText,
    pub routing: RegisterRouting,
    pub units: Vec<AnalysisUnit>,
    #[serde(skip)]
    text_offsets: Vec<usize>,
    #[serde(skip)]
    source_offsets: Vec<usize>,
}

impl DocumentPlan {
    pub fn new(document_id: Option<String>, input: &str, policy: RegisterPolicy) -> Self {
        let prepared = prepare_text(input);
        let text_version = prepared.mapping.source_sha256.clone();
        let id = document_id.unwrap_or_else(|| format!("text:{text_version}"));
        let routing = routing::route_text(&prepared.text, policy);
        let chars: Vec<_> = prepared.text.chars().collect();
        let mut graphemes = vec![0];
        for grapheme in prepared.text.graphemes(true) {
            graphemes.push(graphemes.last().unwrap() + grapheme.chars().count());
        }
        let mut sentences = vec![0];
        let mut breaks = vec![0];
        let mut lines = Vec::new();
        let mut quotes = Vec::new();
        let mut quote_depth_at = vec![0usize; chars.len() + 1];
        let mut at_line_start = true;
        for (index, &character) in chars.iter().enumerate() {
            // 段首新开主引号「时若栈内仍有未闭合引号，复位以避免前段漏闭引号连锁退化。
            if at_line_start && character == '「' && !quotes.is_empty() {
                quotes.clear();
            }
            quote_depth_at[index] = quotes.len();
            match character {
                '「' => quotes.push('」'),
                '『' => quotes.push('』'),
                '」' | '』' if quotes.last() == Some(&character) => {
                    quotes.pop();
                }
                _ => {}
            }
            // 换行遇到明显未闭合跨段对话时提前复位引号栈，避免单处漏闭导致全书退化为 768 字硬切。
            if character == '\n'
                && !quotes.is_empty()
                && !has_matching_quote_close_soon(&chars, index + 1, *quotes.last().unwrap())
            {
                quotes.clear();
            }
            if matches!(character, '。' | '！' | '？' | '!' | '?' | '\n') {
                let mut end = index + 1;
                let mut lookahead_quotes = quotes.clone();
                while end < chars.len()
                    && (matches!(chars[end], '」' | '』' | '）' | ')')
                        || chars[end].is_whitespace())
                {
                    let trailing = chars[end];
                    // 吞入闭合引号时同步弹出前瞻引号栈，使完整独立对话句末能正常产生 breaks。
                    if matches!(trailing, '」' | '』')
                        && lookahead_quotes.last() == Some(&trailing)
                    {
                        lookahead_quotes.pop();
                    }
                    end += 1;
                }
                sentences.push(end);
                if lookahead_quotes.is_empty() {
                    breaks.push(end);
                }
            }
            if character == '\n' {
                lines.push(index + 1);
                at_line_start = true;
            } else if !character.is_whitespace() {
                at_line_start = false;
            }
        }
        quote_depth_at[chars.len()] = quotes.len();
        sentences.push(chars.len());
        sentences.sort_unstable();
        sentences.dedup();
        breaks.push(chars.len());
        breaks.sort_unstable();
        breaks.dedup();
        let mut units = Vec::new();
        let mut start = 0;
        while start < chars.len() {
            let limit = (start + UNIT_CHARACTERS).min(chars.len());
            let end = if limit == chars.len() {
                Some(limit)
            } else {
                lines
                    .get(lines.partition_point(|&end| end <= limit).saturating_sub(1))
                    .copied()
                    .filter(|&end| end > start + UNIT_CHARACTERS / 2)
            }
            .unwrap_or_else(|| {
                if limit == chars.len() {
                    return limit;
                }
                breaks
                    .get(
                        breaks
                            .partition_point(|&end| end <= limit)
                            .saturating_sub(1),
                    )
                    .copied()
                    .filter(|&end| end > start + UNIT_CHARACTERS / 2)
                    .unwrap_or_else(|| {
                        let index = graphemes
                            .partition_point(|&end| end <= limit)
                            .saturating_sub(1);
                        if graphemes[index] > start {
                            graphemes[index]
                        } else {
                            graphemes[index + 1]
                        }
                    })
            });
            let context_start = breaks
                .get(
                    breaks
                        .partition_point(|&offset| offset < start)
                        .saturating_sub(1),
                )
                .copied()
                .filter(|&offset| start - offset <= CONTEXT_CHARACTERS)
                .or_else(|| {
                    sentences
                        .get(
                            sentences
                                .partition_point(|&offset| offset < start)
                                .saturating_sub(1),
                        )
                        .copied()
                        .filter(|&offset| start - offset <= CONTEXT_CHARACTERS)
                })
                .unwrap_or(start);
            let context_end = breaks
                .get(breaks.partition_point(|&offset| offset <= end))
                .copied()
                .filter(|&offset| offset - end <= CONTEXT_CHARACTERS)
                .or_else(|| {
                    sentences
                        .get(sentences.partition_point(|&offset| offset <= end))
                        .copied()
                        .filter(|&offset| offset - end <= CONTEXT_CHARACTERS)
                })
                .unwrap_or(end);
            let mut boundary_diagnostics = Vec::new();
            if context_start > 0 && breaks.binary_search(&context_start).is_err() {
                boundary_diagnostics.push("context_start_inside_sentence".into());
            }
            if context_end < chars.len() && breaks.binary_search(&context_end).is_err() {
                boundary_diagnostics.push("context_end_inside_sentence".into());
            }
            if quote_depth_at[context_start] > 0 {
                boundary_diagnostics.push("context_start_inside_quote".into());
            }
            if quote_depth_at[context_end] > 0 {
                boundary_diagnostics.push("context_end_inside_quote".into());
            }
            let surface: String = chars[start..end].iter().collect();
            let anchor_sha = text_digest(&surface);
            let mut unit_hasher = FastHasher128::new();
            unit_hasher.update_str(&id);
            unit_hasher.update_str(&text_version);
            unit_hasher.update_usize(start);
            unit_hasher.update_usize(end);
            unit_hasher.update_str(&anchor_sha);
            let anchor = OccurrenceAnchor {
                document_id: id.clone(),
                text_version: text_version.clone(),
                char_range: [start, end],
                text_sha256: anchor_sha,
            };
            let source_range = [
                source_boundary(&prepared.mapping, start),
                source_boundary(&prepared.mapping, end),
            ];
            units.push(AnalysisUnit {
                id: format!("unit:{}", &unit_hasher.finish_hex()[..24]),
                anchor,
                context_range: [context_start, context_end],
                source_range,
                boundary_diagnostics,
            });
            start = end;
        }
        let text_offsets = prepared
            .text
            .char_indices()
            .map(|(i, _)| i)
            .chain(std::iter::once(prepared.text.len()))
            .collect();
        let source_offsets = input
            .char_indices()
            .map(|(i, _)| i)
            .chain(std::iter::once(input.len()))
            .collect();
        Self {
            schema: VERSION.into(),
            id,
            text_version,
            prepared,
            routing,
            units,
            text_offsets,
            source_offsets,
        }
    }

    pub fn unit_input(&self, index: usize) -> (PreparedText, RegisterRouting) {
        let [start, end] = self.units[index].context_range;
        let map = &self.prepared.mapping;
        let source_start = source_boundary(map, start);
        let source_end = source_boundary(map, end);
        let source_text = map.source_text
            [self.source_offsets[source_start]..self.source_offsets[source_end]]
            .to_string();
        let text = self.prepared.text[self.text_offsets[start]..self.text_offsets[end]].to_string();
        let mapping = PreparationMap {
            schema: map.schema.clone(),
            source_sha256: text_digest(&source_text),
            text_sha256: text_digest(&text),
            source_text,
            origins: map.origins[start..end]
                .iter()
                .map(|&offset| offset - source_start)
                .collect(),
            removed: {
                let rem_start = map
                    .removed
                    .partition_point(|item| item.source_range[0] < source_start);
                map.removed[rem_start..]
                    .iter()
                    .take_while(|item| item.source_range[0] <= source_end)
                    .filter(|item| item.source_range[1] <= source_end)
                    .map(|item| {
                        let mut item = item.clone();
                        item.source_range = [
                            item.source_range[0] - source_start,
                            item.source_range[1] - source_start,
                        ];
                        item.text_offset -= start;
                        item
                    })
                    .collect()
            },
        };
        let ann_start = self
            .prepared
            .annotations
            .partition_point(|a| a.char_range[0] < start);
        let annotations = self.prepared.annotations[ann_start..]
            .iter()
            .take_while(|a| a.char_range[0] <= end)
            .filter(|a| a.char_range[1] <= end)
            .map(|a| {
                let mut a = a.clone();
                a.char_range = [a.char_range[0] - start, a.char_range[1] - start];
                a
            })
            .collect();
        (
            PreparedText {
                text,
                mapping,
                annotations,
            },
            routing::slice(&self.routing, [start, end]),
        )
    }
}

fn has_matching_quote_close_soon(chars: &[char], start: usize, expected_close: char) -> bool {
    let matching_open = match expected_close {
        '」' => '「',
        '』' => '『',
        _ => return false,
    };
    let mut cursor = start;
    let mut newline_count = 1usize;
    while cursor < chars.len() && chars[cursor].is_whitespace() {
        if chars[cursor] == '\n' {
            newline_count += 1;
        }
        cursor += 1;
    }
    if cursor >= chars.len() || chars[cursor] == '「' {
        return false;
    }
    let crossed_blank_line = newline_count >= 2;
    let limit = (cursor + UNIT_CHARACTERS).min(chars.len());
    let mut depth = 1usize;
    let mut prev_newline = false;
    let mut line_start = false;
    while cursor < limit {
        let ch = chars[cursor];
        if line_start && ch == '「' {
            return false;
        }
        if ch == matching_open {
            depth += 1;
            line_start = false;
            prev_newline = false;
        } else if ch == expected_close {
            depth -= 1;
            if depth == 0 {
                return true;
            }
            line_start = false;
            prev_newline = false;
        } else if ch == '\n' {
            if prev_newline || crossed_blank_line {
                return false;
            }
            prev_newline = true;
            line_start = true;
        } else if !ch.is_whitespace() {
            line_start = false;
            prev_newline = false;
        }
        cursor += 1;
    }
    false
}

fn source_boundary(map: &PreparationMap, offset: usize) -> usize {
    if offset == 0 {
        0
    } else {
        map.origins
            .get(offset)
            .copied()
            .unwrap_or_else(|| map.source_text.chars().count())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use readux_nlp::model::Register;

    #[test]
    fn repeated_text_keeps_distinct_anchors_and_context_mapping() {
        let input = format!(
            "![](x.png){}",
            "警察署《けいさつしょ》へ向かった。\n".repeat(180)
        );
        let plan = DocumentPlan::new(Some("book".into()), &input, RegisterPolicy::Auto);
        assert!(plan.units.len() > 1);
        assert_ne!(plan.units[0].id, plan.units[1].id);
        assert_eq!(
            plan.units[0].anchor.char_range[1],
            plan.units[1].anchor.char_range[0]
        );
        for index in 0..plan.units.len() {
            let (prepared, _) = plan.unit_input(index);
            let source: Vec<_> = prepared.mapping.source_text.chars().collect();
            assert_eq!(
                prepared
                    .mapping
                    .origins
                    .iter()
                    .map(|&i| source[i])
                    .collect::<String>(),
                prepared.text
            );
            assert_eq!(
                prepared.text,
                prepare_text(&prepared.mapping.source_text).text
            );
            assert!(!prepared.annotations.is_empty());
        }
        assert!(plan.units[1].context_range[0] < plan.units[1].anchor.char_range[0]);
        assert!(plan.unit_input(1).0.text.matches("警察署").count() >= 2);
    }

    #[test]
    fn short_lines_fill_windows_without_losing_boundaries() {
        let input = "警察署へ向かった。\n".repeat(150);
        let plan = DocumentPlan::new(Some("book".into()), &input, RegisterPolicy::Auto);
        assert!(plan.units.len() < 5);
        assert!(plan
            .units
            .windows(2)
            .all(|pair| pair[0].anchor.char_range[1] == pair[1].anchor.char_range[0]));
        assert_eq!(
            plan.units.last().unwrap().anchor.char_range[1],
            input.chars().count()
        );
        for unit in &plan.units {
            assert!(unit.anchor.char_range[1] - unit.anchor.char_range[0] <= UNIT_CHARACTERS);
            assert_eq!(input.chars().nth(unit.anchor.char_range[1] - 1), Some('\n'));
        }
    }

    #[test]
    fn long_input_is_bounded_and_quote_routing_survives_window_boundaries() {
        let input = format!("前文。「{}」という発言だった。", "か\u{3099}".repeat(12000));
        let plan = DocumentPlan::new(None, &input, RegisterPolicy::Auto);
        assert!(plan.units.len() > 20);
        assert_eq!(
            plan.units.last().unwrap().anchor.char_range[1],
            input.chars().count()
        );
        assert!(plan
            .units
            .windows(2)
            .all(|p| p[0].anchor.char_range[1] == p[1].anchor.char_range[0]));
        assert!(plan
            .units
            .iter()
            .all(|unit| unit.anchor.char_range[1] - unit.anchor.char_range[0] <= UNIT_CHARACTERS));
        let (prepared, routing) = plan.unit_input(5);
        assert_ne!(prepared.text.chars().next(), Some('\u{3099}'));
        assert_eq!(routing.selected, Some(Register::Csj));
    }

    #[test]
    fn standalone_dialogue_emits_break_and_unclosed_quote_resets_cleanly() {
        // 连续独立对话句（每句 7 字，768 非其整数倍）应在闭合引号后正常切分，不应退化为 768 字硬切。
        let dialogue = "「おはよう。」".repeat(130);
        let plan = DocumentPlan::new(Some("dlg".into()), &dialogue, RegisterPolicy::Auto);
        assert!(plan.units.len() >= 2);
        let first_end = plan.units[0].anchor.char_range[1];
        assert!(first_end < UNIT_CHARACTERS);
        assert_eq!(dialogue.chars().nth(first_end - 1), Some('」'));
        assert!(
            plan.units[0].boundary_diagnostics.is_empty(),
            "完整对话句切分不应报边界诊断：{:?}",
            plan.units[0].boundary_diagnostics
        );

        // 单处漏闭引号跨段后应自动复位，后续段落恢复正常句末切分，不连锁污染整本书。
        let unclosed = format!(
            "「うっかり閉じ忘れた台詞。\n\n{}",
            "普通の地の文が続く。".repeat(120)
        );
        let plan2 = DocumentPlan::new(Some("unclosed".into()), &unclosed, RegisterPolicy::Auto);
        assert!(plan2.units.len() >= 2);
        let u0_end = plan2.units[0].anchor.char_range[1];
        assert_eq!(unclosed.chars().nth(u0_end - 1), Some('。'));
        assert!(
            !plan2.units[1]
                .boundary_diagnostics
                .iter()
                .any(|d| d.contains("inside_quote")),
            "未闭合引号不应污染后续窗口：{:?}",
            plan2.units[1].boundary_diagnostics
        );
    }
}
