@testable import Eigin
import Foundation
import SwiftData
import Testing

/// Regression tests for #285: rows stored under a raw entity ID (`…_v1`) must
/// update, supersede, and delete cleanly when addressed by the Firm-normalized
/// ID (`…_v_1`), instead of failing with a misleading `EntityAlreadyExists`.
@Suite("Knowledge entity ID storage", .serialized)
@MainActor
struct KnowledgeServiceEntityIDTests {
    // MARK: - Harness

    private func makeService() throws -> DefaultKnowledgeService {
        let container = try ModelContainer(
            for: Schema(SchemaV15.models, version: SchemaV15.versionIdentifier),
            configurations: ModelConfiguration(isStoredInMemoryOnly: true)
        )
        return DefaultKnowledgeService(modelContainer: container)
    }

    private func note(_ id: String, content: String) -> FirmEntity {
        FirmEntity(
            id: "note.\(id)",
            entityType: "note",
            fields: [
                FirmField(name: "content", value: .string(value: content)),
                FirmField(
                    name: "created_at",
                    value: .dateTime(value: LocalDateFormatter.iso8601String(from: .now))
                ),
            ]
        )
    }

    // MARK: - #285: update via normalized ID

    @Test func updateViaNormalizedIDReplacesRawIDRow() async throws {
        let service = try makeService()

        // Created as `…_v1` (raw, as add_knowledge receives it). The graph
        // reports it back as `…_v_1`.
        try await service.addEntity(
            note("eigin_draft_v1", content: "short draft"),
            spaceID: nil, agentID: nil
        )
        #expect(
            try await service.getEntity(
                type: "note", id: "eigin_draft_v_1", spaceID: nil, agentID: nil
            ) != nil
        )

        // Update addressed by the normalized ID, with large content — the
        // exact shape that used to fail with EntityAlreadyExists (#285). The
        // old repro content was ~15KB; 699 lines (~17KB) stays comfortably in
        // that regime, without a trailing newline (the Firm DSL round-trip
        // chomps one).
        let bigContent = String(repeating: "# trust stack narrative\n", count: 699) + "# end"
        try await service.addEntity(
            note("eigin_draft_v_1", content: bigContent),
            spaceID: nil, agentID: nil
        )

