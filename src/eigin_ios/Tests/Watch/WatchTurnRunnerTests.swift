@testable import Eigin
import Factory
import Foundation
import os
import SwiftData
import Testing

@Suite("WatchTurnRunner", .serialized)
struct WatchTurnRunnerTests {
    @MainActor
    private func makeContainer() throws -> (Agent, Provider, ModelContainer) {
        let config = ModelConfiguration(isStoredInMemoryOnly: true)
        let container = try ModelContainer(
            for: Schema(SchemaV16.models, version: SchemaV16.versionIdentifier),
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

    @MainActor
    private func registerServices(container: ModelContainer, chatService: FakeChatService) {
        Container.shared.reset()
        Container.shared.modelContainer.register { container }
        Container.shared.chatService.register { chatService }
        Container.shared.knowledgeService.register { PreviewKnowledgeService() }
        Container.shared.intentService.register { PreviewIntentService() }
    }

    @MainActor
    private func watchChat(in container: ModelContainer) throws -> Chat {
        let id = try #require(WatchChat.storedID())
        var descriptor = FetchDescriptor<Chat>(predicate: #Predicate { $0.id == id })
        descriptor.fetchLimit = 1
        return try #require(try container.mainContext.fetch(descriptor).first)
    }

    @Test(
        "a routed small model receives the small-context tools rather than the agent model's tools"
    )
    @MainActor func routedModelControlsPreparation() async throws {
        let (agent, provider, container) = try makeContainer()
        agent.model = "mistral-large-4-0"
        agent.autoModel = true
        provider.availableModels = ["gemma-4-e2b"]
        provider.enabledModels = ["gemma-4-e2b"]
        let dispatchedModels = OSAllocatedUnfairLock(initialState: [String]())
        var dispatchedTools: [String] = []
        let service = ObservedChatService { _, _, tools in
            dispatchedTools = tools.map(\.function.name)
        }
        service.observeEffort = { model, _ in dispatchedModels.withLock { $0.append(model) } }
        service.scripted.enqueueEventStream([.contentDelta("Remembered."), .finished(.stop)])
        registerServices(container: container, chatService: service.scripted)
        Container.shared.chatService.register { service }
        let router = DefaultModelRouter(
            reachability: FakeNetworkReachability(),
            localModelReadiness: { false }
        )
        Container.shared.modelRouter.register { router }
        UserDefaults.standard.removeObject(forKey: StorageKey.watchChat)
        defer {
            UserDefaults.standard.removeObject(forKey: StorageKey.watchChat)
            Container.shared.reset()
        }

        #expect(try await WatchTurnRunner.run(question: "remember this") == "Remembered.")
        #expect(dispatchedModels.withLock { $0 } == ["gemma-4-e2b"])
        let context = try WatchAgentContext.resolve()
        let compact = ToolRegistry.smallChat(
            chatID: context.chat.id, agentID: agent.id, permissionPolicy: context.permissionPolicy
        )
        let expected = try TurnTools(compact, policy: context.permissionPolicy, hasUI: false)
            .registry.inventory().map(\.name)
        #expect(!expected.isEmpty)
        #expect(dispatchedTools == expected)
        #expect(!dispatchedTools.contains("read_core"))
    }

    @Test("a turn persists both sides of the exchange to the watch chat")
    @MainActor func turnPersistsToWatchChat() async throws {
        let (agent, provider, container) = try makeContainer()
        let service = FakeChatService()
        service.enqueueEventStream([.contentDelta("Milk added."), .finished(.stop)])
        registerServices(container: container, chatService: service)
        UserDefaults.standard.removeObject(forKey: StorageKey.watchChat)
        defer { UserDefaults.standard.removeObject(forKey: StorageKey.watchChat) }

        let reply = try await WatchTurnRunner.run(question: "put milk on my shopping list")

        #expect(reply == "Milk added.")
        let chat = try watchChat(in: container)
        #expect(chat.messages.count == 2)
        #expect(chat.messages.map(\.role) == ["user", "assistant"])
        // The chat is titled up front — generation has nothing to do here.
        #expect(chat.title == Localized.Watch.chatTitle)
    }

    @Test("a follow-up turn joins the same chat")
    @MainActor func followUpJoinsSameChat() async throws {
        let (agent, provider, container) = try makeContainer()
        let service = FakeChatService()
        service.enqueueEventStream([.contentDelta("First."), .finished(.stop)])
        service.enqueueEventStream([.contentDelta("Second."), .finished(.stop)])
        registerServices(container: container, chatService: service)
        UserDefaults.standard.removeObject(forKey: StorageKey.watchChat)
        defer { UserDefaults.standard.removeObject(forKey: StorageKey.watchChat) }

        _ = try await WatchTurnRunner.run(question: "first question")
        let chat = try watchChat(in: container)
        _ = try await WatchTurnRunner.run(question: "what did I just ask?")

        #expect(try watchChat(in: container).id == chat.id)
        #expect(try watchChat(in: container).messages.count == 4)
    }

    @Test("a watch tool exchange is saved once before the final reply")
    @MainActor func persistsToolExchangeInOrder() async throws {
        let (_, _, container) = try makeContainer()
        let service = FakeChatService()
        let call = ToolCall(id: "work", type: "function", function: .init(
            name: "read_core", arguments: "{\"core\":\"identity\"}"
        ))
        service.enqueueEventStreams([
            [.toolCall(call), .finished(.toolCalls)], [.contentDelta("Done."), .finished(.stop)],
        ])
        registerServices(container: container, chatService: service)
        UserDefaults.standard.removeObject(forKey: StorageKey.watchChat)
        defer { UserDefaults.standard.removeObject(forKey: StorageKey.watchChat) }

        #expect(try await WatchTurnRunner.run(question: "check") == "Done.")
        let messages = try WatchAgentContext.resolve().messages
        #expect(messages.map(\.role) == ["user", "assistant", "tool", "assistant"])
        #expect(messages.compactMap(\.toolCallID) == ["work"])
    }

    @Test("silent failure keeps completed tool work")
    @MainActor func silentFailureKeepsToolWork() async throws {
        let (_, _, container) = try makeContainer()
        let service = FakeChatService()
        let call = ToolCall(
            id: "work",
            type: "function",
            function: .init(name: "read_core", arguments: "{}")
        )
        service.enqueueEventStreams([
            [.toolCall(call), .finished(.toolCalls)], [.finished(.stop)], [.finished(.stop)],
        ])
        registerServices(container: container, chatService: service)
        UserDefaults.standard.removeObject(forKey: StorageKey.watchChat)
        defer { UserDefaults.standard.removeObject(forKey: StorageKey.watchChat) }
        await #expect(throws: TurnCompletionError.self) {
            try await WatchTurnRunner.run(question: "check")
        }
        let context = try WatchAgentContext.resolve()
        #expect(context.messages.contains { $0.toolCallID == "work" })
    }

    @Test("a failed turn throws, keeps the question, and persists no reply")
    @MainActor func failedTurnThrows() async throws {
        let (agent, provider, container) = try makeContainer()
        let service = FakeChatService()
        service.throwOnEventStream(URLError(.cannotConnectToHost))
        registerServices(container: container, chatService: service)
        UserDefaults.standard.removeObject(forKey: StorageKey.watchChat)
        defer { UserDefaults.standard.removeObject(forKey: StorageKey.watchChat) }

        await #expect(throws: URLError.self) {
            try await WatchTurnRunner.run(question: "anything")
        }

        // The spoken question stays as history; only the reply is withheld.
        let context = try WatchAgentContext.resolve()
        #expect(context.messages.map(\.role) == ["user"])
    }

    @Test("an abandoned turn persists its fragments but yields no reply")
    @MainActor func abandonedTurnPersistsNoReply() async throws {
        let (agent, provider, container) = try makeContainer()
        let service = FakeChatService()
        service.enqueueEventStream([
            .contentDelta("Okay, I'm going to look that up."), .finished(.stop),
        ])
        registerServices(container: container, chatService: service)
        UserDefaults.standard.removeObject(forKey: StorageKey.watchChat)
        defer { UserDefaults.standard.removeObject(forKey: StorageKey.watchChat) }

        await #expect(throws: CancellationError.self) {
            try await WatchTurnRunner.run(
                question: "do the slow thing", isAbandoned: { true }
            )
        }

        // The work did happen: narration and tool results stay in the chat as
        // context for the next message. Only the wrist keeps silent — the
        // give-up message reads on its own.
        let context = try WatchAgentContext.resolve()
        #expect(context.messages.map(\.role) == ["user", "assistant"])
        #expect(context.messages.last?.content == "Okay, I'm going to look that up.")
    }

