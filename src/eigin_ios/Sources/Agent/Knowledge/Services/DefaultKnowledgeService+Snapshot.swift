import EiginSDK
import Foundation
import SwiftData

extension DefaultKnowledgeService {
    /// Publishes graph and memory metadata under the same authorization transaction.
    @concurrent
    func authorizedSnapshot(
        spaceID: UUID?, agentID: UUID?, refreshAuthorization: Bool
    ) async throws -> EiginSDK.Experimental.Knowledge.AuthorizedSnapshot? {
        try withTransaction {
            if refreshAuthorization {
                try rebuild(spaceID: spaceID, agentID: agentID, accessPolicy: currentPolicy(
                    spaceID: spaceID, limiting: activeAccessPolicy
                ))
            } else {
                try ensureBuilt(spaceID: spaceID, agentID: agentID)
            }
            let sources = try allVisibleSources(spaceID: spaceID, agentID: agentID)
            let chats = try linkedChats(for: sources).filter { _, chat in
                guard chat.agentID == agentID else { return false }
                if let spaceID { return chat.spaceID == spaceID }
                return activeAccessPolicy?.canAccess(itemSpaceID: chat.spaceID) == true
            }
            let metadata = sources.map { source in
                EiginSDK.Experimental.Knowledge.SnapshotMetadata(
                    qualifiedId: entityKey(for: source.path),
                    memory: .init(
                        sourceId: source.id.uuidString, embedding: source.embedding ?? [],
                        accessCount: source.accessCount,
                        lastAccessedAt: source.lastAccessedAt?.timeIntervalSince1970,
                        importance: source.importance, expired: source.expired,
                        chatId: source.chatID.flatMap { chats[$0]?.id.uuidString }
                    )
                )
            }
            let revision = sources.map { "\($0.id.uuidString):\($0.expired)" }.sorted()
                .joined(separator: "|")
            return try .init(
                workspace: session,
                metadata: metadata,
                scope: EiginSDK.Experimental.Knowledge.snapshotScopeKey(
                    agentID: agentID?.uuidString,
                    spaceID: spaceID?.uuidString
                ),
                accessRevision: revision
            )
        }
    }
}
