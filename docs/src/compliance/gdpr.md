# GDPR self-assessment

| Version | Date | Author | Status |
|---|---|---|---|
| 0.1 | 2026-09-02 | Daniel Rothmann | Draft |

## Introduction

Eigin is a local-first personal AI app, described in the [compliance overview](./README.md).

This document is our self-assessment against [Regulation (EU) 2016/679](https://eur-lex.europa.eu/eli/reg/2016/679/oj), the GDPR. It sets out which role Eigin ApS holds for each data flow, what personal data the Relay processes, and how each obligation is met. It is not legal advice. The public [privacy policy](https://www.eigin.ai/privacy/) is the user-facing statement; this document is the evidence behind it.

## System context

See the [compliance overview](./README.md).

## Scope

### Roles

Eigin's role differs per data flow, because most processing does not reach Eigin ApS.

| Data flow | Eigin ApS role | Why |
|---|---|---|
| **On-device data**: chats, knowledge, intents, settings, voice | None | Stored and processed on the user's device only ([privacy](../privacy.md)). Eigin ApS has no access. A person using the App for personal purposes is outside the GDPR (Art. 2(2)(c)) |
| **Connected accounts**: Google, Microsoft, IMAP, Aula | None | Read and written on-device with the user's own credentials, held in the Keychain. Content reaches Eigin ApS only if the user sends it for inference through the Relay, covered below |
| **User's own inference provider** | None | The App calls the provider directly with the user's key, under the provider's terms |
| **Eigin Relay**: inference, search, credits, model downloads | Controller (Art. 4(7)) | Eigin ApS decides the purposes and means of the service, and contracts the providers behind it |
| **Early access signup**: email and optional newsletter choice | Controller (Art. 4(7)) | Eigin administers beta signups and decides who receives product news; Tally processes the form |
| **Self-hosted Relay** | None | The operator is the controller of their instance |

The Relay assessment below is supplemented by the early access signup inventory.

### Special categories

Prompts can contain anything a person tells their agent, including health, beliefs, or relationships. The Relay does not read, analyse, or store them (see below), and the user chooses what to send and when. We rely on the user's explicit choice to route a conversation through the Relay (Art. 9(2)(a)) and hold this point for legal review.

## Personal data processed by the Relay

| Data | Purpose | Basis | Retention | Evidence |
|---|---|---|---|---|
| Prompt and response content | Forward inference to a hosted provider | Contract (6(1)(b)) | None. Held in memory only while streaming, not logged | [`handler.rs`](https://code.eigin.ai/dev/eigin/-/blob/main/src/eigin_relay/src/inference/handler.rs), [CASA Annex A](./casa.md#annex-a-user-data) |
| Search query | Forward to the search provider | Contract (6(1)(b)) | None. Not logged | [`search/handler.rs`](https://code.eigin.ai/dev/eigin/-/blob/main/src/eigin_relay/src/search/handler.rs) |
| Client IP address | Rate limiting and abuse prevention; platform access logs | Legitimate interest (6(1)(f)) | Minutes in process memory for the rate limiter. Scaleway edge and object-storage logs, platform default retention | [`rate_limit.rs`](https://code.eigin.ai/dev/eigin/-/blob/main/src/eigin_relay/src/rate_limit.rs), [`client_ip.rs`](https://code.eigin.ai/dev/eigin/-/blob/main/src/eigin_relay/src/client_ip.rs) |
| Credit wallet: hash of the purchase or grant, token digest and ciphertext, balance, product | Deliver purchased or granted credits and settle usage | Contract (6(1)(b)); legal obligation (6(1)(c)) for bookkeeping | Purchased credits do not expire, so their wallet persists. Starter entitlements have separate retention below. Bookkeeping records follow Danish law, then delete | [`0001_create_wallets.sql`](https://code.eigin.ai/dev/eigin/-/blob/main/src/eigin_relay/migrations/0001_create_wallets.sql) |
| Service logs: wallet ID and error text on failures | Operate and reconcile the service | Legitimate interest (6(1)(f)) | Scaleway Cockpit, platform default retention | [infra alerts](../runbooks/infra-alerts.md) |

Content and queries foreseeably contain personal data, so they are treated as such throughout.

The Relay stores no names, emails, Apple login credentials or device identifiers. Purchased wallets use a hash of their App Store transaction or grant ID. Starter wallets use a pseudonymous app/account entitlement fingerprint.

### Starter credit entitlements

- **Data and purpose:** Apple-signed AppTransaction proof is verified in memory, not retained or logged. A hash of the canonical bundle-ID/app-transaction-ID tuple, scoped by verified environment, links the wallet and its recovery token, balance and expiry. Lifetime issuance totals limit promotional exposure.
- **Classification and retention:** This stable app/account fingerprint is pseudonymous personal data. Hashing does not anonymize it. Balance expiry does not delete the entitlement; it remains to prevent repeat claims, with no automatic deletion. Deletion requests need a policy because removing the record permits another grant.
- **Basis and release review:** Proposed bases are contract for delivery/recovery and legitimate interest for duplicate-claim prevention. Confirm these, the public notice, retention and rights handling before distributing an inspecting client, including TestFlight. Inspection sends proof even with zero caps; claiming and AI-sharing consent remain separate.

See the [starter-credit runbook](../runbooks/starter-credits.md) for operational controls.

## Early access signup

| Item | Handling |
|---|---|
| Collection | Hosted Tally form; email address and optional, unchecked newsletter choice |
| Beta administration | Legitimate interest (Art. 6(1)(f)): keep track of beta requests. Limited to email and signup choice; no profiling. People can object or request deletion |
| Product news | Separate consent (Art. 6(1)(a)); access is available without newsletter consent |
| Retention | Delete beta-only submissions and exports when the public beta ends, or earlier on request. Keep newsletter contacts and consent records until unsubscribe |
| Deletion owner | Eigin account owner deletes Tally responses and exports, including on unsubscribe; no automated deletion is configured in this repository |
| Processor | Tally, Belgium; form responses stored in Europe. Owner confirmed review/acceptance of its DPA on 2026-10-28 |
| Provider deletion | Tally documents backup deletion within 90 days after form-data deletion |
| Rights | Requests to hello@eigin.ai; identify signup records by email |
| Launch check | Link the published privacy notice from the hosted form; verify access without newsletter consent. Form configuration is managed outside this repository |

Source: [Tally GDPR documentation](https://tally.so/help/gdpr).
The assessment tables below concern the Relay; signup processing is recorded above and in the annexes.

## Principles (Art. 5)

| Principle | Verdict | Evidence |
|---|---|---|
| Lawfulness, fairness, transparency | Pending human review | Bases above. Privacy policy names the controller, the providers, and the rights |
| Purpose limitation | Met | Each flow serves the request that triggered it. No secondary use, analytics, profiling, or training ([relay](../relay.md)) |
| Data minimisation | Met | The Relay parses only `model` and `stream` from a prompt and reads only token usage from a response. Starter recovery uses a minimal pseudonymous app/account entitlement; raw identity proofs are not retained |
| Accuracy | N/A | The Relay holds no facts about a person to keep accurate |
| Storage limitation | Pending human review | Content is not stored. Purchased wallets persist because purchased credits do not expire. Starter-entitlement retention requires the launch review described above |
| Integrity and confidentiality | Met | TLS, encryption at rest, secret handling, scanning, and access control are assessed in [CASA](./casa.md) |
| Accountability | Met | This document, the CASA assessment, and Terraform-declared infrastructure |

## Obligations

| Requirement | Verdict | Evidence |
|---|---|---|
| Information to data subjects (Art. 13) | Pending human review | [Privacy policy](https://www.eigin.ai/privacy/) covers controller, purposes, bases, recipients, retention, rights, and the supervisory authority |
| Data subject rights (Art. 15 to 22) | Pending human review | Wallet tokens and Apple-backed entitlement recovery address pseudonymous records. Confirm request verification and deletion handling for retained starter entitlements before client distribution |
| Data protection by design and default (Art. 25) | Pending human review | Local-first architecture, no accounts, purchase-hash wallets, unread forwarding, zero retention ([philosophy](../philosophy.md), [CASA Annex A](./casa.md#annex-a-user-data)) |
| Processors (Art. 28) | Met | See [Annex B](#annex-b-processors). Each processor is bound by a DPA |
| Records of processing (Art. 30) | Met | [Annex A](#annex-a-records-of-processing) is the record |
| Security (Art. 32) | Met | [CASA](./casa.md) sections 4 to 6 |
| Breach notification (Art. 33, 34) | Met | [Data breach runbook](../runbooks/data-breach.md). Detection via [infra alerts](../runbooks/infra-alerts.md) and [security disclosure](https://code.eigin.ai/dev/eigin/-/blob/main/SECURITY.md) |
| Impact assessment (Art. 35) | Not required | Screening: no systematic monitoring, no profiling, no large-scale special-category processing, no new technology applied to persons. Prompts are transient and unread. Revisit if the Relay starts to retain or analyse content |
| Data protection officer (Art. 37) | Not required | No public authority, no large-scale monitoring or special-category processing as a core activity |
| EU representative (Art. 27) | N/A | Established in Denmark |
| International transfers (Art. 44 to 49) | Met | Hosting and inference providers are in the EU. The search provider is in the EU. Some queries may fall through to its fallback source — not covered by the provider's privacy policy or DPA; their FAQ states no retention there. Agent-supplied queries may carry personal data the user didn't intend, so this path is treated as needing vendor confirmation. Apple acts as an independent controller for purchases |
| Children (Art. 8) | N/A | The App is for adults. The basis is contract, not consent |

## Annex A: Records of processing

Record kept under Art. 30(1). Controller: Eigin ApS, CVR 46428765, Denmark, hello@eigin.ai. No DPO.

| Activity | Categories of data subjects | Categories of data | Recipients | Transfers | Erasure | Security |
|---|---|---|---|---|---|---|
| Inference proxy | Relay users | Conversation content, IP address | Hosted inference providers (EU) | None | Immediate; not stored | [CASA](./casa.md) |
| Web search proxy | Relay users | Search query, IP address | Search provider (EU) | None | Immediate; not stored | [CASA](./casa.md) |
| Credit wallets | Purchasers and grant recipients | Purchase or grant hash, token digest, balance | Hosting provider (EU) | None | Wallet on request; bookkeeping per Danish law | [CASA](./casa.md) |
| Model asset mirror | App users downloading a local model | IP address | Hosting provider (EU) | None | Platform log retention | [CASA](./casa.md) |
| Service operations | Relay users | Wallet ID, error text, IP address in platform logs | Hosting provider (EU) | None | Platform log retention | [CASA](./casa.md) |
| Early access signup | Prospective beta testers | Email, newsletter choice | Tally | Provider DPA governs subprocessors and transfers | Beta-only records at beta end; newsletter records on unsubscribe; backups within 90 days after deletion | Tally documents encryption in transit and at rest; account owner manages access |
| Contributor agreements | Contributors to the source code | GitLab user ID and username, agreement version, date, sign comment. For entities, the signed agreement and covered accounts | None | None | Kept while the contribution is distributed, as proof of the license (Art. 17(3)(e)) | Private GitLab project, maintainers only |
| Contributor portal | Individual call participants and reviewers | GitLab identity, contact and credit emails, private spec revisions, CLA signing and terms acceptance evidence, reviewer decisions, call-email content, audience snapshots (including superseded previews), test destinations, send outcomes and provider IDs | Eigin reviewer; Scaleway (EU); selected and runner-up work and attribution only on explicit publication | EU hosting; published results available worldwide | Withdrawal and deletion requests via contribute@eigin.ai; attribution and necessary legal records may be retained. Database backups expire after seven days. Review at call closure and after selection, payment or withdrawal. Erase unpublished submissions, private revisions, contact details and email records (including superseded previews and tests) once no longer needed to administer the call or resolve an active claim; retain only necessary legal evidence | Authenticated author access, reviewer ID allowlist, scoped database credentials and TLS |

## Annex B: Processors

| Processor | Role | Location | Terms |
|---|---|---|---|
| Tally | Hosted early access form | Belgium; form storage in Europe | [DPA](https://tally.so/help/data-processing-agreement), owner acceptance confirmed 2026-10-28 |
| Scaleway | Hosting: containers, database, object storage, logs; transactional call-email delivery | EU | [DPA](https://www.scaleway.com/en/contracts/) |
| EUrouter and eligible model hosts | Hosted inference | Europe | Zero retention and no training required; verify terms for eligible hosts |
| Mistral | Hosted inference | France | [DPA](https://legal.mistral.ai/terms/data-processing-addendum), zero data retention |
| Corti | Hosted inference | Denmark | [Terms](https://www.corti.ai/legal/terms-and-conditions), DPA via [trust center](https://app.drata.com/trust/9cc6d701-0c38-11ee-865f-029d78a187d9), zero data retention |
| Staan | Web search | France | [Privacy policy](https://staan.ai/privacy-policy). Zero data retention requested, not yet confirmed; DPO at dpo@qwant.com |

Apple is not a processor. It sells the credit pack as an independent controller and sends the Relay only a signed transaction and refund notifications.
