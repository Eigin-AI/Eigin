# Inference providers

Eigin treats inference as a utility. The agent doesn't care which model is on the other end, as long as it can hold a conversation and call tools. All provider communication flows through a single client protocol, with a few implementations covering the landscape, so switching providers is easy. Three kinds sit behind that protocol: the Eigin Relay, third-party cloud providers, and on-device local models.

## Eigin Relay

A built-in provider backed by Eigin's cloud inference proxy. It's the easiest way to connect cloud AI: buy credits with an in-app purchase and start chatting. Behind the scenes it forwards requests to vetted upstream providers. See [Eigin Relay](./relay.md).

## Cloud providers

Third-party providers connect in three ways: a manual API key, an OAuth sign-in that issues you a provider API key (OpenRouter, EUrouter), or a full account sign-in where the app holds refreshable OAuth tokens — a subscription (ChatGPT) or a provider account (Infercom). Built-in presets: OpenAI, Anthropic, Google (AI Studio), Mistral, OpenRouter, EUrouter, Berget, Infercom, Corti. Each preset bundles a base URL, logo, help text, and a link to get an API key where one applies. You can also add a custom provider with any OpenAI-compatible base URL, and every sign-in provider may also accept a manual key.

## Local providers

Inference can run entirely on-device: offline, on your own hardware. The local provider is a built-in preset, picked like any other. Once downloaded, a model stands in for cloud models in normal chats.

## Clients

Rather than a client per provider, Eigin uses a small set:

- **OpenAI-compatible client**: any provider implementing the OpenAI REST API (`/models`, `/chat/completions`). Covers OpenAI, Google, Mistral, OpenRouter, and most others.
- **Eigin Relay client**: connects to [Eigin Relay](./relay.md) using purchased credits.
- **Anthropic client**: a native implementation for the Messages API, which differs enough to warrant its own client (auth headers, content blocks, typed SSE events, system prompt handling).
- **Responses client**: an adapter to the SDK's OpenAI Responses provider, used for the ChatGPT subscription sign-in flow. The credential is a short-lived OAuth access token rather than an API key.
- **Local client**: bridges the agent loop to the on-device model, holding session state per chat.

A factory selects the client from the base URL: the relay URL routes to the relay client, other cloud URLs to OpenAI or Anthropic, and `local://` to the on-device client. Adding an OpenAI-compatible provider is just adding a preset.

## Using providers

The SDK handles communication with OpenAI-compatible providers, OpenAI Responses, and Eigin Relay. See [SDK inference](sdk/inference.md) to use them.

## Provider adapters

Some providers are mostly OpenAI-compatible but have quirks. SDK provider adapters handle these adjustments:

- **Gemini**: sends `stop` as the finish reason even with tool calls present. The adapter checks for pending tool calls on stop and injects Gemini-specific metadata.
- **Mistral**: requires tool call IDs to be alphanumeric and at most 9 characters. The adapter sanitizes them.
- **Anthropic on OpenRouter**: injects a `cache_control` hint so OpenRouter passes prompt caching through.

## Model catalog

A curated list of known models with metadata: display names, context windows, costs, and capabilities (tool calls, reasoning, vision), ranked by fit. The catalog is what routing ranks against, and what the model selector renders.

## Model routing

When **Automatic** model selection is enabled, a router picks which of the provider's models runs each turn. Picking a specific model turns routing off.

The router is asked before a turn is built, since the prompt budget and tool registry are sized from the model that runs. The chat loop sends requirements (like whether the turn needs vision), relaxed progressively until some model fits, and reports back how the turn went. The result is best-effort, not a guarantee.

The router separates eligibility, ranking, and stickiness:

- **Eligibility:** capabilities, enabled models, health, and response-language suitability.
- **Ranking:** reasoning preference, then context-weighted quality, speed, language, and cost. Without quality or speed evidence, catalog order remains the fallback.
- **Stickiness:** keep a healthy model until a new conversation, interaction, or idle reset. Small score improvements do not trigger switching.

Rejected keys, empty wallets, and malformed requests still appear as errors to the user instead.

### Complexity routing

`QueryComplexity` estimates how much reasoning the message needs. Reasoning matches
sort before other candidates; context-weighted ranking orders each group. Adjustable
models can match either reasoning preference.

For models with verified reasoning controls, Auto raises effort from the lowest
supported setting to a model-specific level, keeping the model when eligible.
Mistral Large 4 uses `low` or `medium`, never `high`. On verified Mistral and relay
endpoints, omitted Large 4 effort defaults to `medium`, including pinned and
background requests. Other pinned models use provider defaults.

Thinking replay is supported for selected models, starting with Mistral directly
and through Eigin relay. Mistral strongly recommends preserving reasoning history
for Large 4. Eigin keeps these traces hidden and replays them only to the same
provider configuration, endpoint, and model.

### Step-up rules

- **New chats start conservatively.** Subtract a depth penalty from complexity: 0.35 initially, then 0.2625, 0.175, 0.0875, and zero after four visible response exchanges. Marker-based demand receives the same adjustment. A clearly difficult first request can still step up.
- **Depth follows visible exchanges.** Agent-started chats without a user request start fast. Tool calls and injected briefings do not advance depth; recovery fragments count once. Saved partial replies count because history does not store completion status.
- **Established chats use the ordinary threshold.** A score of 0.35 or two reasoning markers ("step by step", "tænk igennem") steps up. A stepped-up conversation stays there until idle reset, preserving model continuity.
- **Hedges wait for useful output.** Answer content or an actionable tool call wins the race. Metadata, reasoning history, and completion signals alone do not cancel the alternative.
- **Per conversation.** Stickiness anchors on the model *this conversation* last used, so a step-up in one chat never leaks into another. An unknown conversation ID is a fresh start, and an idle session reset restarts a locked conversation on the fast tier — the prompt cache is cold by then anyway.
- **Failover is the safety net.** A complex turn that fails prefers another reasoning model, but cascades to a fast one rather than answer nothing. Model health stays global — a model quarantined in one conversation is quarantined everywhere.

Rejected keys, empty wallets, and malformed requests still appear as errors to the user instead.

### Headless turns

Headless turns, currently used by the watch, have a limited phone background window. Their instructions ask the model to:

- Answer immediately in one or two short, speakable sentences.
- Use at most one necessary tool call, then reply without further exploration.
- Say briefly when it cannot verify information or complete an action.

These are prompt instructions; they do not enforce a tool-call count. Watch turns use the shared router with watch preferences and retain their eligible model within the daily watch conversation. Watch requests launch an available hedge after three seconds without useful output. Call entry uses three seconds, later call turns four; chat retains its existing six-second default and health-based shortening. Explicitly selected models are not hedged across models.

### Offline

On Automatic, with no network and an on-device model downloaded, the turn runs locally. A user-selected cloud model fails in this scenario.

The detour isn't persisted: the agent's provider and model still point at the best cloud model choice, so the next connected turn returns there.

## Extending

- **New OpenAI-compatible provider**: add a preset.
- **Provider with compatible-API quirks**: add a preset and a Rust SDK adapter; cover the wire behavior in SDK tests.
- **Completely different API**: implement the client protocol and add a URL check in the factory.
- **New models or re-ranking**: update the catalog.
