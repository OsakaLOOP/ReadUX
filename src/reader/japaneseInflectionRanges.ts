export interface InflectionSplit {
  stem: [number, number] | null;
  ending: [number, number] | null;
}

export interface InflectionSplitOptions {
  conjugationType?: string;
  conjugationForm?: string;
  lookupForm?: string;
  dictionaryForm?: string;
  evidence?: ReadonlyArray<string>;
}

const KANA_CHAR_RE = /[\p{Script=Hiragana}\p{Script=Katakana}ー]/u;
const GODAN_O_VOLITIONAL_RE = /[おこそとのほもよろをごぞどぼぽ]う$/u;
const SAHEN_ENDINGS = [
  "しよう", "じよう", "ずろう",
  "する", "ずる", "じる", "すれ", "ずれ", "じれ", "しろ", "じろ", "せよ", "ぜよ", "しよ", "じよ", "そう", "ぞう",
  "し", "さ", "せ", "す", "じ", "ず", "ぜ",
];
const KAHEN_KANA_ENDINGS = ["こよう", "くる", "くれ", "こい", "こよ", "こ", "き", "く"];
const CLASSICAL_NIDAN_TWO_CHAR_RE = /(?:くる|くれ|ぐる|ぐれ|する|すれ|つる|つれ|づる|づれ|ぬる|ぬれ|ふる|ふれ|ぶる|ぶれ|むる|むれ|ゆる|ゆれ|るる|るれ|きよ|ぎよ|しよ|じよ|ちよ|ぢよ|によ|ひよ|びよ|みよ|りよ|けよ|げよ|せよ|ぜよ|てよ|でよ|ねよ|へよ|べよ|めよ|れよ|えよ)$/u;

function isKanaChar(character: string | undefined) {
  return Boolean(character && KANA_CHAR_RE.test(character));
}

function splitAtEnding(range: [number, number], length: number, endingLength: number): InflectionSplit {
  if (endingLength <= 0) return { stem: range, ending: null };
  if (endingLength >= length) return { stem: null, ending: range };
  const split = range[1] - endingLength;
  return {
    stem: [range[0], split],
    ending: [split, range[1]],
  };
}

function commonPrefixLength(a: string, b: string) {
  const charsA = Array.from(a);
  const charsB = Array.from(b);
  let i = 0;
  while (i < charsA.length && i < charsB.length && charsA[i] === charsB[i]) i += 1;
  return i;
}

/** 拆出意向形词干与词尾边界；五段含お段音变假名，形容词含かろう，一段为よう。 */
export function volitionalStemAndEnding(
  surface: string,
  range: [number, number],
  conjugationType = "",
) {
  const characters = Array.from(surface);
  let endingLength = 0;
  if (surface.endsWith("よう")) {
    if (/(サ行変格|サ変)/u.test(conjugationType) && (surface.endsWith("しよう") || surface.endsWith("じよう"))) {
      endingLength = 3;
    } else if (/(カ行変格|カ変)/u.test(conjugationType) && surface === "こよう") {
      endingLength = 3;
    } else {
      endingLength = 2;
    }
  } else if (surface.endsWith("う")) {
    if (conjugationType.includes("形容詞") && surface.endsWith("かろう")) {
      endingLength = 3;
    } else if (/五段/u.test(conjugationType) || (!conjugationType && GODAN_O_VOLITIONAL_RE.test(surface))) {
      endingLength = 2;
    } else {
      endingLength = 1;
    }
  }
  if (!endingLength) return null;
  const split = range[1] - endingLength;
  if (split <= range[0] || characters.length <= endingLength) return null;
  return {
    stem: [range[0], split] as [number, number],
    ending: [split, range[1]] as [number, number],
  };
}

