//! ReadUX L7 后语言管线：L9 构式与关系解释、L9 消歧语义裁决及 `UnifiedDocument` 装配。

pub mod construction;
pub mod construction_morphology_groups;
pub mod construction_relations;
pub mod disambiguation;
pub mod model;
pub mod unify;

pub use readux_nlp::{
    adverb, alignment, alignment_group, application, bunsetsu, clause, expression, external,
    formation, grammar, kyujitai, lexical, lexicon, linguistic_context, morphology,
    morphology_config, morphology_machine, native, phrase, prepare, projection, routing, rules,
    source_alignment, sources, structure, structure_graph, syntax,
};
