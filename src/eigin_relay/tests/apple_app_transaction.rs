//! Exercise the real pinned verifier with a locally generated, test-only trust root.
use base64::{Engine, engine::general_purpose::STANDARD};
use eigin_relay::credits::apple::{AppStoreVerifier, AppleEnvironment, AppleVerifier};
use jsonwebtoken::{Algorithm, EncodingKey, Header};
use serde_json::{Value, json};
use std::{process::Command, sync::LazyLock};

struct SigningFixture {
    root: Vec<u8>,
    chain: Vec<String>,
    key: Vec<u8>,
}
static FIXTURE: LazyLock<SigningFixture> = LazyLock::new(|| {
    let dir = tempfile::tempdir().unwrap();
    let run = |args: &[&str]| {
        let output = Command::new("openssl")
            .current_dir(dir.path())
            .args(args)
            .output()
            .expect("openssl required for certificate verification tests");
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    };
    for name in ["root", "intermediate", "leaf"] {
        run(&[
            "genpkey",
            "-algorithm",
            "EC",
            "-pkeyopt",
            "ec_paramgen_curve:prime256v1",
            "-out",
            &format!("{name}.key"),
        ]);
    }
    run(&[
        "req",
        "-new",
        "-x509",
        "-key",
        "root.key",
        "-sha256",
        "-days",
        "30",
        "-subj",
        "/CN=Eigin test root",
        "-out",
        "root.pem",
    ]);
    for (name, issuer, oid) in [
        ("intermediate", "root", "1.2.840.113635.100.6.2.1"),
        ("leaf", "intermediate", "1.2.840.113635.100.6.11.1"),
    ] {
        std::fs::write(
            dir.path().join(format!("{name}.ext")),
            format!(
                "basicConstraints=critical,CA:{}\n{oid}=DER:05:00\n",
                if name == "intermediate" {
                    "TRUE"
                } else {
                    "FALSE"
                }
            ),
        )
        .unwrap();
        run(&[
            "req",
            "-new",
            "-key",
            &format!("{name}.key"),
            "-subj",
            &format!("/CN=Eigin test {name}"),
            "-out",
            &format!("{name}.csr"),
        ]);
        run(&[
            "x509",
            "-req",
            "-in",
            &format!("{name}.csr"),
            "-CA",
            &format!("{issuer}.pem"),
            "-CAkey",
            &format!("{issuer}.key"),
            "-CAcreateserial",
            "-days",
            "30",
            "-sha256",
            "-extfile",
            &format!("{name}.ext"),
            "-out",
            &format!("{name}.pem"),
        ]);
    }
    let mut der = vec![];
    for name in ["leaf", "intermediate", "root"] {
        run(&[
            "x509",
            "-in",
            &format!("{name}.pem"),
            "-outform",
            "DER",
            "-out",
            &format!("{name}.der"),
        ]);
        der.push(std::fs::read(dir.path().join(format!("{name}.der"))).unwrap());
    }
    SigningFixture {
        root: der[2].clone(),
        chain: der.iter().map(|d| STANDARD.encode(d)).collect(),
        key: std::fs::read(dir.path().join("leaf.key")).unwrap(),
    }
});

fn verifier(environment: &str, app_id: Option<i64>) -> AppStoreVerifier {
    AppStoreVerifier::new(
        vec![FIXTURE.root.clone()],
        "ai.eigin.test".into(),
        app_id,
        environment,
    )
    .unwrap()
}

fn signed(payload: &Value) -> String {
    let mut header = Header::new(Algorithm::ES256);
    header.x5c = Some(FIXTURE.chain.clone());
    jsonwebtoken::encode(
        &header,
        payload,
        &EncodingKey::from_ec_pem(&FIXTURE.key).unwrap(),
    )
    .unwrap()
}

fn payload() -> Value {
    json!({"bundleId":"ai.eigin.test", "receiptType":"Production", "appAppleId":1234, "appTransactionId":"account-1"})
}

#[test]
fn verified_identity_is_scoped_to_app_and_environment() {
    let production = verifier("Production", Some(1234))
        .verify_app_transaction(&signed(&payload()))
        .unwrap();
    assert_eq!(production.app_transaction_id, "account-1");
    assert_eq!(production.bundle_id, "ai.eigin.test");
    assert_eq!(production.environment, AppleEnvironment::Production);
    let mut sandbox = payload();
    sandbox["receiptType"] = json!("Sandbox");
    sandbox.as_object_mut().unwrap().remove("appAppleId");
    assert_eq!(
        verifier("Sandbox", None)
            .verify_app_transaction(&signed(&sandbox))
            .unwrap()
            .environment,
        AppleEnvironment::Sandbox
    );
}

#[test]
fn rejects_signed_proofs_for_wrong_or_missing_identity() {
    let verifier = verifier("Production", Some(1234));
    for (field, invalid) in [
        ("bundleId", json!("other.app")),
        ("receiptType", json!("Sandbox")),
        ("receiptType", json!("LocalTesting")),
        ("appAppleId", json!(9999)),
        ("appTransactionId", json!("")),
        ("appTransactionId", json!("  ")),
    ] {
        let mut value = payload();
        value[field] = invalid;
        assert!(
            verifier.verify_app_transaction(&signed(&value)).is_err(),
            "accepted invalid {field}"
        );
    }
    for field in ["bundleId", "receiptType", "appAppleId", "appTransactionId"] {
        let mut value = payload();
        value.as_object_mut().unwrap().remove(field);
        assert!(
            verifier.verify_app_transaction(&signed(&value)).is_err(),
            "accepted absent {field}"
        );
    }
}

#[test]
fn rejects_invalid_signature_untrusted_root_and_missing_production_app_id() {
    let proof = signed(&payload());
    let mut parts: Vec<_> = proof.split('.').map(str::to_owned).collect();
    let mut signature = parts[2].as_bytes().to_vec();
    signature[0] = if signature[0] == b'A' { b'B' } else { b'A' };
    parts[2] = String::from_utf8(signature).unwrap();
    assert!(
        verifier("Production", Some(1234))
            .verify_app_transaction(&parts.join("."))
            .is_err()
    );
    assert!(
        verifier("Production", None)
            .verify_app_transaction(&proof)
            .is_err()
    );
    let untrusted =
        AppStoreVerifier::new(vec![], "ai.eigin.test".into(), Some(1234), "Production").unwrap();
    assert!(untrusted.verify_app_transaction(&proof).is_err());
}
