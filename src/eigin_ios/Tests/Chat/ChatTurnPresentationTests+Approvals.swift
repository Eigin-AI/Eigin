@testable import Eigin
import EiginSDK
import Factory
import Foundation
import os
import SwiftData
import Testing

extension ChatTurnPresentationTests {
    /// Tool executor with an `onExecute` hook, to observe live loop state
    /// mid-execution. `FakeToolExecutor` is final, so this is test-local.
    private final class HookToolExecutor: ToolExecutor, @unchecked Sendable {
        var onExecute: (@MainActor () -> Void)?

        @MainActor func dispatch(_ toolCall: ToolCall, agent: Agent) async -> ToolDispatchResult {
            onExecute?()
            return .completed(.init(
                toolCallID: toolCall.id,
                content: "{\"result\":\"OK\"}",
                isError: false
            ))
        }
    }

    @Test(arguments: [true, false])
    @MainActor func deniedCallKeepsExistingErrorAndSkipsExecutor(never: Bool) async throws {
        let (agent, _, container) = try makeTestContext()
        _ = container
        let loop = ChatTurnPresentation(permissionPolicy: AgentPermissionPolicy(
            builtInGrants: ["read_core": never ? .never : .ask], discoveredGrants: [:],
            chatGrants: [], canPromptUser: false
        ))
        let executor = FakeToolExecutor()
        let call = ToolCall(
            id: "denied",
            type: "function",
            function: .init(name: "read_core", arguments: "{}")
        )
        let result = await loop.toolExecution.execute(
            call,
            agent: agent,
            executor: executor,
            approval: loop.toolExecution.requestPermission
        )
        let message = never ? Localized.Permission.toolDeniedByPolicy :
            "Permission required. Ask the user to open the app to grant permission for this action."
        #expect(result.toolCallID == call.id)
        #expect(result.isError)
        #expect(result.content == ToolHelpers.output(errors: [message]))
        #expect(loop.toolEvents.first?.status == .error(result.content))
        #expect(executor.calls.isEmpty)
    }

