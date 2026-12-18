@testable import Eigin
import Foundation
import SwiftData
import Testing

extension ChatTurnPresentationTests {
    @MainActor private func approvalLoop(
        level: ToolPermissionLevel = .ask, canPrompt: Bool = true
    ) -> ChatTurnPresentation {
        ChatTurnPresentation(permissionPolicy: AgentPermissionPolicy(
            builtInGrants: ["read_core": level], discoveredGrants: [:],
            chatGrants: [], canPromptUser: canPrompt
        ))
    }

    @MainActor private func nextPrompt(in loop: ChatTurnPresentation) async throws -> String {
        let deadline = ContinuousClock.now.advanced(by: .seconds(5))
        while loop.pendingPermission == nil, ContinuousClock.now < deadline {
            try await Task.sleep(for: .milliseconds(10))
        }
        return try #require(loop.pendingPermission).id
    }

    @MainActor private func submit(
        _ loop: ChatTurnPresentation, executor: FakeToolExecutor,
        rounds: [[String]], inline: Bool = false
    ) async throws -> [ChatMessage] {
        let (agent, provider, container) = try makeTestContext()
        defer { withExtendedLifetime(container) {} }
        let service = FakeChatService()
        if inline { provider.baseURL = "local://test" }
        for ids in rounds {
            let calls = ids.map { id in
                ToolCall(id: id, type: "function", function: .init(
                    name: "read_core", arguments: #"{"core":"\#(id)"}"#
                ))
            }
            if inline {
                service.enqueueInlineToolCalls(calls)
            } else {
                service.enqueueEventStream(calls.map { .toolCall($0) } + [.finished(.toolCalls)])
            }
        }
        service.enqueueEventStream([.contentDelta("Done"), .finished(.stop)])
        return try await ChatTurnHost.run(
            presenting: loop, refreshTools: { executor.registry() },
            messages: [ChatMessage(role: "user", content: "Read")],
            agent: agent, provider: provider, chatService: service, registry: executor.registry()
        )
    }

    @Test(arguments: [ToolPermissionLevel.never, .ask])
    @MainActor func unavailablePermissionSkipsNativeInvocation(
        level: ToolPermissionLevel
    ) async throws {
        let loop = approvalLoop(level: level, canPrompt: false)
        let executor = FakeToolExecutor()
        let output = try await submit(loop, executor: executor, rounds: [["blocked"]])
        let result = try #require(output.first { $0.toolCallID == "blocked" }?.content)
        if level == .ask { #expect(result.contains("cannot respond to a permission request")) }
        #expect(!result.contains("user denied"))
        #expect(loop.pendingPermission == nil)
        #expect(loop.toolEvents.first?.status == .error(Localized.ToolDetail.failed))
        #expect(executor.calls.isEmpty)
    }

    @Test @MainActor func revocationDuringPreparationWithdrawsTheTool() async throws {
        let (agent, provider, container) = try makeTestContext()
        let store = ToolGrantStore(context: container.mainContext, agentID: agent.id)
        try store.set(ReadCoreTool.capability, level: .always)
        let policy = PermissionPolicyLoader.load(
            for: agent,
            chatID: nil,
            modelContext: container.mainContext
        )
        let service = FakeChatService()
        let call = ToolCall(id: "revoked", type: "function", function: .init(
            name: "read_core", arguments: #"{"core":"identity"}"#
        ))
        service.enqueueEventStream([.toolCall(call), .finished(.toolCalls)])
        service.enqueueEventStream([.contentDelta("Done"), .finished(.stop)])
        let executor = FakeToolExecutor()
        try store.set(ReadCoreTool.capability, level: .never)
        let output = try await ChatTurnHost.run(
            presenting: ChatTurnPresentation(permissionPolicy: policy),
            messages: [ChatMessage(role: "user", content: "Read")],
            agent: agent, provider: provider, chatService: service, registry: executor.registry()
        )
        #expect(output
            .contains {
                $0.toolCallID == "revoked" && $0.content?
                    .contains("current permissions block") == true
            })
        #expect(executor.calls.isEmpty)
    }

