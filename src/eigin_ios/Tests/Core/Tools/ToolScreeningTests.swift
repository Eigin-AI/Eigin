@testable import Eigin
import EiginSDK
import Foundation
import Testing

@Suite("Tool screening provenance")
struct ToolScreeningTests {
    @Test @MainActor func resultErrorOriginOverridesToolDefault() async {
        for origin in [Origin.system, .user, .external, .unknown] {
            let result = await dispatch(ErrorTool(defaultOrigin: .external, resultOrigin: origin))
            #expect(result.screeningPolicy?.errorOrigin == origin)
            #expect(parts(result).map(\.origin) == [origin])
            #expect(result.toolCallID == "error-call")
            #expect(result.content == ToolHelpers.output(errors: ["Fixed error"]))
        }
    }

    @Test @MainActor func toolErrorDefaultAndUnknownFallback() async {
        let declared = await dispatch(ErrorTool(defaultOrigin: .system))
        #expect(parts(declared).map(\.origin) == [.system])
        let undeclared = await dispatch(ErrorTool())
        #expect(parts(undeclared).map(\.origin) == [.unknown])
    }

    @Test @MainActor func resultOriginWorksWithoutToolPolicy() async {
        let result = await dispatch(ErrorTool(resultOrigin: .system))
        #expect(result.screeningPolicy?.errorOrigin == .system)
        #expect(parts(result).map(\.origin) == [.system])
    }

    @Test @MainActor func syntheticDenialDoesNotInheritToolErrorOrigin() async {
        let execution = NativeToolExecution(permissionPolicy: DenyPolicy())
        let result = await execution.execute(
            call, agent: agent, executor: ToolRegistry(tools: [ErrorTool(defaultOrigin: .system)])
        )
        #expect(result.isError)
        #expect(result.screeningPolicy == nil)
        #expect(result.errorOrigin == nil)
        #expect(parts(result).map(\.origin) == [.unknown])
    }

    @Test @MainActor func unknownToolPreservesRejectedBytes() async {
        let outcome = await ToolRegistry(tools: []).dispatch(call, agent: agent)
        expectRejection(outcome, content: ToolHelpers.output(errors: ["Unknown tool: error_tool"]))
    }

    @Test @MainActor func cancelledKnowledgeCoordinationPreservesRejectedBytes() async {
        let registry = ToolRegistry(tools: [ErrorTool()], coordinatesKnowledge: true)
        let outcome = await Task { @MainActor in
            withUnsafeCurrentTask { $0?.cancel() }
            return await registry.dispatch(call, agent: agent)
        }.value
        expectRejection(outcome, content: CancellationError().localizedDescription)
    }

    private func expectRejection(_ outcome: ToolDispatchResult, content: String) {
        guard case .rejected(let result) = outcome else {
            Issue.record("Undispatched tool result entered the assessment path")
            return
        }
        #expect(result.isError && result.toolCallID == call.id)
        #expect(result.content.utf8.elementsEqual(content.utf8))
    }

    private typealias Origin = EiginSDK.Experimental.Agent.PartOrigin

    private var call: ToolCall {
        .init(
            id: "error-call",
            type: "function",
            function: .init(name: "error_tool", arguments: "{}")
        )
    }

    @MainActor private var agent: Agent {
        Agent(name: "T", providerID: UUID(), model: "m")
    }

    @MainActor private func dispatch(_ tool: ErrorTool) async -> ToolResult {
        await ToolRegistry(tools: [tool]).execute(call, agent: agent)
    }

    private func parts(_ result: ToolResult) -> [EiginSDK.Experimental.Agent.ScreeningPart] {
        EiginSDK.Experimental.Agent.prepareScreening(.init(
            result: .init(
                toolCallId: result.toolCallID,
                content: result.content,
                isError: result.isError
            ),
            screeningPolicy: result.screeningPolicy
        ), revision: "error-test")
    }
}

private struct DenyPolicy: ToolPermissionPolicy {
    func permissionLevel(for _: String) -> ToolPermissionLevel {
        .never
    }
}

private struct ErrorTool: Tool {
    let category: ToolCapability.Category = .knowledge
    let name = "error_tool"
    let displayName = "Error tool"
    var defaultOrigin: EiginSDK.Experimental.Agent.PartOrigin?
    var resultOrigin: EiginSDK.Experimental.Agent.PartOrigin?

    func screeningPolicy(for _: ToolCall) -> EiginSDK.Experimental.Agent.ResultPolicy? {
        defaultOrigin.map { .init(fields: [], errorOrigin: $0) }
    }

    func definition() -> ToolDefinition {
        .init(name: name, description: "Returns an error", parameters: JSONSchema(type: "object"))
    }

    @MainActor func execute(_ call: ToolCall, agent _: Agent) async -> ToolResult {
        .init(
            toolCallID: call.id,
            content: ToolHelpers.output(errors: ["Fixed error"]),
            isError: true,
            errorOrigin: resultOrigin
        )
    }
}
