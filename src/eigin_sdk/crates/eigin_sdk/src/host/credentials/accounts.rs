use super::account::Account;
use crate::host::{SecretError, SecretNamespace, SecretStore, secret_account};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

pub(in crate::host) struct Accounts {
    service: String,
    secrets: Arc<dyn SecretStore>,
    accounts: Mutex<HashMap<String, Arc<Account>>>,
}

impl Accounts {
    pub(in crate::host) fn new(service: String, secrets: Arc<dyn SecretStore>) -> Self {
        Self {
            service,
            secrets,
            accounts: Mutex::default(),
        }
    }

    pub(super) fn get(&self, id: String) -> Result<Arc<Account>, SecretError> {
        if id.is_empty() || id.contains('.') {
            return Err(SecretError::Unavailable);
        }
        let base = secret_account(self.service.clone(), SecretNamespace::Provider, id, None);
        Ok(self
            .accounts
            .lock()
            .unwrap()
            .entry(base.clone())
            .or_insert_with(|| {
                Arc::new(Account {
                    base,
                    store: self.secrets.clone(),
                    state: Mutex::default(),
                })
            })
            .clone())
    }
}
