# Contributor portal

## Run locally

1. Start Docker and run `npm ci`.
2. Run `just run web contributor`. It starts PostgreSQL 16 for this checkout, applies migrations, and serves `http://localhost:5176`.

The database container is reused across runs and binds to a Docker-assigned loopback port. `just stop web contributor` stops the website; its database stays available. Removing the Docker container and its volume deletes the local data. Existing databases from earlier setups are left untouched and are not imported automatically.

For sign-in, set `CONTRIBUTORS_GITLAB_CLIENT_ID` and `CONTRIBUTORS_GITLAB_CLIENT_SECRET` in the root `.env`. Register `http://localhost:5176/auth/callback` with the GitLab OAuth app (`read_user`). Set `CONTRIBUTORS_REVIEWER_GITLAB_IDS` to a comma-separated list of numeric IDs from `/account`, then restart.

## Calls

Add `content/calls/<slug>/call.json` and `brief.md`. The slug must match the directory. Set `publicListing: true` to list the call. Use `<!-- foldouts -->` and `<!-- end-foldouts -->` for disclosures; the first heading inside sets the item depth.

The first submission freezes dates, awards, and agreement versions. Each account can save up to 20 versions per call. A public call moves to Previous calls at closure. In `/review`, select two different submissions and confirm the exact revisions. Results remain private until explicitly published in a separate step.

## Verify

- `just test contributor` checks the app and Markdown content.
- `just test contributor postgres` starts and removes a disposable PostgreSQL 16 container with fresh credentials, and runs the database, browser, and production smoke tests. Install Playwright Chromium first (`npx playwright install chromium`).

## Deployment

See the [production deployment and rollback runbook](../../infra/scaleway/modules/contributor/README.md).

Inject `ORIGIN`, `DATABASE_URL`, `GITLAB_CLIENT_ID`, `GITLAB_CLIENT_SECRET`, and optionally `REVIEWER_GITLAB_IDS` through the hosting environment. Apply migrations before serving traffic. Schedule `npm run db:prune-oauth --workspace @eigin/contributors` (e.g. every 10 minutes). Production uses the application limiter with at most one replica and trusts one verified proxy hop. Revisit ingress-wide limiting before adding replicas.

Sign-in uses two HttpOnly, SameSite=Lax cookies (Secure on HTTPS): a ten-minute OAuth browser binding and a seven-day session. Participation terms v1.0 describe privacy and payment handling.

Production lists approved calls, including #443. Real submissions explicitly sign the Individual CLA v1.0 and accept participation terms v1.0. Only configured GitLab reviewer IDs have review access. Rehearsal consent is not a signed CLA. Git publication and payments remain manual. Call emails require a separate reviewer confirmation.

## Call emails

Reviewers can open **Message contributors** on a call, write Markdown, exclude contacts, and prepare a preview. Send a test to your own address and inspect the received email before confirming **Send to N contributors**. Only the latest private submission contact addresses are included, once per distinct address. Publishing results never sends email.

Configure `TEM_PROJECT_ID` and `TEM_SECRET_KEY` on the portal. The key needs permission to send using the checked domain in that project. `TEM_SENDER` defaults to `contribute@eigin.ai`; the API uses `fr-par`. Missing credentials disable sending. Production Terraform looks up the existing `eigin.ai` TEM domain in the configured email project, provisions a dedicated API-send-only key scoped to that project, and injects these settings automatically. See [email provisioning](../../infra/scaleway/modules/contributor/README.md#transactional-email) for external DNS verification and key rotation. Local testing still requires explicitly supplied credentials; never commit them. Run migration `011_call_messages.sql` before deploying this version.

Before first use, confirm the existing `eigin.ai` domain remains checked in Scaleway Transactional Email. No DNS changes are needed while verification remains valid. Preserve the existing inbound MX records and verify that replies reach `contribute@eigin.ai`. Check the account’s sending quota. Test HTML, plain text, links, sender authentication, mobile display, and reply routing in your own inbox before the first contributor mailing.

Keep the reviewer page open while sending. Each request sends one email and saves progress. Closing the page pauses after any in-flight request; reopen it and use **Send remaining emails**. Accepted messages are never submitted again by that announcement. A deliberately new announcement is a new mailing.

A timeout or interrupted request may have been accepted by Scaleway. Such entries show **Needs checking** (abandoned submitting entries become uncertain after two minutes) and cannot be retried in the portal. Check the recipient, subject, and time in Scaleway before deciding any further action. Rejected requests may be retried individually after fixing their cause. The portal reports provider acceptance, not inbox receipt; inspect later bounces and delivery details in Scaleway. Do not copy addresses into logs or mailing-list exports.

`npm run test:messages` runs email tests against the isolated database supplied by `just test contributor postgres`. It uses a fake provider and never sends real email.

### Contact retention and erasure

Review contact and email records at call closure, after payment, and on withdrawal; retain only what is needed to administer the call or resolve an active claim. Cleanup is operator-run. For requests to contribute@eigin.ai:

- Suspend affected sends. Remove the address from both audience snapshots in all messages, including superseded previews, and remove matching delivery/test rows and provider IDs. Review message content and reviewer identities for personal data too.
- Request applicable processor-side erasure from Scaleway. Delivered inbox copies remain with their recipients.
- Allow seven-day database backups to expire and reapply erasures after a restore. Never resume an old send after deleting its duplicate-prevention records.

See the [contributor processing inventory](../../docs/src/compliance/gdpr.md#annex-a-records-of-processing).
