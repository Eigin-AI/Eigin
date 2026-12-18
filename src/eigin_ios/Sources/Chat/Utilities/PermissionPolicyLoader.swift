import Foundation
import SwiftData

/// Builds an ``AgentPermissionPolicy`` from persisted grants.
@MainActor
enum PermissionPolicyLoader {
    /// Re-read durable overrides after asynchronous preparation, preserving session grants.
    static func revalidated(
        _ policy: AgentPermissionPolicy,
        for agent: Agent
    ) throws -> AgentPermissionPolicy {
        guard let context = agent.modelContext else { throw CancellationError() }
        return try loadOverrides(for: agent, in: context, chatGrants: policy.chatGrants)
            .prompting(policy.canPromptUser)
    }

    /// Loads the permission policy for an agent in a given chat.
    static func load(
        for agent: Agent,
        chatID: UUID?,
        modelContext: ModelContext
    ) -> AgentPermissionPolicy {
        let resolvedChatID = chatID ?? UUID()
        let chatGrantDescriptor = FetchDescriptor<ChatToolGrant>(
            predicate: #Predicate { $0.chatID == resolvedChatID }
        )
        let chatGrantRows = (try? modelContext.fetch(chatGrantDescriptor)) ?? []
        let chatGrants = Set(chatGrantRows.map(\.key))
        return (try? loadOverrides(for: agent, in: modelContext, chatGrants: chatGrants))
            ?? AgentPermissionPolicy(
                builtInGrants: [:],
                discoveredGrants: [:],
                chatGrants: chatGrants,
                canPromptUser: true,
                fromStore: true
            )
    }

    private static func loadOverrides(
        for agent: Agent,
        in modelContext: ModelContext,
        chatGrants: Set<String>
    ) throws -> AgentPermissionPolicy {
        let agentID = agent.id
        let agentGrantDescriptor = FetchDescriptor<AgentToolGrant>(
            predicate: #Predicate { $0.agentID == agentID }
        )
        let agentGrantRows = try modelContext.fetch(agentGrantDescriptor)

        var builtInGrants: [String: ToolPermissionLevel] = [:]
        var discoveredGrants: [String: ToolPermissionLevel] = [:]
        for row in agentGrantRows {
            if row.kind == .discovered {
                discoveredGrants[row.key] = row.level
            } else {
                builtInGrants[row.key] = row.level
            }
        }

        return AgentPermissionPolicy(
            builtInGrants: builtInGrants,
            discoveredGrants: discoveredGrants,
            chatGrants: chatGrants,
            canPromptUser: true, fromStore: true
        )
    }
}
