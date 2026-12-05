import Factory
import Foundation

extension ChatTurnHost {
    /// Prepares app services for a turn without chat presentation.
    static func headless(
        messages: [ChatMessage], registry: ToolRegistry, agent: Agent, provider: Provider,
        chatService: ChatService, permissionPolicy: any ToolPermissionPolicy, model: String? = nil,
        routing: RouteRequest? = nil,
        conversationID: UUID? = nil, propagatesStreamCancellation: Bool = false
    ) async throws -> ChatTurnHost {
        let (initialModel, route) = try await startingRoute(
            agent: agent,
            provider: provider,
            messages: messages,
            model: model,
            routing: routing
        )
        let paging = try conversationID.map { try ContextPagingSession(agent: agent, chatID: $0) }
            ?? ContextPagingSession()
        return await ChatTurnHost(
            request: .init(
                messages: messages, tools: registry.definitions, agent: agent, provider: provider,
                model: initialModel, cacheKey: conversationID?.uuidString, sentAt: nil,
                routing: route, conversationID: conversationID, initialInstruction: nil,
                propagatesStreamCancellation: propagatesStreamCancellation
            ), environment: .init(
                paging: paging, routing: Container.shared.modelRouter().inferenceContext(),
                chatService: chatService, executor: registry,
                refreshCatalog: catalogRefresh(provider: provider)
            ), toolExecution: NativeToolExecution(permissionPolicy: permissionPolicy)
        )
    }
}
