# Eigin Relay

Eigin Relay is a connectivity service for Eigin agents. It brokers the few capabilities an agent can't perform on device because they need a server-side key or a stable endpoint: today, web search and AI inference. Access uses credit wallets; no Eigin account is required. Apple-backed starter eligibility and recovery use a pseudonymous app/account entitlement.

## Search

Web search queries go to the relay, which forwards them to [Staan](https://staan.ai), a European search API operated by the Qwant + Ecosia joint venture, EU-hosted in France, and returns the results with LLM-ready content snippets. Search draws from a shared usage pool; when it's exhausted, the app falls back to on-device search.

## Inference

The relay forwards inference to vetted upstream providers, so users can run capable models without their own key. Prompt and response content is never logged or stored; the relay reads only the token counts it needs to compute cost.

Choose open-weight models hosted by European-owned providers, or Claude and GPT from US companies. Both options process chats in Europe with zero data retention.

Inference is gated by credit wallets:

- Purchased credit packs and direct grants are non-expiring. Their wallets are identified by a hash of the transaction or grant.
- Eligible Apple app/account entitlements can explicitly claim starter credits. The default offer is 100 credits valid for 30 days after claim; operators configure the terms for new claims. Opening setup checks eligibility and restores existing credits without starting that clock. Availability depends on a funded lifetime issuance cap.
- Starter recovery uses a hash of the verified app/account entitlement, scoped by environment. The record remains after spending or expiry to prevent another allowance. See [privacy](./privacy.md) for proof processing and retention.
- The app spends active starter credits first and shows their balance separately from purchased credits. Cloud-sharing consent is requested before chatting.
- A request is admitted when an active, unexpired wallet can cover its reservation. Credits are debited after completion, based on actual upstream token usage. One credit buys roughly €0.01 of inference. Routed models use fixed rates based on median published upstream prices, with cache reads billed separately. Credit packs are priced at their credit value, plus the store's platform fee and our margin.

`POST /v1/credits/check` verifies purchase, grant or app-entitlement proofs and returns an available offer, an existing wallet, or unavailable issuance. It reserves no budget and creates no credits. `POST /v1/credits/redeem` issues or restores the wallet. Both recovery paths return sensitive bearer tokens with `Cache-Control: no-store`.

## Model health

The relay publishes recent, content-free model health observations at `GET /v1/models/status`.
Apps can use these observations to choose responsive, available models. Routing decisions stay in the app.

## Model assets

On-device models (the local LLM and the TTS voices) download from a mirror the
relay fronts, not from their original HuggingFace repos. The relay serves a
versioned manifest per asset — file list, SHA-256 checksums, and short-lived
presigned download URLs — and the app verifies every file before use.

## Abuse prevention

- The bundled `x-eigin-key` is a public client identifier that filters untargeted traffic; it cannot prove client authenticity.
- Wallet bearer tokens authorize balance access and inference; verified purchases and grants fund spending.
- Per-IP rate limiting caps call speed.
- Per-purchase rate limiting caps how many devices consume one credit pack.
- Shared quota pools bound total usage; an exhausted pool pauses the feature until it resets.

## API

See the live API docs at <https://relay.eigin.ai/docs>.

## Self-hosting

The relay ships as a Docker image with Terraform to deploy it. You can self-host to run your own instance with no shared limits.
