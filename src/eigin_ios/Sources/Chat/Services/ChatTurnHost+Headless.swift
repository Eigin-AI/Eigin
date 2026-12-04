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
        let paging = try conversationID.map { try ContextPagingSession(agent: agent, chatID: $0) }
            ?? ContextPagingSession()
        return await ChatTurnHost(
            request: .init(
                messages: messages, tools: registry.definitions, agent: agent, provider: provider,
                model: model ?? agent.model, cacheKey: conversationID?.uuidString, sentAt: nil,
                routing: routing, conversationID: conversationID, initialInstruction: nil,
                propagatesStreamCancellation: propagatesStreamCancellation
            ), environment: .init(
                paging: paging, routing: Container.shared.modelRouter().inferenceContext(),
                chatService: chatService, executor: registry,
                refreshCatalog: catalogRefresh(agent: agent)
            ), toolExecution: NativeToolExecution(permissionPolicy: permissionPolicy)
        )
    }
}
