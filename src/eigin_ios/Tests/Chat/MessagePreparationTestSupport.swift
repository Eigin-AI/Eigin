@testable import Eigin
import EiginSDK

/// Test-only request builders using the production SDK conversion adapter.
enum MessagePreparationTestSupport {
    static func preparedHistory(
        _ messages: [ChatMessage],
        supportsVision: Bool = true
    ) -> [ChatMessage] {
        Array(MessagePreparationSDKConversion.prepare(
            history: messages, systemPrompt: "", systemHint: nil,
            supportsVision: supportsVision
        ).dropFirst())
    }

    static func buildAPIMessages(
        agent: Agent, conversationMessages: [ChatMessage],
        systemHint: EiginSDK.Experimental.Conversation.Hint? = nil
    ) -> [ChatMessage] {
        MessagePreparationSDKConversion.prepare(
            history: conversationMessages, systemPrompt: SystemPrompt.build(for: agent),
            systemHint: systemHint, supportsVision: true
        )
    }
}
