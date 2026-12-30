use super::*;

/// 在独立格关系进入消歧前检查原句。复合标记可能占据整个目标区间，
/// 也可能只圈出首个助词，因此右侧从助词本身结束的位置开始。
pub fn case_suppression(
    entry: &str,
    range: [usize; 2],
    sentence: &SentenceInput,
) -> Option<&'static str> {
    use crate::phrase::UdPos;
    let marker = match entry.strip_prefix("relation.case.")? {
        "ni" => "に",
        "to" => "と",
        "mo" => "も",
        "ha" => "は",
        "ga" => "が",
        "de" => "で",
        "kara" => "から",
        "yori" => "より",
        _ => return None,
    };
    let tokens = &sentence.tokens;
    let i = tokens.partition_point(|t| t.char_range[0] < range[0]);
    let first = tokens.get(i)?;
    if first.char_range[0] != range[0] {
        return None;
    }
    let text = |ts: &[InputToken]| ts.iter().map(|t| t.surface.as_str()).collect::<String>();
    if !first.surface.starts_with(marker) {
        // 兜底拦截异常多字表层整体落入单助词槽位的情况（如「かもしれない」「にもかかわらず」「とはいえ」）。
        let span_len = tokens[i..]
            .iter()
            .take_while(|t| t.char_range[0] < range[1])
            .count();
        let span_text = text(&tokens[i..i + span_len]);
        return match marker {
            "も" if [
                "かもしれ",
                "かも知れ",
                "にもかかわら",
                "にも関わら",
                "にも拘わら",
                "にも拘ら",
            ]
            .iter()
            .any(|p| span_text.starts_with(p)) =>
            {
                Some("case.compound")
            }
            "は" if [
                "とはいえ",
                "とは言え",
                "とは云え",
                "とはいっても",
                "とは言っても",
                "とは云っても",
                "とは申せ",
            ]
            .iter()
            .any(|p| span_text.starts_with(p)) =>
            {
                Some("case.connective")
            }
            _ => None,
        };
    }
    let before = &tokens[..i];
    let after = &tokens[i + 1..];
    let left = text(&before[i.saturating_sub(24)..]);
    let right = format!(
        "{}{}",
        &first.surface[marker.len()..],
        text(&after[..after.len().min(32)])
    );
    let prev = before.last().map_or("", |t| t.surface.as_str());
    let next = after.first().map_or("", |t| t.surface.as_str());
    let starts = |forms: &[&str]| forms.iter().any(|s| right.starts_with(s));
    let ends = |forms: &[&str]| forms.iter().any(|s| left.ends_with(s));
    let initial = |word: &str| {
        left.strip_suffix(word).is_some_and(|prefix| {
            prefix
                .trim_end()
                .chars()
                .next_back()
                .is_none_or(|c| "「『。！？（".contains(c))
        })
    };
    let preceding = |pos: UdPos| before.last().is_some_and(|t| t.upos == pos as u8);
    let following = |pos: UdPos| after.first().is_some_and(|t| t.upos == pos as u8);
    let nominal = preceding(UdPos::Noun) || preceding(UdPos::Propn) || ends(&["さ", "）", "」"]);
    match marker {
        "に" => {
            if starts(&[
                "対し",
                "対する",
                "対して",
                "関し",
                "関する",
                "依り",
                "依れば",
                "依ると",
                "依らず",
                "より",
                "よって",
                "よれば",
                "よると",
                "於て",
                "於いて",
                "おいて",
                "基いて",
                "基づい",
                "基づく",
                "従って",
                "従つて",
                "反して",
                "際し",
                "際して",
                "限らず",
                "限る",
                "加えて",
                "加え、",
                "してみれば",
                "すぎな",
                "過ぎな",
                "すぎぬ",
                "過ぎぬ",
                "すぎず",
                "過ぎず",
                "すぎません",
                "過ぎません",
                "違いない",
                "ちがいない",
                "違いなく",
                "ちがいなく",
                "違いなかっ",
                "ちがいなかっ",
                "違いありませ",
                "ちがいありませ",
            ]) && !starts(&["基いてい", "基づいてい"])
                || starts(&["つき"])
                    && (range[1] > range[0] + 1
                        || after.first().is_some_and(|t| t.upos == UdPos::Adp as u8))
                || starts(&["あっては"]) && !matches!(prev, "上" | "下" | "中" | "内" | "外")
                || ends(&["を中心", "ととも", "と共", "じゃなし", "ではなし"])
                || matches!(prev, "他" | "ほか")
                    && before
                        .iter()
                        .rev()
                        .nth(1)
                        .is_some_and(|t| t.surface == "の")
                || (starts(&["つけて", "付けて"]) && matches!(prev, "何事" | "万事" | "何"))
            {
                return Some("case.compound");
            }
            if starts(&["なる", "なっ", "なり", "なら", "なれ", "成る"])
                && before
                    .iter()
                    .rev()
                    .take(4)
                    .take_while(|t| {
                        ![UdPos::Adp, UdPos::Punct, UdPos::Aux]
                            .iter()
                            .any(|p| t.upos == *p as u8)
                    })
                    .any(|t| matches!(t.surface.as_str(), "御" | "お" | "ご"))
                && (preceding(UdPos::Verb) || ends(&["り", "し", "み", "き", "い", "れ"]))
            {
                return Some("case.honorific");
            }
            if matches!(
                prev,
                "並び" | "並" | "ならび" | "おまけ" | "代り" | "代わり"
            ) || (initial("同時") && next == "、")
            {
                return Some("case.connective");
            }
            if ends(&["なこと", "な事", "いこと", "い事"])
                && !starts(&["なる", "なっ", "する", "し", "ついて"])
                && (next == "、" || ends(&["不思議な事", "不思議なこと", "幸いなこと"]))
                || ends(&["思う", "察する", "考える", "代える"])
                    && preceding(UdPos::Verb)
                    && !starts(&["は", "も", "足る", "至", "過ぎ"])
            {
                return Some("case.comment");
            }
            if matches!(
                prev,
                "本当"
                    | "ほんと"
                    | "ほんとう"
                    | "絶対"
                    | "すぐ"
                    | "直ぐ"
                    | "一向"
                    | "まさか"
                    | "まこと"
                    | "誠"
                    | "とっさ"
                    | "咄嗟"
                    | "さすが"
                    | "流石"
                    | "互い"
                    | "互"
                    | "いまだ"
                    | "未だ"
                    | "常"
                    | "つね"
                    | "真"
                    | "一般"
                    | "大体"
                    | "ただ"
                    | "仮り"
                    | "仮"
                    | "割合"
                    | "中々"
                    | "実際"
                    | "次第"
                    | "徐々"
                    | "ついで"
                    | "永久"
            ) && !starts(&[
                "なる",
                "なっ",
                "なり",
                "する",
                "しよう",
                "向け",
                "ある",
                "あり",
            ]) || ends(&["それなり", "お互い", "御互", "すで", "既"])
            {
                return Some("case.adverb");
            }
            if nominal
                && following(UdPos::Noun)
                && after.get(1).is_some_and(|t| t.surface == "を")
                && starts_with_wearing_verb(&after[2..])
            {
                return Some("case.coordination");
            }
        }
        "と" => {
            // 言说动词接续条件、原因或句末语气时，单独的引用格仍然成立。
            let attributive = after.get(1).is_some_and(|t| {
                [UdPos::Noun, UdPos::Propn, UdPos::Adj]
                    .iter()
                    .any(|pos| t.upos == *pos as u8)
                    || matches!(t.surface.as_str(), "の" | "よう" | "ふう" | "ぐらい" | "くらい")
            });
            let continuation = after.get(1).map(|t| t.surface.as_str());
            if matches!(next, "いう" | "言う" | "云う" | "謂う")
                && (attributive
                    || nominal && continuation == Some("と")
                    || range[1] > range[0] + 1
                        && matches!(continuation, Some("が" | "から" | "て" | "、"))
                        && next == "いう")
                || starts(&["いった", "云った", "言った"])
                    && (prev == "、" || starts(&["いったこと", "いったもの", "いった例"]))
            {
                return Some("case.to_iu");
            }
            // 未被叠加栈吸收的「とか」（列举/传闻），避免误伤后接か行实词（如「と書いた」）。
            if first.surface == "とか"
                || (first.surface == "と"
                    && next == "か"
                    && after.first().is_some_and(|t| {
                        [UdPos::Adp, UdPos::Part, UdPos::Cconj, UdPos::Sconj]
                            .iter()
                            .any(|p| t.upos == *p as u8)
                    }))
            {
                return Some("case.compound");
            }
            // 「それとなく／それと無く」优先按固定副词处理，避免句首被「それと」接续词分支抢先归类。
            if ends(&["それ"]) && starts(&["なく", "無く"]) {
                return Some("case.adverb");
            }
            if initial("それ") && !following(UdPos::Verb)
                || prev == "か"
                    && !ends(&["何か", "なにか", "誰か", "だれか", "どこか", "何処か"])
                    && starts(&["いって", "言って", "云って"])
                || matches!(prev, "さて" | "扨" | "扨て") && !starts(&["言", "いっ", "云", "思"])
                // 让步接续「〜だろうと／〜であろうと」；后接言说/思考谓语时仍保留引用格。
                || ends(&["だろう", "であろう"])
                    && !starts(&[
                        "思", "言", "云", "いっ", "いう", "考え", "信じ", "感じ", "見", "み", "聞",
                        "きい", "知", "推測", "想像", "予想", "期待", "判断", "確信", "安心",
                        "心配", "不安",
                    ])
            {
                return Some("case.connective");
            }
            if matches!(prev, "自然" | "あれこれ" | "彼此" | "次々" | "続々")
                || ends(&[
                    "彼れ此れ",
                    "日一日",
                    "年一年",
                    "刻一刻",
                    "所狭し",
                    "ところ狭し",
                    "ところせまし",
                    "とてとて",
                    "いずれなり",
                    "何なり",
                    "／″＼",
                    "ーっ",
                ])
                || prev == "不思議" && !starts(&["思", "言", "云", "いっ", "いう", "感"])
                || prev == "何" && starts(&["なき", "なく", "その", "致し", "しても"])
                || matches!(prev, "何" | "なん") && starts(&["してでも"])
                || ends(&["生き"]) && starts(&["し生ける", "しいける"])
                || next == "なく" && (left.contains("となく") || ends(&["誰かれ", "誰彼"]))
            {
                return Some("case.adverb");
            }
            if starts(&["──", "━━"]) {
                return Some("case.index");
            }
            let paired = before.iter().rev().take(24).enumerate().any(|(k, t)| {
                t.surface == "と"
                    && t.upos == UdPos::Adp as u8
                    && k > 0
                    && i > k + 1
                    && before[i - k - 2].upos != UdPos::Verb as u8
                    && !before[i - k..].iter().any(|t| t.surface == "は")
                    && !matches!(before[i - k - 2].surface.as_str(), "など" | "なんて")
                    && !matches!(
                        before[i - k].surface.as_str(),
                        "いう" | "云う" | "言う" | "いっ" | "する" | "し"
                    )
            });
            let list_end = ["とに", "とが", "とは", "との", "とで", "と、"]
                .iter()
                .any(|s| right.contains(s));
            let suffix = prev.chars().last();
            let parallel_nouns = after.iter().take(6).enumerate().any(|(j, t)| {
                matches!(t.surface.as_str(), "が" | "は" | "に" | "の")
                    && j > 0
                    && !after[..j].iter().any(|u| u.upos == UdPos::Adp as u8)
                    && (suffix == after[j - 1].surface.chars().last()
                        || matches!(
                            (prev, after[j - 1].surface.as_str()),
                            ("生まれ", "育ち") | ("性", "さ") | ("さ", "性")
                        ))
            });
            if nominal
                && (paired
                    && (matches!(next, "で" | "、" | "に" | "あっ")
                        || starts(&["二つ", "三つ", "四つ"])
                        || after.windows(2).take(10).any(|w| {
                            w[0].surface == "と" && matches!(w[1].surface.as_str(), "に" | "が")
                        }))
                    || next == "、"
                        && (list_end && prev.ends_with('さ')
                            || right.contains("いずれも")
                            || right.contains("に分かれ")
                            || prev == "こと"
                            || suffix.is_some_and(|c| {
                                right.contains(&format!("{c}と"))
                                    || right.contains(&format!("{c}に"))
                                    || right.contains(&format!("{c}は"))
                            }))
                    || parallel_nouns
                    || matches!(prev, "年" | "月" | "日" | "時間")
                        && (next == "少し" || left.contains('、') && starts(&["過ぎ", "経っ"]))
                    || preceding(UdPos::Propn)
                        && left.contains('、')
                        && starts(&["移り", "巡り", "回り"])
                    || following(UdPos::Verb)
                        && left.contains("した")
                        && right.contains("れた")
                        && right.contains("らは"))
                || preceding(UdPos::Sym) && following(UdPos::Sym)
                || following(UdPos::Propn) && right.contains("のカップリング")
            {
                return Some("case.coordination");
            }
        }
        "も" if prev == "か"
            && starts(&[
                "しれな",
                "知れな",
                "しれませ",
                "知れませ",
                "しれぬ",
                "知れぬ",
                "しれず",
                "知れず",
            ])
            || starts(&["かかわらず", "関わらず", "拘わらず", "拘らず"]) =>
        {
            return Some("case.compound")
        }
        "も" if ends(&["けれど", "けど", "ながら", "つつ"])
            || prev == "で"
                && (preceding(UdPos::Aux) && right.contains("でも") || next == "、") =>
        {
            return Some("case.connective")
        }
        "も" if ends(&[
            "いかに",
            "如何に",
            "もし",
            "若し",
            "あくまで",
            "かりそめに",
            "仮に",
        ]) || prev == "こと" && starts(&["なげ", "無げ"]) =>
        {
            return Some("case.adverb")
        }
        "で" if starts(&["以て", "以って"])
            || range[1] > range[0] + 1 && starts(&["もって"]) =>
        {
            return Some("case.compound")
        }
        "で" if initial("そこ")
            && !sentence.prev_sentence.as_deref().is_some_and(|s| {
                let topic = s.trim_end_matches(['。', 'さ', 'だ', 'よ', 'ね']);
                ["所", "場所", "地点", "町", "村", "市"]
                    .iter()
                    .any(|x| topic.ends_with(x))
                    || topic
                        .chars()
                        .last()
                        .is_some_and(|c| ('ァ'..='ヶ').contains(&c))
                        && starts(&["地方", "地元", "現地", "住民"])
            })
            || prev == "そこ" && next == "、"
            || prev == "一方" && next == "、"
            || initial("そのうえ")
            || initial("その上") =>
        {
            return Some("case.connective")
        }
        "で" if next == "かけ"
            && preceding(UdPos::Noun)
            && before.iter().rev().take(4).any(|t| t.surface == "へ") =>
        {
            return Some("case.lexical_verb")
        }
        "から"
            if matches!(prev, "て" | "で") && preceding(UdPos::Sconj)
                || starts(&["見て"])
                    && !starts(&["見てた", "見てい", "見てる", "見ても", "見てく"])
                || starts(&[
                    "見ると",
                    "見れば",
                    "みれば",
                    "言えば",
                    "云えば",
                    "いえば",
                    "言うと",
                    "いうと",
                    "云うと",
                    "すると",
                ]) =>
        {
            return Some("case.compound")
        }
        "が" if prev == next
            && preceding(UdPos::Num)
            && right
                .strip_prefix(prev)
                .is_some_and(|s| s.starts_with("まで")) =>
        {
            return Some("case.idiom")
        }
        "は" if prev == "の"
            && before.iter().rev().nth(1).is_some_and(|t| {
                [UdPos::Verb, UdPos::Aux, UdPos::Adj]
                    .iter()
                    .any(|p| t.upos == *p as u8)
            }) =>
        {
            return Some("case.nominalization")
        }
        // 固定转折构式「とはいえ／とは言え／とは言っても／とは申せ」（含异常表层「はいえ／は言え」）；排除可能态「とは言えない」等活用形。
        "は" if (prev == "と" || matches!(first.surface.as_str(), "はいえ" | "は言え" | "は云え"))
            && (starts(&["いっても", "言っても", "云っても", "申せ", "もうせ"])
                || starts(&["いえ", "言え", "云え"])
                    && !starts(&[
                        "いえない",
                        "言えない",
                        "云えない",
                        "いえなく",
                        "言えなく",
                        "云えなく",
                        "いえなか",
                        "言えなか",
                        "云えなか",
                        "いえなけ",
                        "言えなけ",
                        "云えなけ",
                        "いえぬ",
                        "言えぬ",
                        "云えぬ",
                        "いえず",
                        "言えず",
                        "云えず",
                        "いえませ",
                        "言えませ",
                        "云えませ",
                        "いえる",
                        "言える",
                        "云える",
                        "いえた",
                        "言えた",
                        "云えた",
                        "いえば",
                        "言えば",
                        "云えば",
                    ])) =>
        {
            return Some("case.connective")
        }
        "より" if ends(&["という", "っていう", "と云う", "と言う"]) => {
            return Some("case.compound")
        }
        // 固定副词「元より／もとより／固より」；排除「師の元より」「足元より」等名词后接起点格。
        "より"
            if prev == "固"
                || matches!(prev, "元" | "もと")
                    && !before.iter().rev().nth(1).is_some_and(|t| {
                        t.surface == "の"
                            || t.upos == UdPos::Noun as u8
                            || t.upos == UdPos::Propn as u8
                    }) =>
        {
            return Some("case.adverb")
        }
        "より"
            if initial("それ")
                && (starts(&["か、", "どうせ", "何", "お前", "おめえ", "君"])
                    || following(UdPos::Propn) && right.contains("さん、")) =>
        {
            return Some("case.connective")
        }
        "より"
            if preceding(UdPos::Adv) || left.contains("よりも") && starts(&["先", "後", "前"]) =>
        {
            return Some("case.degree")
        }
        _ => {}
    }
    None
}

