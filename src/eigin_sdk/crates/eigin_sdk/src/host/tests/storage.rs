use super::fixtures::*;
use crate::{host::*, inference::*};
use futures::executor::block_on;
#[test]
fn shared_accounts_match_existing_keychain_names() {
    let id = "550e8400-e29b-41d4-a716-446655440000";
    for (namespace, prefix) in [
        (SecretNamespace::Provider, "provider"),
        (SecretNamespace::Mcp, "mcp"),
        (SecretNamespace::Integration, "integration"),
    ] {
        let key = secret_account(
            "app".into(),
            namespace,
            id.into(),
            Some("access_token".into()),
        );
        assert_eq!(
            key,
            format!("app.{prefix}.550E8400-E29B-41D4-A716-446655440000.access_token")
        );
    }
    assert_eq!(wallet_account("app".into()), "app.credits.wallets");
    assert_eq!(
        chat_gpt_host_account("app".into()),
        "app.provider.chatgpt.host_id"
    );
}

struct FailedPublish(Store);
impl SecretStore for FailedPublish {
    fn read(&self, key: String) -> Result<Option<String>, SecretError> {
        self.0.read(key)
    }
    fn write(&self, key: String, value: String) -> Result<(), SecretError> {
        if key.ends_with(".token_expiry") || key == "app.provider.a" {
            return Err(SecretError::Unavailable);
        }
        self.0.write(key, value)
    }
    fn remove(&self, key: String) -> Result<(), SecretError> {
        self.0.remove(key)
    }
}

#[test]
fn interrupted_login_is_not_usable_after_restart() {
    block_on(async {
        let (_, store, http) = setup();
        let services = ProviderSessionServices::new(
            "app".into(),
            Box::new(http.clone()),
            Box::new(FailedPublish(store.clone())),
            Box::new(Clock),
        );
        assert!(
            services
                .save_login(
                    "a".into(),
                    ProviderLogin {
                        kind: CredentialKind::Infercom,
                        access_token: "new".into(),
                        refresh_token: Some("rotated".into()),
                        expires_at: Some(2000.),
                        client_id: None,
                        id_token: None,
                        scope: None
                    }
                )
                .is_err()
        );
        let provider = PreparedProvider::cloud(
            services,
            "a".into(),
            CloudEndpoint::Infercom,
            Default::default(),
        );
        assert!(matches!(
            provider.start_session("model".into(), None).await,
            Err(InferenceError::SecureStorageUnavailable)
        ));
        let reopened = ProviderSessionServices::new(
            "app".into(),
            Box::new(http.clone()),
            Box::new(store),
            Box::new(Clock),
        );
        assert!(
            reopened
                .token("a".into(), CredentialKind::Infercom)
                .await
                .is_err()
        );
        assert!(http.0.lock().unwrap().requests.is_empty());
    })
}

#[test]
fn failed_key_publish_blocks_generation_until_reconciled() {
    block_on(async {
        let (_, store, http) = setup();
        let services = ProviderSessionServices::new(
            "app".into(),
            Box::new(http.clone()),
            Box::new(FailedPublish(store)),
            Box::new(Clock),
        );
        assert!(matches!(
            services.save_api_key("a".into(), "new".into()),
            Err(SecretError::Unavailable)
        ));
        let provider = PreparedProvider::cloud(
            services.clone(),
            "a".into(),
            CloudEndpoint::OpenAiCompatible {
                base_url: "https://example.test/v1".into(),
            },
            Default::default(),
        );
        assert!(matches!(
            provider.start_session("model".into(), None).await,
            Err(InferenceError::SecureStorageUnavailable)
        ));
        services.disconnect("a".into()).unwrap();
        assert!(matches!(
            provider.start_session("model".into(), None).await,
            Err(InferenceError::CredentialsUnavailable)
        ));
        assert!(http.0.lock().unwrap().requests.is_empty());
    })
}

#[test]
fn only_verified_infercom_logins_release_a_revocation_token() {
    let (services, store, _) = setup();
    assert!(matches!(
        services.disconnect_infercom("a".into()),
        Err(SecretError::WrongProvider)
    ));
    assert_eq!(
        store
            .read("app.provider.a.refresh_token".into())
            .unwrap()
            .as_deref(),
        Some("rotate")
    );
    store.remove("app.provider.a.client_id".into()).unwrap();
    store.remove("app.provider.a.id_token".into()).unwrap();
    assert_eq!(
        services.disconnect_infercom("a".into()).unwrap().as_deref(),
        Some("rotate")
    );
    assert!(store.0.lock().unwrap().is_empty());
}
