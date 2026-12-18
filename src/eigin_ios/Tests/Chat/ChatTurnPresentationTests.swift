@testable import Eigin
import EiginSDK
import Factory
import Foundation
import os
import SwiftData
import Testing

@Suite("ChatTurnPresentation", .serialized)
struct ChatTurnPresentationTests {
    @MainActor
    func makeTestContext() throws -> (Agent, Provider, ModelContainer) {
        let config = ModelConfiguration(isStoredInMemoryOnly: true)
        let container = try ModelContainer(
            for: Schema(SchemaV15.models, version: SchemaV15.versionIdentifier),
            configurations: config
        )
        let provider = Provider(name: "Test", baseURL: "https://fake.local")
        container.mainContext.insert(provider)

        let agent = Agent(name: "TestAgent", providerID: provider.id, model: "test-model")
        agent.identityCore = "I am a test agent."
        agent.userCore = "The user is a tester."
        agent.soulCore = ""
        container.mainContext.insert(agent)

        return (agent, provider, container)
    }

    @Test(arguments: [ToolPermissionLevel.always, .ask])
    @MainActor func headlessTurnContinuesWithNativeToolResult(
        permission: ToolPermissionLevel
    ) async throws {
        let (agent, provider, container) = try makeTestContext()
        defer { withExtendedLifetime(container) {} }
        let service = FakeChatService()
        let call = ToolCall(id: "headless", type: "function", function: .init(
            name: "read_core", arguments: #"{"core":"identity"}"#
        ))
        service.enqueueEventStream([.toolCall(call), .finished(.toolCalls)])
        service.enqueueEventStream([.contentDelta("Answer"), .finished(.stop)])
        let registry = ToolRegistry(tools: [ReadCoreTool()])
        let policy = AgentPermissionPolicy(
            builtInGrants: ["read_core": permission],
            discoveredGrants: [:], chatGrants: [], canPromptUser: true
        )
        let host = await ChatTurnHost(
            request: .init(
                messages: [ChatMessage(role: "user", content: "Who are you?")],
                registry: registry,
                agent: agent, provider: provider, model: agent.model, cacheKey: nil, sentAt: nil,
                routing: nil, conversationID: nil, initialInstruction: nil,
                propagatesStreamCancellation: false
            ),
            environment: .init(
                paging: ContextPagingSession(),
                routing: Container.shared.modelRouter().inferenceContext(),
                chatService: service,
                refreshCatalog: { _ in nil }
            ),
            toolExecution: NativeToolExecution(permissionPolicy: policy)
        )
        let output = try await host.makeTurn().run()
        let results = service.capturedEventMessages
            .filter { $0.role == "tool" && $0.toolCallID == call.id }
        #expect(results.count == 1)
        #expect(results.first?.content?
            .contains(permission == .always ? "test agent" :
                "cannot respond to a permission request") == true)
        #expect(host.messages(output).last?.content == "Answer")
    }

    @Test(arguments: [false, true], [false, true])
    @MainActor func retainsPrivateHistoryAcrossToolRounds(
        prose: Bool,
        checkpoint: Bool
    ) async throws {
        let (agent, provider, container) = try makeTestContext()
        _ = container
        provider.baseURL = "https://api.mistral.ai/v1"
        agent.model = "mistral-large-4-0"
        let service = FakeChatService()
        let history = try MistralReasoningHistory(
            origin: ReasoningOrigin(
                providerID: provider.id,
                endpoint: provider.baseURL,
                model: agent.model
            ),
            parts: [MistralContentPart(type: "thinking", thinking: [.text("hidden")])]
                + (prose ? [.text("Checking")] : [])
        ).stored()
        let call = ToolCall(
            id: "call00001",
            type: "function",
            function: .init(name: "lookup", arguments: "{}")
        )
        service.enqueueEventStream((prose ? [.contentDelta("Checking")] : []) + [
            .reasoningHistory(history), .toolCall(call), .finished(.toolCalls),
        ])
        service.enqueueEventStream([.contentDelta("Answer"), .finished(.stop)])
        let loop = ChatTurnPresentation()
        var savedCheckpoint: [ChatMessage] = []
        var refreshTools: ChatTurnHost.ToolRefresh?
        if checkpoint {
            refreshTools = {
                savedCheckpoint = loop.stop()
                return .init(tools: [])
            }
        }
        _ = try await ChatTurnHost.run(
            presenting: loop,
            refreshTools: refreshTools,
            messages: [ChatMessage(role: "user", content: "Hello")],
            agent: agent, provider: provider, chatService: service,
            registry: FakeToolExecutor().registry(["lookup"])
        )
        var continuation = service.capturedEventMessages
        if checkpoint {
            continuation = try reloadMessages(
                savedCheckpoint,
                schema: Schema(SchemaV15.models, version: SchemaV15.versionIdentifier)
            )
        }
        #expect(continuation.contains { $0.role == "tool" && $0.toolCallID == call.id })
        #expect(!continuation.contains { $0.content?.contains("hidden") == true })
        let assistant = try await requestAssistant(
            in: continuation,
            agent: agent,
            provider: provider
        )
        let parts = try #require(assistant["content"] as? [[String: Any]])
        #expect((parts.first?["thinking"] as? [[String: String]])?.first?["text"] == "hidden")
        #expect((assistant["tool_calls"] as? [[String: Any]])?.first?["id"] as? String == call.id)
        #expect(parts.count == (prose ? 2 : 1))
    }

    @MainActor func reloadMessages(
        _ messages: [ChatMessage],
        schema: Schema
    ) throws -> [ChatMessage] {
        let store = try ModelContainer(
            for: schema,
            configurations: ModelConfiguration(isStoredInMemoryOnly: true)
        )
        for message in messages {
            store.mainContext.insert(Message.from(message))
        }
        try store.mainContext.save()
        return try ModelContext(store)
            .fetch(FetchDescriptor<Message>(sortBy: [SortDescriptor(\.timestamp)]))
            .map { $0.toChatMessage() }
    }

    @MainActor private func requestAssistant(
        in continuation: [ChatMessage],
        agent: Agent,
        provider: Provider
    ) async throws -> [String: Any] {
        let url = provider.baseURL + "/chat/completions"
        FakeURLProtocol.stubResponse(
            for: url,
            data: Data(
                "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n"
                    .utf8
            ),
            statusCode: 200
        )
        let client = OpenAICompatibleClient(
            baseURL: provider.baseURL,
            apiToken: "test",
            session: FakeURLProtocol.fakeSession(),
            providerID: provider.id
        )
        let stream = try await client.chatCompletionEventStream(
            messages: continuation,
            model: agent.model,
            tools: nil
        )
        for try await _ in stream {}
        let body = try #require(FakeURLProtocol.lastRequestBody(for: url))
        let json = try #require(JSONSerialization.jsonObject(with: body) as? [String: Any])
        let messages = try #require(json["messages"] as? [[String: Any]])
        return try #require(messages.first { $0["role"] as? String == "assistant" })
    }
}

struct SuspendedOptionsExecutor: Tool {
    let executeOptions: @MainActor @Sendable (ToolCall) async -> Void
    let name = "present_options"
    let displayName = "Options"
    let executionMode = ToolExecutionMode.interactive
    let capabilities = [PresentOptionsTool.capability]

    func definition() -> ToolDefinition {
        .init(name: name, description: displayName, parameters: .init(type: "object"))
    }

    @MainActor func execute(_ toolCall: ToolCall, agent: Agent) async -> ToolResult {
        await executeOptions(toolCall)
        return .init(toolCallID: toolCall.id, content: "Dismissed", isError: false)
    }
}
