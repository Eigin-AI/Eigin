use super::*;

impl Backend {
    pub(super) fn candidate_input(
        &self,
        template: &InferenceCompletionInput,
        model: String,
        effort: Option<CatalogReasoningEffort>,
    ) -> InferenceCompletionInput {
        let mut input = template.clone();
        input.model = model;

        let openai_compatible_base = match self {
            Self::Local { .. } => {
                if let Some(effort) = effort {
                    input.reasoning_effort = Some(effort_name(effort));
                }
                return input;
            }
            Self::EiginRelay { provider } => Some(provider.openai_compatible_base_url()),
            Self::Cloud { endpoint, .. } => endpoint.openai_compatible_base_url(),
        };

        let catalog = ModelCatalog::default_catalog();
        apply_model(&mut input, &catalog);

        match openai_compatible_base {
            Some(url) => apply_reasoning_effort(&mut input, &catalog, effort, url),
            None => clear_openai_compatible_options(&mut input),
        }
        input
    }
}

impl CloudEndpoint {
    fn openai_compatible_base_url(&self) -> Option<String> {
        match self {
            Self::OpenAiCompatible { base_url } => Some(base_url.clone()),
            Self::Infercom => Some(INFERCOM_API.to_owned()),
            Self::ChatGpt | Self::Anthropic { .. } => None,
        }
    }
}

fn apply_model(input: &mut InferenceCompletionInput, catalog: &ModelCatalog) {
    if let Some(origin) = &mut input.reasoning_origin {
        origin.model.clone_from(&input.model);
    }

    input.model_family = catalog
        .lookup(input.model.clone())
        .map(|m| m.entry.family.into());
}

fn apply_reasoning_effort(
    input: &mut InferenceCompletionInput,
    catalog: &ModelCatalog,
    effort: Option<CatalogReasoningEffort>,
    base_url: String,
) {
    input.reasoning_effort = catalog
        .bounded_reasoning_effort(effort, input.model.clone(), base_url)
        .map(effort_name);
}

fn effort_name(effort: CatalogReasoningEffort) -> String {
    format!("{effort:?}").to_ascii_lowercase()
}

fn clear_openai_compatible_options(input: &mut InferenceCompletionInput) {
    input.reasoning_effort = None;
    input.prompt_cache_key = None;
    input.text_only = false;
}
