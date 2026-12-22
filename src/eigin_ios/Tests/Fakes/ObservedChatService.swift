@testable import Eigin
import Foundation
import os

/// Observes model requests while forwarding scripted responses to the real loop.
final class ObservedChatService: ScriptedRequestProviding, @unchecked Sendable {
    let scripted = FakeChatService()
    var observeEffort: (@Sendable (String, ReasoningEffort?) -> Void)?
    private let requestCount = OSAllocatedUnfairLock(initialState: 0)
    private let observe: @MainActor @Sendable (Int, [ChatMessage], [ToolDefinition]) async -> Void

    init(observe: @escaping @MainActor @Sendable (Int, [ChatMessage], [ToolDefinition]) async
        -> Void)
    {
        self.observe = observe
    }

    func chatCompletionEventStream(
        baseURL: String, providerID: UUID, messages: [ChatMessage], model: String,
        tools: [ToolDefinition]?, cacheKey: String?, inlineToolRunner: InlineToolRunner?,
        reasoningEffort: ReasoningEffort?
    ) async throws -> AsyncThrowingStream<ChatStreamEvent, Error> {
        observeEffort?(model, reasoningEffort)
        return try await chatCompletionEventStream(
            baseURL: baseURL, providerID: providerID, messages: messages, model: model,
            tools: tools, cacheKey: cacheKey
        )
    }

    func chatCompletionStream(
        baseURL: String,
        providerID: UUID,
        messages: [ChatMessage],
        model: String
    ) async throws -> AsyncThrowingStream<String, Error> {
        try await scripted.chatCompletionStream(
            baseURL: baseURL,
            providerID: providerID,
            messages: messages,
            model: model
        )
    }

    func chatCompletionEventStream(
        baseURL: String,
        providerID: UUID,
        messages: [ChatMessage],
        model: String,
        tools: [ToolDefinition]?,
        cacheKey: String?
    ) async throws -> AsyncThrowingStream<ChatStreamEvent, Error> {
        let index = requestCount.withLock { count in
            defer { count += 1 }
            return count
        }
        await observe(index, messages, tools ?? [])
        return try await scripted.chatCompletionEventStream(
            baseURL: baseURL, providerID: providerID, messages: messages, model: model,
            tools: tools, cacheKey: cacheKey
        )
    }
}
