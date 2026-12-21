@testable import Eigin
import Foundation
import Testing

@Suite("Reasoning history sizing")
struct ReasoningHistorySizingTests {
    @Test func onlyUneditedHistoryContributesToBudget() {
        let origin = ReasoningOrigin(
            providerID: UUID(),
            endpoint: "https://api.mistral.ai/v1",
            model: "mistral-large-4-0"
        )
        let history = ReasoningHistory(
            origin: origin, format: "test-reasoning-v1", payload: Data("opaque state".utf8),
            visibleText: "Answer", additionalInputTokens: 600
        )
        let message = ChatMessage(
            role: "assistant",
            content: "Answer",
            reasoningHistory: history
        )
        let plain = message.reasoningScoped(to: nil)
        #expect(TokenEstimator.estimate(messages: [message]) > TokenEstimator
            .estimate(messages: [plain]) + 400)
        var edited = message
        edited.content = "Changed answer"
        #expect(TokenEstimator.estimate(messages: [edited]) == TokenEstimator.estimate(
            messages: [edited.reasoningScoped(to: nil)]
        ))
        #expect(edited.reasoningScoped(to: origin).reasoningHistory == nil)
        #expect(message.reasoningScoped(to: origin).reasoningHistory == history)
    }
}
