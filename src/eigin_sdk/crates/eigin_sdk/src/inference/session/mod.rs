//! Prepared provider input shared across all candidates of a request.
use super::{
    request_driver::{RequestCandidate, RequestError},
    *,
};
use crate::{
    host::*,
    model_catalog::{CatalogReasoningEffort, ModelCatalog},
};
use futures_util::{FutureExt, future::BoxFuture};
use std::{sync::Arc, time::Duration};

mod active;
mod connection;
mod failure;
mod input;
mod operation;
mod prepared;
mod stream;
mod wallets;

pub use active::ProviderSession;
pub use operation::ProviderSessionOperation;
pub use prepared::{CloudEndpoint, PreparedProvider};

use prepared::Backend;
use stream::ProviderStream;
