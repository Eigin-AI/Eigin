@testable import Eigin
import EiginSDK
import Factory
import Foundation
import os
import SwiftData
import Testing

extension ChatTurnPresentationTests {
    @Test(arguments: ["", " \n\t", "\u{0085}\u{00A0}\u{200B}\u{2028}\u{3000}"])
    @MainActor func recoversEmptyFinalReply(empty: String) async throws {
        let (agent, provider, container) = try makeTestContext()
        _ = container
        let service = FakeChatService()
        service.enqueueEventStream([.contentDelta(empty), .finished(.stop)])
        service.enqueueEventStream([.contentDelta("Done."), .finished(.stop)])
        let loop = ChatTurnPresentation()
        let messages = [
            ChatMessage(role: "system", content: "Stable system prompt"),
            ChatMessage(role: "user", content: "Help"),
        ]
        let produced = try await ChatTurnHost.run(
            presenting: loop,
            messages: messages, tools: nil,
            agent: agent, provider: provider, chatService: service, toolExecutor: FakeToolExecutor()
        )
        #expect(produced.last?.content == "Done.")
        #expect(loop.roundsExecuted == 2)
        #expect(service.capturedEventMessages.first?.content == messages.first?.content)
        #expect(service.capturedEventMessages.last?.role == "user")
        #expect(service.capturedEventMessages.last?.content?.contains("<system_hint>") == true)
        #expect(service.capturedEventMessages.last?.content?
            .contains(Prompt.Hints.Continuation.missingReply) == true)
        #expect(service.capturedEventMessages.count == messages.count)
        #expect(messages.last?.content == "Help")
        #expect(!produced.contains { $0.role == "system" || $0.role == "user" })
    }

    @Test(arguments: [false, true])
    @MainActor func recoveryHintAppliesOnlyToTheRecoveryRequest(hasUserMessage: Bool) async throws {
        let (agent, provider, container) = try makeTestContext()
        _ = container
        let requests = OSAllocatedUnfairLock(initialState: [[ChatMessage]]())
        let service = ObservedChatService { _, messages, _ in
            requests.withLock { $0.append(messages) }
        }
        let call = ToolCall(
            id: "work",
            type: "function",
            function: .init(name: "read_core", arguments: "{}")
        )
        service.scripted.enqueueEventStreams([
            [.finished(.stop)], [.toolCall(call), .finished(.toolCalls)],
            [.contentDelta("Done."), .finished(.stop)],
        ])
        var messages = [ChatMessage(role: "system", content: "Stable system prompt")]
        if hasUserMessage {
            messages.append(ChatMessage(
                role: "user",
                content: "Help\n\n<system_hint>Existing context</system_hint>"
            ))
        }
        let loop = ChatTurnPresentation()
        let produced = try await ChatTurnHost.run(
            presenting: loop,
            messages: messages,
            tools: nil,
            agent: agent,
            provider: provider,
            chatService: service,
            toolExecutor: FakeToolExecutor()
        )
        let captured = requests.withLock { $0 }
        #expect(captured.count == 3)
        for (index, request) in captured.enumerated() {
            #expect(request.first?.content == messages.first?.content)
            #expect(request
                .contains { ($0.content ?? "").contains(Prompt.Hints.Continuation.missingReply) } ==
                (index == 1))
        }
        let recoveryUser = try #require(captured[1].last(where: { $0.role == "user" }))
        #expect(recoveryUser.content?.contains("<system_hint>") == true)
        if hasUserMessage {
            #expect(recoveryUser.localID == messages.last?.localID)
            #expect(recoveryUser.content?.contains("Existing context") == true)
        }
        #expect(!produced
            .contains { ($0.content ?? "").contains(Prompt.Hints.Continuation.missingReply) })
        #expect(!messages
            .contains { ($0.content ?? "").contains(Prompt.Hints.Continuation.missingReply) })
    }

    @Test(arguments: ["empty", "eof", "network"])
    @MainActor func recoversAfterToolsWithoutRepeatingWork(ending: String) async throws {
        let (agent, provider, container) = try makeTestContext()
        _ = container
        let service = FakeChatService()
        let executor = FakeToolExecutor()
        let call = ToolCall(
            id: "work",
            type: "function",
            function: .init(name: "read_core", arguments: "{}")
        )
        service.enqueueEventStream([
            .contentDelta("Checking."),
            .toolCall(call),
            .finished(.toolCalls),
        ])
        service.enqueueEventStream(
            ending == "empty" ? [.finished(.stop)] : [.contentDelta("The result is")],
            endingWith: ending == "network" ? URLError(.networkConnectionLost) : nil
        )
        service.enqueueEventStream([.contentDelta("Done."), .finished(.stop)])
        let loop = ChatTurnPresentation()
        let produced = try await ChatTurnHost.run(
            presenting: loop,
            messages: [ChatMessage(role: "user", content: "Help")], tools: toolDefinitions,
            agent: agent, provider: provider, chatService: service, toolExecutor: executor
        )
        #expect(executor.calls.count == 1)
        #expect(loop.roundsExecuted == 3)
        #expect(produced.last?.content == "Done.")
        #expect(produced.last?.content == loop.fullText)
        #expect(produced.last?.content == loop.displayedText)
        #expect(service.capturedEventMessages.contains { $0.toolCallID == "work" })
        if ending != "empty" {
            #expect(service.capturedEventMessages.contains { $0.content == "The result is" })
        }
    }

    @Test @MainActor func repeatedSilenceOffersContinuationAndPreservesTools() async throws {
        let (agent, provider, container) = try makeTestContext()
        _ = container
        let service = FakeChatService()
        let executor = FakeToolExecutor()
        let call = ToolCall(
            id: "work",
            type: "function",
            function: .init(name: "read_core", arguments: "{}")
        )
        service.enqueueEventStream([.toolCall(call), .finished(.toolCalls)])
        service.enqueueEventStreams([[.finished(.stop)], [.finished(.stop)]])
        let loop = ChatTurnPresentation()
        do {
            _ = try await ChatTurnHost.run(
                presenting: loop,
                messages: [],
                tools: toolDefinitions,
                agent: agent,
                provider: provider,
                chatService: service,
                toolExecutor: executor
            )
            Issue.record("Expected missing reply")
        } catch let error as TurnCompletionError {
            #expect(ConnectionError(from: error).recovery == .continueTurn)
        }
        #expect(loop.roundsExecuted == 3)
        #expect(executor.calls.count == 1)
        #expect(loop.buildCheckpoint().contains { $0.toolCallID == "work" })
    }

    @Test @MainActor func recoveredProseKeepsBothStreamingIdentities() async throws {
        let (agent, provider, container) = try makeTestContext()
        _ = container
        let service = FakeChatService()
        service.enqueueEventStream([.contentDelta("Partial answer")])
        service.enqueueEventStream([.contentDelta("Recovered answer"), .finished(.stop)])
        let loop = ChatTurnPresentation()
        var streamingIDs: [String] = []
        loop.onContentDelta = { _ in streamingIDs.append(loop.currentMessageID) }
        let messages = try await ChatTurnHost.run(
            presenting: loop,
            messages: [], tools: toolDefinitions, agent: agent, provider: provider,
            chatService: service, toolExecutor: FakeToolExecutor()
        )
        #expect(streamingIDs.count == 2)
        #expect(Set(streamingIDs).count == 2)
        #expect(messages.map(\.localID) == streamingIDs)
        #expect(messages.map(\.content) == ["Partial answer", "Recovered answer"])
        #expect(loop.committedMessages.map(\.localID) == Array(streamingIDs.prefix(1)))
        #expect(loop.buildCheckpoint().map(\.localID) == streamingIDs)
        #expect(loop.buildCheckpoint().map(\.localID) == streamingIDs)
        loop.settle()
        #expect(loop.buildCheckpoint().isEmpty)
    }

    @Test @MainActor func bootstrapDoneDoesNotTerminateTheNextPrompt() async throws {
        let (agent, provider, container) = try makeTestContext()
        defer { withExtendedLifetime(container) {} }
        let service = FakeChatService()
        func call(_ id: String, _ name: String) -> ChatStreamEvent {
            .toolCall(.init(id: id, type: "function", function: .init(name: name, arguments: "{}")))
        }
        service.enqueueEventStreams([
            [call("first", "done"), .finished(.toolCalls)],
            [call("second", "read_core"), .finished(.toolCalls)],
            [
                .contentDelta("Next reply"),
                .finished(.stop),
            ],
        ])
        let presentation = ChatTurnPresentation()
        var showsFinish = false
        func prompt(_ text: String) async throws -> [ChatMessage] {
            try await SpaceBootstrapTurn.run(
                presenting: presentation,
                messages: [.init(role: "user", content: text)],
                agent: agent,
                provider: provider,
                chatService: service,
                voiceNames: [],
                onDone: { showsFinish = true }
            )
        }
        #expect(try await prompt("Finish").last?.toolCallID == "first")
        #expect(showsFinish)
        #expect(try await prompt("Another question").last?.content == "Next reply")
    }

    @Test @MainActor func stoppingDuringRecoveryKeepsCompletedTools() async throws {
        let (agent, provider, container) = try makeTestContext()
        _ = container
        let loop = ChatTurnPresentation()
        let saved = OSAllocatedUnfairLock(initialState: [ChatMessage]())
        let service = ObservedChatService { index, _, _ in
            if index == 2 {
                let checkpoint = loop.stop()
                saved.withLock { $0 = checkpoint }
            }
        }
        let call = ToolCall(
            id: "done",
            type: "function",
            function: .init(name: "read_core", arguments: "{}")
        )
        service.scripted.enqueueEventStreams([
            [.toolCall(call), .finished(.toolCalls)], [.finished(.stop)], [.finished(.stop)],
        ])
        _ = try await ChatTurnHost.run(
            presenting: loop,
            messages: [],
            tools: toolDefinitions,
            agent: agent,
            provider: provider,
            chatService: service,
            toolExecutor: FakeToolExecutor()
        )
        #expect(saved.withLock { $0.contains { $0.toolCallID == "done" } })
    }
}