    @Test @MainActor func chatGrantAppliesBeforeTheNextCall() async throws {
        let (agent, _, container) = try makeTestContext()
        _ = container
        let policy = AgentPermissionPolicy(
            builtInGrants: ["read_core": .ask],
            discoveredGrants: [:],
            chatGrants: [],
            canPromptUser: true
        )
        let loop = ChatTurnPresentation(permissionPolicy: policy)
        let executor = FakeToolExecutor()
        var grants: [[String]] = []
        loop.onChatGrant = { grants.append($0.map(\.key)) }
        let first = ToolCall(
            id: "first",
            type: "function",
            function: .init(name: "read_core", arguments: "{}")
        )
        let pending = Task { await loop.toolExecution.execute(
            first,
            agent: agent,
            executor: executor,
            approval: loop.toolExecution.requestPermission
        ) }
        defer { _ = loop.stop(); pending.cancel() }
        let firstToken = try await nextPrompt(in: loop)
        loop.resolvePermission(.allowForChat, requestID: firstToken)
        #expect(await pending.value.isError == false)
        #expect(grants == [["read_core"]])
        loop.reset()
        try #require(loop.permissionPolicy.permissionLevel(for: "read_core") == .always)
        let second = ToolCall(id: "second", type: "function", function: first.function)
        #expect(await loop.toolExecution.execute(
            second,
            agent: agent,
            executor: executor,
            approval: loop.toolExecution.requestPermission
        )
        .isError == false)
        #expect(executor.calls.map(\.id) == ["first", "second"])
        #expect(grants.count == 1)

        let otherChat = ChatTurnPresentation(permissionPolicy: policy)
        let other = Task {
            await otherChat.toolExecution.execute(
                second,
                agent: agent,
                executor: executor,
                approval: otherChat.toolExecution.requestPermission
            )
        }
        defer { _ = otherChat.stop() }
        let otherToken = try await nextPrompt(in: otherChat)
        otherChat.resolvePermission(.deny, requestID: otherToken)
        #expect(await other.value.isError)
        #expect(executor.calls.count == 2)
    }

    @Test(arguments: [false, true])
    @MainActor func pendingCallFinishesBeforeLateApproval(cancel: Bool) async throws {
        let (agent, _, container) = try makeTestContext()
        defer { withExtendedLifetime(container) {} }
        let execution = NativeToolExecution(permissionPolicy: AgentPermissionPolicy(
            builtInGrants: ["read_core": .ask], discoveredGrants: [:], chatGrants: [],
            canPromptUser: true
        ))
        var grants = 0
        execution.onChatGrant = { _ in grants += 1 }
        let executor = FakeToolExecutor()
        let call = ToolCall(
            id: "pending",
            type: "function",
            function: .init(name: "read_core", arguments: "{}")
        )
        let (requests, presented) = AsyncStream<String>.makeStream()
        let (results, completed) = AsyncStream<ToolResult>.makeStream()
        let task = Task {
            let result = await execution
                .execute(call, agent: agent, executor: executor) { request in
                    presented.yield(request.id)
                    return await execution.requestPermission(request)
                }
            completed.yield(result)
            completed.finish()
        }
        let timeout = Task {
            try await Task.sleep(for: .seconds(5))
            Issue.record("Timed out waiting for the permission task")
            presented.finish()
            completed.finish()
            execution.stop()
        }
        defer { timeout.cancel() }
        var iterator = requests.makeAsyncIterator()
        let token = try #require(await iterator.next())
        if cancel { task.cancel() } else { execution.stop() }
        var resultIterator = results.makeAsyncIterator()
        let result = try #require(await resultIterator.next())
        #expect(result.isError)
        execution.resolvePermission(.allowForChat, requestID: token)
        #expect(grants == 0)
        #expect(executor.calls.isEmpty)
    }

    @Test @MainActor func stopAfterApprovalInvalidatesInitialCallAndToken() async throws {
        let (agent, _, container) = try makeTestContext()
        defer { withExtendedLifetime(container) {} }
        let loop = ChatTurnPresentation(permissionPolicy: AgentPermissionPolicy(
            builtInGrants: ["read_core": .ask], discoveredGrants: [:], chatGrants: [],
            canPromptUser: true
        ))
        let executor = FakeToolExecutor()
        var grants = 0
        loop.onChatGrant = { _ in grants += 1 }
        let call = ToolCall(
            id: "reused",
            type: "function",
            function: .init(name: "read_core", arguments: "{}")
        )
        let first = Task { await loop.toolExecution.execute(
            call,
            agent: agent,
            executor: executor,
            approval: loop.toolExecution.requestPermission
        ) }
        let oldToken = try await nextPrompt(in: loop)
        loop.resolvePermission(.allowForChat, requestID: oldToken)
        _ = loop.stop()
        #expect(await first.value.isError)
        loop.reset()
        let second = Task { await loop.toolExecution.execute(
            call,
            agent: agent,
            executor: executor,
            approval: loop.toolExecution.requestPermission
        ) }
        defer { _ = loop.stop() }
        let newToken = try await nextPrompt(in: loop)
        loop.resolvePermission(.allowForChat, requestID: oldToken)
        #expect(loop.pendingPermission?.id == newToken)
        loop.resolvePermission(.deny, requestID: newToken)
        #expect(await second.value.isError)
        #expect(grants == 0)
        #expect(executor.calls.isEmpty)
    }

    @Test @MainActor func cancellationAtGrantSkipsTimedExecutor() async throws {
        let (agent, _, container) = try makeTestContext()
        defer { withExtendedLifetime(container) {} }
        let execution = NativeToolExecution(permissionPolicy: AgentPermissionPolicy(
            builtInGrants: ["read_core": .ask], discoveredGrants: [:], chatGrants: [],
            canPromptUser: true
        ))
        let call = ToolCall(
            id: "cancel",
            type: "function",
            function: .init(name: "read_core", arguments: "{}")
        )
        let executor = FakeToolExecutor()
        execution.onChatGrant = { _ in withUnsafeCurrentTask { $0?.cancel() } }
        let task = Task {
            await execution.executeRegistered(call, agent: agent, executor: executor) { _ in
                .allowForChat
            }
        }
        let cancelled = await task.value
        #expect(cancelled.result.isError)
        #expect(cancelled.result.content.utf8.elementsEqual(ToolResult.interruptedContent.utf8))
        guard case .rejected = cancelled
        else { Issue.record("Cancelled invocation was assessed"); return }
        #expect(executor.calls.isEmpty)
    }

    @Test @MainActor func cancellationBeforeInlineExecutorPreservesContentAcrossBridge(
    ) async throws {
        let (agent, provider, container) = try makeTestContext()
        defer { withExtendedLifetime(container) {} }
        provider.baseURL = "local://test"
        let service = FakeChatService()
        let executor = FakeToolExecutor()
        let call = ToolCall(
            id: "cancel-before-executor", type: "function",
            function: .init(name: "read_core", arguments: "{}")
        )
        service.enqueueInlineToolCalls([call])
        service.enqueueEventStream([.contentDelta("Done"), .finished(.stop)])
        let loop = ChatTurnPresentation(permissionPolicy: AgentPermissionPolicy(
            builtInGrants: ["read_core": .ask], discoveredGrants: [:], chatGrants: [],
            canPromptUser: true
        ))
        loop.onChatGrant = { [weak loop] _ in loop?.toolExecution.stop() }
        let task = Task { @MainActor in
            try await ChatTurnHost.run(
                presenting: loop,
                messages: [ChatMessage(role: "user", content: "Read")],
                tools: toolDefinitions, agent: agent, provider: provider,
                chatService: service, toolExecutor: executor
            )
        }
        defer { task.cancel() }
        let token = try await nextPrompt(in: loop)
        loop.resolvePermission(.allowForChat, requestID: token)
        let output = try await task.value
        let result = try #require(output.first { $0.toolCallID == call.id })
        #expect(result.content?.utf8.elementsEqual(ToolResult.interruptedContent.utf8) == true)
        #expect(executor.calls.isEmpty)
    }

    @Test(arguments: ["approve", "deny", "stop"])
    @MainActor func multiplePermissionsIgnoreLateResponses(action: String) async throws {
        let approveSecond = action == "approve"
        let (agent, provider, container) = try makeTestContext()
        _ = container
        let service = FakeChatService()
        let executor = FakeToolExecutor()
        let calls = ["permission-a", "permission-b"].map {
            ToolCall(id: $0, type: "function", function: .init(name: "read_core", arguments: "{}"))
        }
        service.enqueueEventStream(calls.map { .toolCall($0) } + [.finished(.toolCalls)])
        service.enqueueEventStream([.contentDelta("Done"), .finished(.stop)])
        let loop = ChatTurnPresentation(permissionPolicy: AgentPermissionPolicy(
            builtInGrants: ["read_core": .ask], discoveredGrants: [:],
            chatGrants: [], canPromptUser: true
        ))
        let task = Task { @MainActor in
            try await ChatTurnHost.run(
                presenting: loop,
                messages: [ChatMessage(role: "user", content: "Read twice")],
                tools: toolDefinitions, agent: agent, provider: provider,
                chatService: service, toolExecutor: executor
            )
        }
        defer { _ = loop.stop(); task.cancel() }
        let tokenA = try await nextPrompt(in: loop)
        loop.resolvePermission(.allowOnce, requestID: tokenA)
        let tokenB = try await nextPrompt(in: loop)
        loop.resolvePermission(.deny, requestID: tokenA)
        loop.resolvePermission(.allowOnce, requestID: "unknown")
        #expect(loop.pendingPermission?.id == tokenB)
        #expect(executor.calls.map(\.id) == ["permission-a"])
        if action == "stop" {
            var queuedStarted = false
            let queued = Task {
                queuedStarted = true
                return await loop.requestPermission(PermissionRequest(
                    id: "permission-c", toolName: "read_core", toolDisplayName: "Read",
                    disclosure: nil
                ))
            }
            try await waitForPermissionCondition { queuedStarted }
            let checkpoint = loop.stop()
            #expect(checkpoint.count { $0.toolCallID == "permission-a" } == 1)
            #expect(checkpoint.filter { $0.toolCallID == "permission-b" }.map(\.content)
                == [ToolResult.interruptedContent])
            loop.resolvePermission(.allowOnce, requestID: tokenB)
            #expect(await queued.value == .deny)
            _ = try await task.value
            #expect(loop.pendingPermission == nil)
            #expect(executor.calls.map(\.id) == ["permission-a"])
            return
        }
        loop.resolvePermission(approveSecond ? .allowOnce : .deny, requestID: tokenB)
        let produced = try await task.value
        #expect(executor.calls
            .map(\.id) == (approveSecond ? ["permission-a", "permission-b"] : ["permission-a"]))
        #expect(loop.toolEvents.last?.status == (approveSecond ? .completed : .denied))
        let secondResult = try #require(produced.first { $0.toolCallID == "permission-b" })
        #expect((secondResult.content?.contains("User denied this action.") == true) ==
            !approveSecond)
    }

    @MainActor
    private func nextPrompt(in loop: ChatTurnPresentation) async throws -> String {
        try await waitForPermissionCondition { loop.pendingPermission != nil }
        return try #require(loop.pendingPermission).id
    }

    @MainActor
    private func waitForPermission(_ id: String, in loop: ChatTurnPresentation) async throws {
        try await waitForPermissionCondition { loop.pendingPermission?.id == id }
    }

    @MainActor
    private func waitForPermissionCondition(_ condition: () -> Bool) async throws {
        let deadline = ContinuousClock.now.advanced(by: .seconds(5))
        while !condition(), ContinuousClock.now < deadline {
            try await Task.sleep(for: .milliseconds(10))
        }
        try #require(condition())
    }

    @Test @MainActor func overlappingPermissionWaitsKeepTheirOwnResponses() async throws {
        let loop = ChatTurnPresentation()
        let a = PermissionRequest(
            id: "a",
            toolName: "read_core",
            toolDisplayName: "Read",
            disclosure: nil
        )
        let b = PermissionRequest(
            id: "b",
            toolName: "read_core",
            toolDisplayName: "Read",
            disclosure: nil
        )
        let first = Task { await loop.requestPermission(a) }
        try await waitForPermission("a", in: loop)
        var secondStarted = false
        let second = Task {
            secondStarted = true
            return await loop.requestPermission(b)
        }
        try await waitForPermissionCondition { secondStarted }
        #expect(loop.pendingPermission?.id == "a")
        loop.resolvePermission(.allowOnce, requestID: "a")
        try await waitForPermission("b", in: loop)
        loop.resolvePermission(.deny, requestID: "a")
        #expect(loop.pendingPermission?.id == "b")
        loop.resolvePermission(.deny, requestID: "b")
        #expect(await first.value == .allowOnce)
        #expect(await second.value == .deny)
        #expect(loop.pendingPermission == nil)
    }

    @Test @MainActor func grantingPermissionResumesExecutingStatus() async throws {
        let (agent, provider, _container) = try makeTestContext()
        _ = _container
        let fakeChatService = FakeChatService()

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

        // read_core is `.ask` and prompting is allowed, so the event parks
        // in `.awaitingPermission` until the user resolves the prompt.
        let policy = AgentPermissionPolicy(
            builtInGrants: ["read_core": .ask],
            discoveredGrants: [:],
            chatGrants: [],
            canPromptUser: true
        )
        let executor = HookToolExecutor()
        let loop = ChatTurnPresentation(permissionPolicy: policy)
        var statusDuringExecution: ToolEventStatus?
        executor.onExecute = { [weak loop] in
            // Issue #121 follow-up: after the grant, the row must say
            // ".executing" again, not stay parked on permission.
            statusDuringExecution = loop?.toolEvents.first(where: { $0.id == "call_1" })?.status
        }

        Task { @MainActor in
            let token = try await nextPrompt(in: loop)
            loop.resolvePermission(.allowOnce, requestID: token)
        }

        let produced = try await ChatTurnHost.run(
            presenting: loop,
            messages: [ChatMessage(role: "user", content: "Read my identity")],
            tools: toolDefinitions,
            agent: agent,
            provider: provider,
            chatService: fakeChatService,
            toolExecutor: executor
        )

        #expect(statusDuringExecution == .executing)
        #expect(produced.count == 3)
    }
}
