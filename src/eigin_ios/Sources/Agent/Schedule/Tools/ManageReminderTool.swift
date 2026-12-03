import Foundation

struct ManageReminderTool: Tool {
    static let capability = ToolCapability(
        kind: .builtIn, key: "manage_reminder",
        displayName: Localized.Tools.Schedule.manageReminder,
        description: Localized.Tools.Description.manageReminder,
        defaultPermissionLevel: .ask, category: .reminders
    )

    let name = "manage_reminder"
    var isSmallContext: Bool = false
    let reminderService: (any ReminderService)?
    let canPromptUser: Bool
    var displayName: String {
        Self.capability.displayName
    }

    var capabilities: [ToolCapability] {
        [Self.capability]
    }

    var category: ToolCapability.Category {
        .reminders
    }

    var defaultPermissionLevel: ToolPermissionLevel {
        .ask
    }

    func definition() -> ToolDefinition {
        if isSmallContext {
            return ToolDefinition(
                name: name,
                description: "Create, update, complete, or delete a reminder.",
                parameters: JSONSchema(
                    type: "object",
                    properties: [
                        "action": .init(
                            type: "string",
                            description: "Action.",
                            enum: ["create", "update", "complete", "delete"]
                        ),
                        "title": .init(type: "string", description: "Reminder title."),
                        "reminder_id": .init(type: "string", description: "Reminder ID."),
                    ],
                    required: ["action"]
                )
            )
        }
        return ToolDefinition(
            name: name,
            description: "Create, update, complete, or delete a reminder.",
            parameters: JSONSchema(
                type: "object",
                properties: [
                    "action": .init(
                        type: "string",
                        description: "Action to perform.",
                        enum: ["create", "update", "complete", "delete"]
                    ),
                    "reminder_id": .init(
                        type: "string",
                        description: "Reminder ID (required for update, complete, delete)."
                    ),
                    "title": .init(
                        type: "string",
                        description: "Reminder title (required for create)."
                    ),
                    "list_id": .init(
                        type: "string",
                        description: "Target reminder list ID (for create). Omit for default list."
                    ),
                    "due_date": .init(
                        type: "string",
                        description: "Due date/time (e.g. \"2026-03-27 08:00\")."
                    ),
                    "notes": .init(
                        type: "string",
                        description: "Reminder notes."
                    ),
                    "priority": .init(
                        type: "integer",
                        description: "Priority: 0 = none, 1 = high, 5 = medium, 9 = low."
                    ),
                ],
                required: ["action"]
            )
        )
    }

    func disclosure(for toolCall: ToolCall) -> ToolDisclosure? {
        guard let action = ToolHelpers.stringArgument(toolCall, "action") else { return nil }
        guard let phrase = actionPhrase(action) else { return nil }
        let title = ToolHelpers.stringArgument(toolCall, "title")
        var due: String?
        if let dueString = ToolHelpers.stringArgument(toolCall, "due_date"),
           let date = LocalDateFormatter.parse(dueString)
        {
            due = Localized.Permission.Disclosure.dueFormat(EventTimestamp.string(for: date))
        }

        let summary: String? = switch (title, due) {
        case (let title?, let due?): "\(title) (\(due))"
        case (let title?, nil): title
        case (nil, let due?): due
        case (nil, nil): nil
        }
        return ToolDisclosure(actionPhrase: phrase, detail: summary.map { .inline($0) })
    }

    private func actionPhrase(_ action: String) -> String? {
        switch action {
        case "create": Localized.Permission.Disclosure.reminderAdd
        case "update": Localized.Permission.Disclosure.reminderUpdate
        case "complete": Localized.Permission.Disclosure.reminderComplete
        case "delete": Localized.Permission.Disclosure.reminderRemove
        default: nil
        }
    }

    @MainActor func execute(_ toolCall: ToolCall, agent: Agent) async -> ToolResult {
        let id = toolCall.id

        guard let service = reminderService else {
            return ToolResult(
                toolCallID: id,
                content: ToolHelpers.output(errors: ["Reminder service unavailable."]),
                isError: true
            )
        }

        let auth = await service.authorize(canPromptUser: canPromptUser)
        if case .denied(let reason) = auth {
            return ToolResult(
                toolCallID: id,
                content: ToolHelpers.output(errors: [reason]),
                isError: true
            )
        }

        guard let args = ToolHelpers.parseArguments(toolCall.function.arguments) else {
            return ToolResult(
                toolCallID: id,
                content: ToolHelpers.output(errors: ["Invalid JSON arguments."]),
                isError: true
            )
        }

        guard let rawAction = args["action"] as? String else {
            return failure("Missing 'action'.", callID: id)
        }
        guard let action = Action(rawValue: rawAction) else {
            return failure(
                "Unknown action '\(rawAction)'. Use 'create', 'update', 'complete', or 'delete'.",
                callID: id
            )
        }

        do {
            switch action {
            case .create:
                return try await createReminder(args, using: service, callID: id)
            case .change(let change):
                return try await changeReminder(change, args: args, using: service, callID: id)
            }
        } catch {
            return ToolResult(
                toolCallID: id,
                content: ToolHelpers.output(errors: [error.localizedDescription]),
                isError: true
            )
        }
    }

    private enum Action {
        case create
        case change(Change)

        init?(rawValue: String) {
            if rawValue == "create" {
                self = .create
            } else if let change = Change(rawValue: rawValue) {
                self = .change(change)
            } else {
                return nil
            }
        }
    }

    private enum Change: String {
        case update, complete, delete
    }

    @MainActor private func createReminder(
        _ args: [String: Any],
        using service: any ReminderService,
        callID: String
    ) async throws -> ToolResult {
        guard let title = args["title"] as? String else {
            return failure("Missing 'title' for create.", callID: callID)
        }
        let reminder = NewReminder(
            title: title,
            listID: args["list_id"] as? String,
            dueDate: (args["due_date"] as? String).flatMap { LocalDateFormatter.parse($0) },
            notes: args["notes"] as? String,
            priority: args["priority"] as? Int
        )
        let id = try await service.createReminder(reminder)
        return ToolResult(
            toolCallID: callID,
            content: ToolHelpers.output(result: [
                "status": "created",
                "reminder_id": id,
                "title": title,
            ]),
            isError: false
        )
    }

    @MainActor private func changeReminder(
        _ action: Change,
        args: [String: Any],
        using service: any ReminderService,
        callID: String
    ) async throws -> ToolResult {
        guard let reminderID = args["reminder_id"] as? String else {
            return failure("Missing 'reminder_id' for \(action.rawValue).", callID: callID)
        }
        let status: String
        switch action {
        case .update:
            let changes = ReminderChanges(
                title: args["title"] as? String,
                dueDate: (args["due_date"] as? String).flatMap { LocalDateFormatter.parse($0) },
                notes: args["notes"] as? String,
                priority: args["priority"] as? Int
            )
            try await service.updateReminder(id: reminderID, changes: changes)
            status = "updated"
        case .complete:
            try await service.completeReminder(id: reminderID)
            status = "completed"
        case .delete:
            try await service.deleteReminder(id: reminderID)
            status = "deleted"
        }
        return ToolResult(
            toolCallID: callID,
            content: ToolHelpers.output(result: ["status": status, "reminder_id": reminderID]),
            isError: false
        )
    }

    private func failure(_ message: String, callID: String) -> ToolResult {
        ToolResult(
            toolCallID: callID,
            content: ToolHelpers.output(errors: [message]),
            isError: true
        )
    }
}
