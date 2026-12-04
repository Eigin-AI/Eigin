@testable import Eigin
import EiginSDK
import Factory
import Foundation
import os
import SwiftData
import Testing

extension ChatTurnPresentationTests {
    @Test(arguments: [false, true])
    @MainActor func stoppedOptionsCannotAppendASecondResultAfterSettling(
        cancelTask: Bool
    ) async throws {
        let (agent, provider, container) = try makeTestContext()
        _ = container
        let loop = ChatTurnPresentation()
        let service = FakeChatService()
        let call = ToolCall(
            id: "options", type: "function",
            function: .init(name: "present_options", arguments: "{}")
        )
        service.enqueueEventStream([.toolCall(call), .finished(.toolCalls)])
        let (entered, signal) = AsyncStream<Void>.makeStream()
        let executor = SuspendedOptionsExecutor { _ in
            signal.yield(())
            _ = await loop.presentOptions(OptionSet(id: call.id, question: nil, options: []))
        }
        let task = Task {
            try await ChatTurnHost.run(
                presenting: loop,
                messages: [], tools: nil, agent: agent, provider: provider,
                chatService: service, toolExecutor: executor
            )
        }
        for await _ in entered {
            break
        }
        let checkpoint = loop.stop()
        loop.settle()
        if cancelTask { task.cancel() }
        do {
            let returned = try await task.value
            #expect(returned.isEmpty)
        } catch is CancellationError {
            #expect(cancelTask)
        }

        #expect(checkpoint.count { $0.toolCallID == call.id } == 1)
        #expect(loop.buildCheckpoint().isEmpty)
    }

    @Test @MainActor func cancelledOptionsCannotClearReplacementInteraction() async throws {
        let (agent, provider, container) = try makeTestContext()
        _ = container
        let loop = ChatTurnPresentation()
        let service = FakeChatService()
        let calls = ["old", "new"].map {
            ToolCall(
                id: $0,
                type: "function",
                function: .init(name: "present_options", arguments: "{}")
            )
        }
        service.enqueueEventStreams(calls.map { [.toolCall($0), .finished(.toolCalls)] }
            + [[.contentDelta("Done"), .finished(.stop)]])
        let (entered, signal) = AsyncStream<Void>.makeStream()
        var entry = entered.makeAsyncIterator()
        let (returning, returningSignal) = AsyncStream<Void>.makeStream()
        var releaseOld: CheckedContinuation<Void, Never>?
        let executor = SuspendedOptionsExecutor { call in
            signal.yield(())
            _ = await loop.presentOptions(OptionSet(id: call.id, question: nil, options: []))
            if call.id == "old" {
                await withCheckedContinuation {
                    releaseOld = $0
                    returningSignal.yield(())
                }
            }
        }
        func startTurn() -> Task<[ChatMessage], Error> {
            Task {
                try await ChatTurnHost.run(
                    presenting: loop,
                    messages: [],
                    tools: nil,
                    agent: agent,
                    provider: provider,
                    chatService: service,
                    toolExecutor: executor
                )
            }
        }
        let oldTask = startTurn()
        _ = await entry.next()
        let oldRequest = try #require(loop.pendingOptions)
        _ = loop.stop()
        loop.settle()
        oldTask.cancel()
        for await _ in returning {
            break
        }
        let replacement = startTurn()
        _ = await entry.next()
        #expect(loop.pendingOptions?.id == "new")
        loop.resolveOptions(.dismissed, requestID: oldRequest.responseID)
        #expect(loop.pendingOptions?.id == "new")
        releaseOld?.resume()
        do { _ = try await oldTask.value } catch is CancellationError {}
        #expect(loop.isAwaitingUserInteraction)
        #expect(loop.pendingOptions?.id == "new")
        #expect(!loop.buildCheckpoint().contains { $0.toolCallID == "old" })
        try loop.resolveOptions(
            .selected(label: "Continue"),
            requestID: #require(loop.pendingOptions).responseID
        )
        let completed = try await replacement.value
        #expect(completed.count { $0.toolCallID == "new" } == 1)
    }

