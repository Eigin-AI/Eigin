use super::{
    CredentialKind, ProviderLogin,
    lease::{LoginLifetime, State},
};
use crate::host::{
    ProviderField::{self, *},
    SecretError, SecretStore,
};
use chrono::{DateTime, SecondsFormat};
use std::sync::{Arc, Mutex};

pub(super) struct Account {
    pub(super) store: Arc<dyn SecretStore>,
    pub(super) base: String,
    pub(super) state: Mutex<State>,
}

fn timestamp(seconds: f64) -> Result<String, SecretError> {
    DateTime::from_timestamp(seconds.floor() as i64, 0)
        .map(|d| d.to_rfc3339_opts(SecondsFormat::Secs, true))
        .ok_or(SecretError::Unavailable)
}

impl Account {
    pub(super) fn api_key(&self) -> Result<Option<String>, SecretError> {
        self.store.read(self.base.clone())
    }

    pub(super) fn save_refresh_token(&self, token: String) -> Result<(), SecretError> {
        self.set(RefreshToken, Some(token))
    }

    fn key(&self, field: ProviderField) -> String {
        format!("{}.{}", self.base, field.suffix())
    }

    fn read(&self, field: ProviderField) -> Result<Option<String>, SecretError> {
        self.store.read(self.key(field))
    }

    fn set(&self, field: ProviderField, value: Option<String>) -> Result<(), SecretError> {
        match value {
            Some(value) => self.store.write(self.key(field), value),
            None => self.store.remove(self.key(field)),
        }
    }

    pub(super) fn login(&self, kind: CredentialKind) -> Result<ProviderLogin, SecretError> {
        let client_id = self.read(ClientId)?;
        let id_token = self.read(IdToken)?;
        ProviderLogin::verify(kind, client_id.as_deref(), id_token.as_deref())?;
        Ok(ProviderLogin {
            kind,
            access_token: self.read(AccessToken)?.ok_or(SecretError::Missing)?,
            refresh_token: self.read(RefreshToken)?,
            expires_at: self
                .read(TokenExpiry)?
                .and_then(|s| DateTime::parse_from_rfc3339(&s).ok())
                .map(|d| d.timestamp() as f64),
            client_id,
            id_token,
            scope: self.read(Scope)?,
        })
    }

    pub(super) fn replace_login(
        &self,
        login: Option<ProviderLogin>,
        key: Option<String>,
    ) -> Result<(), SecretError> {
        let mut state = self.state.lock().unwrap();
        state.login = LoginLifetime::default();
        self.replace(&mut state, login, key)
    }

    pub(super) fn disconnect_infercom(&self) -> Result<Option<String>, SecretError> {
        let mut state = self.state.lock().unwrap();
        ProviderLogin::verify(
            CredentialKind::Infercom,
            self.read(ClientId)?.as_deref(),
            self.read(IdToken)?.as_deref(),
        )?;
        let token = if !state.blocked && self.read(AccessToken)?.is_some() {
            self.read(RefreshToken)?
        } else {
            None
        };
        state.login = LoginLifetime::default();
        self.replace(&mut state, None, None)?;
        Ok(token)
    }

    pub(super) fn invalidate(&self, state: &mut State) -> Result<(), SecretError> {
        state.login = LoginLifetime::default();
        self.begin_change(state)?;
        self.set(RefreshToken, None)?;
        self.set(TokenExpiry, None)?;
        // ChatGPT reauthorization uses the issued client ID and ID token hint.
        state.blocked = false;
        Ok(())
    }

    fn begin_change(&self, state: &mut State) -> Result<(), SecretError> {
        state.version += 1;
        state.blocked = true;
        if let Some(pending) = state.pending_refresh.take() {
            pending.cancellation.abort()
        }
        // The access entry is the commit marker for the remaining fields.
        self.set(AccessToken, None)?;
        self.store.remove(self.base.clone())?;
        Ok(())
    }

    pub(super) fn replace(
        &self,
        state: &mut State,
        login: Option<ProviderLogin>,
        key: Option<String>,
    ) -> Result<(), SecretError> {
        self.begin_change(state)?;
        self.set(
            RefreshToken,
            login.as_ref().and_then(|l| l.refresh_token.clone()),
        )?;
        self.set(
            TokenExpiry,
            login
                .as_ref()
                .and_then(|l| l.expires_at)
                .map(timestamp)
                .transpose()?,
        )?;
        self.set(ClientId, login.as_ref().and_then(|l| l.client_id.clone()))?;
        self.set(IdToken, login.as_ref().and_then(|l| l.id_token.clone()))?;
        self.set(Scope, login.as_ref().and_then(|l| l.scope.clone()))?;
        if let Some(login) = login {
            self.set(AccessToken, Some(login.access_token))?;
        } else if let Some(key) = key {
            self.store.write(self.base.clone(), key)?;
        }
        state.blocked = false;
        Ok(())
    }
}
