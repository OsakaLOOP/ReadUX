# 消歧训练集义项抽查

按 4,000 条配额统计，全库有 76 个义项存在缺口，合计 2,443 条。已有确认记录的十个条目中，「も」「より」各义项均已达标。其余八个条目的 18 个义项见下表。导入成功表示进入隔离库待审，语义由人工复核。

| 条目 | 义项 | 已确认 / 目标 | 首轮通过 | 修复后通过 |
|---|---|---:|---:|---:|
| passive_potential | potential | 14/52 | 5/5 | 5/5 |
| passive_potential | honorific | 10/52 | 5/5 | 5/5 |
| passive_potential | spontaneous | 8/51 | 5/5 | 5/5 |
| relation.case.ni | 施事与能力主体 | 29/36 | 3/3 | 3/3 |
| relation.case.ni | 目的与用途 | 29/36 | 1/3 | 3/3 |
| relation.case.ni | 原因与比例基准 | 26/36 | 3/3 | 3/3 |
| relation.case.de | 实施主体与人数 | 13/34 | 5/5 | 5/5 |
| relation.case.de | 原因与理由 | 21/34 | 3/3 | 3/3 |
| relation.case.de | 断定中顿 | 32/33 | 3/3 | 3/3 |
| relation.case.kara | 材料与构成 | 3/29 | 7/7 | 7/7 |
| relation.case.kara | 依据与视角 | 21/29 | 2/3 | 3/3 |
| relation.case.ha | 最低限度 | 34/47 | 3/3 | 3/3 |
| relation.case.ha | 否定焦点 | 26/47 | 3/3 | 3/3 |
| relation.case.ha | 谓语内让步 | 30/47 | 3/3 | 3/3 |
| relation.case.to | 数量与限度 | 3/38 | 2/9 | 9/9 |
| relation.case.ga | 文语连体修饰 | 28/49 | 0/4 | 0/4 |
| relation.mod.no_attributive | 动作与内容对象 | 23/33 | 3/3 | 3/3 |
| relation.mod.no_attributive | 连体从句主体 | 4/32 | 0/9 | 9/9 |

「我が」「我が家」「君が代」缺少独立的目标格关系。「から見ると」「として」由完整构式接管，内部助词可供标注。复测按目标范围内的裁决记录统计，含追加验证的六句，共 85 句，81 句有对应记录。原文刷新后可在训练池选择「规则新增」查看已分析段落中新出现的样本。

### passive_potential · potential

```text
眼鏡があれば小さな字も読めるし、遠くも見【られる】。
生でも食べ【られる】魚だ。
ここから海が見【られる】。
予約なしで入れ【られる】荷物は二個までです。
一人で着替え【られる】ようになった。
```

### passive_potential · honorific

```text
校長先生が祝辞を述べ【られ】た。
先生はもう帰ら【れ】ました。
社長が会場に到着さ【れ】ました。
先生が書か【れ】た本です。
学長は何時に来【られ】ますか。
```

### passive_potential · spontaneous

```text
写真を見ると故郷が思い出さ【れる】。
この歌を聞くと故郷が偲ば【れる】。
息子の将来が案じ【られる】。
祖母の笑顔が思い出さ【れる】。
春の訪れが感じ【られる】。
```

### relation.case.ni · agent_passive

```text
弟【に】日記を読まれた。
犬【に】手をかまれた。
先生【に】褒められた。
```

### relation.case.ni · purpose

```text
映画を見【に】行った。
買い物【に】出かける。
友達を迎え【に】行く。
```

### relation.case.ni · cause_basis

```text
突然の知らせ【に】驚いた。
寒さ【に】震えた。
十人【に】一人が参加した。
```

### relation.case.de · acting_party

```text
三人【で】机を運んだ。
家族全員【で】旅行した。
市【で】費用を負担する。
二人【で】店を経営する。
一人【で】宿題を済ませた。
```

### relation.case.de · cause_reason

```text
大雪【で】列車が止まった。
風邪【で】学校を休んだ。
地震【で】橋が壊れた。
```

### relation.case.de · ellipsis_or_copula

```text
兄は医者【で】、妹は教師だ。
父は会社員【で】、母は公務員だ。
彼は学生【で】、まだ収入がない。
```

### relation.case.kara · material_composition

```text
大豆【から】豆腐を作る。
米【から】酒を造る。
石油【から】プラスチックを作る。
この本は三章【から】成る。
牛乳【から】チーズが作られる。
水は水素と酸素【から】できている。
委員会は十人【から】構成される。
```

### relation.case.kara · basis_viewpoint

```text
私【から】見ると不自然だ。
足跡【から】犯人の身長を推定した。
表情【から】気持ちを読み取る。
この数字【から】傾向を判断した。
```

### relation.case.ha · lower_bound

```text
修理には最低三日【は】かかる。
少なくとも五人【は】必要だ。
完成まで一年【は】かかる。
```

### relation.case.ha · negation_focus

```text
魚は食べるが肉【は】食べない。
一度も行ったこと【は】ない。
今日は酒【は】飲まない。
```

### relation.case.ha · predicate_concession

```text
読み【は】したが理解できなかった。
行き【は】するが長居はしない。
安く【は】あるが品質が悪い。
```

### relation.case.to · extent_limit

```text
一度【と】して遅刻しなかった。
一秒【と】待てない。
一日【と】休まなかった。
一時間【と】もたなかった。
二度【と】行かない。
一分【と】待てなかった。
半年【と】続かなかった。
二言【と】交わさなかった。
一瞬【と】目を離せない。
一晩【と】泊まれない。
一歩【と】動けない。
```

### relation.case.ga · adnominal_ga

```text
我ら【が】母校の校歌を歌った。
我ら【が】町の祭りが始まる。
我ら【が】チームは優勝した。
```

### relation.mod.no_attributive · nominal_object

```text
橋【の】建設が始まった。
日本語【の】研究を続ける。
新薬【の】開発に成功した。
```

### relation.mod.no_attributive · clause_subject

```text
雨【の】降る日に出会った。
私【の】書いた手紙を読んでください。
母【の】作った料理が好きだ。
花【の】咲く季節が来た。
風【の】強い日に出かけた。
彼【の】住む町を訪れた。
英語【の】話せる人を探している。
君【の】来る日を待つ。
猫【の】寝ている椅子を動かした。
```