    @Test @MainActor func stopDuringStreamingPreservesPartialProseIdentity() async throws {
        let (agent, provider, container) = try makeTestContext()
        _ = container
        let loop = ChatTurnPresentation()
        let service = FakeChatService()
        service.enqueueEventStream([
            .contentDelta("Partial"),
            .contentDelta(" discarded"),
            .finished(.stop),
        ])
        var checkpoint: [ChatMessage] = []
        loop.onContentDelta = { _ in checkpoint = loop.stop() }
        let produced = try await ChatTurnHost.run(
            presenting: loop,
            messages: [], tools: nil, agent: agent, provider: provider,
            chatService: service, toolExecutor: FakeToolExecutor()
        )
        #expect(produced.isEmpty)
        #expect(checkpoint.map(\.content) == ["Partial"])
        #expect(checkpoint.first?.toolCalls == nil)
        #expect(loop.buildCheckpoint().map(\.localID) == checkpoint.map(\.localID))
        loop.settle()
        #expect(loop.buildCheckpoint().isEmpty)
    }

    @Test @MainActor func checkpointBeforeExecutionClosesBatchWithoutDuplicatingProse(
    ) async throws {
        let (agent, provider, container) = try makeTestContext()
        _ = container
        let loop = ChatTurnPresentation()
        let executor = FakeToolExecutor()
        let service = FakeChatService()
        let calls = ["a", "b"].map {
            ToolCall(id: $0, type: "function", function: .init(name: "read_core", arguments: "{}"))
        }
        service.enqueueEventStream([.contentDelta("Working")] + calls.map { .toolCall($0) }
            + [.finished(.toolCalls)])
        var checkpoint: [ChatMessage] = []
        loop.beforeToolCall = { _ in checkpoint = loop.stop() }
        _ = try await ChatTurnHost.run(
            presenting: loop,
            messages: [], tools: nil, agent: agent, provider: provider,
            chatService: service, toolExecutor: executor
        )
        #expect(executor.calls.isEmpty)
        #expect(checkpoint.map(\.role) == ["assistant", "tool", "tool"])
        #expect(checkpoint.first?.content == "Working")
        #expect(checkpoint.first?.toolCalls?.map(\.id) == ["a", "b"])
        #expect(checkpoint.dropFirst().map(\.content)
            == [ToolResult.interruptedContent, ToolResult.interruptedContent])
        #expect(loop.buildCheckpoint().first?.localID == checkpoint.first?.localID)
    }

    @Test @MainActor func stoppedBatchPersistsPairedResultsAndContinuesWithoutReplay() async throws {
        let (agent, provider, container) = try makeTestContext()
        _ = container
        let loop = ChatTurnPresentation()
        let executor = FakeToolExecutor()
        let service = FakeChatService()
        let calls = ["first", "second", "third"].map {
            ToolCall(id: $0, type: "function", function: .init(name: $0, arguments: "{}"))
        }
        executor.setResult(for: "first", content: "Completed action")
        service.enqueueEventStream(calls.map { .toolCall($0) } + [.finished(.toolCalls)])
        var checkpoint: [ChatMessage] = []
        loop.beforeToolCall = { name in
            if name == "second" {
                checkpoint = loop.stop()
                let repeated = loop.buildCheckpoint()
                #expect(repeated.map(\.content) == checkpoint.map(\.content))
                #expect(repeated.map(\.toolCallID) == checkpoint.map(\.toolCallID))
                #expect(repeated.prefix(2).map(\.localID) == checkpoint.prefix(2).map(\.localID))
            }
        }
        _ = try await ChatTurnHost.run(
            presenting: loop,
            messages: [],
            tools: nil,
            agent: agent,
            provider: provider,
            chatService: service,
            toolExecutor: executor
        )
        #expect(executor.calls.map(\.id) == ["first"])
        let persisted = try reloadMessages(
            checkpoint,
            schema: Schema(SchemaV12.models, version: SchemaV12.versionIdentifier)
        )
        #expect(persisted.filter { $0.toolCallID == "first" }
            .map(\.content) == ["Completed action"])
        for call in calls {
            #expect(persisted.count { $0.toolCallID == call.id } == 1)
        }
        #expect(persisted.first?.toolCalls?.map(\.id) == calls.map(\.id))
        loop.settle()
        loop.beforeToolCall = nil
        service.enqueueEventStream([
            .contentDelta("The first action completed. The remaining actions were interrupted."),
            .finished(.stop),
        ])
        let reply = try await ChatTurnHost.run(
            presenting: loop,
            messages: persisted,
            tools: nil,
            agent: agent,
            provider: provider,
            chatService: service,
            toolExecutor: executor,
            continuationInstruction: Prompt.Hints.Continuation.interrupted
        )
        #expect(reply.last?.content?.contains("first action completed") == true)
        #expect(executor.calls.map(\.id) == ["first"])
        for call in calls {
            #expect(service.capturedEventMessages.count { $0.toolCallID == call.id } == 1)
        }
    }
}
