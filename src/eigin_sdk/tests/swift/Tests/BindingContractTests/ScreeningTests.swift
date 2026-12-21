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
        let host = try SearchHost()
        await check {
            var records: [[DiagnosticEvent]] = []
            let definition = InferenceToolDefinition(name: "web_search", description: "", parametersJson: "{}")
            for handle in ["first", "second"] {
                let turn = try host.turn(binding: .host(handle: handle, definition: definition))
                // Preparation ends after the inline execution; no provider is contacted.
                _ = try? await turn.run()
                records.append(receiver.events)
            }
            XCTAssertEqual(host.invocations.withLock { $0 }, ["first", "second"])
            let initial = try XCTUnwrap(records.first)
            XCTAssertFalse(initial.contains { $0.message == "Tool result preparation" })
            let parts = initial.filter { $0.message == "Tool result assessment" }
            XCTAssertEqual(parts.count, 3)
            let query = try XCTUnwrap(parts.first)
            XCTAssertEqual(query.fields.first { $0.name == "tool" }?.value, "web_search")
            XCTAssertEqual(query.fields.first { $0.name == "field" }?.value, "query")
            XCTAssertFalse(query.fields.contains { $0.value == "museum" })
            let events = try XCTUnwrap(records.last).dropFirst(initial.count)
            let event = try XCTUnwrap(events.first { $0.message == "Tool result preparation" })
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

private final class SearchHost: TurnHost {
    typealias OperationID = UInt64
    let content: String
    let invocations = Mutex<[String]>([])
    private let registrations: [String: any SearchImplementation]

    init() throws {
        content = try fixture("search")
        registrations = ["first": RelaySearch(body: content), "second": CachedSearch(cached: content)]
    }

    func turn(binding: ToolBinding) throws -> ChatTurnOperation {
        let registration = ToolRegistration(binding: binding, capabilities: [], interactive: false)
        let registry = try TurnToolRegistry(tools: [registration], grants: .init(builtIn: [:], discovered: [:], chat: [], canPrompt: false, scope: .preauthorized))
        let input = ChatTurnInput(messages: [], tools: registry, model: "local", initialInstruction: nil,
                                  allowInterruptionRecovery: false, propagateStreamCancellation: false)
        return ChatTurnOperation(input: input, router: ModelRouter(), host: self)
    }

    func prepare(operationId _: OperationID, context _: TurnContext, inline: InlineTurnOperation, completion: TurnPrepareCallback) {
        Task {
            let result = await inline.execute(call: .init(id: "same-id", kind: "function", name: "web_search", arguments: "{}"))
            XCTAssertTrue(result.content.utf8.elementsEqual(content.utf8))
            completion.fail(error: .NoEligibleModel)
        }
    }

    func invokeHostTool(operationId _: OperationID, handle: String, call: InferenceToolCall, completion: TurnToolCallback) {
        guard let tool = registrations[handle] else { _ = completion.reject(); return }
        invocations.withLock { $0.append(handle) }
        let result = tool.execute(call)
        _ = completion.succeedWithPolicy(result: result, policy: tool.policy)
    }

    func prompt(operationId _: OperationID, call _: InferenceToolCall, completion: TurnGrantCallback) {
        XCTFail("Unexpected prompt")
        _ = completion.succeed(grant: nil)
    }

    func saveGrant(operationId _: OperationID, keys _: [String], completion: TurnNotifyCallback) {
        XCTFail("Unexpected chat grant")
        _ = completion.succeed()
    }

    func toolStatus(operationId _: OperationID, call _: InferenceToolCall, status _: ToolStatus, completion: TurnNotifyCallback) {
        _ = completion.succeed()
    }

    func notify(operationId _: OperationID, event _: ChatTurnEvent, completion: TurnNotifyCallback) {
        _ = completion.succeed()
    }

    func present(operationId _: OperationID, work _: TurnPresentation, completion: TurnNotifyCallback) {
        _ = completion.succeed()
    }

    func signals(operationId _: OperationID, boundary _: TurnSignalBoundary, completion: TurnSignalsCallback) {
        _ = completion.succeed(signals: .init(cancelled: false, stopped: false, terminate: false))
    }

    func refreshTools(operationId _: OperationID, completion: TurnToolsCallback) {
        _ = completion.succeed(tools: nil)
    }

    func classifyFailure(error _: RequestError) -> TurnFailure {
        .terminal
    }

    func cancelOperation(operationId _: OperationID) {}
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
