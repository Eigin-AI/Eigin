import Foundation

struct AddKnowledgeTool: Tool {
    static let capability = ToolCapability(
        kind: .builtIn, key: "add_knowledge",
        displayName: Localized.Tools.Add.knowledge,
        description: Localized.Tools.Description.addKnowledge,
        defaultPermissionLevel: .always, category: .knowledge
    )

    let name = "add_knowledge"
    let knowledgeService: any KnowledgeService
    let spaceID: UUID?
    let agentID: UUID?
    let chatID: UUID?
    var isSmallContext: Bool = false
    var displayName: String {
        Self.capability.displayName
    }

    var capabilities: [ToolCapability] {
        [Self.capability]
    }

    var category: ToolCapability.Category {
        .knowledge
    }

    var defaultPermissionLevel: ToolPermissionLevel {
        .always
    }

    func definition() -> ToolDefinition {
        if isSmallContext {
            return ToolDefinition(
                name: name,
                description: "Add knowledge. Types: actor, thing, fact, output, note.",
                parameters: Self.compactParameters
            )
        }
        return ToolDefinition(
            name: name,
            description: """
            Add a new entry to your knowledge base. \
            Types: actor (people, organisations, AI agents), thing (objects, places, software, concepts), \
            fact (structured truths with a source), output (documents and artefacts), \
            note (lightweight highlights — only requires content). \
            If you get a schema error, the error message shows the expected fields.
            """,
            parameters: Self.fullParameters
        )
    }

    private static let compactParameters = JSONSchema(
        type: "object",
        properties: [
            "type": .init(
                type: "string",
                description: "Knowledge type.",
                enum: ["actor", "thing", "fact", "output", "note"]
            ),
            "id": .init(type: "string", description: "Entry ID (snake_case)."),
            "data": .init(type: "object", description: "Data name-value pairs."),
        ],
        required: ["type", "id", "data"]
    )

    private static let fullParameters = JSONSchema(
        type: "object",
        properties: [
            "type": .init(
                type: "string",
                description: "Knowledge type.",
                enum: ["actor", "thing", "fact", "output", "note"]
            ),
            "id": .init(
                type: "string",
                description: "Entry ID (snake_case). Must be unique within its type."
            ),
            "data": .init(
                type: "object",
                description: """
                Field name-value pairs. \
                Use plain strings for text, enum, and reference values. \
                References are strings like "actor.alice" or "thing.eigin". \
                Lists are arrays of strings. \
                For notes, only "content" is required.
                """
            ),
            "tags": .init(
                type: "array",
                description:
                "Optional tags for searchability (e.g. [\"work\", \"preference\"]).",
                items: .init(type: "string")
            ),
            "importance": .init(
                type: "number",
                description: """
                Optional 0–1 importance (default 0.5). Raise above 0.5 for \
                rare-but-critical facts (e.g. an allergy) so they surface \
                even when seldom used; lower for low-stakes trivia.
                """
            ),
        ],
        required: ["type", "id", "data"]
    )

    @MainActor func execute(_ toolCall: ToolCall, agent: Agent) async -> ToolResult {
        let callID = toolCall.id

        let input: AddInput
        do { input = try parseInput(toolCall.function.arguments) }
        catch { return invalidResult(callID, error.localizedDescription) }
        let entityType = input.type
        let entityID = input.id

        // Check for duplicate entity.
        if await (try? knowledgeService.getEntity(
            type: entityType, id: entityID, spaceID: spaceID, agentID: agentID
        )) != nil {
            return ToolResult(
                toolCallID: callID,
                content: ToolHelpers.output(errors: [
                    "A \(entityType) with ID '\(entityID)' already exists. Use update_knowledge to modify it.",
                ]), isError: true
            )
        }

        let fields = makeFields(input.data, type: entityType, tags: input.tags)
        let draft = FirmEntity(
            id: "\(entityType).\(entityID)",
            entityType: entityType,
            fields: fields
        )
        let (entity, autoLinkedIDs) = await withAutomaticLinks(draft)

        do {
            try await knowledgeService.addEntity(
                entity, spaceID: spaceID, agentID: agentID, chatID: chatID
            )

            await applyRequestedImportance(input)

            let result = await createdResult(
                entity,
                originalID: entityID,
                autoLinkedIDs: autoLinkedIDs,
                importance: input.importance
            )

            return ToolResult(
                toolCallID: callID,
                content: ToolHelpers.output(result: result),
                isError: false
            )
        } catch {
            let schema = try? await knowledgeService.getSchema(
                entityType: entityType, spaceID: spaceID, agentID: agentID
            )
            let message = KnowledgeValidation.formatError(
                error,
                entityType: entityType,
                schema: schema
            )
            return ToolResult(
                toolCallID: callID, content: ToolHelpers.output(errors: [message]), isError: true
            )
        }
    }

