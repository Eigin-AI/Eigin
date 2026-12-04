@testable import Eigin
import EiginSDK
import Factory
import Foundation
import os
import SwiftData
import Testing

extension ChatTurnPresentationTests {
    @Test(arguments: [
        true,
        false,
    ]) @MainActor func toolRoundEndsSpeechSegmentOnlyAfterProse(hasProse: Bool) async throws {
        let (agent, provider, _container) = try makeTestContext()
        _ = _container
        let fakeChatService = FakeChatService()
        let fakeToolExecutor = FakeToolExecutor()

        let toolCall = ToolCall(
            id: "call_1", type: "function",
            function: .init(name: "read_core", arguments: "{\"core\":\"identity\"}")
        )

        // Round 1: prose followed by a tool call — the round boundary.
        fakeChatService
            .enqueueEventStream((hasProse ? [.contentDelta("Let me check my identity. ")] : []) + [
                .toolCall(toolCall),
                .finished(.toolCalls),
            ])
        // Round 2: final content.
        fakeChatService.enqueueEventStream([
            .contentDelta("Got it!"),
            .finished(.stop),
        ])

        fakeToolExecutor.setResult(for: "call_1", content: "{\"result\":\"I am a test agent.\"}")

        var segmentEnds = 0
        let loop = ChatTurnPresentation()
        loop.onSegmentEnd = { segmentEnds += 1 }

        _ = try await ChatTurnHost.run(
            presenting: loop,
            messages: [ChatMessage(role: "user", content: "Read my identity")],
            tools: toolDefinitions,
            agent: agent,
            provider: provider,
            chatService: fakeChatService,
            toolExecutor: fakeToolExecutor
        )

        #expect(segmentEnds == (hasProse ? 1 : 0))
    }

    @Test @MainActor func segmentEndNotFiredOnContentOnlyTurn() async throws {
        let (agent, provider, _container) = try makeTestContext()
        _ = _container
        let fakeChatService = FakeChatService()
        let fakeToolExecutor = FakeToolExecutor()

        fakeChatService.enqueueEventStream([
            .contentDelta("Just an answer."),
            .finished(.stop),
        ])

        var segmentEnds = 0
        let loop = ChatTurnPresentation()
        loop.onSegmentEnd = { segmentEnds += 1 }

        _ = try await ChatTurnHost.run(
            presenting: loop,
            messages: [ChatMessage(role: "user", content: "Hi")],
            tools: nil,
            agent: agent,
            provider: provider,
            chatService: fakeChatService,
            toolExecutor: fakeToolExecutor
        )

        #expect(segmentEnds == 0)
    }

    @Test @MainActor func beforeToolCallRunsBeforeEachToolExecution() async throws {
        let (agent, provider, _container) = try makeTestContext()
        _ = _container
        let fakeChatService = FakeChatService()
        let fakeToolExecutor = FakeToolExecutor()

        let firstCall = ToolCall(
            id: "call_1", type: "function",
            function: .init(name: "read_core", arguments: "{\"core\":\"identity\"}")
        )
        let secondCall = ToolCall(
            id: "call_2", type: "function",
            function: .init(name: "read_core", arguments: "{\"core\":\"user\"}")
        )

        fakeChatService.enqueueEventStream([
            .toolCall(firstCall),
            .toolCall(secondCall),
            .finished(.toolCalls),
        ])
        fakeChatService.enqueueEventStream([
            .contentDelta("Got it!"),
            .finished(.stop),
        ])

        var hookOrder: [String] = []
        let loop = ChatTurnPresentation()
        loop
            .beforeToolCall = { name in
                hookOrder.append("before \(name) \(fakeToolExecutor.calls.count)")
            }
        loop.afterToolCall = { hookOrder.append("after \(fakeToolExecutor.calls.count)") }

        let produced = try await ChatTurnHost.run(
            presenting: loop,
            messages: [ChatMessage(role: "user", content: "Read my identity")],
            tools: toolDefinitions,
            agent: agent,
            provider: provider,
            chatService: fakeChatService,
            toolExecutor: fakeToolExecutor
        )

        #expect(hookOrder == ["before read_core 0", "after 1", "before read_core 1", "after 2"])
        #expect(produced.count == 4)
    }

