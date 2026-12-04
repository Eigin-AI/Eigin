//! Resolve the models a relay instance can actually serve before starting discovery and probes.

use std::collections::HashMap;
use std::sync::Arc;

use super::catalog::ResolvedCatalog;
use super::upstream::UpstreamClient;

impl ResolvedCatalog {
    /// Keep catalog models whose provider has credentials and supports the configured route.
    pub fn retain_available(
        &mut self,
        clients: &HashMap<String, Arc<dyn UpstreamClient>>,
        keys: &HashMap<String, String>,
    ) {
        self.canonical_models.retain(|id, model| {
            let available = keys.get(&model.provider).is_some_and(|key| !key.trim().is_empty())
                && clients.get(&model.provider).is_some_and(|client| client.supports_route(model.route.as_deref()));
            if !available {
                tracing::warn!(model_id = %id, "model unavailable: check provider credentials and route configuration");
            }
            available
        });
        self.alias_map
            .retain(|_, id| self.canonical_models.contains_key(id));
    }
}
