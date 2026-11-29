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
                let context = ModelContext(modelContainer)
                let publicSpaces = try context.fetch(FetchDescriptor<Space>(
                    predicate: #Predicate { $0.isPrivate == false }
                ))
                let currentPublic = Set(publicSpaces.map(\.id))
                let allowedPublic = activeAccessPolicy.map {
                    $0.publicSpaceIDs.intersection(currentPublic)
                } ?? currentPublic
                try rebuild(spaceID: spaceID, agentID: agentID, accessPolicy: SpaceAccessPolicy(
                    currentSpaceID: spaceID, publicSpaceIDs: allowedPublic
                ))
            } else {
                try ensureBuilt(spaceID: spaceID, agentID: agentID)
            }
            let sources = try allVisibleSources(spaceID: spaceID, agentID: agentID)
            let metadata = sources.map { source in
                EiginSDK.Experimental.Knowledge.SnapshotMetadata(
                    qualifiedId: entityKey(for: source.path),
                    memory: .init(
                        sourceId: source.id.uuidString, embedding: source.embedding ?? [],
                        accessCount: source.accessCount,
                        lastAccessedAt: source.lastAccessedAt?.timeIntervalSince1970,
                        importance: source.importance, expired: source.expired,
                        chatId: source.chatID?.uuidString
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
