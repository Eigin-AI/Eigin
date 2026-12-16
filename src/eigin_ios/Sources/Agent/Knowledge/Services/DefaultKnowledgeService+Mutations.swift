import Foundation
import SwiftData

extension DefaultKnowledgeService {
    func addEntity(
        _ entity: FirmEntity,
        spaceID: UUID?,
        agentID: UUID?,
        chatID: UUID? = nil
    ) throws {
        stateLock.lock()
        defer { stateLock.unlock() }
        try ensureBuilt(spaceID: spaceID, agentID: agentID)

        // Stored paths and DSL use the graph's normalized entity identity.
        let rawID = entity.id.hasPrefix("\(entity.entityType).")
            ? String(entity.id.dropFirst(entity.entityType.count + 1))
            : entity.id
        let shortID = FirmIDNormalization.normalize(rawID)
        let targetPath = BundledKnowledge.entityPath(
            prefix: BundledKnowledge.knowledgePrefix,
            type: entity.entityType,
            id: shortID
        )
        let targetKey = entityKey(for: targetPath)
        let canonicalEntity = FirmEntity(
            id: "\(entity.entityType).\(shortID)",
            entityType: entity.entityType,
            fields: entity.fields
        )
        let dsl = try session.generateEntityDsl(entity: canonicalEntity, sourcePath: targetPath)

        let context = ModelContext(modelContainer)
        context.autosaveEnabled = false
        let (visible, existing) = try writeTarget(
            type: entity.entityType, id: shortID, key: targetKey, chatID: chatID,
            spaceID: spaceID, agentID: agentID, context: context
        )

        let sourceID = existing?.id ?? UUID()
        let replacement = SDK.Source(
            id: sourceID.uuidString, path: targetPath, content: dsl, readOnly: false
        )
        let trial = try SDK.Workspace(sources:
            bundledSources + visible.filter { $0.id != sourceID }
                .map(KnowledgeSDKConversion.source) + [replacement]
        )

        let embeddingText = KnowledgeEmbedding.embeddingText(for: canonicalEntity)
        let embedding = EmbeddingHelpers.embed(embeddingText)

        // Save the shadow-winning row in its own scope before publishing the candidate.
        if let existing {
            existing.path = targetPath
            existing.content = dsl
            existing.chatID = chatID
            existing.embedding = embedding
            existing.updatedAt = .now
        } else {
            let source = FirmSource(
                path: targetPath,
                content: dsl,
                spaceID: spaceID,
                agentID: agentID,
                chatID: chatID
            )
            source.id = sourceID
            source.embedding = embedding
            // Creation counts as the first memory access.
            source.accessCount = 1
            source.lastAccessedAt = source.createdAt
            context.insert(source)
        }
        try save(context)

        snapshot = trial
        clearVisibleSourcesCache()
        built = true
    }

    func deleteEntity(type: String, id: String, spaceID: UUID?, agentID: UUID?) throws {
        stateLock.lock()
        defer { stateLock.unlock() }
        // Protect bundled entities before resolving persisted rows.
        if isBundledEntity(type: type, id: id) {
            throw KnowledgeServiceError.cannotDeleteBundled(type: type, id: id)
        }

        let (context, source) = try resolveSource(
            type: type, id: id, spaceID: spaceID, agentID: agentID
        )

        let allSources = try context
            .fetch(FetchDescriptor<FirmSource>(sortBy: [SortDescriptor(\.createdAt)]))
        let remaining = try visibleSources(
            from: allSources.filter { $0.id != source.id }, spaceID: spaceID,
            agentID: agentID, accessPolicy: activeAccessPolicy
        )
        let candidate = try buildWorkspace(remaining)
        context.delete(source)
        try save(context)
        snapshot = candidate
        clearVisibleSourcesCache()
    }

    @concurrent
    func deleteEntity(type: String, id: String, spaceID: UUID?, agentID: UUID?) async throws {
        try withTransaction { try deleteEntity(
            type: type,
            id: id,
            spaceID: spaceID,
            agentID: agentID
        ) }
    }

