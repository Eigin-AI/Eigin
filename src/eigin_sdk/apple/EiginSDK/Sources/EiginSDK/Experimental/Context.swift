import EiginSDKBindings

public extension EiginSDK.Experimental {
    /// Low-level context helpers. Prefer SDK chat orchestration when available.
    enum Context {}
}

public extension EiginSDK.Experimental.Context {
    /// Tool-call fields included in context sizing.
    struct ToolCall: Sendable {
        /// Function name.
        public let name: String
        /// Serialized function arguments.
        public let arguments: String

        /// Creates tool-call sizing facts.
        public init(name: String, arguments: String) {
            self.name = name
            self.arguments = arguments
        }
    }

    /// Portable message facts; reasoning validity is resolved by the host.
    struct Message: Sendable {
        /// API role; user messages delimit turns.
        public let role: String
        /// Visible message content.
        public let content: String?
        /// Optional sender name.
        public let name: String?
        /// Calls included in this message.
        public let toolCalls: [ToolCall]
        /// Token contribution from host-validated reasoning.
        public let additionalInputTokens: Int64
        /// Any reasoning history, even when invalid, blocks partial truncation.
        public let hasReasoningHistory: Bool

        /// Creates message facts without transferring ownership of host messages.
        public init(
            role: String,
            content: String? = nil,
            name: String? = nil,
            toolCalls: [ToolCall] = [],
            additionalInputTokens: Int64 = 0,
            hasReasoningHistory: Bool = false
        ) {
            self.role = role
            self.content = content
            self.name = name
            self.toolCalls = toolCalls
            self.additionalInputTokens = additionalInputTokens
            self.hasReasoningHistory = hasReasoningHistory
        }

        var binding: ContextMessage {
            ContextMessage(
                role: role,
                content: content,
                name: name,
                toolCalls: toolCalls.map { ContextToolCall(
                    name: $0.name,
                    arguments: $0.arguments
                ) },
                additionalInputTokens: additionalInputTokens,
                hasReasoningHistory: hasReasoningHistory
            )
        }
    }

    /// Estimates text using grapheme clusters.
    static func estimate(_ text: String) -> Int {
        Int(EiginSDKBindings.estimateText(text: text))
    }

    /// Estimates message framing, content, tools, and reasoning.
    static func estimate(messages: [Message]) -> Int {
        Int(EiginSDKBindings.estimateMessages(messages: messages.map(\.binding)))
    }

    /// Estimates tool definitions at a fixed cost per tool. The count must be nonnegative.
    static func estimate(toolCount: Int) -> Int {
        Int(EiginSDKBindings.estimateTools(toolCount: UInt64(toolCount)))
    }

    /// Estimates a request including tool definitions. The tool count must be nonnegative.
    static func estimateRequest(messages: [Message], toolCount: Int) -> Int {
        Int(EiginSDKBindings.estimateRequest(
            messages: messages.map(\.binding),
            toolCount: UInt64(toolCount)
        ))
    }

    /// Estimates encoded tool definitions, including schemas and framing.
    static func estimate(serializedTools: String, toolCount: UInt64) -> Int {
        return Int(EiginSDKBindings.estimateSerializedTools(
            serializedTools: serializedTools, toolCount: toolCount
        ))
    }

    /// Estimates message facts and encoded tool definitions with overflow safety.
    static func estimateRequest(messages: [Message], serializedTools: String, toolCount: UInt64) -> Int {
        return Int(EiginSDKBindings.estimateRequestWithTools(
            messages: messages.map(\.binding), serializedTools: serializedTools,
            toolCount: toolCount
        ))
    }
}
