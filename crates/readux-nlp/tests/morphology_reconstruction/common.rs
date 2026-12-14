use readux_nlp::{
    external::{
        Endpoint, Manifest, NodeKind, RelationKind, SourceArtifact, SourceNode, SourceRelation,
    },
    model::{FeatureField, MorphemeToken, ProviderToken, QueryForm, FIELD_LABELS, FIELD_NAMES},
};
use serde_json::json;

#[derive(Clone)]
pub(crate) struct Part {
    pub(crate) surface: &'static str,
    pub(crate) pos: &'static str,
    pub(crate) sub: &'static str,
    pub(crate) ctype: &'static str,
    pub(crate) cform: &'static str,
    pub(crate) lemma: &'static str,
    pub(crate) orth_base: &'static str,
}


pub(crate) fn parts(text: &str, specs: &[Part]) -> (Vec<ProviderToken>, Vec<MorphemeToken>) {
    let mut source = Vec::new();
    let mut morphemes = Vec::new();
    let mut cursor = 0;
    for (index, spec) in specs.iter().enumerate() {
        let start = cursor;
        cursor += spec.surface.chars().count();
        let mut values = vec![None; FIELD_NAMES.len()];
        for (name, value) in [
            ("pos1", spec.pos),
            ("pos2", spec.sub),
            ("cType", spec.ctype),
            ("cForm", spec.cform),
            ("lemma", spec.lemma),
            ("orth", spec.surface),
            ("orthBase", spec.orth_base),
        ] {
            values[FIELD_NAMES.iter().position(|item| *item == name).unwrap()] =
                Some(value.to_owned());
        }
        let fields = values
            .into_iter()
            .enumerate()
            .map(|(field, value)| FeatureField {
                index: field,
                name: FIELD_NAMES[field].into(),
                label: FIELD_LABELS[field].into(),
                raw: value.clone(),
                value,
            })
            .collect();
        source.push(ProviderToken {
            index,
            surface: spec.surface.into(),
            char_range: [start, cursor],
            byte_range: [0, 0],
            lexicon_type: "known".into(),
            left_id: 0,
            right_id: 0,
            word_cost: 0,
            total_cost: 0,
            raw_feature: String::new(),
            fields,
        });
        morphemes.push(MorphemeToken {
            id: format!("m{index}"),
            source_index: index,
            surface: spec.surface.into(),
            char_range: [start, cursor],
            pos: [Some(spec.pos.into()), Some(spec.sub.into()), None, None],
            lemma: Some(spec.lemma.into()),
            reading: None,
            query_forms: vec![QueryForm {
                kind: "base".into(),
                form: spec.lemma.into(),
                reading: None,
                reading_field: None,
            }],
        });
    }
    assert_eq!(cursor, text.chars().count());
    (source, morphemes)
}

pub(crate) fn ginza(text: &str, source: &[ProviderToken], inserted: &[usize]) -> SourceArtifact {
    let nodes = source.iter().enumerate().map(|(index, token)| SourceNode {
        id: format!("t{index}"), kind: NodeKind::Token, source_ranges: vec![token.char_range],
        source_surface: token.surface.clone(), text_ranges: vec![token.char_range], surface: token.surface.clone(),
        head: None, members: Vec::new(), features: json!({"pos": if token.fields[0].value.as_deref() == Some("助詞") { "SCONJ" } else { "VERB" }}),
    }).collect::<Vec<_>>();
    let mut relations = vec![
        SourceRelation {
            id: "mark".into(),
            kind: RelationKind::Dependency,
            source: Endpoint::Node { id: "t1".into() },
            target: Endpoint::Node { id: "t0".into() },
            label: "mark".into(),
            features: json!({}),
        },
        SourceRelation {
            id: "support".into(),
            kind: RelationKind::Dependency,
            source: Endpoint::Node {
                id: format!("t{}", source.len() - 1),
            },
            target: Endpoint::Node { id: "t0".into() },
            label: "advcl".into(),
            features: json!({}),
        },
    ];
    for (offset, index) in inserted.iter().enumerate() {
        relations.push(SourceRelation {
            id: format!("inserted{offset}"),
            kind: RelationKind::Dependency,
            source: Endpoint::Node {
                id: format!("t{index}"),
            },
            target: Endpoint::Node { id: "t0".into() },
            label: if source[*index].surface == "さえ" {
                "mark"
            } else {
                "case"
            }
            .into(),
            features: json!({}),
        });
    }
    SourceArtifact {
        schema: "readux.source-analysis.v1".into(),
        provider: Manifest {
            id: "ginza".into(),
            version: "test".into(),
            model: "test".into(),
            model_version: "test".into(),
            versions: Default::default(),
            tasks: vec!["dependency".into()],
            capabilities: vec!["dependency".into()],
            coordinate_system: "unicode_scalar".into(),
            resources: Vec::new(),
            resource_digest: String::new(),
            execution: Default::default(),
        },
        text_sha256: readux_nlp::external::text_digest(text),
        text_characters: text.chars().count(),
        normalized_text: text.into(),
        normalization_map: text.chars().enumerate().map(|(i, _)| [i, i + 1]).collect(),
        deleted_ranges: Vec::new(),
        nodes,
        relations,
        diagnostics: Vec::new(),
        raw: None,
        elapsed_ms: 0.0,
    }
}

