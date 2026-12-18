import Foundation

/// A single item in a chat feed. Each case renders differently in `ChatFeed`.
enum ChatItem: Identifiable {
    case message(id: String, role: String, content: String, attachments: [MessageAttachment] = [])
    case status(id: String, text: String)
    case error(id: String, error: ConnectionError)
    case toolGroup(id: String, tools: [ToolCallInfo])
    case options(id: String, set: OptionSet)
    case compaction(
        id: String,
        progress: Float?,
        summary: String?
    ) // nil progress = finished, 0–1 = in-progress

    var id: String {
        switch self {
        case .message(let id, _, _, _): id
        case .status(let id, _): id
        case .error(let id, _): id
        case .toolGroup(let id, _): id
        case .options(let id, _): id
        case .compaction(let id, _, _): id
        }
    }
}

extension ChatItem {
    /// Builds feed items from the live chat loop state.
    @MainActor
    static func buildItems(
        from messages: [ChatMessage],
        turnPresentation: ChatTurnPresentation,
        chatError: ConnectionError?
    ) -> [ChatItem] {
        buildItems(
            from: messages,
            toolEvents: turnPresentation.toolEvents,
            pendingOptions: turnPresentation.pendingOptions,
            chatError: chatError
        )
    }

    /// Pure mapping from committed messages + live tool state → feed items.
    /// Reads no loop state.
    static func buildItems(
        from messages: [ChatMessage],
        toolEvents: [ToolEvent],
        pendingOptions: OptionSet?,
        chatError: ConnectionError?
    ) -> [ChatItem] {
        var items: [ChatItem] = []
        var pendingTools: [ToolCallInfo] = []
        var pendingGroupID: String?

        // Cloud calls commit before execution. Show live progress and explicit denials.
        let liveStatusByID = Dictionary(
            toolEvents
                .filter { [.executing, .awaitingPermission, .denied].contains($0.status) }
                .map { ($0.id, $0.status) },
            uniquingKeysWith: { a, _ in a }
        )

        let toolResults = resultLookup(messages)

        func flushTools() {
            guard !pendingTools.isEmpty else { return }
            items.append(.toolGroup(id: pendingGroupID ?? "tools", tools: pendingTools))
            pendingTools = []
            pendingGroupID = nil
        }

        for message in messages {
            switch message.role {
            case "assistant":
                if let prose = assistantProse(message) {
                    flushTools()
                    items.append(prose)
                }
                if let calls = message.toolCalls, let first = calls.first {
                    // Consecutive tool-only rounds share a group until prose arrives.
                    pendingGroupID = pendingGroupID ?? "tools-\(first.id)"
                    pendingTools.append(contentsOf: calls.map { call in
                        committedTool(
                            call,
                            live: liveStatusByID[call.id],
                            result: toolResults[call.id]
                        )
                    })
                }
            case "tool":
                continue
            default:
                flushTools()
                if let item = conversationItem(message) { items.append(item) }
            }
        }

        // In-progress tool events not yet committed to message history
        let committedIDs = Set(messages.compactMap(\.toolCalls).flatMap(\.self).map(\.id))
        for event in toolEvents where !committedIDs.contains(event.id) {
            if pendingGroupID == nil { pendingGroupID = "tools-\(event.id)" }
            pendingTools.append(ToolCallInfo(
                id: event.id,
                name: event.toolName,
                status: event.status,
                arguments: event.arguments
            ))
        }

        flushTools()

        // Append active option set at the end of the feed
        if let optionSet = pendingOptions {
            items.append(.options(id: optionSet.id, set: optionSet))
        }

        if let chatError {
            items.append(.error(id: "error", error: chatError))
        }
        return items
    }

    private static func committedTool(
        _ call: ToolCall, live: ToolEventStatus?, result: ChatMessage?
    ) -> ToolCallInfo {
        let settled: ToolEventStatus = result?
            .toolResultDisposition == .denied ? .denied : .completed
        return ToolCallInfo(
            id: call.id, name: call.function.name, status: live ?? settled,
            arguments: call.function.arguments, result: result?.content
        )
    }

    private static func resultLookup(_ messages: [ChatMessage]) -> [String: ChatMessage] {
        var results: [String: ChatMessage] = [:]
        for message in messages where message.role == "tool" {
            if let callID = message.toolCallID {
                results[callID] = message
            }
        }
        return results
    }

    private static func assistantProse(_ message: ChatMessage) -> ChatItem? {
        guard let content = message.content,
              !content.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        else { return nil }
        return .message(id: "msg-\(message.localID)", role: "assistant", content: content)
    }

    private static func conversationItem(_ message: ChatMessage) -> ChatItem? {
        if message.isCompactionSummary {
            return .compaction(
                id: "compaction-\(message.localID)",
                progress: nil,
                summary: message.content?.replacingOccurrences(
                    of: "Summary of earlier conversation:\n\n",
                    with: ""
                )
            )
        }
        let displayContent = ChatTags.stripAll(from: message.content ?? "")
        let attachments = message.attachments ?? []
        guard !displayContent.isEmpty || !attachments.isEmpty else { return nil }
        return .message(
            id: "msg-\(message.localID)",
            role: message.role,
            content: displayContent,
            attachments: attachments
        )
    }
}