    private struct AddInput {
        let type: String
        let id: String
        let data: [String: Any]
        let tags: [String]?
        let importance: Double?
    }

    private struct InvalidInput: LocalizedError {
        let message: String
        var errorDescription: String? {
            message
        }
    }

    private func parseInput(_ raw: String) throws -> AddInput {
        guard let args = ToolHelpers.parseArguments(raw)
        else { throw InvalidInput(message: "Invalid JSON arguments") }
        guard let type = args["type"] as? String
        else { throw InvalidInput(message: "Missing 'type' parameter") }
        guard let id = args["id"] as? String
        else { throw InvalidInput(message: "Missing 'id' parameter") }
        guard let value = args["data"] else {
            throw InvalidInput(
                message: "Missing 'data' parameter. You must provide a 'data' object containing the entry's properties. Received: \(raw)"
            )
        }
        guard let data = value as? [String: Any] else {
            throw InvalidInput(
                message: "'data' must be an object, not \(Swift.type(of: value)). Received: \(raw)"
            )
        }
        let prefix = type + "."
        return AddInput(
            type: type,
            id: id.hasPrefix(prefix) ? String(id.dropFirst(type.count + 1)) : id,
            data: data,
            tags: args["tags"] as? [String],
            importance: (args["importance"] as? NSNumber)?.doubleValue
        )
    }

    private func invalidResult(_ callID: String, _ message: String) -> ToolResult {
        ToolResult(
            toolCallID: callID,
            content: ToolHelpers.output(errors: [message]),
            isError: true
        )
    }

    private func makeFields(
        _ dataDict: [String: Any],
        type entityType: String,
        tags: [String]?
    ) -> [FirmField] {
        let schema = Self.schemaFields[entityType] ?? [:]
        var fields = dataDict.compactMap { key, value -> FirmField? in
            let fieldType = schema[key]
            guard let fieldValue = convertToFirmFieldValue(value, fieldType: fieldType) else {
                return nil
            }
            return FirmField(name: key, value: fieldValue)
        }

        // Auto-add tags if provided.
        if let tags, !tags.isEmpty {
            let tagValues = tags.map { FirmFieldValue.string(value: $0) }
            fields.append(FirmField(name: "tags", value: .list(items: tagValues)))
        }

        // Auto-add created_at timestamp.
        let now = LocalDateFormatter.iso8601String(from: Date())
        fields.append(FirmField(name: "created_at", value: .dateTime(value: now)))

        return fields
    }

    @MainActor private func withAutomaticLinks(_ draft: FirmEntity) async
        -> (FirmEntity, [String])
    {
        let relationshipFields: Set = [
            "relates_to",
            "belongs_to",
            "uses",
            "describes",
            "supersedes",
        ]
        guard !draft.fields.contains(where: { relationshipFields.contains($0.name) })
        else { return (
            draft,
            []
        ) }
        let ids = await KnowledgeAutoLinker.autoLinks(
            for: draft,
            knowledgeService: knowledgeService,
            spaceID: spaceID,
            agentID: agentID
        )
        guard !ids.isEmpty else { return (draft, []) }
        let refs = ids.map { FirmFieldValue.entityReference(entityId: $0) }
        let fields = draft.fields + [FirmField(name: "relates_to", value: .list(items: refs))]
        return (FirmEntity(id: draft.id, entityType: draft.entityType, fields: fields), ids)
    }

