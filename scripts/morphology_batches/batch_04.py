"""第 4 批 7 条活用规则清洗方案（剩余文言助动词 7）。"""


def build_batch_04_specs():
    """构建第 4 批（收尾 7 条文言助动词）规范化清洗方案。"""
    raben_ctypes = ["文語ラ行変格", "ラ行変格", "助動詞-ケリ", "助動詞-タリ", "助動詞-リ", "助動詞-メリ", "助動詞-ナリ"]
    zu_input0_exclude_ctypes = ["助動詞-ズ", "文語助動詞-ズ"]
    zu_ctypes = ["助動詞-ズ", "助動詞-ヌ", "文語助動詞-ズ", "文語助動詞-ヌ"]
    all_5_cats = ["文語用言", "動詞", "形容詞", "形状詞", "助動詞"]

    def make_terminal_raben_inputs():
        return [
            {"id": "input0", "categories": all_5_cats, "forms": ["terminal"], "exclude_ctype": raben_ctypes + zu_input0_exclude_ctypes},
            {"id": "input1", "categories": all_5_cats, "forms": ["attributive"], "ctype": raben_ctypes},
            {"id": "input2", "categories": all_5_cats, "forms": ["attributive"], "ctype": zu_ctypes},
        ]

    def make_terminal_raben_paths():
        return [
            {"id": "input0", "group": "文言用言", "label": "一般动词・形容词终止形", "steps": [], "input": "input0", "categories": all_5_cats, "forms": ["terminal"], "exclude_ctypes": raben_ctypes + zu_input0_exclude_ctypes, "exclude_previous_operators": ["negative_zuni"], "exact_category": True},
            {"id": "input1", "group": "文言用言", "label": "ラ变及ラ变型助动词连体形", "steps": [], "input": "input1", "categories": all_5_cats, "forms": ["attributive"], "ctypes": raben_ctypes, "exact_category": True},
            {"id": "input2", "group": "文言用言", "label": "文言助动词：ず", "steps": ["变ざる"], "input": "input2", "categories": all_5_cats, "forms": ["attributive"], "ctypes": zu_ctypes, "previous_operators": ["negative_zuni"], "exact_category": True},
        ]

    return {
        "classical_kerashi": {
            "score": 73, "grade": "C", "category": "classical",
            "issues": ["rule_group为「无变化型」", "input_label为日文", "paths按POS复制且缺input_categories", "缺example_pair"],
            "summary": [
                "将 execution.rule_group 规范为「文言过去推定」、input_label 改为「文言用言连用形」，补齐 input_categories",
                "合并为「文言用言」单条路径并置 steps: []，补充 2 条双语 example_pair",
            ],
            "exe": {"rule_group": "文言过去推定", "input_label": "文言用言连用形", "input_category_mode": "judgement_compatible", "input_categories": ["文語用言", "動詞"]},
            "path_label": "文言过去推定／咏叹",
            "paths": [
                {"id": "input0", "group": "文言用言", "label": "用言连用形", "steps": [], "input": "input0", "categories": ["文語用言", "動詞"], "forms": ["continuative"], "exact_category": True},
            ],
            "exp": {
                "title": "けらし（文言过去推定／咏叹）",
                "function_summary": "由「ける＋らし」融合而成的上代・中古文言助动词，表示带有咏叹语气的过去原因推定（原来……了啊）。",
                "connection": "用言连用形＋けらし。",
                "example_pairs": [
                    {"ja": "春過ぎて夏来にけらし。", "zh": "春天已过，夏天看来已然来临了啊。"},
                    {"ja": "夜の間に霜や置きけらし。", "zh": "夜间想必是降下了白霜吧。"},
                ],
            },
            "expected_score": 97,
        },
        "classical_muzu": {
            "score": 73, "grade": "C", "category": "classical",
            "issues": ["rule_group为「サ変型」", "input_label为日文", "paths按POS复制且缺input_categories", "缺example_pair"],
            "summary": [
                "将 execution.rule_group 规范为「文言推量／意志」、input_label 改为「文言用言未然形」，补齐 input_categories",
                "合并为「文言用言」单条路径并置 steps: []，补充 2 条双语 example_pair",
            ],
            "exe": {"rule_group": "文言推量／意志", "input_label": "文言用言未然形", "input_category_mode": "judgement_compatible", "input_categories": ["文語用言", "動詞"]},
            "path_label": "文言推量／意志",
            "paths": [
                {"id": "input0", "group": "文言用言", "label": "用言未然形", "steps": [], "input": "input0", "categories": ["文語用言", "動詞"], "forms": ["irrealis"], "exact_category": True},
            ],
            "exp": {
                "title": "むず／んず（文言推量／意志）",
                "function_summary": "由「む＋と＋す」缩约而成的文言助动词，表示较为强烈的推测、打算或当然趋势（常作「んず」）。",
                "connection": "用言未然形＋むず（んず）。",
                "example_pairs": [
                    {"ja": "今や嵐の吹かむず。", "zh": "眼看暴风雨就要刮起来了。"},
                    {"ja": "われ一人にても渡らんず。", "zh": "哪怕只剩我一人也要渡过河去。"},
                ],
            },
            "expected_score": 97,
        },
        "classical_nari_hearsay": {
            "score": 63, "grade": "D", "category": "classical",
            "issues": ["input1误设为continuative（传闻推定なり应接ラ变连体形而非连用形）", "input0未排除ズ/ヌ", "input1按5类POS复制且steps超长溢出", "rule_group为「ナリ活用」"],
            "summary": [
                "修复接续错误：将 classical_aux.inputs[1] 的 forms 从错误的「continuative」修正为「attributive」（ラ变连体形），input0 仅排除「ズ」以保留完了「ぬ」终止形接续，并通过 previous_operators: [\"negative_zuni\"] 区分否定「ず」",
                "将 execution.rule_group 规范为「文言传闻／推定」、input_label 改为「文言用言终止形或ラ变连体形」，补齐 input_categories",
                "合并为「文言用言」3 条路径消除超长 cType 溢出，补充 2 条双语 example_pair",
            ],
            "exe": {"rule_group": "文言传闻／推定", "input_label": "文言用言终止形或ラ变连体形", "input_category_mode": "judgement_compatible", "input_categories": all_5_cats},
            "rules": {
                "classical_aux": [{
                    "lemma": "なり",
                    "rule": "classical_nari_hearsay",
                    "class_name": "ナリ活用",
                    "ctype": ["助動詞-ナリ"],
                    "forms": {"連用形": ["なり"], "終止形": ["なり"], "連体形": ["なる"], "已然形": ["なれ"]},
                    "connection": ["終止形とラ変型の連体形"],
                    "inputs": make_terminal_raben_inputs(),
                }],
            },
            "path_label": "文言传闻／推定",
            "paths": make_terminal_raben_paths(),
            "exp": {
                "title": "なり（文言传闻／推定）",
                "function_summary": "文言助动词，接在终止形（ラ变接连体形）后表示据听觉或他人之言作出的推定与传闻（区别于接体言・连体形的断定「なり」）。",
                "connection": "一般用言终止形、ラ变连体形或「ず」连体形（ざる）＋なり。",
                "example_pairs": [
                    {"ja": "秋の野に人待つ虫の声すなり。", "zh": "听见秋野里传来鸣虫似在待人的叫声。（推定）"},
                    {"ja": "遠くより鐘の音すなり。", "zh": "听见远处传来钟声。（推定）"},
                ],
            },
            "expected_score": 98,
        },
        "classical_tari_copula": {
            "score": 71, "grade": "C", "category": "classical",
            "issues": ["rule_group为「タリ活用」", "paths含非六组「名词」与内部用语「タリ活用可能词干」", "input_categories为空", "缺example_pair"],
            "summary": [
                "将 execution.rule_group 规范为「文言断定」、input_label 改为「体言或タリ型副词词干」，补齐 input_categories（含名詞・代名詞・形状詞・副詞）",
                "按六组规范清洗 3 条路径（体言入「ナ形容词」「名词」，副词改写为「タリ型副词词干」），置 steps: []",
                "补充 2 条包含「たる」「として／と」用法的双语 example_pair",
            ],
            "exe": {"rule_group": "文言断定", "input_label": "体言或タリ型副词词干", "input_category_mode": "judgement_compatible", "input_categories": ["名詞", "代名詞", "形状詞", "副詞"]},
            "path_label": "文言断定",
            "paths": [
                {"id": "input0_na", "group": "ナ形容词", "label": "词干", "steps": [], "input": "input0", "categories": ["形状詞"], "forms": ["stem"], "exact_category": True},
                {"id": "input0_noun", "group": "名词", "label": "词干", "steps": [], "input": "input0", "categories": ["名詞", "代名詞"], "forms": ["stem"], "exact_category": True},
                {"id": "input0_adverb", "group": "副词", "label": "タリ型副词词干", "steps": [], "input": "input0", "categories": ["副詞"], "forms": ["stem"], "capabilities": 16, "exact_category": True},
            ],
            "exp": {
                "title": "たり（文言断定）",
                "function_summary": "由「と＋あり」融合而成的文言断定助动词，接在体言或汉语音词词干后（现代书面语保留「たる」「として」修饰格式，如「堂々たる」「指導者たる者」）。",
                "connection": "体言或タリ型词干＋たり（连体形たる、连用形と）。",
                "example_pairs": [
                    {"ja": "指導者たる者は常に冷静であるべきだ。", "zh": "身居领导者地位的人应当时刻保持冷静。"},
                    {"ja": "堂々たる態度で会場に入った。", "zh": "以堂堂正正的姿态步入会场。"},
                ],
            },
            "expected_score": 97,
        },
        "classical_yaunari": {
            "score": 73, "grade": "C", "category": "classical",
            "issues": ["rule_group为「ナリ活用」", "paths含非六组「名词」", "input_categories为空", "缺example_pair"],
            "summary": [
                "将 execution.rule_group 规范为「文言比况／例示」、input_label 改为「体言＋の或用言连体形」，补齐 input_categories",
                "新增「の＋やう＋なり」与「やう＋なり」序列规则并补全用言连体形入口，按六组规范清洗 3 条路径",
                "补充 2 条覆盖「体言＋の＋やうなり」与「连体形＋やうなり」的双语 example_pair",
            ],
            "exe": {"rule_group": "文言比况／例示", "input_label": "体言＋の或用言连体形", "input_category_mode": "judgement_compatible", "input_categories": ["名詞", "代名詞", "動詞", "形容詞", "形状詞", "助動詞", "文語用言"]},
            "rules": {
                "sequences": [
                    {
                        "kind": "classical_yaunari",
                        "head": 2,
                        "tokens": [
                            {"equals": {"surface": ["の"], "pos": ["助詞"], "sub": ["格助詞", "連体化"]}},
                            {"equals": {"pos": ["形状詞"], "sub": ["助動詞語幹"], "lemma": ["様"], "surface": ["やう", "よう"]}},
                            {"equals": {"pos": ["助動詞"], "ctype": ["文語助動詞-ナリ-断定", "助動詞-ナリ"]}},
                        ],
                        "forms": ["stem", "attributive"],
                        "categories": ["名詞", "代名詞", "動詞", "形容詞", "形状詞", "助動詞", "文語用言"],
                    },
                    {
                        "kind": "classical_yaunari",
                        "head": 1,
                        "tokens": [
                            {"equals": {"pos": ["形状詞"], "sub": ["助動詞語幹"], "lemma": ["様"], "surface": ["やう", "よう"]}},
                            {"equals": {"pos": ["助動詞"], "ctype": ["文語助動詞-ナリ-断定", "助動詞-ナリ"]}},
                        ],
                        "forms": ["attributive"],
                        "categories": ["文語用言", "動詞", "形容詞", "形状詞", "助動詞"],
                    },
                ],
                "classical_aux": [{
                    "lemma": "やうなり",
                    "aliases": ["ようなり"],
                    "rule": "classical_yaunari",
                    "class_name": "ナリ活用",
                    "ctype": ["助動詞-ヤウナリ", "助動詞-ヨウナリ"],
                    "forms": {
                        "未然形": ["やうなら", "ようなら"],
                        "連用形": ["やうなり", "やうに", "ようなり", "ように"],
                        "終止形": ["やうなり", "ようなり"],
                        "連体形": ["やうなる", "ようなる"],
                        "已然形": ["やうなれ", "ようなれ"],
                        "命令形": ["やうなれ", "ようなれ"],
                    },
                    "connection": ["体言（＋の）或连体形"],
                    "inputs": [
                        {"id": "input0", "categories": ["名詞", "形状詞", "代名詞"], "forms": ["stem"]},
                        {"id": "input1", "categories": ["文語用言", "動詞", "形容詞", "形状詞", "助動詞"], "forms": ["attributive"]},
                    ],
                }],
            },
            "path_label": "文言比况／例示",
            "paths": [
                {"id": "input0_na", "group": "ナ形容词", "label": "词干（＋の）", "steps": [], "input": "input0", "categories": ["形状詞"], "forms": ["stem"], "exact_category": True},
                {"id": "input0_noun", "group": "名词", "label": "词干＋の", "steps": [], "input": "input0", "categories": ["名詞", "代名詞"], "forms": ["stem"], "exact_category": True},
                {"id": "input1", "group": "文言用言", "label": "用言连体形", "steps": [], "input": "input1", "categories": ["文語用言", "動詞", "形容詞", "形状詞", "助動詞"], "forms": ["attributive"], "exact_category": True},
            ],
            "exp": {
                "title": "やうなり（文言比况／例示）",
                "function_summary": "由「やう（様）＋断定なり」构成，接在体言＋の或用言连体形后表示比况、例示或委婉断定（现代语「ようだ」的前身）。",
                "connection": "体言＋の或用言连体形＋やうなり。",
                "example_pairs": [
                    {"ja": "過ぎし日は夢のやうなり。", "zh": "逝去的往日犹如一场梦。"},
                    {"ja": "花の咲くやうなり。", "zh": "宛如花开一般。"},
                ],
            },
            "expected_score": 97,
        },
        "classical_gotokunari": {
            "score": 72, "grade": "C", "category": "classical",
            "issues": ["rule_group为「ナリ活用」", "paths含非六组「名词」且input1按5类POS重复复制", "input_categories为空", "缺example_pair"],
            "summary": [
                "将 execution.rule_group 规范为「文言比况」、input_label 改为「体言（＋の）或用言连体形」，补齐 input_categories",
                "清洗体言入「ナ形容词」「名词」（兼容「体言＋の＋ごとくなり」），并将 5 条重复用言路径合并为「文言用言」单条路径，补充 2 条双语 example_pair",
            ],
            "exe": {"rule_group": "文言比况", "input_label": "体言（＋の）或用言连体形", "input_category_mode": "judgement_compatible", "input_categories": ["名詞", "代名詞", "形状詞", "動詞", "形容詞", "助動詞", "文語用言"]},
            "path_label": "文言比况",
            "paths": [
                {"id": "input0_na", "group": "ナ形容词", "label": "词干（＋の）", "steps": [], "input": "input0", "categories": ["形状詞"], "forms": ["stem"], "exact_category": True},
                {"id": "input0_noun", "group": "名词", "label": "词干（＋の）", "steps": [], "input": "input0", "categories": ["名詞", "代名詞"], "forms": ["stem"], "exact_category": True},
                {"id": "input1", "group": "文言用言", "label": "用言连体形", "steps": [], "input": "input1", "categories": all_5_cats, "forms": ["attributive"], "exact_category": True},
            ],
            "exp": {
                "title": "ごとくなり（文言比况）",
                "function_summary": "「ごとし」与断定「なり」结合的文言比况表达，主要用于汉文训读体，表示“如同……一样”。",
                "connection": "体言（＋の）或用言连体形＋ごとくなり。",
                "example_pairs": [
                    {"ja": "歳月は流るるごとくなり。", "zh": "岁月宛如流水般逝去。"},
                    {"ja": "事の次第は右に記すごとくなり。", "zh": "事情的经过如右所述。"},
                ],
            },
            "expected_score": 97,
        },
        "classical_beranari": {
            "score": 66, "grade": "C", "category": "classical",
            "issues": ["input0未排除ズ/ヌ", "input1按5类POS复制且steps超长cType溢出UI", "rule_group为「ナリ活用」", "input_label为日文"],
            "summary": [
                "将 execution.rule_group 规范为「文言推量」、input_label 改为「文言用言终止形或ラ变连体形」，补齐 input_categories",
                "在 inputs[0] 仅排除「ズ」以保留完了「ぬ」终止形接续，并通过 previous_operators: [\"negative_zuni\"] 区分否定「ず」，按 3 条「文言用言」路径合并消除长串 cType 溢出",
                "补充 2 条双语 example_pair",
            ],
            "exe": {"rule_group": "文言推量", "input_label": "文言用言终止形或ラ变连体形", "input_category_mode": "judgement_compatible", "input_categories": all_5_cats},
            "rules": {
                "classical_aux": [{
                    "lemma": "べらなり",
                    "rule": "classical_beranari",
                    "class_name": "ナリ活用",
                    "ctype": ["助動詞-ベラナリ"],
                    "forms": {"連用形": ["べらに"], "終止形": ["べらなり"], "連体形": ["べらなる"], "已然形": ["べらなれ"]},
                    "connection": ["終止形とラ変型の連体形"],
                    "inputs": make_terminal_raben_inputs(),
                }],
            },
            "path_label": "文言推量",
            "paths": make_terminal_raben_paths(),
            "exp": {
                "title": "べらなり（文言推量）",
                "function_summary": "平安前期（如《古今和歌集》一带）使用的文言推量助动词，多从「べし」派生，表示理当或大概将会如此。",
                "connection": "一般用言终止形、ラ变连体形或「ず」连体形（ざる）＋べらなり。",
                "example_pairs": [
                    {"ja": "梅の花咲きての後は散るべらなり。", "zh": "梅花既已盛开，此后大概要凋零了吧。"},
                    {"ja": "秋の野に宿るべらなる旅人かな。", "zh": "这旅人怕是要宿在这秋原之上了吧。"},
                ],
            },
            "expected_score": 98,
        },
    }
