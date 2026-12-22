import EiginSDK
import Foundation

/// Abstraction over chat completion streaming, allowing real and fake implementations.
protocol ChatService: Sendable {
    func authorize(baseURL: String, providerID: UUID, model: String) async throws
    func providerPreparation(
        _ request: ProviderSessionInput,
        profile: ModelProfile?,
        errors: RequestHostErrors
    ) -> EiginSDK.Experimental.Inference.PrepareProvider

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
    func authorize(baseURL: String, providerID: UUID, model: String) async throws {}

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

/// Supplies user consent and provider configuration for SDK sessions.
///
/// Nothing is sent to a cloud provider the user has not allowed: every request,
/// foreground or background, is refused here until they have.
struct DefaultChatService: ChatService {
    let sessions: ProviderSessions
    let consentStore: any AIConsentStore

    func chatCompletionStream(
        baseURL: String,
        providerID: UUID,
        messages: [ChatMessage],
        model: String
    ) async throws -> AsyncThrowingStream<String, Error> {
        let session = try await open(
            .init(
                baseURL: baseURL,
                providerID: providerID,
                messages: messages,
                tools: nil,
                cacheKey: nil,
                inlineToolRunner: nil,
                textOnly: true
            ),
            model: model,
            reasoningEffort: nil
        )
        return AsyncThrowingStream(unfolding: {
            while let event = try await session.next() {
                if case .contentDelta(let delta) = event { return delta }
            }
            return nil
        })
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
        try await open(
            .init(
                baseURL: baseURL,
                providerID: providerID,
                messages: messages,
                tools: tools,
                cacheKey: cacheKey,
                inlineToolRunner: inlineToolRunner,
                textOnly: false
            ),
            model: model,
            reasoningEffort: reasoningEffort
        )
    }
}
