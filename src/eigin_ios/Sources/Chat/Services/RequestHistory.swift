import Foundation
import SwiftData

/// Adapts older chats for paging. Legacy summaries and current follow-up briefings
/// share a storage marker, so only a verified opening briefing enters the request.
enum RequestHistory {
    static func messages(
        _ rows: [ChatMessage], chatID: UUID? = nil, agentID: UUID? = nil,
        context: ModelContext? = nil
    ) throws -> [ChatMessage] {
        guard rows.contains(where: \.isCompactionSummary) else { return rows }
        let history = rows.filter { !$0.isCompactionSummary }
        guard let chatID, let agentID, let context,
              let briefing = try openingBriefing(chatID: chatID, agentID: agentID, context: context)
        else { return history }
        return [briefing] + history
    }

    private static func openingBriefing(
        chatID: UUID, agentID: UUID, context: ModelContext
    ) throws -> ChatMessage? {
        // A loaded window may start in the middle of a conversation.
        var opening = FetchDescriptor<Message>(
            predicate: #Predicate { $0.chat?.id == chatID },
            sortBy: [SortDescriptor(\.timestamp)]
        )
        opening.fetchLimit = 3
        let rows = try context.fetch(opening)
        guard rows.count >= 2, rows[0].chat?.agentID == agentID,
              rows[0].timestamp < rows[1].timestamp,
              rows.count == 2 || rows[1].timestamp < rows[2].timestamp,
              let text = briefingText(rows[0], followedBy: rows[1]) else { return nil }
        let links = try context.fetch(FetchDescriptor<AgentInitiativeRequest>(
            predicate: #Predicate { $0.chatID == chatID }
        ))
        // Older chats and debug transfers can lack an initiative request.
        if !links.isEmpty {
            guard links.count == 1, links[0].agentID == agentID, links[0].disposition == "opened",
                  links[0].summary == text else { return nil }
        }
        // Keep user-level authority and page the briefing with its opening assistant reply.
        return ChatMessage(
            role: "user", content: "<follow_up_briefing>\n\(text)\n</follow_up_briefing>",
            localID: rows[0].id.uuidString
        )
    }

    private static func briefingText(_ first: Message, followedBy next: Message) -> String? {
        let prefix = "Summary of earlier conversation:\n\n"
        guard first.role == "system", first.isCompactionSummary,
              first.compactionRetainedMessageCount == nil, first.content.hasPrefix(prefix),
              next.role == "assistant", !next.isCompactionSummary else { return nil }
        let text = String(first.content.dropFirst(prefix.count))
        return text.isEmpty ? nil : text
    }
}