    @Test @MainActor func executingEventIsLiveBeforeBeforeToolCallSuspends() async throws {
        let (agent, provider, _container) = try makeTestContext()
        _ = _container
        let fakeChatService = FakeChatService()
        let fakeToolExecutor = FakeToolExecutor()

        let call = ToolCall(
            id: "call_1", type: "function",
            function: .init(name: "read_core", arguments: "{\"core\":\"identity\"}")
        )

        fakeChatService.enqueueEventStream([
            .toolCall(call),
            .finished(.toolCalls),
        ])
        fakeChatService.enqueueEventStream([
            .contentDelta("Done"),
            .finished(.stop),
        ])
        fakeToolExecutor.setResult(for: "read_core", content: "{\"result\":\"ok\"}")

        // The assistant message commits before tool execution, so a live
        // `.executing` event must exist already when `beforeToolCall` (which
        // can take seconds) suspends — otherwise the committed row reads as
        // done with no output (issue #121).
        var eventStatusAtSuspension: ToolEventStatus?
        let loop = ChatTurnPresentation()
        loop.beforeToolCall = { [weak loop] _ in
            eventStatusAtSuspension = loop?.toolEvents.first(where: { $0.id == "call_1" })?.status
        }

        _ = try await ChatTurnHost.run(
            presenting: loop,
            messages: [ChatMessage(role: "user", content: "Read my identity")],
            tools: toolDefinitions,
            agent: agent,
            provider: provider,
            chatService: fakeChatService,
            toolExecutor: fakeToolExecutor
        )

        #expect(eventStatusAtSuspension == .executing)
    }

    /// A mid-round prose message's feed row ("msg-<localID>") must match the id the live
    /// streaming row used while that prose was still displaying (`streamingItemID`).
    /// If they diverge, the feed sees a new row identity when the round seals and
    /// re-mounts it — replaying the grow-in animation as a visible flicker (#173).
    @Test @MainActor func proseSealsKeepStreamingRowIdentity() async throws {
        let (agent, provider, _container) = try makeTestContext()
        _ = _container
        let fakeChatService = FakeChatService()
        let fakeToolExecutor = FakeToolExecutor()

        let toolCall = ToolCall(
            id: "call_1", type: "function",
            function: .init(name: "read_core", arguments: "{\"core\":\"identity\"}")
        )

        // Round 1: prose, then a tool call — the flicker-prone mid-round seal.
        fakeChatService.enqueueEventStream([
            .contentDelta("Checking your identity..."),
            .toolCall(toolCall),
            .finished(.toolCalls),
        ])

        // Round 2: final prose.
        fakeChatService.enqueueEventStream([
            .contentDelta("You are a test agent."),
            .finished(.stop),
        ])

        fakeToolExecutor.setResult(for: "call_1", content: "{\"result\":\"I am a test agent.\"}")

        let loop = ChatTurnPresentation()

        // Capture the live row id in call order, once per prose segment. Each
        // enqueued round here emits exactly one contentDelta, so the Nth capture
        // corresponds to the Nth committed prose message.
        var streamingIDs: [String] = []
        loop.onContentDelta = { [weak loop] _ in
            guard let loop, let id = loop.streamingItemID else { return }
            streamingIDs.append(id)
        }

        let messages = [ChatMessage(role: "user", content: "Read my identity")]

        let produced = try await ChatTurnHost.run(
            presenting: loop,
            messages: messages,
            tools: toolDefinitions,
            agent: agent,
            provider: provider,
            chatService: fakeChatService,
            toolExecutor: fakeToolExecutor
        )

        let proseMessages = produced.filter { $0.role == "assistant" && $0.content != nil }
        #expect(proseMessages.count == 2)
        #expect(streamingIDs.count == 2)

        // Each committed prose message's feed id must equal the id its live row used
        // while streaming, and the two segments must not collide on the same id.
        for (message, liveID) in zip(proseMessages, streamingIDs) {
            #expect(liveID == "msg-\(message.localID)")
        }
        #expect(streamingIDs[0] != streamingIDs[1])
    }
}
