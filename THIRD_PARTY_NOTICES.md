# 第三方许可与致谢 (Third-Party Notices)

**Apache License, Version 2.0**（见 [LICENSE](LICENSE)）仅适用于 ReadUX 项目自身的代码和工程脚本；原创规则、词条与指南内容适用专有版权声明（见 [LICENSE-CONTENT.md](LICENSE-CONTENT.md) 与 [NOTICE](NOTICE)）。

发行包与开发环境中的第三方程序、模型、词典资源及其派生文件继续遵循各自的许可和分发条件。

## UniDic

ReadUX 使用 UniDic-CWJ 与 UniDic-CSJ 资源进行日语词法分析。UniDic 官方发布信息列出 GPL v2.0、LGPL v2.1 与 BSD 三重许可；发行包保留资源随附的许可文件和来源信息。

- 官方主页：<https://clrd.ninjal.ac.jp/unidic/>
- 资源索引：<https://clrd.ninjal.ac.jp/unidic_archive/2512/>

## GiNZA / Sudachi / spaCy

ReadUX 使用 GiNZA 及其日语模型提供可选的结构分析。GiNZA 项目采用 MIT License；spaCy、SudachiPy、SudachiDict 及 Python 运行时组件分别遵循各自的许可。

- 官方仓库：<https://github.com/megagonlabs/ginza>
- 官方文档：<https://megagonlabs.github.io/ginza/>

## Vibrato

ReadUX 集成的 `vibrato` 分词引擎依据 `MIT OR Apache-2.0` 双许可发布，保留于 `vendor/vibrato/`。

## 词典源包（`.kdict`）与 MDict 资源社区

- `data/dict-sources/starter.kdict` 与 `public/dicts/fallback-starter.kdict` 为 ReadUX 原创基础词典（受 [LICENSE-CONTENT.md](LICENSE-CONTENT.md) 版权声明约束）。
- `data/dict-sources/` 中其余第三方词典打包（`daijirin.kdict`、`shogakukan.kdict`、`crown.kdict`）转换自 [FreeMdict 论坛](https://forum.freemdict.com/) 社区整理的 `.mdx` 格式词典数据。**这些第三方词典数据不包含在 ReadUX 开源许可证范围内，其版权归各自原出版方与制作者所有；任何二次分发或部署均须由使用方自行确认合规性与授权边界。**
