/// A hydrated knowledge match retained by the knowledge hint section.
#[derive(Clone, Debug)]
pub struct HintKnowledgeEntry {
    pub qualified_id: String,
    pub entity_type: String,
    pub summary: String,
    pub score: f64,
    pub relationships: Vec<String>,
    pub more_relationships: usize,
}
