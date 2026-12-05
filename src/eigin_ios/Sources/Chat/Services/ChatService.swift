import EiginSDK
import Foundation

/// Abstraction over chat completion streaming, allowing real and fake implementations.
protocol ChatService: Sendable {
    func inferenceSession(
        baseURL: String, providerID: UUID, messages: [ChatMessage], model: String,
        tools: [ToolDefinition]?, cacheKey: String?, inlineToolRunner: InlineToolRunner?,
        reasoningEffort: ReasoningEffort?
    ) async throws -> EiginSDK.Experimental.Inference.RequestSession

    func chatCompletionStream(
        baseURL: String,
        providerID: UUID,
        messages: [ChatMessage],
        model: String
    ) async throws -> AsyncThrowingStream<String, Error>

    func chatCompletionEventStream(
        baseURL: String,
        providerID: UUID,
        messages: [ChatMessage],
        model: String,
        tools: [ToolDefinition]?,
        cacheKey: String?
    ) async throws -> AsyncThrowingStream<ChatStreamEvent, Error>

    /// Variant for local models: passes an ``InlineToolRunner`` so the
    /// runtime can execute tools mid-stream without the chat loop needing
    /// any provider-specific branching. Cloud implementations forward to the
    /// standard method and ignore the runner.
    func chatCompletionEventStream(
        baseURL: String,
        providerID: UUID,
        messages: [ChatMessage],
        model: String,
        tools: [ToolDefinition]?,
        cacheKey: String?,
        inlineToolRunner: InlineToolRunner?
    ) async throws -> AsyncThrowingStream<ChatStreamEvent, Error>
    func chatCompletionEventStream(
        baseURL: String, providerID: UUID, messages: [ChatMessage], model: String,
        tools: [ToolDefinition]?, cacheKey: String?, inlineToolRunner: InlineToolRunner?,
        reasoningEffort: ReasoningEffort?
    ) async throws -> AsyncThrowingStream<ChatStreamEvent, Error>
}

extension ChatService {
    func inferenceSession(
        baseURL: String, providerID: UUID, messages: [ChatMessage], model: String,
        tools: [ToolDefinition]?, cacheKey: String?, inlineToolRunner: InlineToolRunner?,
        reasoningEffort: ReasoningEffort?
    ) async throws -> EiginSDK.Experimental.Inference.RequestSession {
        let stream = try await chatCompletionEventStream(
            baseURL: baseURL,
            providerID: providerID,
            messages: messages,
            model: model,
            tools: tools,
            cacheKey: cacheKey,
            inlineToolRunner: inlineToolRunner,
            reasoningEffort: reasoningEffort
        )
        let cursor = RequestEventCursor(stream)
        return .init(next: { try await cursor.next() }, cancel: { cursor.cancel() })
    }

    func chatCompletionEventStream(
        baseURL: String, providerID: UUID, messages: [ChatMessage], model: String,
        tools: [ToolDefinition]?, cacheKey: String?, inlineToolRunner: InlineToolRunner?,
        reasoningEffort _: ReasoningEffort?
    ) async throws -> AsyncThrowingStream<ChatStreamEvent, Error> {
        try await chatCompletionEventStream(
            baseURL: baseURL, providerID: providerID, messages: messages, model: model,
            tools: tools, cacheKey: cacheKey, inlineToolRunner: inlineToolRunner
        )
    }

    /// Default implementation: ignores the runner and forwards to the
    /// standard method. Cloud providers adopt this automatically.
    func chatCompletionEventStream(
        baseURL: String,
        providerID: UUID,
        messages: [ChatMessage],
        model: String,
        tools: [ToolDefinition]?,
        cacheKey: String?,
        inlineToolRunner _: InlineToolRunner?
    ) async throws -> AsyncThrowingStream<ChatStreamEvent, Error> {
        try await chatCompletionEventStream(
            baseURL: baseURL,
            providerID: providerID,
            messages: messages,
            model: model,
            tools: tools,
            cacheKey: cacheKey
        )
    }
}

/// Implementation that uses ``LLMClientFactory`` to pick the right client for each provider.
///
/// Nothing is sent to a cloud provider the user has not allowed: every request,
/// foreground or background, is refused here until they have.
struct DefaultChatService: ChatService {
    let keychainService: KeychainService
    let providerCredentialResolver: any ProviderCredentialResolving
    let consentStore: any AIConsentStore

    func chatCompletionStream(
        baseURL: String,
        providerID: UUID,
        messages: [ChatMessage],
        model: String
    ) async throws -> AsyncThrowingStream<String, Error> {
        guard !consentStore.needsConsent(baseURL: baseURL) else {
            throw AIConsentError.notAllowed
        }
        if ProviderPreset.isRelay(baseURL) { try await ModelProfile.validate(
            providerID: providerID,
            model: model
        ) }
        guard let apiKey = await ProviderCredentials.apiToken(
            baseURL: baseURL,
            providerID: providerID,
            keychain: keychainService,
            credentialStores: providerCredentialResolver
        ) else {
            AppLogger.error(
                "API key not found for provider \(public: providerID)",
                category: .chat
            )
            throw ChatServiceError.apiKeyNotFound
        }
        let client = LLMClientFactory.client(
            baseURL: baseURL,
            apiToken: apiKey,
            providerID: providerID
        )
        return try await withRetry {
            try await client.chatCompletionStream(messages: messages, model: model)
        }
    }

