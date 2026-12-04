import Foundation

/// Retains paging state for related turns without a stored conversation ID.
@MainActor
final class ConversationPaging {
    private var ephemeral = ContextPagingSession()
    private var pagingAgentID: UUID?
    private var pagingHistory: Set<String> = []

    func session(
        for messages: [ChatMessage],
        agent: Agent,
        conversationID: UUID?
    ) throws -> ContextPagingSession {
        if let conversationID {
            return try ContextPagingSession(agent: agent, chatID: conversationID)
        }
        let historyIDs = Set(messages.filter { $0.role == "user" }.map(\.localID))
        if pagingAgentID != agent.id || pagingHistory.isDisjoint(with: historyIDs) {
            ephemeral = ContextPagingSession()
        }
        pagingAgentID = agent.id
        pagingHistory = historyIDs
        return ephemeral
    }
}