        // Exactly one row survived, at the canonical path, holding the new
        // content.
        let matchingRows = try await service.allVisibleSources(spaceID: nil, agentID: nil)
            .filter { $0.path.contains("eigin_draft") }
        let row = try #require(
            matchingRows.count == 1 ? matchingRows[0] : nil,
            "Expected one eigin_draft row, got \(matchingRows.count): \(matchingRows.map(\.path))"
        )
        #expect(row.path == "knowledge/note/eigin_draft_v_1.firm")
        #expect(row.content.contains("trust stack narrative"))

        let updated = try #require(
            try await service.getEntity(
                type: "note",
                id: "eigin_draft_v_1",
                spaceID: nil,
                agentID: nil
            )
        )
        guard case .string(let actualContent)? = updated.fields
            .first(where: { $0.name == "content" })?.value
        else {
            Issue.record("Updated entity has no content field: \(updated.fields.map(\.name))")
            return
        }
        if actualContent != bigContent {
            let firstDiff = zip(actualContent, bigContent).first(where: { $0 != $1 })
            let counts = "\(actualContent.count)/\(bigContent.count)"
            Issue
                .record(
                    "Content round-trip mismatch: counts \(counts), first diff \(String(describing: firstDiff))"
                )
        }
        // The original raw ID still resolves to the updated entity too —
        // lookups are normalization-tolerant in both directions.
        let viaRawID = try #require(
            try await service.getEntity(
                type: "note",
                id: "eigin_draft_v1",
                spaceID: nil,
                agentID: nil
            )
        )
        guard case .string(let rawContent)? = viaRawID.fields
            .first(where: { $0.name == "content" })?.value
        else {
            Issue.record("Entity fetched via raw ID has no content field")
            return
        }
        #expect(rawContent == bigContent)
    }

    @Test func supersedeFlowsThroughNormalizedIDs() async throws {
        let service = try makeService()
        try await service.addEntity(
            note("old_draft_v1", content: "old"), spaceID: nil, agentID: nil
        )
        try await service.addEntity(
            note("old_draft_v2", content: "new"), spaceID: nil, agentID: nil
        )

        // The supersede tool: fetch the new entity (normalized ID), link it to
        // the old, expire the old.
        let replacement = try #require(
            try await service.getEntity(
                type: "note",
                id: "old_draft_v_2",
                spaceID: nil,
                agentID: nil
            )
        )
        try await appendKnowledgeRelation(
            "supersedes", targets: ["note.old_draft_v_1"], on: replacement,
            knowledgeService: service, spaceID: nil, agentID: nil, chatID: nil
        )
        try await service.setExpired(
            type: "note", id: "old_draft_v_1", expired: true, spaceID: nil, agentID: nil
        )

        // One row per entity (no EntityAlreadyExists, no forked duplicates).
        let rows = try await service.allVisibleSources(spaceID: nil, agentID: nil)
            .filter { $0.path.contains("old_draft") }
        #expect(rows.count == 2)

        // The new entry carries the supersedes link; the old is soft-hidden.
        #expect(rows.first { $0.path.contains("old_draft_v_2.firm") }?.expired == false)
        #expect(rows.first { $0.path.contains("old_draft_v_1.firm") }?.expired == true)
        let updated = try await service.getEntity(
            type: "note", id: "old_draft_v_2", spaceID: nil, agentID: nil
        )
        let linkField = try #require(updated?.fields.first { $0.name == "supersedes" })
        #expect(
            linkField.value == .list(items: [.entityReference(entityId: "note.old_draft_v_1")])
        )
    }

    private func scopedMemories(globalChat: Bool = false) throws
        -> (DefaultKnowledgeService, Agent, Space, Chat)
    {
        let service = try makeService()
        let context = service.modelContainer.mainContext
        let agent = Agent(name: "Test", providerID: UUID(), model: "test")
        let space = Space(agentID: agent.id)
        space.isPrivate = true
        let chat = Chat(agentID: agent.id)
        chat.spaceID = globalChat ? nil : space.id
        context.insert(agent)
        context.insert(space)
        context.insert(chat)
        let message = Message(role: "user", content: "confidential transcript")
        message.chat = chat
        context.insert(message)
        try context.save()
        try service.addEntity(
            note("shared", content: "original"),
            spaceID: nil,
            agentID: agent.id, chatID: globalChat ? chat.id : nil
        )
        return (service, agent, space, chat)
    }

    @Test func privateEditCannotPublishContentOrChatLink() async throws {
        let (service, agent, space, chat) = try scopedMemories()
        let context = service.modelContainer.mainContext
        await #expect(throws: KnowledgeServiceError.self) {
            try await service.addEntity(
                note("shared", content: "secret"),
                spaceID: space.id,
                agentID: agent.id,
                chatID: chat.id
            )
        }
        let tool = GetKnowledgeTool(knowledgeService: service, spaceID: nil, agentID: agent.id)
        let call = ToolCall(id: "get", type: "function", function: .init(
            name: "get_knowledge",
            arguments: #"{"type":"note","id":"shared","include_context":true}"#
        ))
        let result = await tool.execute(call, agent: agent)
        #expect(result.content.contains("original"))
        #expect(!result.content.contains("secret"))
        #expect(!result.content.contains("confidential transcript"))
        #expect(!result.content.contains(chat.id.uuidString))

        let row = try #require(context.fetch(FetchDescriptor<FirmSource>()).first)
        #expect(row.chatID == nil)
        row.chatID = chat.id
        try context.save()
        let fresh = DefaultKnowledgeService(modelContainer: service.modelContainer)
        let legacy = GetKnowledgeTool(knowledgeService: fresh, spaceID: nil, agentID: agent.id)
        let hidden = await legacy.execute(call, agent: agent)
        #expect(!hidden.content.contains(chat.id.uuidString))
        #expect(!hidden.content.contains("original"))
        #expect(!hidden.content.contains("confidential transcript"))
    }

    @Test func privateChatCanReadSharedAndEditItsOwnMemory() async throws {
        let (service, agent, space, chat) = try scopedMemories()
        let shared = try await service.getEntity(
            type: "note",
            id: "shared",
            spaceID: space.id,
            agentID: agent.id
        )
        #expect(shared != nil)
        await #expect(throws: KnowledgeServiceError.self) {
            try await service.deleteEntity(
                type: "note",
                id: "shared",
                spaceID: space.id,
                agentID: agent.id
            )
        }
        for content in ["first", "revised"] {
            try await service.addEntity(
                note("local", content: content),
                spaceID: space.id,
                agentID: agent.id,
                chatID: chat.id
            )
        }
        let tool = GetKnowledgeTool(knowledgeService: service, spaceID: space.id, agentID: agent.id)
        let call = ToolCall(id: "get", type: "function", function: .init(
            name: "get_knowledge",
            arguments: #"{"type":"note","id":"local","include_context":true}"#
        ))
        let result = await tool.execute(call, agent: agent)
        #expect(result.content.contains("revised"))
        #expect(result.content.contains("confidential transcript"))
        let outside = try await service.getEntity(
            type: "note",
            id: "local",
            spaceID: nil,
            agentID: agent.id
        )
        #expect(outside == nil)
    }

    @Test func sharedMemoryDoesNotGrantTranscriptAccessAndFollowsChatMove() async throws {
        let (service, agent, space, chat) = try scopedMemories(globalChat: true)
        let context = service.modelContainer.mainContext
        let scoped = GetKnowledgeTool(
            knowledgeService: service,
            spaceID: space.id,
            agentID: agent.id
        )
        let call = ToolCall(id: "get", type: "function", function: .init(
            name: "get_knowledge",
            arguments: #"{"type":"note","id":"shared"}"#
        ))
        let limited = await scoped.execute(call, agent: agent)
        #expect(limited.content.contains("original"))
        #expect(!limited.content.contains(chat.id.uuidString))

        let global = GetKnowledgeTool(knowledgeService: service, spaceID: nil, agentID: agent.id)
        let before = await global.execute(call, agent: agent)
        #expect(before.content.contains(chat.id.uuidString))
        try ChatMigration.moveChat(chat, toSpaceID: space.id, context: context)
        let after = await global.execute(call, agent: agent)
        #expect(after.isError)
        #expect(!after.content.contains("original"))
        let inside = await scoped.execute(call, agent: agent)
        #expect(inside.content.contains(chat.id.uuidString))
    }

    @Test func mixedScopeReconciliationLeavesBothMemoriesUntouched() async throws {
        let (service, agent, space, _) = try scopedMemories()
        let context = service.modelContainer.mainContext
        try await service.addEntity(
            note("local", content: "private"),
            spaceID: space.id,
            agentID: agent.id
        )
        let cases: [(any Tool, String)] = [
            (
                MergeKnowledgeTool(
                    knowledgeService: service,
                    spaceID: space.id,
                    agentID: agent.id,
                    chatID: nil
                ),
                #"{"into":"note.local","from":["note.shared"]}"#
            ),
            (
                SupersedeKnowledgeTool(
                    knowledgeService: service,
                    spaceID: space.id,
                    agentID: agent.id,
                    chatID: nil
                ),
                #"{"new":"note.local","old":"note.shared"}"#
            ),
            (
                ContestKnowledgeTool(
                    knowledgeService: service,
                    spaceID: space.id,
                    agentID: agent.id
                ),
                #"{"ids":["note.local","note.shared"]}"#
            ),
        ]
        let before = try context.fetch(FetchDescriptor<FirmSource>())
        let initial = Dictionary(uniqueKeysWithValues: before.map { ($0.id, $0.content) })
        for (tool, arguments) in cases {
            let call = ToolCall(
                id: "check",
                type: "function",
                function: .init(name: tool.name, arguments: arguments)
            )
            let result = await tool.execute(call, agent: agent)
            #expect(result.isError)
            let rows = try ModelContext(service.modelContainer).fetch(FetchDescriptor<FirmSource>())
            #expect(rows.count == 2)
            #expect(rows
                .allSatisfy { !$0.expired && !$0.contested && initial[$0.id] == $0.content })
        }
    }

    @Test func updateFromPublicSpaceUpdatesGlobalRowInPlace() async throws {
        let service = try makeService()
        let agent = UUID()
        try await service.addEntity(
            note("meeting_notes", content: "global version"), spaceID: nil, agentID: agent
        )

        let publicSpace = Space(agentID: agent)
        publicSpace.isPrivate = false
        service.modelContainer.mainContext.insert(publicSpace)
        try service.modelContainer.mainContext.save()
        let space = publicSpace.id
        try await service.addEntity(
            note("meeting_notes", content: "edited from space"), spaceID: space, agentID: agent
        )

        // The edit landed on the global row — no space-scoped fork was created.
        let rows = try await service.allVisibleSources(spaceID: space, agentID: agent)
            .filter { $0.path.contains("meeting_notes") }
        let row = try #require(
            rows.count == 1 ? rows[0] : nil,
            "Expected one meeting_notes row, got \(rows.count): \(rows.map(\.path))"
        )
        #expect(row.spaceID == nil)
        #expect(row.content.contains("edited from space"))
    }

    // MARK: - Bundled entities

    @Test func updateBundledEntityThrowsClearError() async throws {
        let service = try makeService()
        // thing.eigin ships as a bundled seed entity.
        do {
            try await service.addEntity(
                FirmEntity(
                    id: "thing.eigin", entityType: "thing",
                    fields: [FirmField(name: "name", value: .string(value: "Eigin"))]
                ),
                spaceID: nil, agentID: nil
            )
            Issue.record("Expected cannotModifyBundled")
        } catch let error as KnowledgeServiceError {
            guard case .cannotModifyBundled = error else {
                Issue.record("Unexpected error: \(error)")
                return
            }
        }
        // Nothing was persisted.
        let rows = try await service.allVisibleSources(spaceID: nil, agentID: nil)
            .filter { $0.path.hasPrefix("knowledge/") && $0.path.contains("/eigin.firm") }
        #expect(rows.isEmpty)
    }

    // MARK: - Mutator lookups tolerate raw vs normalized IDs

    @Test func setExpiredResolvesRawRowByNormalizedID() async throws {
        let service = try makeService()
        try await service.addEntity(
            note("expiry_probe_v1", content: "probe"), spaceID: nil, agentID: nil
        )

        try await service.setExpired(
            type: "note", id: "expiry_probe_v_1", expired: true, spaceID: nil, agentID: nil
        )

        let rows = try await service.allVisibleSources(spaceID: nil, agentID: nil)
            .filter { $0.path.contains("expiry_probe") }
        let row = try #require(
            rows.count == 1 ? rows[0] : nil,
            "Expected one expiry_probe row, got \(rows.count): \(rows.map(\.path))"
        )
        #expect(row.expired)
    }

    @Test func deleteResolvesRawRowByNormalizedID() async throws {
        let service = try makeService()
        try await service.addEntity(
            note("delete_probe_v1", content: "probe"), spaceID: nil, agentID: nil
        )

        try await service.deleteEntity(
            type: "note", id: "delete_probe_v_1", spaceID: nil, agentID: nil
        )

        let rows = try await service.allVisibleSources(spaceID: nil, agentID: nil)
            .filter { $0.path.contains("delete_probe") }
        #expect(rows.isEmpty)
    }

    @Test func deleteBundledEntityThrows() async throws {
        let service = try makeService()
        // thing.eigin ships as a bundled seed entity.
        do {
            try await service.deleteEntity(
                type: "thing", id: "eigin", spaceID: nil, agentID: nil
            )
            Issue.record("Expected cannotDeleteBundled")
        } catch let error as KnowledgeServiceError {
            guard case .cannotDeleteBundled = error else {
                Issue.record("Unexpected error: \(error)")
                return
            }
        }
    }

    @Test func expireBundledEntityThrows() async throws {
        let service = try makeService()
        do {
            try await service.setExpired(
                type: "thing", id: "eigin", expired: true, spaceID: nil, agentID: nil
            )
            Issue.record("Expected cannotModifyBundled")
        } catch let error as KnowledgeServiceError {
            guard case .cannotModifyBundled = error else {
                Issue.record("Unexpected error: \(error)")
                return
            }
        }
    }

    @Test func deleteUnknownIDThrows() async throws {
        let service = try makeService()
        do {
            try await service.deleteEntity(
                type: "note", id: "no_such_entity", spaceID: nil, agentID: nil
            )
            Issue.record("Expected entityNotFound")
        } catch let error as KnowledgeServiceError {
            guard case .entityNotFound = error else {
                Issue.record("Unexpected error: \(error)")
                return
            }
        }
    }

    // MARK: - Retired entries (#319)

    @Test func isRetiredFlagsExpiredSource() async throws {
        let service = try makeService()
        try await service.addEntity(
            note("retire_probe", content: "kept for history"), spaceID: nil, agentID: nil
        )
        #expect(
            try await !service.isRetired(
                type: "note",
                id: "retire_probe",
                spaceID: nil,
                agentID: nil
            )
        )

        try await service.setExpired(
            type: "note", id: "retire_probe", expired: true, spaceID: nil, agentID: nil
        )
        #expect(
            try await service.isRetired(
                type: "note",
                id: "retire_probe",
                spaceID: nil,
                agentID: nil
            )
        )
    }

    @Test func activeSupersedesEdgeRetiresTargetWithoutExpiredFlag() async throws {
        // Legacy data: entries superseded before the expired flag was reliably
        // set carry only the `supersedes` edge — the target must still be
        // retired.
        let service = try makeService()
        try await service.addEntity(note("legacy_old", content: "old"), spaceID: nil, agentID: nil)
        try await service.addEntity(note("legacy_new", content: "new"), spaceID: nil, agentID: nil)
        let replacement = try #require(
            try await service.getEntity(type: "note", id: "legacy_new", spaceID: nil, agentID: nil)
        )
        try await appendKnowledgeRelation(
            "supersedes", targets: ["note.legacy_old"], on: replacement,
            knowledgeService: service, spaceID: nil, agentID: nil, chatID: nil
        )

        #expect(
            try await service.isRetired(type: "note", id: "legacy_old", spaceID: nil, agentID: nil)
        )
        #expect(
            try await !service.isRetired(type: "note", id: "legacy_new", spaceID: nil, agentID: nil)
        )
    }

    @Test func retiredPredecessorDoesNotCascadeRetirement() async throws {
        // old ← mid ← new (each supersedes the previous, no expired flags).
        // mid is retired by the active new; old is superseded only by the
        // retired mid, so its edge doesn't cascade further retirement.
        let service = try makeService()
        try await service.addEntity(note("chain_old", content: "old"), spaceID: nil, agentID: nil)
        try await service.addEntity(note("chain_mid", content: "mid"), spaceID: nil, agentID: nil)
        try await service.addEntity(note("chain_new", content: "new"), spaceID: nil, agentID: nil)
        for (successor, target) in [("chain_mid", "chain_old"), ("chain_new", "chain_mid")] {
            let entity = try #require(
                try await service.getEntity(type: "note", id: successor, spaceID: nil, agentID: nil)
            )
            try await appendKnowledgeRelation(
                "supersedes", targets: ["note.\(target)"], on: entity,
                knowledgeService: service, spaceID: nil, agentID: nil, chatID: nil
            )
        }

        #expect(try await service.isRetired(
            type: "note",
            id: "chain_mid",
            spaceID: nil,
            agentID: nil
        ))
        #expect(
            try await !service.isRetired(type: "note", id: "chain_old", spaceID: nil, agentID: nil)
        )
        #expect(
            try await !service.isRetired(type: "note", id: "chain_new", spaceID: nil, agentID: nil)
        )
    }

    @Test func explicitAccessIsDebouncedAcrossQualifiedAndNormalizedIDs() async throws {
        let service = try makeService()
        try await service.addEntity(
            note("access_draft_v1", content: "Read tracking"),
            spaceID: nil,
            agentID: nil
        )
        func count() async throws -> Double {
            let sources = try await service.allVisibleSources(spaceID: nil, agentID: nil)
            return try #require(sources.first { $0.path.contains("access_draft") }).accessCount
        }
        let initial = try await count()
        await service.recordAccess(type: "note", id: "access_draft_v1", spaceID: nil, agentID: nil)
        #expect(try await count() == initial + 1)
        await service.recordAccess(
            type: "note",
            id: "note.access_draft_v_1",
            spaceID: nil,
            agentID: nil
        )
        #expect(try await count() == initial + 1)
    }
}
