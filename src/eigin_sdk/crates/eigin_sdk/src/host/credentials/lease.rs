use super::{account::Account, rotation::PendingRefresh};
use crate::host::SecretError;
use futures_channel::oneshot;
use futures_util::{
    FutureExt,
    future::{BoxFuture, Shared},
};
use std::sync::Arc;

type Revocation = Shared<BoxFuture<'static, ()>>;

pub(super) struct LoginLifetime {
    _sender: oneshot::Sender<()>,
    revoked: Revocation,
}

impl Default for LoginLifetime {
    fn default() -> Self {
        let (sender, receiver) = oneshot::channel();
        Self {
            _sender: sender,
            revoked: receiver.map(|_| ()).boxed().shared(),
        }
    }
}

#[derive(Default)]
pub(super) struct State {
    pub(super) login: LoginLifetime,
    pub(super) version: u64,
    pub(super) blocked: bool,
    pub(super) pending_refresh: Option<PendingRefresh>,
}

/// Token bound to a login lifetime and the version that may be rejected.
#[derive(Clone)]
pub(crate) struct CredentialLease {
    account: Arc<Account>,
    version: u64,
    pub token: String,
    pub revoked: Revocation,
}

impl CredentialLease {
    pub fn check(&self) -> Result<(), SecretError> {
        let state = self.account.state.lock().unwrap();
        if state.version != self.version || state.blocked {
            return Err(SecretError::Unavailable);
        }
        Ok(())
    }

    pub fn reject(&self) -> Result<(), SecretError> {
        let mut state = self.account.state.lock().unwrap();
        if state.version == self.version {
            self.account.invalidate(&mut state)?;
        }
        Ok(())
    }
}

impl Account {
    pub(super) fn lease(self: &Arc<Self>, state: &State, token: String) -> CredentialLease {
        CredentialLease {
            account: self.clone(),
            version: state.version,
            revoked: state.login.revoked.clone(),
            token,
        }
    }
}