fn starts_with_wearing_verb(tokens: &[InputToken]) -> bool {
    tokens
        .first()
        .is_some_and(|t| matches!(t.surface.as_str(), "履い" | "はい" | "穿い" | "着" | "被っ"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::phrase::UdPos;

    fn mk_sentence(items: &[(&str, UdPos)]) -> (SentenceInput, Vec<[usize; 2]>) {
        let mut tokens = Vec::with_capacity(items.len());
        let mut ranges = Vec::with_capacity(items.len());
        let mut text = String::new();
        let mut c = 0usize;
        for &(surf, upos) in items {
            let len = surf.chars().count();
            let range = [c, c + len];
            tokens.push(InputToken {
                surface: surf.into(),
                char_range: range,
                upos: upos as u8,
                deprel: 0,
                quote_depth: 0,
                lemma: None,
                reading: None,
            });
            ranges.push(range);
            text.push_str(surf);
            c += len;
        }
        (
            SentenceInput {
                logical_sentence_idx: 0,
                sentence_text: text,
                sentence_char_start: 0,
                prev_sentence: None,
                next_sentence: None,
                previous_tokens: Vec::new(),
                next_tokens: Vec::new(),
                morpheme_start: 0,
                tokens,
                pred_absent: false,
                nested_coordination: false,
            },
            ranges,
        )
    }

    #[test]
    fn suppresses_new_fixed_constructions_without_hurting_free_cases() {
        // から：言うと／見れば
        let (s, r) = mk_sentence(&[
            ("結果", UdPos::Noun),
            ("から", UdPos::Adp),
            ("言うと", UdPos::Verb),
            ("成功", UdPos::Noun),
        ]);
        assert_eq!(
            case_suppression("relation.case.kara", r[1], &s),
            Some("case.compound")
        );
        let (s, r) = mk_sentence(&[
            ("私", UdPos::Pron),
            ("から", UdPos::Adp),
            ("見れ", UdPos::Verb),
            ("ば", UdPos::Sconj),
        ]);
        assert_eq!(
            case_suppression("relation.case.kara", r[1], &s),
            Some("case.compound")
        );

        // と：固定副词、接续与とか
        for (items, idx, expected) in [
            (
                vec![
                    ("刻一刻", UdPos::Noun),
                    ("と", UdPos::Adp),
                    ("迫る", UdPos::Verb),
                ],
                1,
                Some("case.adverb"),
            ),
            (
                vec![
                    ("不思議", UdPos::Adj),
                    ("と", UdPos::Adp),
                    ("落ち着く", UdPos::Verb),
                ],
                1,
                Some("case.adverb"),
            ),
            (
                vec![
                    ("所狭し", UdPos::Adj),
                    ("と", UdPos::Adp),
                    ("並ぶ", UdPos::Verb),
                ],
                1,
                Some("case.adverb"),
            ),
            (
                vec![
                    ("とてとて", UdPos::Adv),
                    ("と", UdPos::Adp),
                    ("歩く", UdPos::Verb),
                ],
                1,
                Some("case.adverb"),
            ),
            (
                vec![
                    ("それ", UdPos::Pron),
                    ("と", UdPos::Adp),
                    ("なく", UdPos::Adj),
                    ("尋ねる", UdPos::Verb),
                ],
                1,
                Some("case.adverb"),
            ),
            (
                vec![
                    ("生き", UdPos::Verb),
                    ("と", UdPos::Adp),
                    ("し", UdPos::Adp),
                    ("生ける", UdPos::Verb),
                ],
                1,
                Some("case.adverb"),
            ),
            (
                vec![
                    ("か", UdPos::Adp),
                    ("と", UdPos::Adp),
                    ("いっ", UdPos::Verb),
                    ("て", UdPos::Sconj),
                ],
                1,
                Some("case.connective"),
            ),
            (
                vec![
                    ("何", UdPos::Pron),
                    ("と", UdPos::Adp),
                    ("し", UdPos::Verb),
                    ("て", UdPos::Sconj),
                    ("でも", UdPos::Adp),
                ],
                1,
                Some("case.adverb"),
            ),
            (
                vec![
                    ("さて", UdPos::Cconj),
                    ("と", UdPos::Adp),
                    ("始めよう", UdPos::Verb),
                ],
                1,
                Some("case.connective"),
            ),
            (
                vec![
                    ("誰", UdPos::Pron),
                    ("だろう", UdPos::Aux),
                    ("と", UdPos::Adp),
                    ("許さない", UdPos::Verb),
                ],
                2,
                Some("case.connective"),
            ),
            (
                vec![
                    ("林檎", UdPos::Noun),
                    ("と", UdPos::Adp),
                    ("か", UdPos::Adp),
                    ("蜜柑", UdPos::Noun),
                ],
                1,
                Some("case.compound"),
            ),
        ] {
            let (s, r) = mk_sentence(&items);
            assert_eq!(
                case_suppression("relation.case.to", r[idx], &s),
                expected,
                "failed on {}",
                s.sentence_text
            );
        }

        // 不误伤自由格助词「と」：〜だろうと思った / 彼と書いた / 不思議と思う
        let (s, r) = mk_sentence(&[
            ("雨", UdPos::Noun),
            ("だろう", UdPos::Aux),
            ("と", UdPos::Adp),
            ("思った", UdPos::Verb),
        ]);
        assert_eq!(case_suppression("relation.case.to", r[2], &s), None);
        let (s, r) = mk_sentence(&[
            ("彼", UdPos::Pron),
            ("と", UdPos::Adp),
            ("書い", UdPos::Verb),
            ("た", UdPos::Aux),
        ]);
        assert_eq!(case_suppression("relation.case.to", r[1], &s), None);
        let (s, r) = mk_sentence(&[
            ("不思議", UdPos::Adj),
            ("と", UdPos::Adp),
            ("思う", UdPos::Verb),
        ]);
        assert_eq!(case_suppression("relation.case.to", r[1], &s), None);

        // は：とはいえ／とは言っても／とは申せ／异常表层はいえ；不误伤とは言えない
        let (s, r) = mk_sentence(&[
            ("と", UdPos::Adp),
            ("は", UdPos::Adp),
            ("いえ", UdPos::Verb),
            ("、", UdPos::Punct),
            ("難しい", UdPos::Adj),
        ]);
        assert_eq!(
            case_suppression("relation.case.ha", r[1], &s),
            Some("case.connective")
        );
        let (s, r) = mk_sentence(&[
            ("と", UdPos::Adp),
            ("はいえ", UdPos::Adp),
            ("、", UdPos::Punct),
        ]);
        assert_eq!(
            case_suppression("relation.case.ha", r[1], &s),
            Some("case.connective")
        );
        let (s, r) = mk_sentence(&[
            ("正しい", UdPos::Adj),
            ("と", UdPos::Adp),
            ("は", UdPos::Adp),
            ("言え", UdPos::Verb),
            ("ない", UdPos::Aux),
        ]);
        assert_eq!(case_suppression("relation.case.ha", r[2], &s), None);

        // より：元より／固より；不误伤師の元より／足元より
        let (s, r) = mk_sentence(&[
            ("元", UdPos::Noun),
            ("より", UdPos::Adp),
            ("承知", UdPos::Noun),
        ]);
        assert_eq!(
            case_suppression("relation.case.yori", r[1], &s),
            Some("case.adverb")
        );
        let (s, r) = mk_sentence(&[
            ("師", UdPos::Noun),
            ("の", UdPos::Adp),
            ("元", UdPos::Noun),
            ("より", UdPos::Adp),
            ("去る", UdPos::Verb),
        ]);
        assert_eq!(case_suppression("relation.case.yori", r[3], &s), None);

        // に／で／も 固定多字表层；不误伤駅につき／手で持って行く
        let (s, r) = mk_sentence(&[
            ("故障", UdPos::Noun),
            ("に", UdPos::Adp),
            ("つき", UdPos::Verb),
            ("休業", UdPos::Noun),
        ]);
        assert_eq!(
            case_suppression("relation.case.ni", [r[1][0], r[2][1]], &s),
            Some("case.compound")
        );
        let (s, r) = mk_sentence(&[
            ("駅", UdPos::Noun),
            ("に", UdPos::Adp),
            ("つき", UdPos::Verb),
            ("降りた", UdPos::Verb),
        ]);
        assert_eq!(case_suppression("relation.case.ni", r[1], &s), None);
        let (s, r) = mk_sentence(&[
            ("それ", UdPos::Pron),
            ("に", UdPos::Adp),
            ("過ぎず", UdPos::Verb),
        ]);
        assert_eq!(
            case_suppression("relation.case.ni", r[1], &s),
            Some("case.compound")
        );
        let (s, r) = mk_sentence(&[
            ("彼", UdPos::Pron),
            ("に", UdPos::Adp),
            ("違いない", UdPos::Adj),
        ]);
        assert_eq!(
            case_suppression("relation.case.ni", r[1], &s),
            Some("case.compound")
        );
        let (s, r) = mk_sentence(&[
            ("力", UdPos::Noun),
            ("で", UdPos::Adp),
            ("以て", UdPos::Verb),
            ("制す", UdPos::Verb),
        ]);
        assert_eq!(
            case_suppression("relation.case.de", r[1], &s),
            Some("case.compound")
        );
        let (s, r) = mk_sentence(&[
            ("手", UdPos::Noun),
            ("で", UdPos::Adp),
            ("持っ", UdPos::Verb),
            ("て", UdPos::Sconj),
            ("行く", UdPos::Verb),
        ]);
        assert_eq!(case_suppression("relation.case.de", r[1], &s), None);
        let (s, r) = mk_sentence(&[
            ("雨", UdPos::Noun),
            ("か", UdPos::Adp),
            ("も", UdPos::Adp),
            ("しれ", UdPos::Verb),
            ("ない", UdPos::Aux),
        ]);
        assert_eq!(
            case_suppression("relation.case.mo", r[2], &s),
            Some("case.compound")
        );
        assert_eq!(
            case_suppression("relation.case.mo", [r[1][0], r[4][1]], &s),
            Some("case.compound")
        );
        let (s, r) = mk_sentence(&[
            ("雨", UdPos::Noun),
            ("に", UdPos::Adp),
            ("も", UdPos::Adp),
            ("関わらず", UdPos::Verb),
        ]);
        assert_eq!(
            case_suppression("relation.case.mo", r[2], &s),
            Some("case.compound")
        );
    }
}
