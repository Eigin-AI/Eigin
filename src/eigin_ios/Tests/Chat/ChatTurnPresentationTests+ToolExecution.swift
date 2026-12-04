@testable import Eigin
import EiginSDK
import Factory
import Foundation
import os
import SwiftData
import Testing

extension ChatTurnPresentationTests {
    @Test @MainActor func toolCallWithErrorResultContinues() async throws {
        let (agent, provider, _container) = try makeTestContext()
        _ = _container
        let fakeChatService = FakeChatService()
        let fakeToolExecutor = FakeToolExecutor()

        let toolCall = ToolCall(
            id: "call_err", type: "function",
            function: .init(name: "read_core", arguments: "{\"core\":\"bad\"}")
        )

        fakeChatService.enqueueEventStream([
            .toolCall(toolCall),
            .finished(.toolCalls),
        ])
        fakeChatService.enqueueEventStream([
            .contentDelta("I see there was an error."),
            .finished(.stop),
        ])

        fakeToolExecutor.setResult(
            for: "call_err",
            content: "{\"error\":\"Unknown core\"}",
            isError: true
        )

        let loop = ChatTurnPresentation()
        let produced = try await ChatTurnHost.run(
            presenting: loop,
            messages: [ChatMessage(role: "user", content: "Read bad core")],
            tools: toolDefinitions,
            agent: agent,
            provider: provider,
            chatService: fakeChatService,
            toolExecutor: fakeToolExecutor
        )

        #expect(produced.count == 3)
        #expect(produced[2].content == "I see there was an error.")
    }

    // MARK: - InlineToolRunner (local model path)

    @Test @MainActor func localModelCannotActivateSkillsInline() throws {
        let activation = ActivateSkillTool().definition()
        let search = ToolDefinition(
            name: "search_knowledge",
            description: "Search",
            parameters: .init(type: "object")
        )
        #expect(try LocalClient.makeBridgedTools([InferenceSDKConversion.tool(activation)]).isEmpty)
        #expect(try LocalClient.makeBridgedTools([InferenceSDKConversion.tool(search)]).count == 1)
    }

    /// Verifies that when a local model executes a tool inline via the
    /// ``InlineToolRunner``, the loop records the assistant(tool_calls) +
    /// tool(result) round into `produced` and appends a final assistant message.
    ///
    /// The fake chat service acts as the local model: it invokes the runner
    /// mid-stream, then yields only prose + .finished(.stop), never a
    /// .toolCall event. The loop must not try a second round.
    @Test @MainActor func inlineRunnerRecordsToolRoundInProduced() async throws {
        let (agent, provider, _container) = try makeTestContext()
        _ = _container
        let fakeChatService = FakeChatService()
        let fakeToolExecutor = FakeToolExecutor()

        let call = ToolCall(
            id: "inline_1", type: "function",
            function: .init(name: "read_core", arguments: "{\"core\":\"identity\"}")
        )
        fakeToolExecutor.setResult(
            for: "inline_1", content: "{\"result\":\"I am a test agent.\"}"
        )

        provider.baseURL = "local://test"
        // Queue a tool call to be executed inline by the fake service.
        fakeChatService.enqueueInlineToolCalls([call])

        // After inline execution, the "model" yields prose + stop.
        fakeChatService.enqueueEventStream([
            .contentDelta("Here is what I found."),
            .finished(.stop),
        ])

        let loop = ChatTurnPresentation(
            permissionPolicy: AlwaysAllowPolicy()
        )

        let refreshTools: ChatTurnHost.ToolRefresh = {
            Issue.record("Local inline execution must not refresh the batch registry")
            return (tools: [], executor: fakeToolExecutor)
        }

        let produced = try await ChatTurnHost.run(
            presenting: loop,
            refreshTools: refreshTools,
            messages: [ChatMessage(role: "user", content: "Who am I?")],
            tools: toolDefinitions,
            agent: agent,
            provider: provider,
            chatService: fakeChatService,
            toolExecutor: fakeToolExecutor
        )

        // Expected: assistant(tool_calls:[inline_1]) + tool(result) + assistant(prose)
        #expect(produced.count == 3)
        #expect(produced[0].role == "assistant")
        #expect(produced[0].toolCalls?.first?.id == "inline_1")
        #expect(produced[1].role == "tool")
        #expect(produced[1].toolCallID == "inline_1")
        #expect(produced[2].role == "assistant")
        #expect(produced[2].content == "Here is what I found.")
        let checkpoint = loop.buildCheckpoint()
        #expect(checkpoint.map(\.localID) == produced.map(\.localID))
        #expect(checkpoint.map(\.content) == produced.map(\.content))
        #expect(checkpoint.count { $0.toolCallID == "inline_1" } == 1)
    }