pub(crate) fn run(
    text: &str,
    specs: &[Part],
    inserted: &[usize],
) -> readux_nlp::morphology::MorphologyArtifact {
    let (source, morphemes) = parts(text, specs);
    let external = if inserted.is_empty() {
        Vec::new()
    } else {
        vec![ginza(text, &source, inserted)]
    };
    readux_nlp::morphology::collect_with_external(&source, &morphemes, &external).unwrap()
}

pub(crate) fn run_with_support_edges(
    text: &str,
    specs: &[Part],
    support_edges: &[(usize, usize)],
) -> readux_nlp::morphology::MorphologyArtifact {
    let (source, morphemes) = parts(text, specs);
    let mut external = ginza(text, &source, &[]);
    external
        .relations
        .retain(|relation| relation.id != "support");
    for (offset, (support, parent)) in support_edges.iter().enumerate() {
        external.relations.push(SourceRelation {
            id: format!("support{offset}"),
            kind: RelationKind::Dependency,
            source: Endpoint::Node {
                id: format!("t{support}"),
            },
            target: Endpoint::Node {
                id: format!("t{parent}"),
            },
            label: "advcl".into(),
            features: json!({}),
        });
    }
    readux_nlp::morphology::collect_with_external(&source, &morphemes, &[external]).unwrap()
}

pub(crate) fn verb(surface: &'static str, cform: &'static str) -> Part {
    Part {
        surface,
        pos: "動詞",
        sub: "自立",
        ctype: "五段-マ行",
        cform,
        lemma: "読む",
        orth_base: "読む",
    }
}

pub(crate) fn te() -> Part {
    te_token("で")
}

pub(crate) fn te_token(surface: &'static str) -> Part {
    Part {
        surface,
        pos: "助詞",
        sub: "接続助詞",
        ctype: "",
        cform: "",
        lemma: surface,
        orth_base: surface,
    }
}

pub(crate) fn aux(surface: &'static str, lemma: &'static str, orth_base: &'static str) -> Part {
    aux_form(surface, lemma, orth_base, "終止形-一般")
}

pub(crate) fn aux_form(
    surface: &'static str,
    lemma: &'static str,
    orth_base: &'static str,
    cform: &'static str,
) -> Part {
    Part {
        surface,
        pos: "動詞",
        sub: "非自立可能",
        ctype: "上一段-ア行",
        cform,
        lemma,
        orth_base,
    }
}


/// 阶段七用例共用来源节点，依存关系按各用例显式声明。
pub(crate) fn stage_seven_artifact(
    specs: &[Part],
    edges: Option<&[(usize, usize, &str)]>,
) -> readux_nlp::morphology::MorphologyArtifact {
    let text = specs.iter().map(|part| part.surface).collect::<String>();
    let (source, morphemes) = parts(&text, specs);
    let external = edges.map(|edges| {
        let mut artifact = ginza(&text, &source, &[]);
        artifact.relations = edges
            .iter()
            .enumerate()
            .map(|(index, &(dependent, head, label))| SourceRelation {
                id: format!("edge{index}"),
                kind: RelationKind::Dependency,
                source: Endpoint::Node {
                    id: format!("t{dependent}"),
                },
                target: Endpoint::Node {
                    id: format!("t{head}"),
                },
                label: label.into(),
                features: json!({}),
            })
            .collect();
        artifact
    });
    readux_nlp::morphology::collect_with_external(
        &source,
        &morphemes,
        &external.into_iter().collect::<Vec<_>>(),
    )
    .unwrap()
}

pub(crate) fn focus_particle(surface: &'static str, sub: &'static str) -> Part {
    Part {
        surface,
        pos: "助詞",
        sub,
        ctype: "",
        cform: "",
        lemma: surface,
        orth_base: surface,
    }
}