    /// Resolve the shadow-winner ``FirmSource`` for `(type, id)` in the scope.
    ///
    /// Matches by normalized entity key, so callers may pass either the raw or
    /// the Firm-normalized ID ("v1" vs "v_1"); rows stored under a raw-ID path
    /// are still found. Throws `entityNotFound` when no visible row matches.
    func resolveSource(
        type: String, id: String, spaceID: UUID?, agentID: UUID?
    ) throws -> (context: ModelContext, source: FirmSource) {
        stateLock.lock()
        defer { stateLock.unlock() }
        try ensureBuilt(spaceID: spaceID, agentID: agentID)
        let context = ModelContext(modelContainer)
        context.autosaveEnabled = false
        let allSources = try context.fetch(
            FetchDescriptor<FirmSource>(sortBy: [SortDescriptor(\.createdAt)])
        )
        let visible = try visibleSources(
            from: allSources, spaceID: spaceID, agentID: agentID,
            accessPolicy: activeAccessPolicy
        )
        let targetKey = FirmIDNormalization.normalize("\(type).\(id)")
        guard let source = visible.first(where: { entityKey(for: $0.path) == targetKey }) else {
            // Bundled entities report protection errors.
            if isBundledEntity(type: type, id: id) {
                throw KnowledgeServiceError.cannotModifyBundled(type: type, id: id)
            }
            throw KnowledgeServiceError.entityNotFound(type: type, id: id)
        }
        try requireWritable(source, spaceID: spaceID, agentID: agentID, context: context)
        return (context, source)
    }

    /// Resolve and authorize the row before changing the workspace or persistence.
    private func writeTarget(
        type: String, id: String, key: String, chatID: UUID?, spaceID: UUID?,
        agentID: UUID?, context: ModelContext
    ) throws -> ([FirmSource], FirmSource?) {
        let sources = try context.fetch(
            FetchDescriptor<FirmSource>(sortBy: [SortDescriptor(\.createdAt)])
        )
        let visible = try visibleSources(
            from: sources,
            spaceID: spaceID,
            agentID: agentID,
            accessPolicy: activeAccessPolicy
        )
        let existing = visible.first { entityKey(for: $0.path) == key }
        if let existing {
            try requireWritable(existing, spaceID: spaceID, agentID: agentID, context: context)
        } else if isBundledEntity(type: type, id: id) {
            throw KnowledgeServiceError.cannotModifyBundled(type: type, id: id)
        }
        if existing == nil {
            try validateScope(spaceID, agentID: agentID, context: context)
        }
        if let chatID {
            guard let chat = try context.fetch(FetchDescriptor<Chat>(
                predicate: #Predicate { $0.id == chatID }
            )).first, chat.agentID == agentID, chat.spaceID == spaceID else {
                throw KnowledgeServiceError.readOnlyScope
            }
        }
        return (visible, existing)
    }

    private func validateScope(_ spaceID: UUID?, agentID: UUID?, context: ModelContext) throws {
        guard let spaceID else { return }
        guard let agentID, try context.fetch(FetchDescriptor<Space>(
            predicate: #Predicate { $0.id == spaceID && $0.agentID == agentID }
        )).first != nil else { throw KnowledgeServiceError.readOnlyScope }
    }

    func requireWritable(
        _ source: FirmSource,
        spaceID: UUID?,
        agentID: UUID?,
        context: ModelContext
    ) throws {
        guard source.agentID == agentID else { throw KnowledgeServiceError.readOnlyScope }
        try validateScope(spaceID, agentID: agentID, context: context)
        if source.spaceID == spaceID { return }
        try validateScope(source.spaceID, agentID: agentID, context: context)
        let spaces = try context.fetch(FetchDescriptor<Space>(
            predicate: #Predicate { !$0.isPrivate }
        ))
        let policy = SpaceAccessPolicy(
            currentSpaceID: spaceID,
            publicSpaceIDs: Set(spaces.map(\.id))
        )
        guard policy.canWrite(itemSpaceID: source.spaceID) else {
            throw KnowledgeServiceError.readOnlyScope
        }
    }

    @concurrent
    func validateEdits(_ ids: [String], spaceID: UUID?, agentID: UUID?) async throws {
        for id in ids {
            guard let parsed = parseQualifiedKnowledgeID(id)
            else { throw KnowledgeServiceError.readOnlyScope }
            _ = try resolveSource(
                type: parsed.type,
                id: parsed.id,
                spaceID: spaceID,
                agentID: agentID
            )
        }
    }

    /// Whether a bundled seed entity exists for `(type, id)`, compared by
    /// normalized key so raw and normalized IDs both match.
    func isBundledEntity(type: String, id: String) -> Bool {
        stateLock.lock()
        defer { stateLock.unlock() }
        let targetKey = FirmIDNormalization.normalize("\(type).\(id)")
        return BundledKnowledge.allSources.contains { entityKey(for: $0.path) == targetKey }
    }
}