    @Test @MainActor func chunkedReplyMatchesDrainedPresentation() async throws {
        let (agent, provider, container) = try makeTestContext()
        _ = container
        let service = FakeChatService()
        service.enqueueEventStream([
            .contentDelta("Hello "), .contentDelta("🌍"), .contentDelta("!"), .finished(.stop),
        ])
        let loop = ChatTurnPresentation()
        let produced = try await ChatTurnHost.run(
            presenting: loop,
            messages: [], tools: nil, agent: agent, provider: provider,
            chatService: service, toolExecutor: FakeToolExecutor()
        )
        #expect(produced.count == 1)
        #expect(produced.last?.content == "Hello 🌍!")
        #expect(produced.last?.content == loop.fullText)
        #expect(produced.last?.content == loop.displayedText)
    }

    @Test @MainActor func multipleInlineResultsRemainOrderedIncludingErrors() async throws {
        let (agent, provider, container) = try makeTestContext()
        _ = container
        let service = FakeChatService()
        let executor = FakeToolExecutor()
        let calls = ["inline_a", "inline_b"].map {
            ToolCall(id: $0, type: "function", function: .init(name: "read_core", arguments: "{}"))
        }
        service.enqueueInlineToolCalls(calls, after: [.contentDelta("Before. ")])
        executor.setResult(for: "inline_a", content: "failed", isError: true)
        executor.setResult(for: "inline_b", content: "success")
        service.enqueueEventStream([.contentDelta("Answer"), .finished(.stop)])
        let loop = ChatTurnPresentation(permissionPolicy: AlwaysAllowPolicy())
        let produced = try await ChatTurnHost.run(
            presenting: loop,
            messages: [ChatMessage(role: "user", content: "Read")], tools: toolDefinitions,
            agent: agent, provider: provider, chatService: service, toolExecutor: executor
        )
        #expect(produced.map(\.role) == ["assistant", "tool", "assistant", "tool", "assistant"])
        #expect(produced[0].content == nil)
        #expect(produced[2].content == nil)
        #expect(produced[1].content == "failed")
        #expect(produced[3].content == "success")
        #expect(produced[4].content == "Before. Answer")
        #expect(produced[4].content == loop.fullText)
        #expect(produced[4].content == loop.displayedText)
        #expect(executor.calls.map(\.id) == calls.map(\.id))
        #expect(loop.roundsExecuted == 1)
    }

    @Test @MainActor func stopAfterOutputPrecedesMalformedBatchValidation() async throws {
        let (agent, provider, container) = try makeTestContext()
        _ = container
        let router = FakeModelRouter()
        Container.shared.modelRouter.register { router }
        defer { Container.shared.modelRouter.reset() }
        let loop = ChatTurnPresentation()
        loop.onContentDelta = { _ in _ = loop.stop() }
        let service = FakeChatService()
        let executor = FakeToolExecutor()
        service.enqueueEventStream([
            .contentDelta("Partial"),
            .toolCall(.init(
                id: "bad",
                type: "function",
                function: .init(name: "read_core", arguments: "[]")
            )),
            .finished(.toolCalls),
        ])
        let produced = try await ChatTurnHost.run(
            presenting: loop,
            messages: [],
            tools: nil,
            agent: agent,
            provider: provider,
            chatService: service,
            toolExecutor: executor
        )
        #expect(produced.isEmpty)
        #expect(executor.calls.isEmpty)
    }