/** 依据 UniDic 活用型、活用形及辅助证据，将活用语素拆分为不变词干与可变词尾（或纯词干 / 纯可变）。 */
export function classifyInflection(
  surface: string,
  range: [number, number],
  options: InflectionSplitOptions = {},
): InflectionSplit | null {
  const characters = Array.from(surface);
  const length = characters.length;
  if (length === 0 || range[1] <= range[0]) return null;

  const {
    conjugationType = "",
    conjugationForm = "",
    lookupForm = "",
    dictionaryForm = "",
    evidence = [],
  } = options;
  const lastChar = characters[length - 1];
  const isPotential = evidence.includes("unidic:potential")
    && (!lookupForm || !dictionaryForm || lookupForm !== dictionaryForm);

  // 1. 纯词干形（如形容词 語幹-一般）：全部为不变部分
  if (conjugationForm.startsWith("語幹")) {
    return { stem: range, ending: null };
  }

  // 2. 五段可能动词（由五段派生为下一段，如 めくる→めくれる、なる→なれ）
  if (isPotential && /(下一段|一段)/u.test(conjugationType)) {
    let endingLength = 2;
    if (conjugationForm.startsWith("未然形") || conjugationForm.startsWith("連用形")) {
      endingLength = 1;
    } else if (conjugationForm === "意志推量形" || conjugationForm === "仮定形-融合") {
      endingLength = 3;
    }
    return splitAtEnding(range, length, endingLength);
  }

  // 3. 五段活用（含音变、意向形、融合形）
  if (conjugationType.startsWith("五段")) {
    if (conjugationForm === "意志推量形") {
      return splitAtEnding(range, length, surface.endsWith("う") ? 2 : 1);
    }
    if (conjugationForm === "仮定形-融合") {
      const endingLength = surface.endsWith("りゃ") ? 3 : surface.endsWith("ゃ") ? 2 : 1;
      return splitAtEnding(range, length, endingLength);
    }
    return splitAtEnding(range, length, isKanaChar(lastChar) ? 1 : 0);
  }

  // 4. 现代上一段 / 下一段活用
  if (/^(上一段|下一段|一段)/u.test(conjugationType)) {
    if (conjugationForm === "未然形-オ") {
      return splitAtEnding(range, length, isKanaChar(lastChar) ? 1 : 0);
    }
    if (conjugationForm.startsWith("未然形") || conjugationForm.startsWith("連用形")) {
      return { stem: range, ending: null };
    }
    if (conjugationForm === "意志推量形") {
      return splitAtEnding(range, length, surface.endsWith("よう") ? 2 : 1);
    }
    if (conjugationForm === "仮定形-融合") {
      const endingLength = surface.endsWith("れりゃ") ? 3 : surface.endsWith("りゃ") ? 2 : 1;
      return splitAtEnding(range, length, endingLength);
    }
    if (conjugationForm.startsWith("命令形")) {
      return splitAtEnding(range, length, /[ろよ]$/u.test(surface) ? 1 : 0);
    }
    return splitAtEnding(range, length, isKanaChar(lastChar) ? 1 : 0);
  }

  // 5. サ行変格（含现代・文言，区分独立假名与带词干形式）
  if (/(サ行変格|サ変)/u.test(conjugationType)) {
    if (surface.startsWith("為") && length === 2 && /[るれ]$/u.test(surface)) {
      return splitAtEnding(range, length, 1);
    }
    const matched = SAHEN_ENDINGS.find((ending) => surface.endsWith(ending));
    if (matched) {
      return splitAtEnding(range, length, Array.from(matched).length);
    }
    return splitAtEnding(range, length, isKanaChar(lastChar) ? 1 : 0);
  }

  // 6. カ行変格（含现代・文言，区分汉字「来」与纯假名「くる／こ／き」）
  if (/(カ行変格|カ変)/u.test(conjugationType)) {
    if (surface.endsWith("来よう")) {
      return splitAtEnding(range, length, 2);
    }
    if (/来[るれいよ]$/u.test(surface)) {
      return splitAtEnding(range, length, 1);
    }
    if (surface.endsWith("来")) {
      return { stem: range, ending: null };
    }
    const matched = KAHEN_KANA_ENDINGS.find((ending) => surface.endsWith(ending));
    if (matched) {
      return splitAtEnding(range, length, Array.from(matched).length);
    }
    return splitAtEnding(range, length, isKanaChar(lastChar) ? 1 : 0);
  }

  // 7. 现代与文言形容词
  if (conjugationType.startsWith("文語形容詞")) {
    if (/(から|かり|かる|かれ|けれ)$/u.test(surface)) {
      return splitAtEnding(range, length, 2);
    }
    if (conjugationForm.startsWith("終止形") && conjugationType.includes("シク")) {
      return { stem: range, ending: null };
    }
    return splitAtEnding(range, length, isKanaChar(lastChar) ? 1 : 0);
  }

  if (conjugationType === "形容詞") {
    if (conjugationForm === "未然形-一般" || conjugationForm === "未然形-補助") {
      return splitAtEnding(range, length, /(から|かろ)$/u.test(surface) && length > 2 ? 2 : 1);
    }
    if (conjugationForm === "意志推量形") {
      return splitAtEnding(range, length, surface.endsWith("かろう") ? 3 : surface.endsWith("う") ? 1 : 0);
    }
    if (conjugationForm === "連用形-一般") {
      return splitAtEnding(range, length, 1);
    }
    if (conjugationForm === "連用形-促音便") {
      return splitAtEnding(range, length, surface.endsWith("かっ") ? 2 : 1);
    }
    if (conjugationForm === "連用形-ウ音便") {
      return splitAtEnding(range, length, /[ゃゅょ]う$/u.test(surface) && length > 2 ? 2 : 1);
    }
    if (conjugationForm.endsWith("-融合")) {
      if (conjugationForm.startsWith("仮定形")) {
        return splitAtEnding(range, length, surface.endsWith("けりゃ") ? 3 : surface.endsWith("りゃ") ? 2 : 1);
      }
      if (lookupForm) {
        const prefix = commonPrefixLength(surface, lookupForm);
        if (prefix > 0 && prefix < length) {
          return splitAtEnding(range, length, length - prefix);
        }
      }
      return splitAtEnding(range, length, surface.endsWith("ー") && length > 2 ? 2 : 1);
    }
    if (conjugationForm === "仮定形-一般" || conjugationForm === "已然形-一般") {
      return splitAtEnding(range, length, surface.endsWith("けれ") ? 2 : 1);
    }
    if (conjugationForm === "命令形-一般") {
      return splitAtEnding(range, length, surface.endsWith("かれ") ? 2 : 1);
    }
    if (conjugationForm === "終止形-一般" || conjugationForm === "連体形-一般") {
      return splitAtEnding(range, length, isKanaChar(lastChar) ? 1 : 0);
    }
    return null;
  }

  // 8. 文言四段 / 上二段 / 下二段 / ナ変 / ラ変
  if (/四段|ラ行変格/u.test(conjugationType)) {
    return splitAtEnding(range, length, isKanaChar(lastChar) ? 1 : 0);
  }
  if (/ナ行変格/u.test(conjugationType)) {
    const endingLength = /(ぬる|ぬれ)$/u.test(surface) ? 2 : isKanaChar(lastChar) ? 1 : 0;
    return splitAtEnding(range, length, endingLength);
  }
  if (/(上二段|下二段)/u.test(conjugationType)) {
    const endingLength = CLASSICAL_NIDAN_TWO_CHAR_RE.test(surface) ? 2 : isKanaChar(lastChar) ? 1 : 0;
    return splitAtEnding(range, length, endingLength);
  }

  return null;
}

/** 依据 UniDic 活用型，将句中词元拆成词干和紧随词干的活用词尾；无法拆分时返回 null。 */
export function inflectionStemAndEnding(
  surface: string,
  range: [number, number],
  conjugationType = "",
  conjugationForm = "",
  options: Omit<InflectionSplitOptions, "conjugationType" | "conjugationForm"> = {},
) {
  const classified = classifyInflection(surface, range, {
    ...options,
    conjugationType,
    conjugationForm,
  });
  if (!classified?.stem || !classified.ending) return null;
  return { stem: classified.stem, ending: classified.ending };
}
