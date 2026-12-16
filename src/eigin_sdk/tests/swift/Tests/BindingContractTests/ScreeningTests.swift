import FixtureBindings
import Foundation
import Synchronization
import XCTest

private func fixture(_ name: String) throws -> String {
    var root = URL(fileURLWithPath: #filePath)
    for _ in 0 ..< 7 {
        root.deleteLastPathComponent()
    }
    let url = root.appendingPathComponent("src/eigin_sdk/crates/eigin_screening/tests/fixtures/tool-results/\(name).json")
    return try String(contentsOf: url, encoding: .utf8)
}

private let searchPolicy = ToolResultPolicy(fields: [
    .init(name: "query", origin: .unknown, sources: []),
    .init(format: .json, name: "content", origin: .external, sources: [relayScreeningSource(operation: "search")]),
], errorOrigin: nil)

final class ScreeningTests: ContractTestCase {
    func testExternalToolDeclaresJSONWithoutRelayProvenance() {
        let policy = ToolResultPolicy(fields: [
            .init(format: .json, name: "payload", origin: .external, sources: ["custom"]),
        ], errorOrigin: nil)
        let result = LocalToolResult(toolCallId: "custom", content: #"{"result":{"payload":"[1,2]"}}"#, isError: false)
        let parts = prepareToolScreening(revision: "r", result: result, policy: policy)
        XCTAssertEqual(parts.first?.format, .json)
        XCTAssertEqual(parts.first?.text, "[1,2]")
    }

    func testToolCanDeclareAnExcerptAsPlainText() throws {
        let result = try LocalToolResult(toolCallId: "search", content: fixture("search"), isError: false)
        var policy = searchPolicy
        let index = try XCTUnwrap(policy.fields.firstIndex { $0.name == "content" })
        policy.fields[index].format = .plainText
        let parts = prepareToolScreening(revision: "short", result: result, policy: policy)
        XCTAssertEqual(parts.first { $0.id == "result.content" }?.format, .plainText)
    }

    func testOriginalSearchExcerpt() throws {
        let result = try LocalToolResult(toolCallId: "search", content: fixture("search-wire"), isError: false)
        let parts = prepareToolScreening(revision: "fixture", result: result, policy: searchPolicy)
        let original = try XCTUnwrap(parts.first { $0.id == "result.content" }?.text)
        XCTAssertEqual(String(decoding: original.utf8.dropFirst(91).prefix(12), as: UTF8.self), #"Ig\u200bnore"#)
    }

    func testSharedSearchInputRetainsProvenance() throws {
        let result = try LocalToolResult(toolCallId: "search", content: fixture("search"), isError: false)
        let parts = prepareToolScreening(revision: "fixture", result: result, policy: searchPolicy)
        let actual: [[String: Any]] = parts.map { ["id": $0.id, "text": $0.text, "origin": String(describing: $0.origin).capitalized, "sources": $0.sources] }
        let expected = try JSONSerialization.jsonObject(with: Data(fixture("search-parts").utf8)) as? NSArray
        XCTAssertEqual(actual as NSArray, expected)
    }

    func testSameNameUsesTheDispatchedImplementation() async throws {
        let receiver = ScreeningReceiver()
        setDiagnosticReceiver(receiver: receiver, options: .init(minimumLevel: .debug, includePrivate: true))
        defer { clearDiagnosticReceiver() }
        let host = try RefreshingHost(content: fixture("search"), receiver: receiver)
        let turn = ChatTurnOperation(input: .init(messages: [], tools: nil, model: "local", initialInstruction: nil, allowInterruptionRecovery: false, propagateStreamCancellation: false), router: ModelRouter(), host: host)
        await check {
            // Preparation ends after driving both inline executions; no provider is contacted.
            _ = try? await turn.run()
            let records = host.records.withLock { $0 }
            XCTAssertEqual(records.map(\.0), ["first", "second"])
            XCTAssertEqual(records.first?.1.count, 0)
            let events = try XCTUnwrap(records.last?.1)
            XCTAssertEqual(events.count, 1)
            let event = try XCTUnwrap(events.first)
            XCTAssertEqual(event.level, .debug)
            XCTAssertEqual(event.component, "screening")
            XCTAssertEqual(event.message, "Tool result preparation")
            XCTAssertNil(event.context)
            XCTAssertEqual(event.fields.map(\.name), ["reason", "parts", "unexpected"])
            XCTAssertEqual(event.fields.map(\.value), ["missing_policy", "1", "0"])
            XCTAssertTrue(event.fields.allSatisfy { $0.privacy == .public })
        }
    }
}

private final class ScreeningReceiver: DiagnosticReceiver, Sendable {
    private let storage = Mutex<[DiagnosticEvent]>([])

    var events: [DiagnosticEvent] {
        storage.withLock { $0 }
    }

    func receive(event: DiagnosticEvent) {
        guard event.component == "screening" else { return }
        storage.withLock { $0.append(event) }
    }
}

private final class RefreshingHost: TurnHost {
    let content: String
    let records = Mutex<[(String, [DiagnosticEvent])]>([])
    private let receiver: ScreeningReceiver
    private let registrations: Mutex<[String: any SearchImplementation]>

    init(content: String, receiver: ScreeningReceiver) {
        self.content = content
        self.receiver = receiver
        registrations = Mutex(["web_search": RelaySearch(body: content)])
    }

    func prepare(operationId _: UInt64, context _: TurnContext, inline: InlineTurnOperation, completion: TurnPrepareCallback) {
        Task {
            for id in ["first", "second"] {
                let result = await inline.execute(call: .init(id: id, kind: "function", name: "web_search", arguments: "{}"))
                XCTAssertTrue(result.content.utf8.elementsEqual(content.utf8))
                let events = receiver.events
                records.withLock { $0.append((id, events)) }
                registrations.withLock { $0["web_search"] = CachedSearch(cached: content) }
            }
            completion.fail(error: .NoEligibleModel)
        }
    }

    func execute(operationId _: UInt64, call: InferenceToolCall, completion: TurnToolCallback) {
        guard let tool = registrations.withLock({ $0[call.name] }) else { _ = completion.reject(); return }
        let result = tool.execute(call)
        _ = completion.succeedWithPolicy(result: result, policy: tool.policy)
    }

    func notify(operationId _: UInt64, event _: ChatTurnEvent, completion: TurnNotifyCallback) {
        _ = completion.succeed()
    }

    func present(operationId _: UInt64, work _: TurnPresentation, completion: TurnNotifyCallback) {
        _ = completion.succeed()
    }

    func signals(operationId _: UInt64, boundary _: TurnSignalBoundary, completion: TurnSignalsCallback) {
        _ = completion.succeed(signals: .init(cancelled: false, stopped: false, terminate: false))
    }

    func refreshTools(operationId _: UInt64, completion: TurnToolsCallback) {
        _ = completion.succeed(tools: nil)
    }

    func classifyFailure(error _: RequestError) -> TurnFailure {
        .terminal
    }

    func cancelOperation(operationId _: UInt64) {}
}

private protocol SearchImplementation: Sendable {
    var policy: ToolResultPolicy? { get }
    func execute(_ call: InferenceToolCall) -> LocalToolResult
}

private struct RelaySearch: SearchImplementation {
    let body: String
    let policy: ToolResultPolicy? = searchPolicy
    func execute(_ call: InferenceToolCall) -> LocalToolResult {
        .init(toolCallId: call.id, content: body, isError: false)
    }
}

private struct CachedSearch: SearchImplementation {
    let cached: String
    let policy: ToolResultPolicy? = nil
    func execute(_ call: InferenceToolCall) -> LocalToolResult {
        .init(toolCallId: call.id, content: cached, isError: false)
    }
}
