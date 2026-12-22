use super::{CredentialKind, CredentialLease, ProviderSessionServices};
use crate::host::SecretError;
use std::sync::Arc;

impl ProviderSessionServices {
    pub(crate) async fn resolve_credential(
        self: &Arc<Self>,
        id: String,
        kind: CredentialKind,
    ) -> Result<CredentialLease, SecretError> {
        let account = self.accounts.get(id)?;
        let work = {
            let mut state = account.state.lock().unwrap();
            if state.blocked {
                return Err(SecretError::Unavailable);
            }
            if kind == CredentialKind::ApiKey {
                let key = account.api_key()?.ok_or(SecretError::Missing)?;
                return Ok(account.lease(&state, key));
            }
            let login = account.login(kind)?;
            if login.usable_at(self.clock.wall_time()) {
                return Ok(account.lease(&state, login.access_token));
            }
            if login.refresh_token.is_none() {
                account.invalidate(&mut state)?;
                return Err(SecretError::Missing);
            }
            self.join_or_start_refresh(&account, &mut state, login)?
        };
        work.await
    }
}