    @Test(arguments: [false, true])
    @MainActor func inlineCheckpointExcludesExchangeUntilExecutionCompletes(
        stopDuringExecution: Bool
    ) async throws {
        let (agent, provider, container) = try makeTestContext()
        _ = container
        let loop = ChatTurnPresentation()
        let service = FakeChatService()
        let call = ToolCall(
            id: "inline_options",
            type: "function",
            function: .init(name: "present_options", arguments: "{}")
        )
        service.enqueueInlineToolCalls([call])
        service.enqueueEventStream([.contentDelta("Done"), .finished(.stop)])
        let (entered, signal) = AsyncStream<Void>.makeStream()
        let executor = SuspendedOptionsExecutor { _ in
            signal.yield(())
            _ = await loop.presentOptions(OptionSet(id: call.id, question: nil, options: []))
        }
        let task = Task {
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
        for await _ in entered {
            break
        }
        #expect(loop.buildCheckpoint().isEmpty)
        if stopDuringExecution {
            let stopped = loop.stop()
            #expect(stopped.isEmpty)
            #expect(try await task.value.isEmpty)
            #expect(loop.buildCheckpoint().isEmpty)
        } else {
            try loop.resolveOptions(
                .selected(label: "Continue"),
                requestID: #require(loop.pendingOptions).responseID
            )
            let produced = try await task.value
            #expect(produced.map(\.role) == ["assistant", "tool", "assistant"])
            #expect(produced[1].toolCallID == call.id)
            #expect(produced.last?.content == "Done")
        }
    }

    @Test(arguments: [false, true], ["content", "empty", "error"])
    @MainActor func lateInlineCompletionCannotChangeOutputAfterSettlement(
        replacement: Bool,
        ending: String
    ) async throws {
        let (agent, provider, container) = try makeTestContext()
        _ = container
        let loop = ChatTurnPresentation()
        let service = FakeChatService()
        let call = ToolCall(
            id: "old_inline", type: "function",
            function: .init(name: "present_options", arguments: "{}")
        )
        service.enqueueInlineToolCalls([call])
        service.enqueueEventStream(
            ending == "content" ? [.contentDelta("Old answer"), .finished(.stop)] : [],
            endingWith: ending == "error" ? URLError(.networkConnectionLost) : nil
        )
        let (entered, signal) = AsyncStream<Void>.makeStream()
        let (release, resume) = AsyncStream<Void>.makeStream()
        var executions = 0
        let executor = SuspendedOptionsExecutor { _ in
            executions += 1
            signal.yield(())
            for await _ in release {
                break
            }
        }
        let old = Task {
            try await ChatTurnHost.run(
                presenting: loop,
                messages: [], tools: nil, agent: agent, provider: provider,
                chatService: service, toolExecutor: executor
            )
        }
        for await _ in entered {
            break
        }
        #expect(loop.stop().isEmpty)
        loop.settle()
        #expect(loop.buildCheckpoint().isEmpty)
        var newMessages: [ChatMessage] = []
        if replacement {
            let nextService = FakeChatService()
            nextService.enqueueEventStream([.contentDelta("New answer"), .finished(.stop)])
            newMessages = try await ChatTurnHost.run(
                presenting: loop,
                messages: [], tools: nil, agent: agent, provider: provider,
                chatService: nextService, toolExecutor: FakeToolExecutor()
            )
            #expect(newMessages.map(\.content) == ["New answer"])
        }
        resume.yield(())
        resume.finish()
        #expect(try await old.value.isEmpty)
        let rejected = await service.capturedInlineRunner?.run(call)
        #expect(rejected?.isError == true)
        #expect(executions == 1)
        let later = loop.buildCheckpoint()
        #expect(later.map(\.role) == (replacement ? ["assistant"] : []))
        #expect(!later.contains { $0.toolCallID == call.id })
        if replacement {
            #expect(later.first?.localID == newMessages.first?.localID)
            #expect(later.first?.content == "New answer")
        }
    }

    @Test @MainActor func toolRefreshReachesNextRequestAndExecutor() async throws {
        let (agent, provider, container) = try makeTestContext()
        _ = container
        let service = FakeChatService()
        let original = FakeToolExecutor()
        let refreshed = FakeToolExecutor()
        let calls = ["activate", "new_tool"].map {
            ToolCall(id: $0, type: "function", function: .init(name: "read_core", arguments: "{}"))
        }
        service.enqueueEventStreams([
            [
                .contentDelta("Checking"),
                .providerMetadata(["signature": "first"]),
                .providerMetadata(["signature": "last"]),
                .toolCall(calls[0]),
                .finished(.toolCalls),
            ],
            [.toolCall(calls[1]), .finished(.toolCalls)],
            [.contentDelta("Done"), .providerMetadata(["final": "omitted"]), .finished(.stop)],
        ])
        let definitions = toolDefinitions
        let updated = Array(definitions.prefix(1))
        let loop = ChatTurnPresentation(permissionPolicy: AlwaysAllowPolicy())
        let refreshTools: ChatTurnHost.ToolRefresh = { (tools: updated, executor: refreshed) }
        let produced = try await ChatTurnHost.run(
            presenting: loop,
            refreshTools: refreshTools,
            messages: [ChatMessage(role: "user", content: "Activate")], tools: definitions,
            agent: agent, provider: provider, chatService: service, toolExecutor: original
        )
        #expect(original.calls.map(\.id) == ["activate"])
        #expect(refreshed.calls.map(\.id) == ["new_tool"])
        #expect(service.capturedEventTools?.map { $0.function.name } == updated
            .map { $0.function.name })
        #expect(produced[0].providerMetadata == ["signature": "last"])
        #expect(produced.last?.providerMetadata == nil)
        #expect(service.capturedEventMessages.contains { $0.toolCallID == "new_tool" })
        #expect(produced.last?.content == "Done")
    }

