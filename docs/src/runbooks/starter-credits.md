# Starter credits

Operate the one-time Apple-backed allowance: change terms, fund or stop issuance, and diagnose recovery failures.

## Configure

Edit the non-secret starter settings in [`staging.tfvars`](https://code.eigin.ai/dev/eigin/-/blob/main/infra/scaleway/environments/staging.tfvars) or [`production.tfvars`](https://code.eigin.ai/dev/eigin/-/blob/main/infra/scaleway/environments/production.tfvars): allowance, validity and both lifetime caps. New claims currently receive 100 credits for 30 days; generic cap defaults remain zero.

- Allowance: 1–1,000 whole credits. Validity: 1–36,500 days. Changes affect new claims only; existing balances, expiry dates and issued totals stay unchanged.
- Caps apply separately to each accepted bundle and verified Apple environment. Current allocations split the deployment budget equally between two bundles; unused capacity cannot move between them. Review funding before adding bundles or raising caps.
- Spending and expiry never replenish lifetime issuance. Earlier grants count against the cap. A remaining budget smaller than one allowance cannot fund a claim.
- Staging accepts Sandbox proofs only. Production verification also requires `APPLE_APP_APPLE_ID`. Funded issuance requires PostgreSQL.
- Sandbox inference costs real money. Starter caps limit issued credit value, not exact provider charges; sandbox purchase quotas are separate.

To stop issuance, set the relevant cap to zero. A human must deploy configuration changes and restart all instances so none retain an older, higher cap. Recovery and spending of existing valid credits remain available.

## Before first client distribution

- Complete the [privacy, legal-basis and retention review](../compliance/gdpr.md#starter-credit-entitlements), including TestFlight: automatic inspection sends Apple proof even with zero caps.
- Deploy migration `0006_starter_credits.sql` and the check/redeem contract; run verifier and PostgreSQL concurrency/expiry tests. With real Apple proof, verify reinstall/cross-device recovery, exhausted/expired wallets, interrupted claims and sharing consent. Synthetic certificates alone cannot validate live Apple or App Review behavior.
- Keep production issuance disabled until validation and funding approval are complete. Use a funded sandbox cap for device tests.

## Diagnose

- App: search for `Starter credits`. A proof-stage failure precedes any check request; later events distinguish relay failures, unavailable offers, persistence and timeouts.
- Relay: `credit_proof` reports verification/rejection; `starter_credits` reports issuance/recovery or eligibility reasons `funded`, `disabled`, and `budget_exhausted`.
- Never log proofs, bearer tokens, raw app transaction IDs, fingerprints or arbitrary error text.
- Use durable issuance totals rather than summing logs:

```sql
SELECT origin, bundle_id, issued_millicredits FROM starter_issuance;
```

## Recovery

Rechecking a verified entitlement restores its original wallet, even with zero caps. Keep exhausted and expired entitlement records: deleting one permits another grant. Follow the [processing inventory](../compliance/gdpr.md#starter-credit-entitlements) for rights requests and retention review; token encryption/rotation follows the existing wallet procedures.

The European onboarding profile is an app-side choice. Starter wallets have no relay-enforced model restriction.
