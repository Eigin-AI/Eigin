## [1.1.0] - 2026-12-14

Includes SDK **0.2.0**.

### Features

- Where available, eligible new users can claim starter credits during setup and see when they expire.
- *(sdk)* Shared OAuth sign-in with PKCE and preparation of tool results for prompt-injection screening. The SDK does not yet detect prompt injection.
- *(website)* Updated pricing information and examples of proactive assistance.

### Bug Fixes

- Chat now asks before opening a link.
- Live calls recover more reliably when starting and work better with car audio.
- You can now sign in to custom MCP servers that require an HTTPS redirect. If you registered your own client, add `https://auth.eigin.ai/callback/` as a redirect URI before signing in again.
- Removed retired Anthropic models from the model list.
- *(relay)* Improved security checks for client keys.

### Breaking Changes

- *(sdk)* Rust: update `ChatTurnHost::execute` to accept `completion: ToolCompletion` after `call` and return `BoxFuture<'_, ToolExecution>` instead of `BoxFuture<'_, LocalToolResult>`. Include the screening policy of the tool that ran.

## [1.0.0] - 2026-12-11

First public App Store release. Includes SDK **0.1.0**.

### Features

- Memory consolidation and maintenance.
- Conversation history search and context paging.
- Semantic skill discovery and activation.
- App Intents, Shortcuts, and Quick Actions widget.
- Private-space chats hidden from the default list.
- ChatGPT subscription and Infercom sign-in.
- Background reflections, scheduled follow-ups, and due initiatives in For You.
- Apple Watch companion with fresh daily conversations.
- Notion, Basecamp, Pleo, and Dinero MCP presets.
- Read PDF email attachments.
- Context-aware model selection and verified European inference routes.
- Clearer onboarding, connections, and cloud AI consent.
- *(sdk)* Shared agent execution, tool calls, and recovery.
- *(sdk)* Model catalog, routing, and cloud/local inference support.
- *(sdk)* Knowledge processing, context management, and system hints.
- *(sdk)* Host-native tools and privacy-aware diagnostics.
- *(sdk)* Apple bindings and experimental browser bindings.
- *(website)* Bilingual website, News, RSS, and contributor portal.
- *(relay)* Inference-cost reservations and token-encryption key rotation.

### Bug Fixes

- Better email folder discovery and search.
- Clearer voice, faster chat, and better recovery from interruptions.
- Credit recovery after interrupted purchases or reinstalls.
- *(relay)* Rate limits, security headers, and Apple notification freshness checks.

## [0.16.0] - 2026-08-13

### Features

- Pi coding agent workflow
- Integrations framework + Gmail integration
- Workflow pipelines (Feature/Bug/Prototype) for the eigin pi extension
- Pi session observability (auto-naming, trimmed title, idle bell)
- Guardrails via @aliou/pi-guardrails
- Add Microsoft email integration
- Choose active provider per capability
- Migrate MCP servers onto activatable-catalog gating
- Add IMAP email integration
- Aula integration
- Update model catalog with relay-hosted and newly released models
- Browse integrations by category
- Automatic model selection
- Vendor markdown rendering pipeline
- Collaborative plan review, GitLab MR review; retire Plannotator
- Auto-activate bundled skills from trigger keywords
- Add agent release helper

### Bug Fixes

- Vendor LiteRT-LM as a local Swift package
- Add pi MR changes that were missed
- Give propose_stage awareness of the active workflow's stages
- Update icon for Aula
- Constrain collapsed user message tap target to visible bounds
- Rotate initiative intents and stop notifications from collapsing
- Speak a farewell and hang up gracefully on non-recoverable live call errors
- Squash three build warnings
- Token-first Aula sessions, drop the web-session anchor
- Debug symbols for LiteRT-LM breaking sequential tests
- Scope CLiteRTLM dSYM generation to Release builds

### Documentation

- Add build from source notes
- Tidy and restructure technical docs
- Update contributor docs
## [0.15.0] - 2026-07-04

### Features

