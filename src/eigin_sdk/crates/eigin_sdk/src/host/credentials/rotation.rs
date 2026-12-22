use super::{
    CredentialKind, CredentialLease, ProviderLogin, ProviderSessionServices, account::Account,
    lease::State,
};
use crate::host::{SecretError, refresh};
use crate::{http::HttpOperation, oauth::*};
use futures_util::{
    FutureExt,
    future::{AbortHandle, Abortable, BoxFuture, Shared, WeakShared},
};
use std::sync::Arc;

pub(super) type Refresh = BoxFuture<'static, Result<CredentialLease, SecretError>>;

pub(super) struct PendingRefresh {
    kind: CredentialKind,
    pub(super) cancellation: AbortHandle,
    work: WeakShared<Refresh>,
}

impl ProviderSessionServices {
    pub(super) fn join_or_start_refresh(
        self: &Arc<Self>,
        account: &Arc<Account>,
        state: &mut State,
        login: ProviderLogin,
    ) -> Result<Shared<Refresh>, SecretError> {
        if let Some(pending) = &state.pending_refresh
            && let Some(shared) = pending.work.upgrade()
        {
            if pending.kind != login.kind {
                return Err(SecretError::WrongProvider);
            }
            return Ok(shared);
        }
        let kind = login.kind;
        let (abort, registration) = AbortHandle::new_pair();
        let work = self.clone().refresh(account.clone(), state.version, login);
        let shared = Abortable::new(work, registration)
            .map(|result| result.unwrap_or(Err(SecretError::Unavailable)))
            .boxed()
            .shared();
        // Only waiters retain the operation, so dropping the last waiter stops HTTP.
        state.pending_refresh = Some(PendingRefresh {
            kind,
            cancellation: abort,
            work: shared.downgrade().unwrap(),
        });
        Ok(shared)
    }

    async fn refresh(
        self: Arc<Self>,
        account: Arc<Account>,
        version: u64,
        mut login: ProviderLogin,
    ) -> Result<CredentialLease, SecretError> {
        let config = refresh::config(login.kind, login.client_id.clone());
        let response = oauth_refresh_credential(
            config,
            login.refresh_token.clone().unwrap(),
            HttpOperation::with_transport(self.transport.clone()),
        )
        .await;
        let mut tokens = match response {
            Ok(tokens) => tokens,
            Err(OAuthError::RejectedGrant { .. }) => {
                let mut state = account.state.lock().unwrap();
                if state.version == version {
                    state.pending_refresh = None;
                    account.invalidate(&mut state)?;
                }
                return Err(SecretError::Missing);
            }
            Err(_) => return Err(SecretError::RefreshUnavailable),
        };
        if let Some(rotated) = tokens.refresh_token.take() {
            let mut state = account.state.lock().unwrap();
            if state.version != version {
                return Err(SecretError::Unavailable);
            }
            // Infercom rotates login credentials before a separate, fallible exchange.
            if let Err(error) = account.save_refresh_token(rotated.clone()) {
                state.pending_refresh = None;
                account.invalidate(&mut state)?;
                return Err(error);
            }
            login.refresh_token = Some(rotated);
        }
        if login.kind == CredentialKind::Infercom {
            tokens = self.exchange(tokens.access_token).await?;
        }
        login.access_token = tokens.access_token;
        let now = self.clock.wall_time();
        login.expires_at = tokens.expires_in.map(|duration| now + duration);
        if !login.usable_at(now) {
            return Err(SecretError::RefreshUnavailable);
        }
        login.scope = tokens.scope.or(login.scope);
        let mut state = account.state.lock().unwrap();
        if state.version != version {
            return Err(SecretError::Unavailable);
        }
        state.pending_refresh = None;
        let token = login.access_token.clone();
        account.replace(&mut state, Some(login), None)?;
        Ok(account.lease(&state, token))
    }
}
