# Runbooks

Step-by-step operational procedures. Read the page through before starting, and rehearse
on staging first.

- [Starter credits](./starter-credits.md) — fund lifetime issuance caps, validate Apple recovery,
  monitor expiry, and stop new issuance without breaking existing wallets.
- [Token key rotation](./token-key-rotation.md) — rotate the key that encrypts credit
  tokens at rest. Includes a re-encryption sweep.
- [Relay key rotation](./relay-key-rotation.md) — rotate the `x-eigin-key` client gate.
- [Grant key rotation](./grant-key-rotation.md) — rotate the grant signing key.
- [Database key rotation](./database-key-rotation.md) — rotate the relay's database IAM
  key and reset its one-year expiry.
- [Terraform remote state](./terraform-remote-state.md) — move Terraform state to a
  private, versioned bucket.
- [Website releases](./website-deployment.md) — publish, verify and recover website content.
- [Model mirror](./model-mirror.md) — upload a new version of a downloadable model
  asset to the mirror and make it live.
- [Infra alerts](./infra-alerts.md) — relay alerts on Scaleway Cockpit: what
  fires, how to tune and verify.
