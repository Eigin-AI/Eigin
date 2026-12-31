//! Reviewed #605 delivery modules and their unchanged host dependencies.
use super::inputs::fingerprint;
use std::path::Path;

pub(super) fn verify(dir: &Path) -> anyhow::Result<()> {
    for (name, hash) in [
        (
            "continuous.py",
            "5328b4cde0d9484e6705cbc131a91e35b969fede8f9b086d2d75e413d7445637",
        ),
        (
            "goals.py",
            "5bac67e97e84128213371a3900a294d98fc01fb1a3ab1ae305f7a1b475911a2f",
        ),
        (
            "focused.py",
            "a9ad49691fb50a6ee528e231e6f4062d3684f9eea33989c6af9ac1843ab45865",
        ),
        (
            "reopened.py",
            "bd9302249a33d57896d61493736e021ef9495f9eae534a560a106a8518e0396f",
        ),
        (
            "supervise.py",
            "ca4709ab5f652e41711a4dd82b3cc11fe30f9974c2ff79e67cbadbdb17e71f83",
        ),
        (
            "draft.py",
            "f09a9ecbcda2bcaaaaeac751aa792738a3afce1fde8a78f0b2ee09b418840722",
        ),
        (
            "heartbeat_idle.py",
            "b9c5d715b3a57b24ef38396245d690858380fb90ee4f89d5b961ea56ca9ccd3c",
        ),
        (
            "heartbeat_state.py",
            "ef53bf56cad2e1cb62c24d8d6c67d9f0c00812904e64fc3b0999cc2ebe80cf00",
        ),
        (
            "heartbeat.py",
            "0abb91057e2a788f726c176b588a7ebfd75d69f7cca7a6f8f4b0769fe57c6710",
        ),
        (
            "inbox_guard.py",
            "461ee31bec3fb75d8b775500ad66ea758422315b8494607c892c019b5fab31c5",
        ),
        (
            "inbox_host.py",
            "4b81b55774000062e083309d8a479bc863fbd95dfc490612e9e3688fa567f69b",
        ),
        (
            "inbox_pickup.py",
            "c6893636304730029f01e5d892ce8153a2abc00774c5daa5c31b52203604efa1",
        ),
    ] {
        fingerprint(&dir.join(name), hash, false)?;
    }
    Ok(())
}
