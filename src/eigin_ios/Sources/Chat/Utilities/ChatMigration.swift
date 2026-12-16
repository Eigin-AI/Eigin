import Foundation
import SwiftData

/// Moves records owned by a chat together. Only a direct user action may leave a private space.
@MainActor
enum ChatMigration {
    enum MoveError: Error { case unauthorized }

    private static func authorize(
        _ chat: Chat,
        destination: UUID?,
        userInitiated: Bool,
        context: ModelContext
    ) throws {
        let spaces = try context.fetch(FetchDescriptor<Space>())
            .filter { $0.agentID == chat.agentID }
        if let destination, !spaces.contains(where: { $0.id == destination }) {
            throw MoveError.unauthorized
        }
        if let origin = chat.spaceID, !userInitiated,
           !spaces.contains(where: { $0.id == origin && !$0.isPrivate })
        {
            throw MoveError.unauthorized
        }
    }

    /// Scheduled deliveries and unfinished conversations depend on their original scope.
    private static func checkInitiatives(
        chatID: UUID,
        intents: [Intent],
        context: ModelContext
    ) throws {
        let ids = Set(intents.map(\.id))
        let pending = try context.fetch(FetchDescriptor<InitiativeOccurrence>(
            predicate: #Predicate { $0.completedAt == nil }
        ))
        guard !pending.contains(where: {
            $0.chatID == chatID || !ids.isDisjoint(with: $0.intentIDs)
        }) else { throw MoveError.unauthorized }
        guard !ids.isEmpty else { return }
        let active = try context.fetch(FetchDescriptor<IntentInitiative>(
            predicate: #Predicate { $0.enabled }
        ))
        guard !active.contains(where: { ids.contains($0.intentID) }) else {
            throw MoveError.unauthorized
        }
    }

    private struct Records {
        let chat: Chat
        let sources: [FirmSource]
        let intents: [Intent]
        let requests: [AgentInitiativeRequest]

        init(chat: Chat, context: ModelContext) throws {
            self.chat = chat
            let id = chat.id
            let origin = chat.spaceID
            sources = try context.fetch(FetchDescriptor<FirmSource>(
                predicate: #Predicate { $0.chatID == id }
            )).filter { $0.spaceID == origin && ($0.agentID == nil || $0.agentID == chat.agentID) }
            intents = try context.fetch(FetchDescriptor<Intent>(
                predicate: #Predicate { $0.chatID == id }
            )).filter { $0.spaceID == origin && $0.agentID == chat.agentID }
            requests = try context.fetch(FetchDescriptor<AgentInitiativeRequest>(
                predicate: #Predicate { $0.chatID == id }
            )).filter { $0.spaceID == origin && $0.agentID == chat.agentID }
        }

        func assign(_ spaceID: UUID?) {
            chat.spaceID = spaceID
            for source in sources {
                source.spaceID = spaceID
            }
            for intent in intents {
                intent.spaceID = spaceID
            }
            for request in requests {
                request.spaceID = spaceID
            }
        }
    }

    static func moveChat(
        _ chat: Chat, toSpaceID destination: UUID?, context: ModelContext,
        userInitiated: Bool = false
    ) throws {
        let origin = chat.spaceID
        guard destination != origin else { return }
        try authorize(
            chat,
            destination: destination,
            userInitiated: userInitiated,
            context: context
        )
        let records = try Records(chat: chat, context: context)
        try checkInitiatives(chatID: chat.id, intents: records.intents, context: context)
        let updatedAt = chat.updatedAt
        records.assign(destination)
        chat.updatedAt = .now
        do {
            try context.save()
            DefaultKnowledgeService.migrationRevision.withLock { $0 &+= 1 }
        } catch {
            records.assign(origin)
            chat.updatedAt = updatedAt
            throw error
        }
    }
}
