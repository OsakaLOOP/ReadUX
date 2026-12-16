pub use readux_nlp::model::*;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UnifiedDocument {
    pub schema: String,
    pub id: String,
    pub text: String,
    pub characters: usize,
    pub preparation: readux_nlp::prepare::PreparationMap,
    pub author_ruby: Vec<readux_nlp::prepare::RubyAnnotation>,
    pub source: SourceAnalysis,
    pub routing: RegisterRouting,
    pub ruby_validations: Vec<RubyValidation>,
    pub morphemes: Vec<MorphemeToken>,
    pub gaps: Vec<TextGap>,
    pub structure: readux_nlp::structure::StructureArtifact,
    pub formation: readux_nlp::formation::FormationArtifact,
    pub bunsetsu: readux_nlp::bunsetsu::BunsetsuArtifact,
    pub clause: readux_nlp::clause::ClauseArtifact,
    pub dictionary_candidates: readux_nlp::lexical::DictionaryCandidateArtifact,
    pub grammar: readux_nlp::grammar::GrammarArtifact,
    pub expression: readux_nlp::expression::ExpressionArtifact,
    pub projection: readux_nlp::projection::ProjectionArtifact,
    pub morphology: readux_nlp::morphology::MorphologyArtifact,
    #[serde(default)]
    pub phrase: readux_nlp::phrase::PhraseArtifact,
    #[serde(default)]
    pub construction: crate::construction::ConstructionArtifact,
    #[serde(default)]
    pub disambiguation: crate::disambiguation::DisambiguationArtifact,
    #[serde(default)]
    pub application: readux_nlp::application::ApplicationArtifact,
    #[serde(default)]
    pub structure_diagnostics: Vec<readux_nlp::syntax::AlignmentDiagnostic>,
    #[serde(default)]
    pub provider_token_alignments: Vec<readux_nlp::alignment::TokenAlignmentArtifact>,
    #[serde(default)]
    pub external_sources: Vec<readux_nlp::external::SourceArtifact>,
    pub structure_graph: readux_nlp::structure_graph::StructureGraph,
    #[serde(default)]
    pub stage_timings: Vec<StageTiming>,
    pub elapsed_ms: f64,
}

impl UnifiedDocument {
    pub fn pre_l9_view(&self) -> PreL9DocumentView<'_> {
        PreL9DocumentView {
            id: &self.id,
            text: &self.text,
            morphemes: &self.morphemes,
            ruby_validations: &self.ruby_validations,
            formation: &self.formation,
            morphology: &self.morphology,
            phrase: &self.phrase,
        }
    }
}