    func chatCompletionEventStream(
        baseURL: String,
        providerID: UUID,
        messages: [ChatMessage],
        model: String,
        tools: [ToolDefinition]?,
        cacheKey: String?
    ) async throws -> AsyncThrowingStream<ChatStreamEvent, Error> {
        try await chatCompletionEventStream(
            baseURL: baseURL,
            providerID: providerID,
            messages: messages,
            model: model,
            tools: tools,
            cacheKey: cacheKey,
            inlineToolRunner: nil
        )
    }

    func chatCompletionEventStream(
        baseURL: String,
        providerID: UUID,
        messages: [ChatMessage],
        model: String,
        tools: [ToolDefinition]?,
        cacheKey: String?,
        inlineToolRunner: InlineToolRunner?
    ) async throws -> AsyncThrowingStream<ChatStreamEvent, Error> {
        try await chatCompletionEventStream(
            baseURL: baseURL, providerID: providerID, messages: messages, model: model,
            tools: tools, cacheKey: cacheKey, inlineToolRunner: inlineToolRunner,
            reasoningEffort: nil
        )
    }

    func chatCompletionEventStream(
        baseURL: String,
        providerID: UUID,
        messages: [ChatMessage],
        model: String,
        tools: [ToolDefinition]?,
        cacheKey: String?,
        inlineToolRunner: InlineToolRunner?,
        reasoningEffort: ReasoningEffort?
    ) async throws -> AsyncThrowingStream<ChatStreamEvent, Error> {
        try await InferenceSDKStream.events(inferenceSession(
            baseURL: baseURL,
            providerID: providerID,
            messages: messages,
            model: model,
            tools: tools,
            cacheKey: cacheKey,
            inlineToolRunner: inlineToolRunner,
            reasoningEffort: reasoningEffort
        ))
    }

    func inferenceSession(
        baseURL: String, providerID: UUID, messages: [ChatMessage], model: String,
        tools: [ToolDefinition]?, cacheKey: String?, inlineToolRunner: InlineToolRunner?,
        reasoningEffort: ReasoningEffort?
    ) async throws -> EiginSDK.Experimental.Inference.RequestSession {
        guard !consentStore.needsConsent(baseURL: baseURL) else {
            throw AIConsentError.notAllowed
        }
        if ProviderPreset.isRelay(baseURL) { try await ModelProfile.validate(
            providerID: providerID,
            model: model
        ) }
        guard let apiKey = await ProviderCredentials.apiToken(
            baseURL: baseURL,
            providerID: providerID,
            keychain: keychainService,
            credentialStores: providerCredentialResolver
        ) else {
            AppLogger.error(
                "API key not found for provider \(public: providerID)",
                category: .chat
            )
            throw ChatServiceError.apiKeyNotFound
        }
        let client = LLMClientFactory.client(
            baseURL: baseURL,
            apiToken: apiKey,
            providerID: providerID
        )
        return try await withRetry {
            try await client.inferenceSession(
                messages: messages,
                model: model,
                tools: tools,
                cacheKey: cacheKey,
                inlineToolRunner: inlineToolRunner,
                reasoningEffort: reasoningEffort
            )
        }
    }
}

// MARK: - Retry

private func isRetryable(_ error: Error) -> Bool {
    switch error {
    case let clientError as OpenAICompatibleClientError:
        guard case .httpError(let code, _) = clientError else { return false }
        return code == 429 || (500 ... 599).contains(code)
    case let responsesError as ResponsesAPIError:
        return responsesError.isRetryable
    case let urlError as URLError:
        return [.timedOut, .networkConnectionLost].contains(urlError.code)
    default:
        return false
    }
}

/// Retries the connection phase of a stream factory on transient errors.
///
/// Only the `makeStream` call (which establishes the HTTP connection) is retried.
/// Once a stream is returned, any errors during SSE parsing are not retried.
func withRetry<T: Sendable>(
    maxAttempts: Int = 3,
    makeStream: @escaping @Sendable () async throws -> T
) async throws -> T {
    for attempt in 1 ... maxAttempts {
        do {
            return try await makeStream()
        } catch {
            if isRetryable(error), attempt < maxAttempts {
                let delay = UInt64(pow(2.0, Double(attempt - 1)))
                AppLogger.warning(
                    "Retryable error (attempt \(public: attempt)/\(public: maxAttempts)): \(private: error.localizedDescription). Retrying in \(public: delay)s…",
                    category: .network
                )
                try await Task.sleep(for: .seconds(delay))
                continue
            }
            throw error
        }
    }
    fatalError("unreachable")
}
