"""第 3 批 50 条活用规则清洗方案（连用/缩约/て形/列举意向补助 34 + 文言助动词前 16）。"""


def build_batch_03_specs():
    """构建第 3 批 50 条规范化清洗方案。"""

    def make_continuative_paths():
        """连用形复合动词标准模板（合并动词与使役／被动助动词）。"""
        return [
            {
                "id": "verb",
                "group": "动词／助动词",
                "label": "连用形",
                "steps": [],
                "categories": ["動詞", "助動詞"],
                "forms": ["continuative"],
                "exclude_ctypes": ["助動詞-マス", "助動詞-タ", "助動詞-デス", "助動詞-ダ"],
                "exact_category": True,
            },
        ]

    def make_te_verb_paths(include_negative=False):
        """て形动词／助动词补助路径模板（严格标注 branch: て/で）。"""
        if include_negative:
            return [
                {
                    "id": "te",
                    "group": "动词／助动词",
                    "label": "て形",
                    "steps": [],
                    "branch": "て",
                    "categories": ["動詞", "助動詞"],
                    "forms": ["te"],
                    "exclude_ctypes": ["五段-ガ行", "五段-ナ行", "五段-バ行", "五段-マ行", "助動詞-マス", "助動詞-タイ", "助動詞-ナイ"],
                    "exclude_previous_operators": ["negative", "negative_de", "passive_potential", "causative"],
                    "exact_category": True,
                },
                {
                    "id": "de",
                    "group": "动词／助动词",
                    "label": "で形",
                    "steps": ["拨音便／イ音便"],
                    "branch": "で",
                    "categories": ["動詞", "助動詞"],
                    "forms": ["te"],
                    "ctypes": ["五段-ガ行", "五段-ナ行", "五段-バ行", "五段-マ行"],
                    "exclude_previous_operators": ["negative", "negative_de", "passive_potential", "causative"],
                    "exact_category": True,
                },
                {
                    "id": "voice_negative",
                    "group": "动词／助动词",
                    "label": "否定／被动／使役て形",
                    "steps": [],
                    "branch": "て",
                    "categories": ["動詞", "形容詞", "助動詞"],
                    "forms": ["te", "other"],
                    "previous_operators": ["negative", "negative_de", "passive_potential", "causative"],
                    "exact_category": True,
                },
            ]
        return [
            {
                "id": "te",
                "group": "动词／助动词",
                "label": "て形",
                "steps": [],
                "branch": "て",
                "categories": ["動詞", "助動詞"],
                "forms": ["te"],
                "exclude_ctypes": ["五段-ガ行", "五段-ナ行", "五段-バ行", "五段-マ行", "助動詞-マス", "助動詞-タイ", "助動詞-ナイ"],
                "exact_category": True,
            },
            {
                "id": "de",
                "group": "动词／助动词",
                "label": "で形",
                "steps": ["拨音便／イ音便"],
                "branch": "で",
                "categories": ["動詞", "助動詞"],
                "forms": ["te"],
                "ctypes": ["五段-ガ行", "五段-ナ行", "五段-バ行", "五段-マ行"],
                "exact_category": True,
            },
        ]

    def make_contracted_paths(surf_te, surf_de):
        """缩约て形动词／助动词 2 路径模板。"""
        return [
            {
                "id": "te",
                "group": "动词／助动词",
                "label": "て形",
                "steps": [],
                "branch": "て",
                "categories": ["動詞", "助動詞"],
                "forms": ["continuative"],
                "exclude_ctypes": ["五段-ガ行", "五段-ナ行", "五段-バ行", "五段-マ行"],
                "exact_category": True,
                "next": {"starts_with": {"surface": surf_te}},
            },
            {
                "id": "de",
                "group": "动词／助动词",
                "label": "で形",
                "steps": ["拨音便／イ音便"],
                "branch": "で",
                "categories": ["動詞"],
                "forms": ["continuative"],
                "ctypes": ["五段-ガ行", "五段-ナ行", "五段-バ行", "五段-マ行"],
                "exact_category": True,
                "next": {"starts_with": {"surface": surf_de}},
            },
        ]

    def make_tari_paths():
        """たり接续七路径模板（与 enumerative 对齐，不重复目标词）。"""
        return [
            {"id": "verb_te", "group": "动词／助动词", "label": "一段／变格／五段清音", "steps": ["连用形"], "categories": ["動詞", "助動詞", "文語用言"], "forms": ["continuative"], "exclude_ctypes": ["五段-ガ行", "五段-ナ行", "五段-バ行", "五段-マ行", "助動詞-マス", "助動詞-タイ", "助動詞-ナイ", "助動詞-ダ", "助動詞-デス"], "exact_category": True, "next": {"equals": {"surface": ["たり"]}}},
            {"id": "verb_de", "group": "动词／助动词", "label": "五段浊音", "steps": ["拨音便／イ音便"], "categories": ["動詞", "助動詞"], "forms": ["continuative"], "ctypes": ["五段-ガ行", "五段-ナ行", "五段-バ行", "五段-マ行"], "exact_category": True, "next": {"equals": {"surface": ["だり"]}}},
            {"id": "auxiliary", "group": "动词／助动词", "label": "助动词：ます", "steps": ["变まし"], "categories": ["動詞", "助動詞"], "forms": ["continuative"], "ctypes": ["助動詞-マス"], "exact_category": True},
            {"id": "auxiliary_tai_nai", "group": "动词／助动词", "label": "助动词：たい／ない", "steps": ["变たかっ／なかっ"], "categories": ["形容詞", "助動詞"], "forms": ["continuative"], "ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exact_category": True},
            {"id": "adjective", "group": "イ形容词", "label": "连用形", "steps": ["词尾い变かっ"], "categories": ["形容詞"], "forms": ["continuative"], "exclude_ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exact_category": True},
            {"id": "na", "group": "ナ形容词", "label": "词干＋だっ／でし", "steps": [], "categories": ["形状詞"], "forms": ["stem", "terminal", "attributive", "continuative"], "exact_category": True},
            {"id": "noun", "group": "名词", "label": "词干＋だっ／でし", "steps": [], "categories": ["名詞", "代名詞"], "forms": ["stem", "terminal", "attributive", "continuative"], "exact_category": True},
        ]

    # 共用：文言终止形 + ラ変连体形 + ず(ざる) 3 条规范输入与路径
    raben_ctypes = ["文語ラ行変格", "ラ行変格", "助動詞-ケリ", "助動詞-タリ", "助動詞-リ", "助動詞-メリ", "助動詞-ナリ"]
    zu_input0_exclude_ctypes = ["助動詞-ズ", "文語助動詞-ズ"]
    zu_ctypes = ["助動詞-ズ", "助動詞-ヌ", "文語助動詞-ズ", "文語助動詞-ヌ"]
    all_5_cats = ["文語用言", "動詞", "形容詞", "形状詞", "助動詞"]

    def make_terminal_raben_inputs(extra_input0_forms=None):
        f0 = extra_input0_forms or ["terminal"]
        return [
            {"id": "input0", "categories": all_5_cats, "forms": f0, "exclude_ctype": raben_ctypes + zu_input0_exclude_ctypes},
            {"id": "input1", "categories": all_5_cats, "forms": ["attributive"], "ctype": raben_ctypes},
            {"id": "input2", "categories": all_5_cats, "forms": ["attributive"], "ctype": zu_ctypes},
        ]

    def make_terminal_raben_paths(input0_forms=None, input0_label="一般动词・形容词终止形"):
        f0 = input0_forms or ["terminal"]
        return [
            {"id": "input0", "group": "文言用言", "label": input0_label, "steps": [], "input": "input0", "categories": all_5_cats, "forms": f0, "exclude_ctypes": raben_ctypes + zu_input0_exclude_ctypes, "exclude_previous_operators": ["negative_zuni"], "exact_category": True},
            {"id": "input1", "group": "文言用言", "label": "ラ变及ラ变型助动词连体形", "steps": [], "input": "input1", "categories": all_5_cats, "forms": ["attributive"], "ctypes": raben_ctypes, "exact_category": True},
            {"id": "input2", "group": "文言用言", "label": "文言助动词：ず", "steps": ["变ざる"], "input": "input2", "categories": all_5_cats, "forms": ["attributive"], "ctypes": zu_ctypes, "previous_operators": ["negative_zuni"], "exact_category": True},
        ]

    return {
        # ================= 连用形复合补助 (10) =================
        "completion": {
            "score": 84, "grade": "B", "category": "auxiliary",
            "issues": ["rule_group为「连用形补助」", "input_label为日文「動詞」", "共用continuative未拆分", "缺第二条双语例句"],
            "summary": [
                "将 execution.rule_group 归为「动作阶段」、input_label 规范为「动词／助动词连用形」、input_categories 补充「助動詞」",
                "从共用 continuative 拆出独立 connection_rule: \"completion\"，区分一般动词与使役／被动连用形",
                "补充 2 条包含「切る／抜く」的双语 example_pair",
            ],
            "exe": {"rule_group": "动作阶段", "input_label": "动词／助动词连用形", "input_categories": ["動詞", "助動詞"]},
            "connection_rule": "completion",
            "path_rule_id": "completion",
            "path_label": "彻底完成",
            "paths": make_continuative_paths(),
            "exp": {
                "title": "切る／抜く／尽くす（彻底完成）",
                "function_summary": "构成复合动词，表示动作进行到底、彻底完成或耗尽精力。",
                "connection": "动词或使役／被动助动词连用形＋切る／抜く／尽くす。",
                "example_pairs": [
                    {"ja": "長い小説を一晩で読み切った。", "zh": "一个晚上把长篇小说彻底读完了。"},
                    {"ja": "彼は苦しい練習を最後までやり抜いた。", "zh": "他把艰苦的训练坚持到了最后。"},
                ],
            },
            "expected_score": 97,
        },
        "continuative_aspect": {
            "score": 81, "grade": "B", "category": "auxiliary",
            "issues": ["rule_group为「连用形补助」", "input_label为日文「動詞」", "共用continuative未拆分", "缺example_pair"],
            "summary": [
                "将 execution.rule_group 归为「动作阶段」、input_label 规范为「动词／助动词连用形」、input_categories 补充「助動詞」",
                "拆出独立 connection_rule: \"continuative_aspect\"，重构两路标准路径",
                "补充 2 条「続ける／通す」双语 example_pair",
            ],
            "exe": {"rule_group": "动作阶段", "input_label": "动词／助动词连用形", "input_categories": ["動詞", "助動詞"]},
            "connection_rule": "continuative_aspect",
            "path_rule_id": "continuative_aspect",
            "path_label": "动作持续",
            "paths": make_continuative_paths(),
            "exp": {
                "title": "続ける／通す（动作持续）",
                "function_summary": "构成复合动词，表示动作或状态不间断地持续进行，或克服阻碍贯彻到底。",
                "connection": "动词或使役／被动助动词连用形＋続ける／通す。",
                "example_pairs": [
                    {"ja": "雨の中をずっと歩き続けた。", "zh": "在雨中一直不停地走着。"},
                    {"ja": "彼女は自分の主張を最後まで押し通した。", "zh": "她把自己的主张贯彻到了最后。"},
                ],
            },
            "expected_score": 97,
        },
        "corrective": {
            "score": 81, "grade": "B", "category": "auxiliary",
            "issues": ["rule_group为「连用形补助」", "input_label为日文「動詞」", "共用continuative未拆分", "缺example_pair"],
            "summary": [
                "将 execution.rule_group 归为「动作实现」、input_label 规范为「动词／助动词连用形」、input_categories 补充「助動詞」",
                "拆出独立 connection_rule: \"corrective\"，重构两路标准路径",
                "补充 2 条「直す」双语 example_pair",
            ],
            "exe": {"rule_group": "动作实现", "input_label": "动词／助动词连用形", "input_categories": ["動詞", "助動詞"]},
            "connection_rule": "corrective",
            "path_rule_id": "corrective",
            "path_label": "重新进行",
            "paths": make_continuative_paths(),
            "exp": {
                "title": "直す（重新／改正）",
                "function_summary": "构成复合动词，表示重新执行前项动作以加以改正或再试一次。",
                "connection": "动词或使役／被动助动词连用形＋直す。",
                "example_pairs": [
                    {"ja": "間違えたところをもう一度書き直した。", "zh": "把写错的地方重新改写了一遍。"},
                    {"ja": "計画を最初から考え直す必要がある。", "zh": "有必要从头重新考虑计划。"},
                ],
            },
            "expected_score": 97,
        },
        "failure": {
            "score": 81, "grade": "B", "category": "auxiliary",
            "issues": ["rule_group为「连用形补助」", "input_label为日文「動詞」", "共用continuative未拆分", "缺example_pair"],
            "summary": [
                "将 execution.rule_group 归为「动作实现」、input_label 规范为「动词／助动词连用形」、input_categories 补充「助動詞」",
                "拆出独立 connection_rule: \"failure\"，重构两路标准路径",
                "补充 2 条「損なう」双语 example_pair",
            ],
            "exe": {"rule_group": "动作实现", "input_label": "动词／助动词连用形", "input_categories": ["動詞", "助動詞"]},
            "connection_rule": "failure",
            "path_rule_id": "failure",
            "path_label": "实施失败",
            "paths": make_continuative_paths(),
            "exp": {
                "title": "損なう（做错／未能）",
                "function_summary": "构成复合动词，表示做事失误、损伤状态或未能顺利完成预期动作。",
                "connection": "动词或使役／被动助动词连用形＋損なう。",
                "example_pairs": [
                    {"ja": "緊張して大事なことを言い損なった。", "zh": "一时紧张，结果没能说出重要的话。"},
                    {"ja": "終電に乗り損なった。", "zh": "没赶上末班电车。"},
                ],
            },
            "expected_score": 97,
        },
        "inchoative": {
            "score": 81, "grade": "B", "category": "auxiliary",
            "issues": ["rule_group为「连用形补助」", "input_label为日文「動詞」", "共用continuative未拆分", "缺example_pair"],
            "summary": [
                "将 execution.rule_group 归为「动作阶段」、input_label 规范为「动词／助动词连用形」、input_categories 补充「助動詞」",
                "拆出独立 connection_rule: \"inchoative\"，重构两路标准路径",
                "补充 2 条「出す」双语 example_pair",
            ],
            "exe": {"rule_group": "动作阶段", "input_label": "动词／助动词连用形", "input_categories": ["動詞", "助動詞"]},
            "connection_rule": "inchoative",
            "path_rule_id": "inchoative",
            "path_label": "开始发生",
            "paths": make_continuative_paths(),
            "exp": {
                "title": "出す（突然开始）",
                "function_summary": "构成复合动词，表示动作或自然现象突然、意外地发生或启动。",
                "connection": "动词或使役／被动助动词连用形＋出す。",
                "example_pairs": [
                    {"ja": "さっきまで晴れていたのに、急に雨が降り出した。", "zh": "刚才还晴着，突然下起雨来了。"},
                    {"ja": "子どもが突然大声で笑い出した。", "zh": "孩子突然大笑起来。"},
                ],
            },
            "expected_score": 97,
        },
        "incomplete": {
            "score": 81, "grade": "B", "category": "auxiliary",
            "issues": ["rule_group为「连用形补助」", "input_label为日文「動詞」", "共用continuative未拆分", "缺example_pair"],
            "summary": [
                "将 execution.rule_group 归为「动作阶段」、input_label 规范为「动词／助动词连用形」、input_categories 补充「助動詞」",
                "拆出独立 connection_rule: \"incomplete\"，重构两路标准路径",
                "补充 2 条「掛ける」双语 example_pair",
            ],
            "exe": {"rule_group": "动作阶段", "input_label": "动词／助动词连用形", "input_categories": ["動詞", "助動詞"]},
            "connection_rule": "incomplete",
            "path_rule_id": "incomplete",
            "path_label": "动作未完",
            "paths": make_continuative_paths(),
            "exp": {
                "title": "かける（动作未完／正要）",
                "function_summary": "构成复合动词，表示动作刚开始但半途中断，或正处于即将发生的临界阶段。",
                "connection": "动词或使役／被动助动词连用形＋かける。",
                "example_pairs": [
                    {"ja": "読みかけの小説を机の上に置いた。", "zh": "把读了一半的小说放在了桌子上。"},
                    {"ja": "何か言いかけて、そのまま黙ってしまった。", "zh": "话刚要出口，又咽了回去沉默不语。"},
                ],
            },
            "expected_score": 97,
        },
        "iterative_aspect": {
            "score": 81, "grade": "B", "category": "auxiliary",
            "issues": ["rule_group为「连用形补助」", "input_label为日文「動詞」", "共用continuative未拆分", "缺example_pair"],
            "summary": [
                "将 execution.rule_group 归为「动作阶段」、input_label 规范为「动词／助动词连用形」、input_categories 补充「助動詞」",
                "拆出独立 connection_rule: \"iterative_aspect\"，重构两路标准路径",
                "补充 2 条「まくる」双语 example_pair",
            ],
            "exe": {"rule_group": "动作阶段", "input_label": "动词／助动词连用形", "input_categories": ["動詞", "助動詞"]},
            "connection_rule": "iterative_aspect",
            "path_rule_id": "iterative_aspect",
            "path_label": "反复动作",
            "paths": make_continuative_paths(),
            "exp": {
                "title": "まくる（接连／反复）",
                "function_summary": "构成复合动词，带有口语夸张色彩，表示接连不断、毫无节制或大量反复地做某事。",
                "connection": "动词或使役／被动助动词连用形＋まくる。",
                "example_pairs": [
                    {"ja": "試験が終わってから、友達と遊びまくった。", "zh": "考试一结束，就和朋友痛快地玩了个够。"},
                    {"ja": "セールで気に入った服を買いまくった。", "zh": "趁着打折把喜欢的衣服买了一大堆。"},
                ],
            },
            "expected_score": 97,
        },
        "missed_opportunity": {
            "score": 81, "grade": "B", "category": "auxiliary",
            "issues": ["rule_group为「连用形补助」", "input_label为日文「動詞」", "共用continuative未拆分", "缺example_pair"],
            "summary": [
                "将 execution.rule_group 归为「动作实现」、input_label 规范为「动词／助动词连用形」、input_categories 补充「助動詞」",
                "拆出独立 connection_rule: \"missed_opportunity\"，重构两路标准路径",
                "补充 2 条「そびれる」双语 example_pair",
            ],
            "exe": {"rule_group": "动作实现", "input_label": "动词／助动词连用形", "input_categories": ["動詞", "助動詞"]},
            "connection_rule": "missed_opportunity",
            "path_rule_id": "missed_opportunity",
            "path_label": "错失机会",
            "paths": make_continuative_paths(),
            "exp": {
                "title": "そびれる（错失机会）",
                "function_summary": "构成复合动词，表示本想做某事却因顾虑、忙碌等原因错过了时机而未能实行。",
                "connection": "动词或使役／被动助动词连用形＋そびれる。",
                "example_pairs": [
                    {"ja": "忙しくて昼ご飯を食べそびれてしまった。", "zh": "因为太忙，结果错过了吃午饭。"},
                    {"ja": "ずっと謝ろうと思いながら言いそびれていた。", "zh": "一直想着要道歉，却始终没能找到机会开口。"},
                ],
            },
            "expected_score": 97,
        },
        "reluctance": {
            "score": 81, "grade": "B", "category": "auxiliary",
            "issues": ["rule_group为「连用形补助」", "input_label为日文「動詞」", "共用continuative未拆分", "缺example_pair"],
            "summary": [
                "将 execution.rule_group 归为「难易」、input_label 规范为「动词／助动词连用形」、input_categories 补充「助動詞」",
                "拆出独立 connection_rule: \"reluctance\"，重构两路标准路径",
                "补充 2 条「かねる」双语 example_pair",
            ],
            "exe": {"rule_group": "难易", "input_label": "动词／助动词连用形", "input_categories": ["動詞", "助動詞"]},
            "connection_rule": "reluctance",
            "path_rule_id": "reluctance",
            "path_label": "难以实施",
            "paths": make_continuative_paths(),
            "exp": {
                "title": "かねる（难以／不便）",
                "function_summary": "接在动词连用形后，表示从礼节、立场或条件来看难以做到、不便答应；「かねない」则表示有可能出现坏结果。",
                "connection": "动词或使役／被动助动词连用形＋かねる。",
                "example_pairs": [
                    {"ja": "そのご要望にはお応えしかねます。", "zh": "抱歉，您的这项要求我们实在难以满足。"},
                    {"ja": "一人だけの判断では決めかねている。", "zh": "仅凭个人判断实在难以决定。"},
                ],
            },
            "expected_score": 97,
        },
        "terminative": {
            "score": 84, "grade": "B", "category": "auxiliary",
            "issues": ["rule_group为「连用形补助」", "input_label为日文「動詞」", "共用continuative未拆分", "缺第二条双语例句"],
            "summary": [
                "将 execution.rule_group 归为「动作阶段」、input_label 规范为「动词／助动词连用形」、input_categories 补充「助動詞」",
                "拆出独立 connection_rule: \"terminative\"，重构两路标准路径",
                "补充 2 条「終わる／終える」双语 example_pair",
            ],
            "exe": {"rule_group": "动作阶段", "input_label": "动词／助动词连用形", "input_categories": ["動詞", "助動詞"]},
            "connection_rule": "terminative",
            "path_rule_id": "terminative",
            "path_label": "动作结束",
            "paths": make_continuative_paths(),
            "exp": {
                "title": "終わる／終える（动作结束）",
                "function_summary": "构成复合动词，表示前项动作有始有终地全部做完。",
                "connection": "动词或使役／被动助动词连用形＋終わる／終える。",
                "example_pairs": [
                    {"ja": "宿題を全部やり終わってから出かけた。", "zh": "把作业全部做完之后才出的门。"},
                    {"ja": "原稿を書き終えることができた。", "zh": "终于把稿件写完了。"},
                ],
            },
            "expected_score": 97,
        },

        # ================= contracted_te 缩约补助 (3) =================
        "contracted_te_iku": {
            "score": 68, "grade": "C", "category": "auxiliary",
            "issues": ["共用contracted_te含形容词/名词/否定冗余路径", "规则组label为三义超长拼接", "缺助動詞入参"],
            "summary": [
                "从原 contracted_te 拆出独立 connection_rule: \"contracted_te_iku\"，仅保留动词／助动词 3 条缩约路径并声明 branch: \"て\"/\"で\"",
                "将 input_label 规范为「动词／助动词连用形」、input_categories 补充「助動詞」",
                "更新释义与接续说明，补充包含缩约形「てく／でく」的双语例句",
            ],
            "exe": {"input_label": "动词／助动词连用形", "input_categories": ["動詞", "助動詞"]},
            "connection_rule": "contracted_te_iku",
            "path_rule_id": "contracted_te_iku",
            "path_label": "远离／持续发展（缩约）",
            "paths": make_contracted_paths(["て"], ["で"]),
            "exp": {
                "title": "ていく（缩约形：てく／でく）",
                "function_summary": "「ていく」的口语缩约形式，表示动作或变化从当前延续发展，或从说话人位置逐渐远离（口语常省去「い」作「てく」「でく」）。",
                "connection": "动词／助动词连用形＋てく／でく。",
                "example_pairs": [
                    {"ja": "これからも少しずつ日本語を覚えてくつもりだ。", "zh": "今后也打算一点一点记日语单词。"},
                    {"ja": "駅に向かって走ってく後ろ姿が見えた。", "zh": "看到了他朝车站跑去的背影。"},
                ],
            },
            "expected_score": 98,
        },
        "contracted_te_iru": {
            "score": 65, "grade": "C", "category": "auxiliary",
            "issues": ["rule_group为「补助动词接续」", "共用contracted_te含形容词/名词冗余路径", "summary含「自身按下一段动词活用」套话"],
            "summary": [
                "从原 contracted_te 拆出独立 connection_rule: \"contracted_te_iru\"，仅保留动词／助动词 3 条缩约路径并声明 branch: \"て\"/\"で\"",
                "将 execution.rule_group 细化为「进行与持续」、input_label 规范为「动词／助动词连用形」、input_categories 补充「助動詞」",
                "去除 summary 中的活用套话，补充缩约形「てる／でる」双语例句",
            ],
            "exe": {"rule_group": "进行与持续", "input_label": "动词／助动词连用形", "input_categories": ["動詞", "助動詞"]},
            "connection_rule": "contracted_te_iru",
            "path_rule_id": "contracted_te_iru",
            "path_label": "进行／状态持续（缩约）",
            "paths": make_contracted_paths(["て"], ["で"]),
            "exp": {
                "title": "ている（缩约形：てる／でる）",
                "function_summary": "「ている」的口语缩约形式，表示动作正在进行、习惯性反复或结果的持续状态（口语常作「てる」「でる」）。",
                "connection": "动词／助动词连用形＋てる／でる。",
                "example_pairs": [
                    {"ja": "友達とカフェで話してるところだ。", "zh": "正和朋友在咖啡馆聊天。"},
                    {"ja": "外では朝からずっと雨が降ってる。", "zh": "外面从早上一场雨一直下到现在。"},
                ],
            },
            "expected_score": 98,
        },
        "contracted_te_oku": {
            "score": 68, "grade": "C", "category": "auxiliary",
            "issues": ["rule_group为「补助动词接续」", "共用contracted_te含形容词/名词冗余路径", "缺助動詞入参"],
            "summary": [
                "从原 contracted_te 拆出独立 connection_rule: \"contracted_te_oku\"，仅保留动词／助动词 3 条缩约路径（と/ど）并声明 branch: \"て\"/\"で\"",
                "将 execution.rule_group 规范为「预先处置」、input_label 改为「动词／助动词连用形」、input_categories 补充「助動詞」",
                "更新释义并补充含缩约形「とく／どく」的 2 条双语例句",
            ],
            "exe": {"rule_group": "预先处置", "input_label": "动词／助动词连用形", "input_categories": ["動詞", "助動詞"]},
            "connection_rule": "contracted_te_oku",
            "path_rule_id": "contracted_te_oku",
            "path_label": "预先处置／保持（缩约）",
            "paths": make_contracted_paths(["と"], ["ど"]),
            "exp": {
                "title": "ておく（缩约形：とく／どく）",
                "function_summary": "「ておく」的口语缩约形式，表示为后续事项提前准备或维持状态（口语常作「とく」「どく」）。",
                "connection": "动词／助动词连用形＋とく／どく。",
                "example_pairs": [
                    {"ja": "会議の前に資料を配っとくね。", "zh": "开会前我先把资料发一下。"},
                    {"ja": "飲み物は冷蔵庫で冷やしといたよ。", "zh": "饮料我已经提前放冰箱冰好啦。"},
                ],
            },
            "expected_score": 98,
        },

        # ================= て形补助与授受 (18) =================
        "te_ageru": {
            "score": 78, "grade": "C", "category": "auxiliary",
            "issues": ["rule_group为「补助动词接续」", "直接继承te全部12条路径含形容词/名词/副词", "缺形容詞/助動詞覆盖否定て形"],
            "summary": [
                "将 execution.rule_group 规范为「授受」、input_label 改为「动词／助动词て形」、input_categories 补全「形容詞」「助動詞」并添加 exclude_input_ctypes 排除一般イ形容词",
                "声明 connector_alternatives: [\"negative_de\"] 以支持「ないで」，建立独立裁剪路径 te_ageru，仅保留「动词／助动词」3 条路径并标注 branch: \"て\"/\"で\"",
            ],
            "def": {"connector_alternatives": ["negative_de"]},
            "exe": {"rule_group": "授受", "input_label": "动词／助动词て形", "input_categories": ["動詞", "形容詞", "助動詞"], "input_forms": ["te", "other"], "exclude_input_ctypes": ["形容詞-一般", "形容詞-非自立可能", "形容詞-ク復元", "形容詞-ク", "形容詞-シク"], "order_rank": 31},
            "connection_rule": "te_ageru",
            "paths_bundle": {"source": "explicit", "rule_id": "te_ageru", "label": "给予", "paths": make_te_verb_paths(include_negative=True)},
            "exp": {
                "title": "てあげる（给予）",
                "function_summary": "表示从说话人或行为主体的角度为他人执行某项动作（对长辈或上级的委婉说法作「てさしあげる」）。",
                "connection": "动词／助动词て形或否定て形＋あげる。",
                "example_pairs": [
                    {"ja": "弟に本を読んであげた。", "zh": "给弟弟读了书。"},
                    {"ja": "友達に道を教えてあげた。", "zh": "给朋友指了路。"},
                ],
            },
            "expected_score": 97,
        },
        "te_aru": {
            "score": 81, "grade": "B", "category": "auxiliary",
            "issues": ["直接继承te全集含形容词/名词/副词", "缺助動詞入参"],
            "summary": [
                "将 execution.input_label 规范为「动词／助动词て形」、input_categories 补充「助動詞」",
                "建立独立裁剪路径 te_aru，仅保留「动词／助动词」3 条路径并标注 branch: \"て\"/\"で\"",
            ],
            "exe": {"input_label": "动词／助动词て形", "input_categories": ["動詞", "助動詞"], "input_forms": ["te"]},
            "connection_rule": "te_aru",
            "paths_bundle": {"source": "explicit", "rule_id": "te_aru", "label": "结果存续", "paths": make_te_verb_paths(include_negative=False)},
            "exp": {
                "title": "てある（结果存续）",
                "function_summary": "多接在他动词て形后，表示某动作已由人为预先完成，其结果状态目前正持续存在。",
                "connection": "动词／助动词て形＋ある。",
                "example_pairs": [
                    {"ja": "窓が開けてある。", "zh": "窗户开着（已提前打开）。"},
                    {"ja": "壁に今週の予定が書いてある。", "zh": "墙上写着本周的日程。"},
                ],
            },
            "expected_score": 97,
        },
        "te_goran": {
            "score": 71, "grade": "C", "category": "auxiliary",
            "issues": ["rule_group为「补助动词接续」", "input_label为「用言」且带入名词/形容词", "直接继承te全集", "缺example_pair"],
            "summary": [
                "将 execution.rule_group 规范为「尝试」、input_label 改为「动词／助动词て形」、input_categories 收敛为 [\"動詞\", \"助動詞\"]",
                "建立独立裁剪路径 te_goran，仅保留「动词／助动词」3 条路径并标注 branch: \"て\"/\"で\"",
                "补充 2 条双语 example_pair",
            ],
            "exe": {"rule_group": "尝试", "input_label": "动词／助动词て形", "input_category_mode": "exact", "input_categories": ["動詞", "助動詞"], "input_forms": ["te"], "order_rank": 31},
            "connection_rule": "te_goran",
            "paths_bundle": {"source": "explicit", "rule_id": "te_goran", "label": "建议尝试", "paths": make_te_verb_paths(include_negative=False)},
            "exp": {
                "title": "てごらん（建议尝试）",
                "function_summary": "表示带着亲切或上对下提醒的语气劝导对方试着做某事（敬体常用「てごらんなさい」）。",
                "connection": "动词／助动词て形＋ごらん。",
                "example_pairs": [
                    {"ja": "まずは自分の力で考えてごらん。", "zh": "先试着用自己的脑筋想一想看。"},
                    {"ja": "分からなかったら、もう一度読んでごらんなさい。", "zh": "要是不懂的话，再读一遍看看吧。"},
                ],
            },
            "expected_score": 97,
        },
        "te_hoshii": {
            "score": 76, "grade": "C", "category": "auxiliary",
            "issues": ["rule_group为「补助动词接续」", "直接继承te全集", "缺形容詞/助動詞覆盖否定て形", "缺example_pair"],
            "summary": [
                "将 execution.rule_group 规范为「愿望」、input_label 改为「动词／助动词て形」、input_categories 补全「形容詞」「助動詞」并添加 exclude_input_ctypes 排除一般イ形容词",
                "声明 connector_alternatives: [\"negative_de\"] 以支持「ないでほしい」，建立独立裁剪路径 te_hoshii 并标注 branch: \"て\"/\"で\"，补充 2 条含肯／否て形的双语 example_pair",
            ],
            "def": {"connector_alternatives": ["negative_de"]},
            "exe": {"rule_group": "愿望", "input_label": "动词／助动词て形", "input_categories": ["動詞", "形容詞", "助動詞"], "input_forms": ["te", "other"], "exclude_input_ctypes": ["形容詞-一般", "形容詞-非自立可能", "形容詞-ク復元", "形容詞-ク", "形容詞-シク"], "order_rank": 31},
            "connection_rule": "te_hoshii",
            "paths_bundle": {"source": "explicit", "rule_id": "te_hoshii", "label": "希望", "paths": make_te_verb_paths(include_negative=True)},
            "exp": {
                "title": "てほしい（希望他人）",
                "function_summary": "表示说话人希望对方或第三方实施（或不实施）某项动作。",
                "connection": "动词／助动词て形或否定て形＋ほしい。",
                "example_pairs": [
                    {"ja": "結論を急がずに、もう少し待ってほしい。", "zh": "希望你别急着下结论，再稍等一会儿。"},
                    {"ja": "そんな危ないことはしないでほしい。", "zh": "希望你不要做那么危险的事。"},
                ],
            },
            "expected_score": 97,
        },
        "te_iku": {
            "score": 81, "grade": "B", "category": "auxiliary",
            "issues": ["直接继承te全集含形容词/名词/副词", "缺助動詞入参"],
            "summary": [
                "将 execution.input_label 规范为「动词／助动词て形」、input_categories 补充「助動詞」",
                "建立独立裁剪路径 te_iku，仅保留「动词／助动词」3 条路径并标注 branch: \"て\"/\"で\"",
            ],
            "exe": {"input_label": "动词／助动词て形", "input_categories": ["動詞", "助動詞"], "input_forms": ["te"]},
            "connection_rule": "te_iku",
            "paths_bundle": {"source": "explicit", "rule_id": "te_iku", "label": "远离／持续发展", "paths": make_te_verb_paths(include_negative=False)},
            "exp": {
                "title": "ていく（趋远／持续）",
                "function_summary": "表示移动动作逐渐远离说话人，或某变化、趋势从当前向未来持续发展（口语常作「てく／でく」）。",
                "connection": "动词／助动词て形＋いく。",
                "example_pairs": [
                    {"ja": "これからも日本語の勉強を続けていく。", "zh": "今后也会继续坚持学习日语。"},
                    {"ja": "鳥が空の彼方へ飛んでいった。", "zh": "鸟儿飞向了远方的天空。"},
                ],
            },
            "expected_score": 97,
        },
        "te_itadaku": {
            "score": 76, "grade": "C", "category": "auxiliary",
            "issues": ["rule_group为「补助动词接续」", "直接继承te全集", "function_summary/connection混杂使役许可说明或活用套话", "缺example_pair"],
            "summary": [
                "将 execution.rule_group 规范为「授受」、input_label 改为「动词／助动词て形」、input_categories 补全「形容詞」「助動詞」并添加 exclude_input_ctypes 排除一般イ形容词",
                "声明 connector_alternatives: [\"negative_de\"] 支持「ないで」，建立独立裁剪路径 te_itadaku 并标注 branch: \"て\"/\"で\"，去除 connection 中的「按五段动词继续活用」冗余",
                "补充 2 条双语 example_pair",
            ],
            "def": {"connector_alternatives": ["negative_de"]},
            "exe": {"rule_group": "授受", "input_label": "动词／助动词て形", "input_categories": ["動詞", "形容詞", "助動詞"], "input_forms": ["te", "other"], "exclude_input_ctypes": ["形容詞-一般", "形容詞-非自立可能", "形容詞-ク復元", "形容詞-ク", "形容詞-シク"], "order_rank": 31},
            "connection_rule": "te_itadaku",
            "paths_bundle": {"source": "explicit", "rule_id": "te_itadaku", "label": "受惠（自谦）", "paths": make_te_verb_paths(include_negative=True)},
            "exp": {
                "title": "ていただく（自谦受惠）",
                "function_summary": "以自谦语气表示承蒙对方或尊长为己方做某事；前接使役て形时表示请求或获准自己做某事。",
                "connection": "动词／助动词て形或否定／使役て形＋いただく。",
                "example_pairs": [
                    {"ja": "先生に発表の原稿を直していただいた。", "zh": "请老师帮我修改了演讲稿。"},
                    {"ja": "体調が悪いので、今日は早退させていただきます。", "zh": "因为身体不适，今天请允许我早退。"},
                ],
            },
            "expected_score": 97,
        },
        "te_kakaru": {
            "score": 76, "grade": "C", "category": "auxiliary",
            "issues": ["直接继承te全集", "connection含「按五段动词继续活用」冗余", "缺example_pair"],
            "summary": [
                "将 execution.input_label 规范为「动词／助动词て形」、input_categories 补充「助動詞」、order_rank 对齐（31）",
                "建立独立裁剪路径 te_kakaru 并标注 branch: \"て\"/\"で\"，清洗 connection 中的活用套话并补充 2 条双语 example_pair",
            ],
            "exe": {"input_label": "动词／助动词て形", "input_categories": ["動詞", "助動詞"], "input_forms": ["te"], "order_rank": 31},
            "connection_rule": "te_kakaru",
            "paths_bundle": {"source": "explicit", "rule_id": "te_kakaru", "label": "态度／应对", "paths": make_te_verb_paths(include_negative=False)},
            "exp": {
                "title": "てかかる（态度应对）",
                "function_summary": "前项动词说明行动时所秉持的心态或方式，后接「かかる」表示以该态度投入应对。",
                "connection": "动词／助动词て形＋かかる。",
                "example_pairs": [
                    {"ja": "相手を甘く見てかかると失敗する。", "zh": "小看对手而掉以轻心的话就会失败。"},
                    {"ja": "最初は誰でも疑ってかかるものだ。", "zh": "起初谁都会抱着怀疑的态度去对待。"},
                ],
            },
            "expected_score": 97,
        },
        "te_kudasaru": {
            "score": 78, "grade": "C", "category": "auxiliary",
            "issues": ["rule_group为「补助动词接续」", "直接继承te全集", "缺形容詞/助動詞覆盖否定て形"],
            "summary": [
                "将 execution.rule_group 规范为「授受」、input_label 改为「动词／助动词て形」、input_categories 补全「形容詞」「助動詞」并添加 exclude_input_ctypes 排除一般イ形容词",
                "声明 connector_alternatives: [\"negative_de\"] 支持「ないで」，建立独立裁剪路径 te_kudasaru 并标注 branch: \"て\"/\"で\"",
            ],
            "def": {"connector_alternatives": ["negative_de"]},
            "exe": {"rule_group": "授受", "input_label": "动词／助动词て形", "input_categories": ["動詞", "形容詞", "助動詞"], "input_forms": ["te", "other"], "exclude_input_ctypes": ["形容詞-一般", "形容詞-非自立可能", "形容詞-ク復元", "形容詞-ク", "形容詞-シク"], "order_rank": 31},
            "connection_rule": "te_kudasaru",
            "paths_bundle": {"source": "explicit", "rule_id": "te_kudasaru", "label": "受惠（尊敬）", "paths": make_te_verb_paths(include_negative=True)},
            "exp": {
                "title": "てくださる（尊敬受惠）",
                "function_summary": "以尊敬语气表示尊长为说话人或己方进行某项动作。",
                "connection": "动词／助动词て形或否定て形＋くださる。",
                "example_pairs": [
                    {"ja": "先生が丁寧に説明してくださった。", "zh": "老师耐心地为我作了说明。"},
                    {"ja": "忙しいところ、わざわざ来てくださってありがとうございます。", "zh": "感谢您在百忙之中特意赶来。"},
                ],
            },
            "expected_score": 97,
        },
        "te_kuru": {
            "score": 78, "grade": "C", "category": "auxiliary",
            "issues": ["rule_group为「补助动词接续」", "直接继承te全集", "缺形容詞/助動詞入参"],
            "summary": [
                "将 execution.rule_group 规范为「趋向与发展」、input_label 改为「动词／助动词て形」、input_categories 补全「形容詞」「助動詞」（覆盖否定て形）",
                "建立独立裁剪路径 te_kuru 并标注 branch: \"て\"/\"で\"，补全否定／被动／使役て形分支",
            ],
            "exe": {"rule_group": "趋向与发展", "input_label": "动词／助动词て形", "input_categories": ["動詞", "形容詞", "助動詞"], "input_forms": ["te"], "exclude_input_ctypes": ["形容詞-一般", "形容詞-非自立可能", "形容詞-ク復元", "形容詞-ク", "形容詞-シク"], "order_rank": 35},
            "connection_rule": "te_kuru",
            "paths_bundle": {"source": "explicit", "rule_id": "te_kuru", "label": "趋近／逐渐显现", "paths": make_te_verb_paths(include_negative=True)},
            "exp": {
                "title": "てくる（趋近／开始显现）",
                "function_summary": "表示移动动作向说话人靠近，或变化从过去持续到现在、某种状态开始显现。",
                "connection": "动词／助动词て形或否定て形＋くる。",
                "example_pairs": [
                    {"ja": "空が暗くなって、急に雨が降ってきた。", "zh": "天阴下来，突然下起雨来了。"},
                    {"ja": "友達が駅の方から走ってきた。", "zh": "朋友从车站那边跑过来了。"},
                ],
            },
            "expected_score": 97,
        },
        "te_miru": {
            "score": 78, "grade": "C", "category": "auxiliary",
            "issues": ["rule_group为「补助动词接续」", "直接继承te全集", "缺助動詞入参"],
            "summary": [
                "将 execution.rule_group 规范为「尝试」、input_label 改为「动词／助动词て形」、input_categories 补充「助動詞」",
                "建立独立裁剪路径 te_miru 并标注 branch: \"て\"/\"で\"",
            ],
            "exe": {"rule_group": "尝试", "input_label": "动词／助动词て形", "input_categories": ["動詞", "助動詞"], "input_forms": ["te"], "order_rank": 31},
            "connection_rule": "te_miru",
            "paths_bundle": {"source": "explicit", "rule_id": "te_miru", "label": "尝试", "paths": make_te_verb_paths(include_negative=False)},
            "exp": {
                "title": "てみる（尝试）",
                "function_summary": "表示试着进行某项动作，以观察结果或亲身体验感受。",
                "connection": "动词／助动词て形＋みる。",
                "example_pairs": [
                    {"ja": "新しい方法を一度試してみる。", "zh": "试着用一次新方法看看。"},
                    {"ja": "分からない点を先輩に聞いてみた。", "zh": "试着向学长请教了不懂的地方。"},
                ],
            },
            "expected_score": 97,
        },
        "te_miseru": {
            "score": 76, "grade": "C", "category": "auxiliary",
            "issues": ["rule_group为「补助动词接续」", "直接继承te全集", "缺助動詞入参", "缺example_pair"],
            "summary": [
                "将 execution.rule_group 规范为「决心与展示」、input_label 改为「动词／助动词て形」、input_categories 补充「助動詞」",
                "建立独立裁剪路径 te_miseru 并标注 branch: \"て\"/\"で\"，补充 2 条双语 example_pair",
            ],
            "exe": {"rule_group": "决心与展示", "input_label": "动词／助动词て形", "input_categories": ["動詞", "助動詞"], "input_forms": ["te"], "order_rank": 31},
            "connection_rule": "te_miseru",
            "paths_bundle": {"source": "explicit", "rule_id": "te_miseru", "label": "决心／展示", "paths": make_te_verb_paths(include_negative=False)},
            "exp": {
                "title": "てみせる（决心／做给人看）",
                "function_summary": "表示说话人下定决心一定要把某事做成，或将动作结果实际展示给他人看。",
                "connection": "动词／助动词て形＋みせる。",
                "example_pairs": [
                    {"ja": "今度こそ自分の力で成功してみせる。", "zh": "这次一定要靠自己的实力成功给人看。"},
                    {"ja": "先生が正しい発音をやってみせてくれた。", "zh": "老师示范着发了一遍正确的读音给我们看。"},
                ],
            },
            "expected_score": 97,
        },
        "te_morau": {
            "score": 78, "grade": "C", "category": "auxiliary",
            "issues": ["rule_group为「补助动词接续」", "直接继承te全集", "缺形容詞/助動詞覆盖否定与使役て形"],
            "summary": [
                "将 execution.rule_group 规范为「授受」、input_label 改为「动词／助动词て形」、input_categories 补全「形容詞」「助動詞」并添加 exclude_input_ctypes 排除一般イ形容词",
                "声明 connector_alternatives: [\"negative_de\"] 支持「ないで」，建立独立裁剪路径 te_morau 并标注 branch: \"て\"/\"で\"",
            ],
            "def": {"connector_alternatives": ["negative_de"]},
            "exe": {"rule_group": "授受", "input_label": "动词／助动词て形", "input_categories": ["動詞", "形容詞", "助動詞"], "input_forms": ["te", "other"], "exclude_input_ctypes": ["形容詞-一般", "形容詞-非自立可能", "形容詞-ク復元", "形容詞-ク", "形容詞-シク"], "order_rank": 31},
            "connection_rule": "te_morau",
            "paths_bundle": {"source": "explicit", "rule_id": "te_morau", "label": "受惠／请求", "paths": make_te_verb_paths(include_negative=True)},
            "exp": {
                "title": "てもらう（受惠／请求）",
                "function_summary": "从接受者的立场表示接受或委托他人为己方做某事；前接使役て形表示征得对方同意自己做某事。",
                "connection": "动词／助动词て形或否定／使役て形＋もらう。",
                "example_pairs": [
                    {"ja": "友達に引っ越しを手伝ってもらった。", "zh": "请朋友帮忙搬了家。"},
                    {"ja": "詳しいことは先生に説明してもらおう。", "zh": "详细情况请老师说明一下吧。"},
                ],
            },
            "expected_score": 97,
        },
        "te_naranai": {
            "score": 65, "grade": "C", "category": "auxiliary",
            "issues": ["sequence末项死锁surface:ない导致ならなかった失效", "rule_group为「补助动词接续」", "缺copula_de协同且直接继承te全集含名词/副词", "缺example_pair"],
            "summary": [
                "修复序列局限：移除 sequences 第二项 surface: [\"ない\"] 限制，兼容「ならなかった」「ならなくて」等变化",
                "将 rule_group 规范为「程度与感受」、input_label 改为「用言て形或体言＋で」，input_categories 补全「名詞」「代名詞」（支持「心配でならない」等形状詞可能名词），声明 connector_alternatives: [\"copula_de\"]",
                "建立独立裁剪路径 te_naranai（动词・助动词・イ形容词・ナ形容词＋で・名词＋で），并补充 2 条双语 example_pair",
            ],
            "def": {"connector_alternatives": ["copula_de"]},
            "exe": {"rule_group": "程度与感受", "input_label": "用言て形或体言＋で", "input_categories": ["動詞", "形容詞", "形状詞", "名詞", "代名詞", "助動詞"], "input_forms": ["te", "continuative"], "order_rank": 31},
            "connection_rule": "te_naranai",
            "rules": {
                "connections": [{
                    "index": 38,
                    "action": "support",
                    "when": [
                        {"next": {"equals": {"pos": ["動詞", "形容詞", "助動詞", "名詞"]}}, "forms": ["te"]},
                        {"next": {"equals": {"pos": ["動詞"], "base": ["なる", "成る"]}}, "forms": ["continuative"], "operators": ["copula_de"]},
                    ],
                    "support_group": "te",
                }],
                "sequences": [{
                    "kind": "te_naranai",
                    "tokens": [
                        {"equals": {"pos": ["動詞"], "base": ["なる", "成る"]}},
                        {"equals": {"pos": ["助動詞"], "ctype": ["助動詞-ナイ"]}},
                    ],
                    "forms": ["te", "continuative"],
                    "operators": ["te_connection", "copula_de"],
                }],
            },
            "paths_bundle": {
                "source": "explicit",
                "rule_id": "te_naranai",
                "label": "程度与感受",
                "paths": [
                    {"id": "te", "group": "动词／助动词", "label": "て形", "steps": [], "branch": "て", "categories": ["動詞", "助動詞"], "forms": ["te"], "exclude_ctypes": ["五段-ガ行", "五段-ナ行", "五段-バ行", "五段-マ行", "助動詞-マス", "助動詞-タイ", "助動詞-ナイ"], "exact_category": True},
                    {"id": "de", "group": "动词／助动词", "label": "で形", "steps": ["拨音便／イ音便"], "branch": "で", "categories": ["動詞", "助動詞"], "forms": ["te"], "ctypes": ["五段-ガ行", "五段-ナ行", "五段-バ行", "五段-マ行"], "exact_category": True},
                    {"id": "desire_negative", "group": "动词／助动词", "label": "助动词：たい／ない", "steps": ["变たく／なく"], "branch": "て", "categories": ["形容詞", "助動詞"], "forms": ["te"], "ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exact_category": True},
                    {"id": "adjective", "group": "イ形容词", "label": "连用形", "steps": ["词尾い变く"], "branch": "て", "categories": ["形容詞"], "forms": ["te"], "exclude_ctypes": ["助動詞-タイ", "助動詞-ナイ"], "exact_category": True},
                    {"id": "na", "group": "ナ形容词", "label": "词干＋で", "steps": [], "branch": "で", "categories": ["形状詞"], "forms": ["te", "continuative"], "exact_category": True},
                    {"id": "noun", "group": "名词", "label": "词干＋で", "steps": [], "branch": "で", "categories": ["名詞", "代名詞"], "forms": ["te", "continuative"], "exact_category": True},
                ],
            },
            "exp": {
                "title": "てならない（不禁／非常）",
                "function_summary": "接在表示情感、感觉或心理活动的用言后，表示某种感受自然涌现、难以抑制。",
                "connection": "动词／イ形容词て形或名词・ナ形容词词干＋で＋ならない。",
                "example_pairs": [
                    {"ja": "遠くに住む家族のことが心配でならない。", "zh": "非常担心住在远方的家人。"},
                    {"ja": "長い間会っていない友人に会いたくてならない。", "zh": "非常想见好久没见的朋友。"},
                ],
            },
            "expected_score": 98,
        },
        "te_oku": {
            "score": 81, "grade": "B", "category": "auxiliary",
            "issues": ["直接继承te全集含形容词/名词/副词", "缺助動詞入参"],
            "summary": [
                "将 execution.input_label 规范为「动词／助动词て形」、input_categories 补充「助動詞」",
                "建立独立裁剪路径 te_oku，仅保留「动词／助动词」3 条路径并标注 branch: \"て\"/\"で\"",
            ],
            "exe": {"input_label": "动词／助动词て形", "input_categories": ["動詞", "助動詞"], "input_forms": ["te"]},
            "connection_rule": "te_oku",
            "paths_bundle": {"source": "explicit", "rule_id": "te_oku", "label": "预先处置／保持", "paths": make_te_verb_paths(include_negative=False)},
            "exp": {
                "title": "ておく（预先准备／保持）",
                "function_summary": "表示为后续需要预先做某件事，或让动作形成的状态保持下去（口语常作「とく／どく」）。",
                "connection": "动词／助动词て形＋おく。",
                "example_pairs": [
                    {"ja": "明日の資料を事前に読んでおく。", "zh": "提前把明天的资料看一遍。"},
                    {"ja": "部屋が暑いので、窓を開けておこう。", "zh": "屋里很热，把窗户开着吧。"},
                ],
            },
            "expected_score": 97,
        },
        "te_shimau": {
            "score": 77, "grade": "C", "category": "auxiliary",
            "issues": ["直接继承te全集含形容词/名词/副词", "summary含「自身按五段动词活用」套话", "缺助動詞入参"],
            "summary": [
                "将 execution.input_label 规范为「动词／助动词て形」、input_categories 补充「助動詞」",
                "建立独立裁剪路径 te_shimau 并标注 branch: \"て\"/\"で\"，去除摘要中的「自身按五段动词活用」套话",
            ],
            "exe": {"input_label": "动词／助动词て形", "input_categories": ["動詞", "助動詞"], "input_forms": ["te"]},
            "connection_rule": "te_shimau",
            "paths_bundle": {"source": "explicit", "rule_id": "te_shimau", "label": "完成／遗憾／感慨", "paths": make_te_verb_paths(include_negative=False)},
            "exp": {
                "title": "てしまう（完成／遗憾）",
                "function_summary": "表示动作彻底完成，或对非预期结果带有遗憾、意外、无奈的语气（口语常作「ちゃう」「じゃう」）。",
                "connection": "动词／助动词て形＋しまう。",
                "example_pairs": [
                    {"ja": "大切な手紙をうっかり捨ててしまった。", "zh": "一不小心把重要的信给扔了。"},
                    {"ja": "宿題はもう全部やってしまった。", "zh": "作业已经全都做完了。"},
                ],
            },
            "expected_score": 97,
        },
        "te_yamanai": {
            "score": 66, "grade": "C", "category": "auxiliary",
            "issues": ["sequence末项死锁surface:ない导致やまなかった失效", "rule_group为「补助动词接续」", "input_label为「用言」但实仅动词", "缺example_pair"],
            "summary": [
                "修复序列局限：移除 sequences 第二项 surface: [\"ない\"] 限制，兼容「やまなかった」「やまなく」等活用形式",
                "将 rule_group 规范为「程度与感受」、input_label 改为「动词／助动词て形」、input_categories 收敛为 [\"動詞\", \"助動詞\"]",
                "建立独立裁剪路径 te_yamanai 并标注 branch: \"て\"/\"で\"，补充 2 条双语 example_pair",
            ],
            "exe": {"rule_group": "程度与感受", "input_label": "动词／助动词て形", "input_category_mode": "exact", "input_categories": ["動詞", "助動詞"], "input_forms": ["te"], "order_rank": 31},
            "connection_rule": "te_yamanai",
            "rules": {
                "sequences": [{
                    "kind": "te_yamanai",
                    "tokens": [
                        {"equals": {"pos": ["動詞"], "base": ["やむ", "止む"]}},
                        {"equals": {"pos": ["助動詞"], "ctype": ["助動詞-ナイ"]}},
                    ],
                    "forms": ["te"],
                    "operators": ["te_connection"],
                }],
            },
            "paths_bundle": {"source": "explicit", "rule_id": "te_yamanai", "label": "感情持续", "paths": make_te_verb_paths(include_negative=False)},
            "exp": {
                "title": "てやまない（始终怀抱／无比）",
                "function_summary": "书面惯用补助表达，接在心理或愿望类动词后，表示内心持续怀有强烈的期待、信念或敬意。",
                "connection": "动词／助动词て形＋やまない。",
                "example_pairs": [
                    {"ja": "世界の平和を願ってやまない。", "zh": "由衷祈愿世界和平。"},
                    {"ja": "先輩のさらなる活躍を期待してやみません。", "zh": "衷心期待前辈今后更加活跃。"},
                ],
            },
            "expected_score": 98,
        },
        "te_yaru": {
            "score": 78, "grade": "C", "category": "auxiliary",
            "issues": ["rule_group为「补助动词接续」", "直接继承te全集", "缺形容詞/助動詞覆盖否定て形"],
            "summary": [
                "将 execution.rule_group 规范为「授受」、input_label 改为「动词／助动词て形」、input_categories 补全「形容詞」「助動詞」并添加 exclude_input_ctypes 排除一般イ形容词",
                "声明 connector_alternatives: [\"negative_de\"] 支持「ないで」，建立独立裁剪路径 te_yaru 并标注 branch: \"て\"/\"で\"",
            ],
            "def": {"connector_alternatives": ["negative_de"]},
            "exe": {"rule_group": "授受", "input_label": "动词／助动词て形", "input_categories": ["動詞", "形容詞", "助動詞"], "input_forms": ["te", "other"], "exclude_input_ctypes": ["形容詞-一般", "形容詞-非自立可能", "形容詞-ク復元", "形容詞-ク", "形容詞-シク"], "order_rank": 31},
            "connection_rule": "te_yaru",
            "paths_bundle": {"source": "explicit", "rule_id": "te_yaru", "label": "给予", "paths": make_te_verb_paths(include_negative=True)},
            "exp": {
                "title": "てやる（给予／处置）",
                "function_summary": "表示为关系亲近者、晚辈或动植物做某事，口语中有时也带有“痛快做给别人看”的粗犷语气。",
                "connection": "动词／助动词て形或否定て形＋やる。",
                "example_pairs": [
                    {"ja": "庭の花に水をやっておいた。", "zh": "提前给院子里的花浇了水。"},
                    {"ja": "弟の宿題を少し見てやった。", "zh": "帮弟弟稍微看了下作业。"},
                ],
            },
            "expected_score": 97,
        },
        "te_yuku": {
            "score": 78, "grade": "C", "category": "auxiliary",
            "issues": ["直接继承te全集含形容词/名词/副词", "缺助動詞入参", "缺example_pair"],
            "summary": [
                "将 execution.input_label 规范为「动词／助动词て形」、input_categories 补充「助動詞」",
                "建立独立裁剪路径 te_yuku 并标注 branch: \"て\"/\"で\"，补充 2 条双语 example_pair",
            ],
            "exe": {"input_label": "动词／助动词て形", "input_categories": ["動詞", "助動詞"], "input_forms": ["te"]},
            "connection_rule": "te_yuku",
            "paths_bundle": {"source": "explicit", "rule_id": "te_yuku", "label": "远离／持续发展", "paths": make_te_verb_paths(include_negative=False)},
            "exp": {
                "title": "てゆく（趋远／持续）",
                "function_summary": "「ていく」的偏书面或韵律感用字，表示变化向未来延续或逐渐远离眼前。",
                "connection": "动词／助动词て形＋ゆく。",
                "example_pairs": [
                    {"ja": "季節は静かに移り変わってゆく。", "zh": "季节静静地流转更替下去。"},
                    {"ja": "人は経験を積みながら成長してゆく。", "zh": "人在积累经验的过程中不断成长。"},
                ],
            },
            "expected_score": 97,
        },

        # ================= 列举与意向接续补助 (3) =================
        "tari_dekiru": {
            "score": 71, "grade": "C", "category": "auxiliary",
            "issues": ["共用grammar.particle.tari未区分「たりできる」", "enumerative原路径含「判断」且缺名词路径", "input_label为「用言」", "缺example_pair"],
            "summary": [
                "建立独立 concept（grammar.auxiliary.tari_dekiru），将 rule_group 规范为「列举」、input_label 改为「用言连用形或体言＋だっ／でし」，补全「名詞」「代名詞」入参",
                "随 connector: \"enumerative\" 对齐六组 7 条规范路径，补充 2 条「〜たりできる」双语 example_pair",
            ],
            "def": {"concept": "grammar.auxiliary.tari_dekiru"},
            "exe": {"rule_group": "列举", "input_label": "用言连用形或体言＋だっ／でし", "input_categories": ["動詞", "形容詞", "形状詞", "名詞", "代名詞", "助動詞", "文語用言"]},
            "paths": make_tari_paths(),
            "exp": {
                "concept_id": "grammar.auxiliary.tari_dekiru",
                "title": "たりできる（列举能力／许可）",
                "function_summary": "接在列举助词「たり／だり」后，表示能够做列举出来的若干动作，或允许这样去做。",
                "connection": "用言连用形或体言＋だっ／でし＋たり／だり＋できる。",
                "example_pairs": [
                    {"ja": "このアプリなら、スマホで動画を編集したり共有したりできる。", "zh": "用这款应用的话，可以在手机上剪辑或分享视频。"},
                    {"ja": "図書館では本を借りたり調べ物をしたりできます。", "zh": "在图书馆里可以借书或查资料。"},
                ],
            },
            "expected_score": 97,
        },
        "tari_suru": {
            "score": 71, "grade": "C", "category": "auxiliary",
            "issues": ["共用grammar.particle.tari未区分「たりする」", "enumerative原路径含「判断」且缺名词路径", "input_label为「用言」", "缺example_pair"],
            "summary": [
                "建立独立 concept（grammar.auxiliary.tari_suru），将 rule_group 规范为「列举」、input_label 改为「用言连用形或体言＋だっ／でし」，补全「名詞」「代名詞」入参",
                "随 connector: \"enumerative\" 对齐六组 7 条规范路径，补充 2 条「〜たりする」双语 example_pair",
            ],
            "def": {"concept": "grammar.auxiliary.tari_suru"},
            "exe": {"rule_group": "列举", "input_label": "用言连用形或体言＋だっ／でし", "input_categories": ["動詞", "形容詞", "形状詞", "名詞", "代名詞", "助動詞", "文語用言"]},
            "paths": make_tari_paths(),
            "exp": {
                "concept_id": "grammar.auxiliary.tari_suru",
                "title": "たりする（列举收结）",
                "function_summary": "用「する」收结「たり／だり」列举的若干动作或状态（有时也仅单举一项表示举例试为或委婉提及）。",
                "connection": "用言连用形或体言＋だっ／でし＋たり／だり＋する。",
                "example_pairs": [
                    {"ja": "日曜日は掃除をしたり買い物に行ったりする。", "zh": "星期天会打扫卫生或去买东西之类。"},
                    {"ja": "たまに昔の写真を思い出して見返したりする。", "zh": "偶尔也会想起旧照片翻出来看看。"},
                ],
            },
            "expected_score": 97,
        },
        "volitional_to_suru": {
            "score": 73, "grade": "C", "category": "auxiliary",
            "issues": ["随connector paths混入「＋と（后接する）」冗余", "input_label为日文「動詞」", "缺助動詞入参", "connection含活用套话且缺example_pair"],
            "summary": [
                "将 execution.rule_group 规范为「意向引用」、input_label 改为「动词／助动词意向形」、input_categories 补充「助動詞」",
                "补全 connections[0].when[0].categories 为 [\"動詞\", \"助動詞\"]，随 volitional_to_connection 清洗合并为「动词／助动词｜意向形」",
                "去除 connection 中的「按自身活用」冗余，补充 2 条双语 example_pair",
            ],
            "exe": {"rule_group": "意向引用", "input_label": "动词／助动词意向形", "input_categories": ["動詞", "助動詞"]},
            "rules": {
                "connections": [{
                    "index": 1,
                    "action": "support",
                    "support_group": "volitional",
                    "when": [{
                        "next": {"equals": {"pos": ["動詞"]}},
                        "categories": ["動詞", "助動詞"],
                        "forms": ["other"],
                        "operators": ["volitional_to_connection"],
                    }],
                }],
            },
            "paths": [
                {"id": "verb", "group": "动词／助动词", "label": "意向形", "steps": [], "categories": ["動詞", "助動詞"], "forms": ["volitional"], "exact_category": True},
            ],
            "exp": {
                "title": "ようとする（尝试／即将）",
                "function_summary": "表示主体试图着手做某动作，或某种动作、自然变化正要发生；作「ようとしている」时常突出正在试图或临近状态。",
                "connection": "动词／助动词意向形＋と＋する。",
                "example_pairs": [
                    {"ja": "彼が何か言おうとしたとき、電話が鳴った。", "zh": "他正想说些什么的时候，电话响了。"},
                    {"ja": "太陽が今まさに沈もうとしている。", "zh": "太阳此刻正要西沉。"},
                ],
            },
            "expected_score": 97,
        },

        # ================= 文言助动词前 16 条 =================
        "negative_zuni": {
            "score": 68, "grade": "C", "category": "classical",
            "issues": ["paths含「形容词」非六组且label含「分词恢复」黑话", "steps混入目标词「ず」及「接续助词に」", "input_label为日文「動詞」且漏形容詞/助動詞/文語用言", "缺example_pair"],
            "summary": [
                "将 execution.input_label 规范为「用言未然形」、input_categories 补全「形容詞」「助動詞」「文語用言」并设为 judgement_compatible",
                "移除 features 对「ず」的表层死锁与冗余单字 sequence，消除 recovered_adjective 脆弱的 2-token predecessors，为 classical 路径排除「形容詞」以消除双命中，并将展示标签统一为「未然形／カリ活用未然形」",
                "修正 rule.classical_aux[0].inputs 对齐各词类，补充 2 条双语 example_pair",
            ],
            "exe": {"input_label": "用言未然形", "input_category_mode": "judgement_compatible", "input_categories": ["動詞", "形容詞", "助動詞", "文語用言"]},
            "rules": {
                "features": [{
                    "kind": "negative_zuni",
                    "token": {"equals": {"pos": ["助動詞"], "ctype": ["助動詞-ヌ", "助動詞-ズ"], "lemma": ["ず"]}},
                }],
                "sequences": [],
                "classical_aux": [{
                    "lemma": "ず",
                    "aliases": ["ぬ"],
                    "rule": "negative_zuni",
                    "class_name": "特殊型",
                    "ctype": ["助動詞-ズ", "助動詞-ヌ"],
                    "forms": {"未然形": ["ず", "ざら", "な"], "連用形": ["ず", "ざり", "に"], "終止形": ["ず", "ぬ"], "連体形": ["ぬ", "ざる"], "已然形": ["ね", "ざれ"], "命令形": ["ざれ"]},
                    "connection": ["未然形"],
                    "inputs": [
                        {"id": "input0", "categories": ["形容詞", "文語用言"], "forms": ["irrealis"]},
                        {"id": "input1", "categories": ["文語用言", "動詞", "助動詞"], "forms": ["irrealis"]},
                        {"id": "input2", "categories": ["文語用言", "動詞"], "forms": ["continuative"], "ctype": ["上一段", "下一段", "文語上一段", "文語下一段"]},
                    ],
                }],
            },
            "paths": [
                {"id": "verb", "group": "动词／助动词", "label": "未然形", "steps": [], "categories": ["動詞", "助動詞"], "forms": ["irrealis"], "exact_category": True},
                {"id": "verb_ichidan_compat", "group": "动词／助动词", "label": "未然形", "steps": [], "categories": ["動詞"], "forms": ["continuative"], "ctypes": ["上一段", "下一段"], "exact_category": True},
                {"id": "adjective", "group": "イ形容词", "label": "カリ活用未然形", "steps": ["变から"], "categories": ["形容詞", "文語用言"], "forms": ["irrealis"], "ctypes": ["形容詞", "文語形容詞"], "exclude_ctypes": ["形容詞-ク復元"], "exact_category": True},
                {"id": "recovered_adjective", "group": "イ形容词", "label": "カリ活用未然形", "steps": ["变から"], "categories": ["形容詞"], "forms": ["irrealis"], "ctypes": ["形容詞-ク復元"], "exact_category": True},
                {"id": "classical", "group": "文言用言", "label": "未然形", "steps": [], "categories": ["文語用言"], "forms": ["irrealis"], "exclude_ctypes": ["形容詞", "文語形容詞"], "exact_category": True},
                {"id": "classical_ichidan_compat", "group": "文言用言", "label": "未然形", "steps": [], "categories": ["文語用言"], "forms": ["continuative"], "ctypes": ["文語上一段", "文語下一段"], "exact_category": True},
            ],
            "exp": {
                "title": "ず／ずに（文言否定）",
                "function_summary": "文言否定助动词（ず／ぬ／ね；辅活用ざら／ざり／ざる），接在未然形后表示否定；「ずに」作副词性修饰，表示“不做……而……”。",
                "connection": "用言未然形＋ず／ぬ／ずに。",
                "example_pairs": [
                    {"ja": "傘を持たずに家を出た。", "zh": "没带伞就出了门。"},
                    {"ja": "言はぬが花。", "zh": "不说反倒好（尽在不言中）。"},
                ],
            },
            "expected_score": 97,
        },
        "classical_su": {
            "score": 71, "grade": "C", "category": "classical",
            "issues": ["rule_group为「下二段型」", "input_label为日文", "paths按POS拆成2条且steps重复长串cType", "缺example_pair"],
            "summary": [
                "将 definition.label 与 title 补齐为「使役／尊敬」，execution.rule_group 规范为「文言使役／尊敬」、input_label 改为「四段／ナ变／ラ变未然形」，补齐 input_categories",
                "在「文言用言」下合并为单条多 categories 路径并置 steps: []，补充 2 条双语 example_pair",
            ],
            "def": {"label": "使役／尊敬", "title": "使役／尊敬"},
            "exe": {"rule_group": "文言使役／尊敬", "input_label": "四段／ナ变／ラ变未然形", "input_category_mode": "judgement_compatible", "input_categories": ["文語用言", "動詞"]},
            "path_label": "文言使役／尊敬",
            "paths": [
                {"id": "input0", "group": "文言用言", "label": "四段・ナ变・ラ变未然形", "steps": [], "input": "input0", "categories": ["文語用言", "動詞"], "forms": ["irrealis"], "ctypes": ["文語四段", "四段", "文語ナ行変格", "ナ行変格", "文語ラ行変格", "ラ行変格"], "exact_category": True},
            ],
            "exp": {
                "title": "す（文言使役／尊敬）",
                "function_summary": "文言助动词，表示使役或最高尊敬（常与「給ふ」连用，构成二重敬语）。",
                "connection": "四段・ナ变・ラ变动词未然形＋す。",
                "example_pairs": [
                    {"ja": "使者を都に遣はす。", "zh": "派遣使者前往京城。（使役）"},
                    {"ja": "大臣、書を読ませ給ふ。", "zh": "大臣阁下诵读书卷。（尊敬）"},
                ],
            },
            "expected_score": 97,
        },
        "classical_raru": {
            "score": 65, "grade": "C", "category": "classical",
            "issues": ["inputs[0]错误允许continuative（らる只接未然形）", "rule_group为「下二段型」", "input_label为日文", "paths.label含「受身」且steps冗余"],
            "summary": [
                "修复语言学误判：从 classical_aux.inputs[0] 移除「continuative」，使「らる」严格只接四段・ナ变・ラ变以外动词的未然形",
                "将 execution.rule_group 规范为「文言被动／可能等」、input_label 改为「四段・ナ变・ラ变以外未然形」，补齐 input_categories",
                "合并为「文言用言」单条路径并剔除冗余 steps，更新摘要术语与 2 条双语 example_pair",
            ],
            "exe": {"rule_group": "文言被动／可能等", "input_label": "四段・ナ变・ラ变以外未然形", "input_category_mode": "judgement_compatible", "input_categories": ["文語用言", "動詞"]},
            "rules": {
                "classical_aux": [{
                    "lemma": "らる",
                    "rule": "classical_raru",
                    "class_name": "下二段型",
                    "ctype": ["助動詞-ラル"],
                    "forms": {"未然形": ["られ"], "連用形": ["られ"], "終止形": ["らる"], "連体形": ["らるる"], "已然形": ["らるれ"], "命令形": ["られよ"]},
                    "connection": ["四段・ナ変・ラ変以外の未然形"],
                    "inputs": [{"id": "input0", "categories": ["文語用言", "動詞"], "forms": ["irrealis"], "exclude_ctype": ["文語四段", "四段", "文語ナ行変格", "ナ行変格", "文語ラ行変格", "ラ行変格"]}],
                }],
            },
            "path_label": "文言被动／可能等",
            "paths": [
                {"id": "input0", "group": "文言用言", "label": "一段・二段・カ变・サ变未然形", "steps": [], "input": "input0", "categories": ["文語用言", "動詞"], "forms": ["irrealis"], "exclude_ctypes": ["文語四段", "四段", "文語ナ行変格", "ナ行変格", "文語ラ行変格", "ラ行変格"], "exact_category": True},
            ],
            "exp": {
                "title": "らる（文言被动／可能等）",
                "function_summary": "文言助动词，接在四段・ナ变・ラ变以外动词未然形后，表示被动、自发、可能或尊敬。",
                "connection": "一段・二段・カ变・サ变动词未然形＋らる。",
                "example_pairs": [
                    {"ja": "先生に褒めらる。", "zh": "受到老师的表扬。（被动）"},
                    {"ja": "この文字は小さくして見られず。", "zh": "这字太小而看不清。（可能）"},
                ],
            },
            "expected_score": 98,
        },
        "classical_shimu": {
            "score": 73, "grade": "C", "category": "classical",
            "issues": ["rule_group为「下二段型」", "input_label为日文", "paths按POS复制且缺input_categories", "缺example_pair"],
            "summary": [
                "将 execution.rule_group 规范为「文言使役／尊敬」、input_label 改为「文言用言未然形」，补齐 input_categories",
                "合并为「文言用言」单条路径并置 steps: []，补充 2 条双语 example_pair",
            ],
            "exe": {"rule_group": "文言使役／尊敬", "input_label": "文言用言未然形", "input_category_mode": "judgement_compatible", "input_categories": ["文語用言", "動詞"]},
            "path_label": "文言使役／尊敬",
            "paths": [
                {"id": "input0", "group": "文言用言", "label": "用言未然形", "steps": [], "input": "input0", "categories": ["文語用言", "動詞"], "forms": ["irrealis"], "exact_category": True},
            ],
            "exp": {
                "title": "しむ（文言使役／尊敬）",
                "function_summary": "文言使役助动词，与「す／さす」相比常用于汉文训读体或庄重文章，与「給ふ」连用时表示最高尊敬。",
                "connection": "用言未然形＋しむ。",
                "example_pairs": [
                    {"ja": "部下をして調査せしむ。", "zh": "令部下展开调查。（使役）"},
                    {"ja": "法皇、御幸あらしめ給ふ。", "zh": "法皇陛下移驾出行。（尊敬）"},
                ],
            },
            "expected_score": 97,
        },
        "classical_keri": {
            "score": 68, "grade": "C", "category": "classical",
            "issues": ["inputs[0]混入terminal未区分标准与兼容", "rule_group为「ラ変型」", "input_label为日文", "缺example_pair"],
            "summary": [
                "将 execution.rule_group 规范为「文言过去／咏叹」、input_label 改为「文言用言连用形」，补齐 input_categories",
                "将 classical_aux.inputs 拆分为「用言连用形」（标准）与「动词终止形（兼容）」，在「文言用言」下合并多 categories 路径",
                "补充 2 条分别体现过去传闻与咏叹的双语 example_pair",
            ],
            "exe": {"rule_group": "文言过去／咏叹", "input_label": "文言用言连用形", "input_category_mode": "judgement_compatible", "input_categories": ["文語用言", "動詞"]},
            "rules": {
                "classical_aux": [{
                    "lemma": "けり",
                    "rule": "classical_keri",
                    "class_name": "ラ変型",
                    "ctype": ["助動詞-ケリ"],
                    "forms": {"未然形": ["けら"], "終止形": ["けり"], "連体形": ["ける"], "已然形": ["けれ"]},
                    "connection": ["連用形"],
                    "inputs": [
                        {"id": "input0", "categories": ["文語用言", "動詞"], "forms": ["continuative"]},
                        {"id": "input1", "categories": ["文語用言", "動詞"], "forms": ["terminal"]},
                    ],
                }],
            },
            "path_label": "文言过去／咏叹",
            "paths": [
                {"id": "input0", "group": "文言用言", "label": "用言连用形", "steps": [], "input": "input0", "categories": ["文語用言", "動詞"], "forms": ["continuative"], "exact_category": True},
                {"id": "input1", "group": "文言用言", "label": "用言连用形", "steps": [], "input": "input1", "categories": ["文語用言", "動詞"], "forms": ["terminal"], "exact_category": True},
            ],
            "exp": {
                "title": "けり（文言过去／咏叹）",
                "function_summary": "文言助动词，主要表示间接听闻的过去传闻（与亲历过去「き」相对），或表示恍然察觉后的咏叹语气。",
                "connection": "用言连用形＋けり。",
                "example_pairs": [
                    {"ja": "今は昔、竹取の翁といふものありけり。", "zh": "相传古时有一位被称为竹取翁的老者。（过去传闻）"},
                    {"ja": "庭の桜もはや散りにけり。", "zh": "没想到庭院里的樱花竟然已经凋谢了。（咏叹）"},
                ],
            },
            "expected_score": 96,
        },
        "classical_tsu": {
            "score": 73, "grade": "C", "category": "classical",
            "issues": ["rule_group为「下二段型」", "input_label为日文", "paths按POS复制且缺input_categories", "缺example_pair"],
            "summary": [
                "将 execution.rule_group 规范为「文言完了／强意」、input_label 改为「文言用言连用形」，补齐 input_categories",
                "合并为「文言用言」单条路径并置 steps: []，补充 2 条双语 example_pair",
            ],
            "exe": {"rule_group": "文言完了／强意", "input_label": "文言用言连用形", "input_category_mode": "judgement_compatible", "input_categories": ["文語用言", "動詞"]},
            "path_label": "文言完了／强意",
            "paths": [
                {"id": "input0", "group": "文言用言", "label": "用言连用形", "steps": [], "input": "input0", "categories": ["文語用言", "動詞"], "forms": ["continuative"], "exact_category": True},
            ],
            "exp": {
                "title": "つ（文言完了／强意）",
                "function_summary": "文言完了助动词（て／つ／つる／つれ／てよ），多接他动词后表示有意识动作的完结，或在推量助动词前加强确信；与「ぬ」并用时表示“一会儿……一会儿……”。",
                "connection": "用言连用形＋つ。",
                "example_pairs": [
                    {"ja": "手紙を書き終へて送りつ。", "zh": "写完信便寄了出去。（完了）"},
                    {"ja": "浮きつ沈みつ波に揺らる。", "zh": "时沉时浮，随波晃荡。（列举并行）"},
                ],
            },
            "expected_score": 97,
        },
        "classical_tari_perfect": {
            "score": 71, "grade": "C", "category": "classical",
            "issues": ["rule_group为「ラ変型・タリ活用」", "paths按5种POS重复复制", "input_categories为空", "缺example_pair"],
            "summary": [
                "将 execution.rule_group 规范为「文言完了／存续」、input_label 改为「文言用言连用形」，补齐 input_categories（移除原生形容詞／形状詞，保留文語用言・動詞・助動詞）",
                "将 5 条重复路径合并为「文言用言」单条多 categories 路径并同步收敛 classical_aux.inputs，补充 2 条双语 example_pair",
            ],
            "exe": {"rule_group": "文言完了／存续", "input_label": "文言用言连用形", "input_category_mode": "judgement_compatible", "input_categories": ["文語用言", "動詞", "助動詞"]},
            "rules": {
                "classical_aux": [{
                    "lemma": "たり",
                    "rule": "classical_tari_perfect",
                    "class_name": "ラ変型",
                    "ctype": ["助動詞-タリ"],
                    "forms": {"未然形": ["たら"], "連用形": ["たり"], "終止形": ["たり"], "連体形": ["たる"], "已然形": ["たれ"], "命令形": ["たれ"]},
                    "connection": ["用言連用形"],
                    "inputs": [{"id": "input0", "categories": ["文語用言", "動詞", "助動詞"], "forms": ["continuative"]}],
                }],
            },
            "path_label": "文言完了／存续",
            "paths": [
                {"id": "input0", "group": "文言用言", "label": "用言连用形", "steps": [], "input": "input0", "categories": ["文語用言", "動詞", "助動詞"], "forms": ["continuative"], "exact_category": True},
            ],
            "exp": {
                "title": "たり（文言完了／存续）",
                "function_summary": "由「てあり」音变而来的文言助动词，接在用言连用形后表示动作完成或动作结果状态的存续（区别于接体言的断定「たり」）。",
                "connection": "用言连用形＋たり。",
                "example_pairs": [
                    {"ja": "庭の桜美しく咲きたり。", "zh": "庭院的樱花正开得绚丽。（存续）"},
                    {"ja": "約束の書状は既に届きたり。", "zh": "约定好的书信已经送达。（完了）"},
                ],
            },
            "expected_score": 97,
        },
        "classical_ramu": {
            "score": 66, "grade": "C", "category": "classical",
            "issues": ["input0未排除ズ/ヌ", "input1按5类POS复制且steps超长cType溢出UI", "rule_group为「四段型」", "input_label为日文"],
            "summary": [
                "将 execution.rule_group 规范为「文言现在推量」、input_label 改为「文言用言终止形或ラ变连体形」，补齐 input_categories",
                "在 inputs[0] 仅排除「ズ」以保留完了「ぬ」终止形接续，并新增 input2 通过 previous_operators: [\"negative_zuni\"] 承接「ざる」，按 3 条「文言用言」路径合并消除长串 cType 溢出",
                "补充含缩约「らん」的双语 example_pair 2 条",
            ],
            "exe": {"rule_group": "文言现在推量", "input_label": "文言用言终止形或ラ变连体形", "input_category_mode": "judgement_compatible", "input_categories": all_5_cats},
            "rules": {
                "classical_aux": [{
                    "lemma": "らむ",
                    "aliases": ["らん"],
                    "rule": "classical_ramu",
                    "class_name": "四段型",
                    "ctype": ["助動詞-ラム"],
                    "forms": {"終止形": ["らむ", "らん"], "連体形": ["らむ", "らん"], "已然形": ["らめ"]},
                    "connection": ["終止形とラ変型の連体形"],
                    "inputs": make_terminal_raben_inputs(),
                }],
            },
            "path_label": "文言现在推量／传闻",
            "paths": make_terminal_raben_paths(),
            "exp": {
                "title": "らむ／らん（文言现在推量）",
                "function_summary": "文言助动词，表示对眼前未直接目击之事的现在推量、原因推量、传闻或婉曲；有时作「らん」。",
                "connection": "一般用言终止形、ラ变连体形或「ず」连体形（ざる）＋らむ（らん）。",
                "example_pairs": [
                    {"ja": "都では今頃、桜が咲くらむ。", "zh": "京城如今大概正开着樱花吧。"},
                    {"ja": "などて君の来ぬらん。", "zh": "不知为何您没来呢。"},
                ],
            },
            "expected_score": 98,
        },
        "classical_kemu": {
            "score": 73, "grade": "C", "category": "classical",
            "issues": ["rule_group为「四段型」", "input_label为日文", "paths按POS复制且缺input_categories", "缺example_pair"],
            "summary": [
                "将 execution.rule_group 规范为「文言过去推量」、input_label 改为「文言用言连用形」，补齐 input_categories",
                "合并为「文言用言」单条路径并置 steps: []，补充含「けん」的双语 example_pair 2 条",
            ],
            "exe": {"rule_group": "文言过去推量", "input_label": "文言用言连用形", "input_category_mode": "judgement_compatible", "input_categories": ["文語用言", "動詞"]},
            "path_label": "文言过去推量／传闻",
            "paths": [
                {"id": "input0", "group": "文言用言", "label": "用言连用形", "steps": [], "input": "input0", "categories": ["文語用言", "動詞"], "forms": ["continuative"], "exact_category": True},
            ],
            "exp": {
                "title": "けむ／けん（文言过去推量）",
                "function_summary": "文言助动词，表示对过去事情的推量、原因推测、传闻或婉曲指代；有时作「けん」。",
                "connection": "用言连用形＋けむ（けん）。",
                "example_pairs": [
                    {"ja": "昔の人もかくや見けむ。", "zh": "古人当年大概也是这样看的吧。"},
                    {"ja": "いかなる理由ありて去りけん。", "zh": "不知是因何缘故才离去的呢。"},
                ],
            },
            "expected_score": 97,
        },
        "classical_mashi": {
            "score": 73, "grade": "C", "category": "classical",
            "issues": ["rule_group为「特殊型」", "input_label为日文", "paths按POS复制且缺input_categories", "缺example_pair"],
            "summary": [
                "将 execution.rule_group 规范为「文言反实／愿望」、input_label 改为「文言用言未然形」，补齐 input_categories",
                "合并为「文言用言」单条路径并置 steps: []，补充 2 条双语 example_pair",
            ],
            "exe": {"rule_group": "文言反实／愿望", "input_label": "文言用言未然形", "input_category_mode": "judgement_compatible", "input_categories": ["文語用言", "動詞"]},
            "path_label": "文言反实／愿望",
            "paths": [
                {"id": "input0", "group": "文言用言", "label": "用言未然形", "steps": [], "input": "input0", "categories": ["文語用言", "動詞"], "forms": ["irrealis"], "exact_category": True},
            ],
            "exp": {
                "title": "まし（文言反实虚拟／犹豫）",
                "function_summary": "文言助动词（ましか／ませ／まし），表示与事实相反的虚拟推量（常与「〜ましかば〜まし」呼应）、未实现的愿望或举棋不定的犹豫。",
                "connection": "用言未然形＋まし。",
                "example_pairs": [
                    {"ja": "世の中に絶えて桜のなかりせば春の心はのどけからまし。", "zh": "倘若世间本无樱花，春天的心境想必安闲许多吧。（反实）"},
                    {"ja": "行かましや、とどまらましや。", "zh": "究竟去好呢，还是留下来好呢。（犹豫）"},
                ],
            },
            "expected_score": 97,
        },
        "classical_ji": {
            "score": 73, "grade": "C", "category": "classical",
            "issues": ["rule_group为「特殊型」", "input_label为日文", "paths按POS复制且缺input_categories", "缺example_pair"],
            "summary": [
                "将 execution.rule_group 规范为「文言否定推量／意志」、input_label 改为「文言用言未然形」，补齐 input_categories",
                "合并为「文言用言」单条路径并置 steps: []，补充 2 条双语 example_pair",
            ],
            "exe": {"rule_group": "文言否定推量／意志", "input_label": "文言用言未然形", "input_category_mode": "judgement_compatible", "input_categories": ["文語用言", "動詞"]},
            "path_label": "文言否定推量／意志",
            "paths": [
                {"id": "input0", "group": "文言用言", "label": "用言未然形", "steps": [], "input": "input0", "categories": ["文語用言", "動詞"], "forms": ["irrealis"], "exact_category": True},
            ],
            "exp": {
                "title": "じ（文言否定推量／否定意志）",
                "function_summary": "文言否定助动词（与「む」的否定相对应），表示否定推量（大概不会）或否定意志（决不）。",
                "connection": "用言未然形＋じ。",
                "example_pairs": [
                    {"ja": "二度とその過ちを繰り返さじ。", "zh": "决不再重蹈那个覆辙。（否定意志）"},
                    {"ja": "明日は雨も降らじ。", "zh": "明天大概也不会下雨吧。（否定推量）"},
                ],
            },
            "expected_score": 97,
        },
        "classical_maji": {
            "score": 66, "grade": "C", "category": "classical",
            "issues": ["input0未排除ズ/ヌ", "input1按5类POS复制且steps超长cType溢出UI", "rule_group为「ク活用」", "input_label为日文"],
            "summary": [
                "将 execution.rule_group 规范为「文言否定推量／禁止」、input_label 改为「文言用言终止形或ラ变连体形」，补齐 input_categories",
                "在 inputs[0] 仅排除「ズ」以保留完了「ぬ」终止形接续，并新增 input2 通过 previous_operators: [\"negative_zuni\"] 承接「ざる」，按 3 条「文言用言」路径合并消除长串 cType 溢出",
                "补充 2 条体现禁止与不可能的双语 example_pair",
            ],
            "exe": {"rule_group": "文言否定推量／禁止", "input_label": "文言用言终止形或ラ变连体形", "input_category_mode": "judgement_compatible", "input_categories": all_5_cats},
            "rules": {
                "classical_aux": [{
                    "lemma": "まじ",
                    "rule": "classical_maji",
                    "class_name": "ク活用",
                    "ctype": ["助動詞-マジ"],
                    "forms": {"未然形": ["まじく", "まじから"], "連用形": ["まじく", "まじかり"], "終止形": ["まじ"], "連体形": ["まじき", "まじかる"], "已然形": ["まじけれ"]},
                    "connection": ["終止形とラ変型の連体形"],
                    "inputs": make_terminal_raben_inputs() + [
                        {"id": "input3", "categories": ["文語用言", "動詞"], "forms": ["continuative"], "ctype": ["上一段", "下一段", "カ行変格", "文語上一段", "文語下一段"]},
                    ],
                }],
            },
            "path_label": "文言否定推量／禁止",
            "paths": make_terminal_raben_paths() + [
                {"id": "input3", "group": "文言用言", "label": "一段／カ变连用形", "steps": [], "input": "input3", "categories": ["文語用言", "動詞"], "forms": ["continuative"], "ctypes": ["上一段", "下一段", "カ行変格", "文語上一段", "文語下一段"], "exact_category": True},
            ],
            "exp": {
                "title": "まじ（文言否定推量／禁止）",
                "function_summary": "文言否定助动词（与「べし」相对应），表示否定推量、不可、禁止或不应该（现代语残留为「あるまじき」等书面固定搭配）。",
                "connection": "一般用言终止形、ラ变连体形或「ず」连体形（ざる）＋まじ。",
                "example_pairs": [
                    {"ja": "決して油断すまじきこと。", "zh": "绝不可掉以轻心。（禁止）"},
                    {"ja": "人間としてあるまじき行為だ。", "zh": "这是为人所不齿的行为。（不当）"},
                ],
            },
            "expected_score": 98,
        },
        "classical_mahoshi": {
            "score": 73, "grade": "C", "category": "classical",
            "issues": ["rule_group为「シク活用」", "input_label为日文", "paths按POS复制且缺input_categories", "缺example_pair"],
            "summary": [
                "将 execution.rule_group 规范为「文言愿望」、input_label 改为「文言用言未然形」，补齐 input_categories",
                "合并为「文言用言」单条路径并置 steps: []，补充 2 条双语 example_pair",
            ],
            "exe": {"rule_group": "文言愿望", "input_label": "文言用言未然形", "input_category_mode": "judgement_compatible", "input_categories": ["文語用言", "動詞"]},
            "path_label": "文言愿望",
            "paths": [
                {"id": "input0", "group": "文言用言", "label": "用言未然形", "steps": [], "input": "input0", "categories": ["文語用言", "動詞"], "forms": ["irrealis"], "exact_category": True},
            ],
            "exp": {
                "title": "まほし（文言愿望）",
                "function_summary": "平安时期常用的文言愿望助动词，接在未然形后，表示说话人自己的希望、愿望（想要……）。",
                "connection": "用言未然形＋まほし。",
                "example_pairs": [
                    {"ja": "都の桜を今一度見まほし。", "zh": "真想再看一次京城的樱花。"},
                    {"ja": "語らまほしきこと多かり。", "zh": "想倾诉的话语实在太多。"},
                ],
            },
            "expected_score": 97,
        },
        "classical_tashi": {
            "score": 73, "grade": "C", "category": "classical",
            "issues": ["rule_group为「ク活用」", "input_label为日文", "paths按POS复制且缺input_categories", "缺example_pair"],
            "summary": [
                "将 execution.rule_group 规范为「文言愿望」、input_label 改为「文言用言连用形」，补齐 input_categories",
                "合并为「文言用言」单条路径并置 steps: []，补充 2 条双语 example_pair",
            ],
            "exe": {"rule_group": "文言愿望", "input_label": "文言用言连用形", "input_category_mode": "judgement_compatible", "input_categories": ["文語用言", "動詞"]},
            "path_label": "文言愿望",
            "paths": [
                {"id": "input0", "group": "文言用言", "label": "用言连用形", "steps": [], "input": "input0", "categories": ["文語用言", "動詞"], "forms": ["continuative"], "exact_category": True},
            ],
            "exp": {
                "title": "たし（文言愿望）",
                "function_summary": "镰仓以后常用的文言愿望助动词（现代日语愿望助动词「たい」的前身），接在连用形后表示愿望。",
                "connection": "用言连用形＋たし。",
                "example_pairs": [
                    {"ja": "故郷の母を早く見たし。", "zh": "好想早日见到故乡的母亲。"},
                    {"ja": "書き留めたきことあり。", "zh": "有想要记下来的事情。"},
                ],
            },
            "expected_score": 97,
        },
        "classical_meri": {
            "score": 66, "grade": "C", "category": "classical",
            "issues": ["input0未排除ズ/ヌ", "input1按5类POS复制且steps超长cType溢出UI", "rule_group为「ラ変型」", "input_label为日文"],
            "summary": [
                "将 execution.rule_group 规范为「文言推定／婉曲」、input_label 改为「文言用言终止形或ラ变连体形」，补齐 input_categories",
                "在 inputs[0] 仅排除「ズ」以保留完了「ぬ」终止形接续，并新增 input2 通过 previous_operators: [\"negative_zuni\"] 承接「ざる」，按 3 条「文言用言」路径合并消除长串 cType 溢出",
                "补充 2 条双语 example_pair",
            ],
            "exe": {"rule_group": "文言推定／婉曲", "input_label": "文言用言终止形或ラ变连体形", "input_category_mode": "judgement_compatible", "input_categories": all_5_cats},
            "rules": {
                "classical_aux": [{
                    "lemma": "めり",
                    "rule": "classical_meri",
                    "class_name": "ラ変型",
                    "ctype": ["助動詞-メリ"],
                    "forms": {"連用形": ["めり"], "終止形": ["めり"], "連体形": ["める"], "已然形": ["めれ"]},
                    "connection": ["終止形とラ変型の連体形"],
                    "inputs": make_terminal_raben_inputs(),
                }],
            },
            "path_label": "文言推定／婉曲",
            "paths": make_terminal_raben_paths(),
            "exp": {
                "title": "めり（文言视觉推定／婉曲）",
                "function_summary": "文言助动词，主要根据视觉观察到的情形作出“似乎、好像”的委婉推定，或用于缓和断定语气。",
                "connection": "一般用言终止形、ラ变连体形或「ず」连体形（ざる）＋めり。",
                "example_pairs": [
                    {"ja": "庭の桜もやうやく咲くめり。", "zh": "庭院里的樱花似乎也渐渐开放了。"},
                    {"ja": "人々みな帰りぬめる。", "zh": "众人看来都已回去了。"},
                ],
            },
            "expected_score": 98,
        },
        "classical_rashi": {
            "score": 66, "grade": "C", "category": "classical",
            "issues": ["input0未排除ズ/ヌ", "input1按5类POS复制且steps超长cType溢出UI", "rule_group为「无变化型」", "input_label为日文"],
            "summary": [
                "将 execution.rule_group 规范为「文言客观推定」、input_label 改为「文言用言终止形或ラ变连体形」，补齐 input_categories",
                "在 inputs[0] 仅排除「ズ」以保留完了「ぬ」终止形接续，并新增 input2 通过 previous_operators: [\"negative_zuni\"] 承接「ざる」，按 3 条「文言用言」路径合并消除长串 cType 溢出",
                "补充 2 条双语 example_pair",
            ],
            "exe": {"rule_group": "文言客观推定", "input_label": "文言用言终止形或ラ变连体形", "input_category_mode": "judgement_compatible", "input_categories": all_5_cats},
            "rules": {
                "classical_aux": [{
                    "lemma": "らし",
                    "rule": "classical_rashi",
                    "class_name": "无变化型",
                    "ctype": ["助動詞-ラシ"],
                    "forms": {"終止形": ["らし"], "連体形": ["らし", "らしき"], "已然形": ["らし"]},
                    "connection": ["終止形とラ変型の連体形"],
                    "inputs": make_terminal_raben_inputs(),
                }],
            },
            "path_label": "文言推定",
            "paths": make_terminal_raben_paths(),
            "exp": {
                "title": "らし（文言客观推定）",
                "function_summary": "文言助动词，基于客观迹象、传闻或自然现象推知“想来大概确实如此”（上代・中古常用）。",
                "connection": "一般用言终止形、ラ变连体形或「ず」连体形（ざる）＋らし。",
                "example_pairs": [
                    {"ja": "深山には霰降るらし。", "zh": "深山之中大概正下着霰雪吧。"},
                    {"ja": "この川の水面を見るに、上流に雨降りたるらし。", "zh": "看这河水水面，上游似乎下过雨了。"},
                ],
            },
            "expected_score": 98,
        },
    }
