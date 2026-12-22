@testable import EiginSDK
import EiginSDKBindings
import Synchronization
import Testing

@Test func adapterForwardsThePolicyReturnedByDispatch() async throws {
    var host = TurnHostFixture(prepare: { _, _ in throw RequestError.NoEligibleModel }, execute: { call in
        Issue.record("Adapter bypassed the registration")
        return .init(toolCallId: call.id, content: "", isError: true)
    }, refreshTools: { nil }, classifyFailure: { _ in .terminal })
    host.registered = { call in
        .completed(.init(result: .init(toolCallId: call.id, content: "done", isError: false), screeningPolicy: .init(fields: [], errorOrigin: .system)))
    }
    let adapter = TurnHostAdapter(host: host, presentation: nil, observe: { _ in }, lifecycle: .init(), scheduleTool: { $0() }, beforeToolExecution: {})
    let callback = PolicyCallback(noHandle: .init())
    adapter.invokeHostTool(operationId: 1, handle: "native", call: turnCall("observed"), completion: callback)
    try await waitForTurn { callback.completed.withLock { $0 } }
}

@Test func adapterDoesNotSubmitRejectedResults() async throws {
    var host = TurnHostFixture(prepare: { _, _ in throw RequestError.NoEligibleModel }, execute: { call in
        Issue.record("Rejected work must not invoke the executor")
        return .init(toolCallId: call.id, content: "unexpected", isError: false)
    }, refreshTools: { nil }, classifyFailure: { _ in .terminal })
    host.registered = { call in
        .rejected(.init(toolCallId: call.id, content: "interrupted", isError: true))
    }
    let adapter = TurnHostAdapter(host: host, presentation: nil, observe: { _ in }, lifecycle: .init(), scheduleTool: { $0() }, beforeToolExecution: {})
    let callback = RejectionCallback(noHandle: .init())
    adapter.invokeHostTool(operationId: 1, handle: "native", call: turnCall("rejected"), completion: callback)
    try await waitForTurn { callback.completed.withLock { $0 } }
}

private final class RejectionCallback: TurnToolCallback, @unchecked Sendable {
    let completed = Mutex(false)
    override func rejectWithResult(result: LocalToolResult) -> Bool {
        #expect(result.toolCallId == "rejected" && result.content == "interrupted" && result.isError)
        completed.withLock { $0 = true }
        return true
    }

    override func succeedWithPolicy(result _: LocalToolResult, policy _: ToolResultPolicy?) -> Bool {
        Issue.record("Rejected results must not be submitted for assessment")
        completed.withLock { $0 = true }
        return false
    }
}

@Test func rejectedInlineResultCrossesTheRustBridgeUnchanged() async throws {
    let content = "{\"errors\":[\"Interrupted — café e\u{301}\"]}"
    var host = TurnHostFixture(prepare: { _, inline in
        let events = TurnEvents([.contentDelta(text: "answer"), .finished(reason: .stop)])
        return .init(providerID: "local", local: true, services: .scripted(validate: { _ in }, open: { _, _ in
            let result = await inline.execute(turnCall("rejected"))
            #expect(result.toolCallId == "rejected")
            #expect(result.isError)
            #expect(result.content.utf8.elementsEqual(content.utf8))
            return .init(next: { await events.next() }, cancel: {})
        }))
    }, execute: { call in
        Issue.record("Rejected work must not invoke the executor")
        return .init(toolCallId: call.id, content: "unexpected", isError: false)
    }, refreshTools: { nil }, classifyFailure: { _ in .terminal })
    host.registered = { call in
        .rejected(.init(toolCallId: call.id, content: content, isError: true))
    }
    let output = try await makeTurn(input: turnInput(), router: .init(), services: host).run()
    let result = try #require(output.first { $0.message.role == "tool" })
    #expect(result.message.content?.utf8.elementsEqual(content.utf8) == true)
}

private final class PolicyCallback: TurnToolCallback, @unchecked Sendable {
    let completed = Mutex(false)
    override func succeedWithPolicy(result: LocalToolResult, policy: ToolResultPolicy?) -> Bool {
        #expect(result.content == "done" && result.toolCallId == "observed")
        #expect(policy == .init(fields: [], errorOrigin: .system))
        completed.withLock { $0 = true }
        return true
    }
}
