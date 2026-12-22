# Inference

Use [ChatTurn](turn-progression.md) for tool rounds and [model routing](model-routing.md) for model selection. For a single request, open a provider session and read events until the stream ends.

## Managed sessions on Rust and Apple

Share **one handle per protected store** across requests, sign-in and disconnect. The host supplies HTTP, secure storage and Unix time. Return `nil` for missing secrets and throw on storage failures.

```swift
typealias Inference = EiginSDK.Experimental.Inference
let services = try await EiginSDK.initialize(host: .init(
    service: service, secrets: secrets, clock: clock, session: session
))
let provider = Inference.Prepared.cloud(
    services: services, providerId: id, endpoint: .infercom, input: input
)
let request = Inference.RequestServices(prepare: { provider }, validate: authorize)
```

Validate consent before dispatch. The SDK opens each candidate and shares pending refreshes. Use `Prepared.relay` for a wallet source or `Local.prepared(input:)` for native execution.

In Rust, create `host::ProviderSessionServices::new(service, transport, secrets, clock)`. For a signed-in Infercom account:

```rust,ignore
use eigin_sdk::inference::{CloudEndpoint, PreparedProvider};

let provider = PreparedProvider::cloud(services.clone(), id, CloudEndpoint::Infercom, input);
let session = provider.start_session(model, None).await?;
while let Some(event) = session.next().await? {
    consume(event);
}
```

- Connect with `save_api_key` or `save_login`. Include client ID and ID token for ChatGPT only.
- Replace or `disconnect` to cancel work for the old login. `disconnect_infercom` also returns the grant for remote revocation.
- Reconnect on `CredentialsUnavailable`, restore storage access on `SecureStorageUnavailable`, and retry later on `CredentialRefreshUnavailable`.
- Cancel `ProviderSessionOperation` during opening, then the session during streaming.

## Use a provider with explicit credentials

| Platform | OpenAI-compatible | OpenAI Responses | Anthropic | Eigin Relay |
|---|---|---|---|---|
| Apple | `EiginSDK.Experimental.Inference.OpenAICompatible` | `EiginSDK.Experimental.Inference.OpenAIResponses` | `EiginSDK.Experimental.Inference.Anthropic` | `EiginSDK.Experimental.Inference.EiginRelay` |
| Browser | `OpenAICompatible` | `OpenAIResponses` | `Anthropic` | `EiginRelay` |
| Rust | `OpenAiCompatibleProvider` | `OpenAiResponsesProvider` | `AnthropicProvider` | `EiginRelayProvider` |

These APIs are experimental. Supply an endpoint, credentials and input. Read events in order and cancel when the user stops.

For relay, supply the root URL, application key and wallet source. The SDK calls `next_token(excluded)` and `mark_exhausted(token)` to switch wallets. The host persists balances and purchases.

Browser endpoints require CORS. Anthropic also requires `anthropic-dangerous-direct-browser-access: true` in `extraHeaders`. Keep application secrets on a backend. Authenticated Anthropic and deployed relay browser streaming remain unverified.

## Host-provided local models

The host loads models, checks [availability](model-routing.md#offline-fallback) and stops generation on cancellation. Implement `LocalInferenceExecutor` in Rust or wrap a native runtime on Apple:

```swift
let local = Inference.Local { input, tools in
    let session = try await runtime.prepare(input, tools: tools)
    return .init(next: { try await session.nextEvent() }, cancel: { session.cancelGeneration() })
}
let provider = local.prepared(input: input)
```

Emit `finished` before returning `nil`. For inline tools, pass `executeTool` when preparing the provider. Forward calls to the current `ChatTurn` inline handle.

## Performance observations

Cloud streams can emit `Performance` before `Finished`. `time_to_first_token_ms` measures dispatch to first text or tool output, excluding thinking. `tokens_per_second` excludes reasoning and requires provider counts, four useful tokens and a measurable interval.

## Try it

```sh
just run cli experimental inference chat --base-url https://api.openai.com/v1 \
  --api-key-env OPENAI_API_KEY --model YOUR_MODEL --prompt 'Hello'
```

Use `models` without `--model` or `--prompt` to list models. See [provider selection](../providers.md).
