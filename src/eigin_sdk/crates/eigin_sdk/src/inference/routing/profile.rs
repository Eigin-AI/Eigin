use super::{RoutingInventory, RoutingRequest, RoutingRequirements};
use crate::model_catalog::ModelCatalog;

/// Returns the exact served and enabled IDs admitted by this provider's model profile.
#[uniffi::export]
pub fn profile_models(
    available: Vec<String>,
    enabled: Vec<String>,
    requirements: RoutingRequirements,
) -> Vec<String> {
    available
        .into_iter()
        .filter(|id| enabled.contains(id) && requirements.allows(id))
        .collect()
}

impl RoutingRequirements {
    pub(crate) fn excludes(&self, model: &str, inventory: Option<&RoutingInventory>) -> bool {
        self.model_families.is_some()
            && !inventory.is_some_and(|i| {
                i.available.iter().any(|id| id == model)
                    && i.enabled.iter().any(|id| id == model)
                    && self.allows(model)
            })
    }

    fn allows(&self, id: &str) -> bool {
        let Some(families) = &self.model_families else {
            return true;
        };
        ModelCatalog::default_catalog()
            .lookup(id.into())
            .is_some_and(|m| {
                families.contains(&m.entry.family)
                    && (!self.needs_tools || m.entry.supports_tool_call)
                    && (!self.needs_vision || m.entry.supports_vision)
            })
    }

    pub(crate) fn apply_profile(&self, inventory: &mut RoutingInventory) {
        if self.model_families.is_none() {
            return;
        }
        inventory
            .available
            .retain(|id| inventory.enabled.contains(id) && self.allows(id));
        inventory.enabled.clone_from(&inventory.available);
    }
}

impl RoutingRequest {
    pub(crate) fn constrain_inventory(&mut self) {
        self.automatic = self.effective_auto();
        if let Some(inventory) = &mut self.inventory {
            self.requirements.apply_profile(inventory);
        }
    }

    /// An excluded pin uses Auto within this request without changing the saved choice.
    pub(crate) fn effective_auto(&self) -> bool {
        self.automatic
            || self
                .requirements
                .excludes(&self.current_model, self.inventory.as_ref())
    }
}