    /// Verifies that the runner is always passed through to the chat service,
    /// even for cloud providers (where it will be ignored via the default extension).
    @Test @MainActor func inlineRunnerIsPassedToServiceEvenForCloudProvider() async throws {
        let (agent, provider, _container) = try makeTestContext()
        _ = _container
        let fakeChatService = FakeChatService()
        let fakeToolExecutor = FakeToolExecutor()

        fakeChatService.enqueueEventStream([
            .contentDelta("Cloud response."),
            .finished(.stop),
        ])

        let loop = ChatTurnPresentation()
        _ = try await ChatTurnHost.run(
            presenting: loop,
            messages: [ChatMessage(role: "user", content: "Hello")],
            tools: nil,
            agent: agent,
            provider: provider,
            chatService: fakeChatService,
            toolExecutor: fakeToolExecutor
        )

        // The runner is always built and passed; the fake captures it.
        #expect(fakeChatService.capturedInlineRunner != nil)
    }

    /// The pre-stream wait must land in ``timeToFirstToken``, not be measured away as zero.
    @Test @MainActor func recordsTimeToFirstTokenFromRequestDispatch() async throws {
        let (agent, provider, container) = try makeTestContext()
        _ = container
        let service = FakeChatService()
        service.delayBeforeStream(.milliseconds(200))
        service.enqueueEventStream([.contentDelta("Hi"), .finished(.stop)])
        let router = DefaultModelRouter(
            reachability: FakeNetworkReachability(),
            localModelReadiness: { false }
        )
        let attempt = try await InferenceAttemptCoordinator(modelRouter: router).open(
            chatService: service, host: provider.baseURL, hostID: provider.id, model: agent.model,
            messages: [], tools: nil, cacheKey: nil, routing: { _ in nil }
        )
        for try await event in attempt.stream {
            attempt.observe(event)
        }
        let report = await attempt.report(sentAt: nil, result: .succeeded)
        let ttft = try #require(report?.firstTokenSeconds)
        #expect(ttft > 0.1)
    }
}