- *(relay)* Inference proxy with credit ledger
- Eigin relay inference with IAP credits
- Rebalance known model catalog
- *(relay)* Accept Apple Sandbox IAP in production under a credit budget
- *(relay)* Accept an optional secondary API key (safe key rotation)
- Conversational onboarding flow
- *(relay)* Multi-provider routing, canonical model IDs, and alias support
- Explicit prompt caching with a generic cache key
- Refreshable model catalog
- Agent behavioural guidelines and brand voice guide
- Redesign live call screen and improve speech pipeline
- Retry last user message in chat
- Seasonal system hints for Denmark
- LiteRT LM local Gemma
- Planning skill and flow mechanism
- Vision support
- Cooking skill
- Branded icebreaker prompts
- Recommendations skill
- Bundle knowledge as an external Firm workspace

### Bug Fixes

- Bump Apple IAP product version
- *(ios)* Add OAuth state validation for provider flows
- *(relay)* Use the same canonical ID for mistral 3.5 as known model catalog
- Improve chat streaming performance
- Pagination aware chat pinning
- Make app header safe-area aware across orientations
- Run background prompts for relay and on-device providers
- Don't strip apostrophes in spoken text
- Consistent primary agent resolution
- Generate debug symbols for LiteRT and bump build version
- Hide icebreaker pills on agent-initiated and loading chats

### Refactor

- Migrate system prompts to Jinja templates
- Centralise hint, skill, and title prompts as templates

### Styling

- Improve code block look and feel: Fira Code, card container, syntax theme
- Switch design component
- Spaces screens designs and card surface component
- Segmented control component
- Disclosure component
- Polish Agent tab layout and information hierarchy
- Polish Settings tab layout and information hierarchy
## [0.14.0] - 2026-06-12

### Features

- Button component system (UI Kit v0.3)
- Chat input bar component (UI Kit v0.3)
- In-app feedback sheet
- Rebalance model preference list to prioritise reliable Western models
- Replace Scaleway/OVHcloud with Berget and Infercom
- Agent option cards
- Friendlier error cards and detail sheet
- Request notification permission and hint when initiative is reactive
- Apple Maps integration for agent spatial awareness
- Rework food skill into broader health skill
- Permanent intents with tasks, events, and schedules
- Word-level stream throttling for chat

### Bug Fixes

- Onboarding polish, error handling, and background download notifications
- Revert FluidAudio TTS to last known working state
- Add startup audio buffering and align TTS thread priorities
- Constrain get_reminders with default ±28 day window and fix include_completed+date range bug (#41)
- Rename knowledge tool "fields" → "data" and improve error feedback (#43)
- Local model in provider list shows status instead of generic text
- Enable file-based logging by default
- Auto-trigger local model compilation on app foreground (#56)
- Drop download notifications and update onboarding copy
- Eliminate layout pop when streaming text swaps to committed message
- Revert model auto compile as it was causing stability issues
- Ensure app icons don't have transparency channel
- Typo in OAuth callback URL
- Improved local model management
- Eliminate dictation-driven re-render cascade in ChatFeed
- Gate local model on device RAM, consolidate device info service
- Local model badge shows 'not downloaded' when it is
- Prewarm local model on new builds
- Seed user and agent actor knowledge entries on onboarding completion
- Update model catalog (#72)
- Migrate food database client to Search-a-licious API (#76)
- Food log query ignoring date parameter
- Don't show an error card when the user cancels a run
- Surface insufficient-resources error for local model instead of crashing

### Styling

- Design tokens for UI kit v0.3
- Text input component (UI Kit v0.3)
- Bottom sheet component (UI Kit v0.3)
- Generated iconography, navigation header, brand avatar
- Decrease size of message font
- Replace native TabView with custom navigation bar
- Replace toolbar with design-system header, fix line spacing
- OpenType font feature support
- Chat input bar with sheet-based interactions
- Integrate design component messages into chat feed
- Hide deep views and refresh provider flows
- Improve look and feel of asset download sheet
- Update color tokens
- Generate app icon from SVG with light/dark/tinted variants
- Refine onboarding copy to clarify local model as starting point
- Update mdbook style
- Update Eigin logo
- Update docs branding
- Implement AppCard and AppVisualCard UI components
## [0.13.0] - 2026-05-12

### Features

- Migrate Eigin Relay to Scaleway
- Design token system

### Bug Fixes

- Deal with preparation state for dictation
- Show dictation stream view also when preparing
- Anticipate odd MCP configs
- Some translations had "new" status making them fall back to key name
- Incorrect format specifier for space chat count localization
- Empty replies in live call now direct back to listening phase

### Refactor

- Absorb one-off scripts into a tools CLI

### Styling

- Collapse long user messages in chat feed
- Prevent text from floating around when expanding a chat message