    @Test @MainActor func losingPromptUILeavesTheNextCallEligible() async throws {
        let loop = approvalLoop()
        let executor = FakeToolExecutor()
        let task = Task { try await submit(loop, executor: executor, rounds: [["first", "second"]])
        }
        defer { _ = loop.stop(); task.cancel() }
        let first = try await nextPrompt(in: loop)
        loop.resolvePermission(.unavailable, requestID: first)
        let second = try await nextPrompt(in: loop)
        loop.resolvePermission(.allowOnce, requestID: second)
        let output = try await task.value
        #expect(output
            .contains {
                $0.toolCallID == "first" && $0.content?
                    .contains("cannot respond to a permission request") == true
            })
        #expect(executor.calls.map(\.id) == ["second"])
        loop.canPresentPermission = { false }
        let background = try await submit(loop, executor: executor, rounds: [["third"]])
        #expect(background
            .contains {
                $0.toolCallID == "third" && $0.content?
                    .contains("cannot respond to a permission request") == true
            })
    }

    @Test @MainActor func changedPolicyDiscardsApprovalBeforePersistence() async throws {
        let (agent, provider, container) = try makeTestContext()
        let service = FakeChatService()
        let call = ToolCall(id: "pending", type: "function", function: .init(
            name: "read_core", arguments: #"{"core":"identity"}"#
        ))
        service.enqueueEventStream([.toolCall(call), .finished(.toolCalls)])
        service.enqueueEventStream([.contentDelta("Done"), .finished(.stop)])
        let loop = approvalLoop()
        let executor = FakeToolExecutor()
        loop.onChatGrant = { _ in Issue.record("Saved a revoked permission") }
        let task = Task {
            try await ChatTurnHost.run(
                presenting: loop, messages: [ChatMessage(role: "user", content: "Read")],
                agent: agent, provider: provider, chatService: service,
                registry: executor.registry()
            )
        }
        defer { _ = loop.stop(); task.cancel() }
        let token = try await nextPrompt(in: loop)
        let store = ToolGrantStore(context: container.mainContext, agentID: agent.id)
        try store.set(ReadCoreTool.capability, level: .never)
        loop.resolvePermission(.allowForChat, requestID: token)
        let output = try await task.value
        #expect(output.contains { $0.toolCallID == "pending" })
        #expect(executor.calls.isEmpty)
    }

    @Test @MainActor func disconnectedServerCannotReceiveLateApproval() async throws {
        let config = URLSessionConfiguration.ephemeral
        config.protocolClasses = [InitiativeMCPProtocol.self]
        let manager = MCPServerManager(
            keychainService: PreviewKeychainService(), oauthService: StoredBackgroundMCPAuth(),
            httpConfiguration: config
        )
        let server = MCPServer(
            name: "Calendar",
            url: "https://catalog.test/appointments",
            authType: .oauth
        )
        #expect(await manager.connect(server: server) == nil)
        let remote = try #require(manager.toolProxies(serverID: server.id).first)
        let (agent, provider, container) = try makeTestContext()
        defer { withExtendedLifetime(container) {} }
        let service = FakeChatService()
        let call = ToolCall(id: "pending", type: "function", function: .init(
            name: remote.name, arguments: "{}"
        ))
        service.enqueueEventStream([.toolCall(call), .finished(.toolCalls)])
        service.enqueueEventStream([.contentDelta("Done"), .finished(.stop)])
        let loop = approvalLoop()
        loop.onChatGrant = { _ in Issue.record("Saved a grant for a disconnected server") }
        let task = Task {
            try await ChatTurnHost.run(
                presenting: loop, messages: [ChatMessage(role: "user", content: "Check")],
                agent: agent, provider: provider, chatService: service,
                registry: ToolRegistry(tools: [remote])
            )
        }
        defer { _ = loop.stop(); task.cancel() }
        let token = try await nextPrompt(in: loop)
        manager.disconnect(serverID: server.id)
        loop.resolvePermission(.allowForChat, requestID: token)
        let output = try await task.value
        let result = try #require(output.first { $0.toolCallID == "pending" })
        #expect(result.content?.contains("no longer available") == true)
        #expect(!InitiativeMCPProtocol.calledTools.contains("appointments"))
    }

    @Test(arguments: [true, false])
    @MainActor func decisionCoversQueuedCallsAndRefresh(approve: Bool) async throws {
        let loop = approvalLoop()
        let executor = FakeToolExecutor()
        var grants: [[String]] = []
        loop.onChatGrant = { grants.append($0.map(\.key)) }
        let task = Task {
            try await submit(loop, executor: executor, rounds: [["a", "b"], ["c"]])
        }
        defer { _ = loop.stop(); task.cancel() }
        let token = try await nextPrompt(in: loop)
        #expect(loop.toolEvents.first?.status == .awaitingPermission)
        loop.resolvePermission(approve ? .allowForChat : .deny, requestID: token)
        let output = try await task.value
        #expect(grants == (approve ? [["read_core"]] : []))
        #expect(executor.calls.map(\.id) == (approve ? ["a", "b", "c"] : []))
        #expect(loop.toolEvents.map(\.status) == Array(
            repeating: approve ? ToolEventStatus.completed : .denied,
            count: 3
        ))
        if !approve {
            let results = output.filter { $0.role == "tool" }
            #expect(results.count == 3)
            #expect(results.allSatisfy { $0.toolResultDisposition == .denied })
            #expect(results.allSatisfy { $0.content?.contains("denied `read_core`") == true })
        }
        loop.reset()
        #expect(loop.permissionPolicy
            .permissionLevel(for: "read_core") == (approve ? .always : .ask))
        let retry = Task { try await submit(loop, executor: executor, rounds: [["retry"]]) }
        defer { retry.cancel() }
        if !approve {
            let newToken = try await nextPrompt(in: loop)
            #expect(newToken != token)
            loop.resolvePermission(.allowOnce, requestID: newToken)
        }
        _ = try await retry.value
        #expect(executor.calls.last?.id == "retry")
    }

    @Test(arguments: ["approve", "deny", "stop"])
    @MainActor func multiplePermissionsIgnoreLateResponses(action: String) async throws {
        let loop = approvalLoop()
        let executor = FakeToolExecutor()
        var statusDuringExecution: ToolEventStatus?
        executor
            .onExecute = { [weak loop] in statusDuringExecution = loop?.toolEvents.last?.status }
        let task = Task { try await submit(loop, executor: executor, rounds: [["a", "b"]]) }
        defer { _ = loop.stop(); task.cancel() }
        let tokenA = try await nextPrompt(in: loop)
        loop.resolvePermission(.allowOnce, requestID: tokenA)
        let tokenB = try await nextPrompt(in: loop)
        #expect(statusDuringExecution == .executing)
        loop.resolvePermission(.deny, requestID: tokenA)
        loop.resolvePermission(.allowOnce, requestID: "unknown")
        #expect(loop.pendingPermission?.id == tokenB)
        #expect(executor.calls.map(\.id) == ["a"])
        if action == "stop" {
            let checkpoint = loop.stop()
            #expect(checkpoint.count { $0.toolCallID == "a" } == 1)
            #expect(checkpoint.filter { $0.toolCallID == "b" }
                .map(\.content) == [ToolResult.interruptedContent])
            loop.resolvePermission(.allowForChat, requestID: tokenB)
            _ = try await task.value
            #expect(loop.pendingPermission == nil)
            #expect(executor.calls.map(\.id) == ["a"])
            return
        }
        let approve = action == "approve"
        loop.resolvePermission(approve ? .allowOnce : .deny, requestID: tokenB)
        _ = try await task.value
        #expect(executor.calls.map(\.id) == (approve ? ["a", "b"] : ["a"]))
        #expect(loop.toolEvents.last?.status == (approve ? .completed : .denied))
    }

    @Test @MainActor func cancellationBeforeInlineExecutorPreservesContentAcrossBridge(
    ) async throws {
        let loop = approvalLoop()
        let executor = FakeToolExecutor()
        loop.onChatGrant = { [weak loop] _ in loop?.toolExecution.stop() }
        let task = Task { try await submit(
            loop,
            executor: executor,
            rounds: [["cancel"]],
            inline: true
        ) }
        defer { task.cancel() }
        let token = try await nextPrompt(in: loop)
        loop.resolvePermission(.allowForChat, requestID: token)
        let output = try await task.value
        #expect(output.first { $0.toolCallID == "cancel" }?.content == ToolResult
            .interruptedContent)
        #expect(executor.calls.isEmpty)
    }

    @Test @MainActor func cancelledPermissionWaitDoesNotConsumeNextResponse() async throws {
        let loop = approvalLoop()
        func request(_ id: String) -> PermissionRequest {
            .init(id: id, toolName: "read_core", toolDisplayName: "Read", disclosure: nil)
        }
        let first = Task { await loop.requestPermission(request("first")) }
        _ = try await nextPrompt(in: loop)
        let second = Task { await loop.requestPermission(request("second")) }
        first.cancel()
        #expect(await first.value == .deny)
        let token = try await nextPrompt(in: loop)
        #expect(token == "second")
        loop.resolvePermission(.allowForChat, requestID: "first")
        loop.resolvePermission(.allowOnce, requestID: token)
        #expect(await second.value == .allowOnce)
    }
}