    @MainActor private func applyRequestedImportance(_ input: AddInput) async {
        guard let importance = input.importance else { return }
        try? await knowledgeService.setImportance(
            type: input.type, id: input.id, importance: importance,
            spaceID: spaceID, agentID: agentID
        )
    }

    @MainActor private func createdResult(
        _ entity: FirmEntity,
        originalID entityID: String,
        autoLinkedIDs: [String],
        importance: Double?
    ) async -> [String: Any] {
        let entityType = entity.entityType
        var result: [String: Any] = [
            // Echo the Firm-normalized ID — the same ID get_knowledge and
            // list_knowledge report — so callers don't have to reconcile
            // two spellings of the same entry.
            "id": "\(entityType).\(FirmIDNormalization.normalize(entityID))",
            "status": "created",
        ]

        if let importance {
            result["importance"] = importance
        }

        if !autoLinkedIDs.isEmpty {
            result["auto_linked"] = autoLinkedIDs
        }

        // Gentle, non-blocking nudge if this looks like a duplicate or
        // contradiction of something already known.
        let similar = await KnowledgeConflictHint.similarExisting(
            to: entity, knowledgeService: knowledgeService,
            spaceID: spaceID, agentID: agentID
        )
        if !similar.isEmpty {
            result["similar_existing"] = similar
            result["reconcile_hint"] = KnowledgeConflictHint.message
        }

        return result
    }

    // MARK: - Value conversion

    private func convertToFirmFieldValue(_ value: Any, fieldType: String?) -> FirmFieldValue? {
        if let arr = value as? [Any] {
            let items = arr.compactMap { convertListItem($0) }
            return .list(items: items)
        }
        if let text = value as? String { return convertString(text, fieldType: fieldType) }
        if let n = value as? Int { return .integer(value: Int64(n)) }
        if let n = value as? Double { return .float(value: n) }
        if let b = value as? Bool { return .boolean(value: b) }
        return nil
    }

    private func convertString(_ text: String, fieldType: String?) -> FirmFieldValue {
        let sanitized = text.replacingOccurrences(of: "\"", with: "'")
        switch fieldType {
        case "enum": return .enum(value: sanitized)
        case "datetime":
            if let date = LocalDateFormatter.parse(text) {
                return .dateTime(value: LocalDateFormatter.iso8601String(from: date))
            }
            return .dateTime(value: text)
        default: return .string(value: sanitized)
        }
    }

    private func convertListItem(_ value: Any) -> FirmFieldValue? {
        if let s = value as? String {
            if s.contains("."), !s.contains(" ") {
                return .entityReference(entityId: s)
            }
            return .string(value: s.replacingOccurrences(of: "\"", with: "'"))
        }
        if let n = value as? Int { return .integer(value: Int64(n)) }
        if let n = value as? Double { return .float(value: n) }
        if let b = value as? Bool { return .boolean(value: b) }
        return nil
    }

    // MARK: - Schema field types

    /// Maps entity type → field name → field type (from BundledKnowledge schemas).
    static let schemaFields: [String: [String: String]] = {
        let sharedRelations: [String: String] = [
            "tags": "list",
            "created_at": "datetime",
            "relates_to": "list",
            "belongs_to": "list",
            "uses": "list",
            "describes": "list",
            "supersedes": "list",
        ]
        return [
            "actor": sharedRelations.merging(["name": "string", "type": "enum"]) { _, new in new },
            "thing": sharedRelations.merging(["name": "string", "category": "enum"]) { _, new in new
            },
            "fact": sharedRelations.merging([
                "name": "string", "claim": "string", "source": "enum", "last_verified": "datetime",
            ]) { _, new in new },
            "output": sharedRelations.merging([
                "name": "string", "content": "string", "authors": "list",
            ]) { _, new in new },
            "note": sharedRelations.merging(["content": "string"]) { _, new in new },
        ]
    }()
}
