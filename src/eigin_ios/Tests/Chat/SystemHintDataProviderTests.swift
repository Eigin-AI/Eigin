@testable import Eigin
import EiginSDK
import Foundation
import SwiftData
import Testing

@Suite("System hint host data")
@MainActor
struct SystemHintDataProviderTests {
    @Test func guidancePreservesStorageKeysAndRejectsStaleUpdates() throws {
        let suite = "system-hint-test-\(UUID().uuidString)"
        let defaults = try #require(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        let agent = UUID()
        let key = "hint_history_\(agent.uuidString)"
        defaults.set(["collect_knowledge": 100.0], forKey: key)
        defaults.set(["collect_knowledge": 2], forKey: "hint_shows_" + key)
        let previous = try #require(SystemHintGuidanceStore.read(agentID: agent, defaults: defaults)
            .first)
        #expect(previous.lastDelivery == Date(timeIntervalSinceReferenceDate: 100)
            .timeIntervalSince1970)
        #expect(previous.showCount == 2)
        let delivery = EiginSDK.Experimental.SystemHints.GuidanceEntry(
            id: previous.id, lastDelivery: previous.lastDelivery + 1, showCount: 3
        )
        #expect(SystemHintGuidanceStore.compareAndSet(
            agentID: agent,
            expected: previous,
            delivery: delivery,
            defaults: defaults
        ))
        #expect(!SystemHintGuidanceStore.compareAndSet(
            agentID: agent,
            expected: previous,
            delivery: delivery,
            defaults: defaults
        ))
        #expect((defaults.dictionary(forKey: key) as? [String: Double])?[previous.id] == 101)
        #expect(SystemHintGuidanceStore.read(agentID: UUID(), defaults: defaults).isEmpty)
    }

    @Test func knowledgeSnapshotKeepsScopeMetadataAndDetectsPublicSpaceRevocation() async throws {
        let container = try ModelContainer(
            for: Schema(SchemaV16.models, version: SchemaV16.versionIdentifier),
            configurations: ModelConfiguration(isStoredInMemoryOnly: true)
        )
        let context = container.mainContext
        let agent = UUID()
        let publicSpace = Space(agentID: agent)
        publicSpace.isPrivate = false
        let privateSpace = Space(agentID: agent)
        privateSpace.isPrivate = true
        context.insert(publicSpace); context.insert(privateSpace)
        func source(_ id: String, space: UUID?, owner: UUID?) -> FirmSource {
            let source = FirmSource(
                path: "knowledge/note/\(id).firm",
                content: "note \(id) { content = \"\(id)\" }",
                spaceID: space,
                agentID: owner
            )
            source.embedding = [1, 0]
            return source
        }
        let publicNote = source("public_hint", space: publicSpace.id, owner: agent)
        context.insert(publicNote)
        context.insert(source("private_hint", space: privateSpace.id, owner: agent))
        context.insert(source("other_agent_hint", space: nil, owner: UUID()))
        try context.save()
        let restricted = DefaultKnowledgeService(
            modelContainer: container,
            initialAccessPolicy: SpaceAccessPolicy(currentSpaceID: nil, publicSpaceIDs: [])
        )
        let restrictedSnapshot = try #require(try await restricted.authorizedSnapshot(
            spaceID: nil, agentID: agent, refreshAuthorization: true
        ))
        #expect(restrictedSnapshot.workspace
            .getEntity(entityType: "note", id: "public_hint") == nil)
        let service = DefaultKnowledgeService(modelContainer: container)
        let snapshot = try #require(try await service.authorizedSnapshot(
            spaceID: nil,
            agentID: agent,
            refreshAuthorization: true
        ))
        #expect(snapshot.workspace.getEntity(entityType: "note", id: "public_hint") != nil)
        #expect(snapshot.workspace.getEntity(entityType: "note", id: "private_hint") == nil)
        #expect(snapshot.workspace.getEntity(entityType: "note", id: "other_agent_hint") == nil)
        let metadata = try #require(snapshot.metadata
            .first { $0.qualifiedId == "note.public_hint" })
        #expect(metadata.memory.sourceId == publicNote.id.uuidString)
        #expect(metadata.memory.embedding == [1, 0])
        publicSpace.isPrivate = true
        try context.save()
        let revoked = try #require(try await service.authorizedSnapshot(
            spaceID: nil,
            agentID: agent,
            refreshAuthorization: true
        ))
        #expect(revoked.accessRevision != snapshot.accessRevision)
        #expect(revoked.workspace.getEntity(entityType: "note", id: "public_hint") == nil)
    }
}