    @Test("an ask-only tool returns a denial instead of reading agent data")
    @MainActor func watchDeniesUnapprovedRead() async throws {
        let (agent, _, container) = try makeContainer()
        container.mainContext.insert(AgentToolGrant(
            agentID: agent.id,
            capability: ReadCoreTool.capability,
            level: .ask
        ))
        let service = FakeChatService()
        registerServices(container: container, chatService: service)
        UserDefaults.standard.removeObject(forKey: StorageKey.watchChat)
        defer { UserDefaults.standard.removeObject(forKey: StorageKey.watchChat) }
        service.enqueueEventStreams([
            [
                .toolCall(.init(
                    id: "read",
                    type: "function",
                    function: .init(name: "read_core", arguments: #"{"core":"identity"}"#)
                )),
                .toolCall(.init(
                    id: "fetch", type: "function",
                    function: .init(name: "web_fetch", arguments: "{}")
                )),
                .finished(.toolCalls),
            ],
            [.contentDelta("Permission needed."), .finished(.stop)],
        ])
        _ = try await WatchTurnRunner.run(question: "read your identity")
        let result = try #require(service.capturedEventMessages.first { $0.toolCallID == "read" }?
            .content)
        // The self-modification skill is inactive; web fetch is registered but requires UI.
        #expect(result.contains("no longer available"))
        let fetch = try #require(service.capturedEventMessages.first { $0.toolCallID == "fetch" }?
            .content)
        #expect(fetch.contains("cannot respond to a permission request"))
        #expect(!result.contains(agent.identityCore))
    }

    @Test("permission prompting is disabled for a pocketed phone")
    @MainActor func promptingDisabled() throws {
        let (agent, provider, container) = try makeContainer()
        registerServices(
            container: container, chatService: FakeChatService()
        )
        UserDefaults.standard.removeObject(forKey: StorageKey.watchChat)
        defer { UserDefaults.standard.removeObject(forKey: StorageKey.watchChat) }

        let context = try WatchAgentContext.resolve()

        #expect(context.agent.id == agent.id)
        #expect(context.provider.id == provider.id)
        #expect(context.permissionPolicy.canPromptUser == false)
    }
}
