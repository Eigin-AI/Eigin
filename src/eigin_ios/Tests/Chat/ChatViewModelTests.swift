@testable import Eigin
import Factory
import Foundation
import os
import SwiftData
import Testing
import UIKit

@Suite("ChatViewModel", .serialized)
struct ChatViewModelTests {
    // MARK: - Helpers

    @MainActor
    func makeContext() throws -> (Chat, Agent, Provider, ModelContainer) {
        let config = ModelConfiguration(isStoredInMemoryOnly: true)
        let container = try ModelContainer(
            for: Schema(SchemaV16.models, version: SchemaV16.versionIdentifier),
            configurations: config
        )
        let ctx = container.mainContext

        let provider = Provider(name: "Test", baseURL: "https://fake.local")
        ctx.insert(provider)

        let agent = Agent(name: "TestAgent", providerID: provider.id, model: "test-model")
        agent.bootstrapComplete = true
        agent.identityCore = "Test"
        agent.userCore = "Test"
        agent.soulCore = ""
        ctx.insert(agent)

        let chat = Chat(agentID: agent.id, spaceID: nil)
        ctx.insert(chat)

        return (chat, agent, provider, container)
    }

    @MainActor
    private func makeViewModel(
        chat: Chat,
        container: ModelContainer
    ) -> ChatViewModel {
        Container.shared.reset()
        Container.shared.chatService.register { FakeChatService() }
        Container.shared.knowledgeService.register { PreviewKnowledgeService() }
        Container.shared.intentService.register { PreviewIntentService() }

        let vm = ChatViewModel(chatID: chat.id)
        vm.setUp(modelContext: container.mainContext)
        return vm
    }

    @Test("Icebreakers stay unavailable for initiative chats across startup and reload")
    @MainActor
    func initiativeIcebreakerEligibility() async throws {
        let (chat, _, _, container) = try makeContext()
        let occurrence = InitiativeOccurrence(
            id: "icebreaker-occurrence", registrationID: "icebreaker-test",
            deliveredAt: .now, chatID: chat.id, intentIDs: []
        )
        container.mainContext.insert(occurrence)
        try container.mainContext.save()
        let vm = makeViewModel(chat: chat, container: container)
        #expect(!vm.allowsIcebreakers)
        await vm.preloadAllMessages().value
        #expect(vm.window.isPreloaded)
        #expect(vm.chatItems.isEmpty)
        #expect(!vm.allowsIcebreakers)

        occurrence.startedAt = .now
        try container.mainContext.save()
        #expect(!vm.allowsIcebreakers)
        occurrence.completedAt = .now
        try container.mainContext.save()
        #expect(!vm.allowsIcebreakers)

        let reopened = makeViewModel(chat: chat, container: container)
        await reopened.preloadAllMessages().value
        #expect(reopened.window.isPreloaded)
        #expect(!reopened.allowsIcebreakers)
    }

    @Test("Ordinary empty chats allow icebreakers after preload, until preparation starts")
    @MainActor
    func emptyChatIcebreakerEligibility() async throws {
        let (chat, agent, provider, container) = try makeContext()
        let service = FakeChatService()
        service.enqueueEventStream([.contentDelta("Hello"), .finished(.stop)])
        let vm = makeViewModel(chat: chat, agent: agent, container: container, chatService: service)
        #expect(!vm.allowsIcebreakers)
        await vm.preloadAllMessages().value
        #expect(vm.window.isPreloaded)
        #expect(vm.allowsIcebreakers)

        vm.continueTurn(agent: agent, provider: provider, space: nil, spaces: [], mcpServers: [])
        #expect(vm.isTurnInProgress)
        #expect(!vm.isStreaming)
        #expect(!vm.allowsIcebreakers)
        vm.handleStop()
        await vm.streamTask?.value
    }

    @Test(
        "Sending the first message clears the draft with a user item and turn guard already available"
    )
    @MainActor
    func firstSendIcebreakerEligibility() async throws {
        let (chat, agent, provider, container) = try makeContext()
        let service = FakeChatService()
        service.enqueueEventStream([.contentDelta("Hello"), .finished(.stop)])
        let vm = makeViewModel(chat: chat, agent: agent, container: container, chatService: service)
        await vm.preloadAllMessages().value
        #expect(vm.allowsIcebreakers)
        #expect(vm.chatItems.isEmpty)

        vm.messageText = "Hi"
        vm.send(agent: agent, provider: provider, space: nil, spaces: [], mcpServers: [])

        #expect(vm.messageText.isEmpty)
        #expect(vm.chatItems.contains {
            if case .message(_, "user", _, _) = $0 { return true }
            return false
        })
        #expect(vm.isTurnInProgress)
        #expect(!vm.isStreaming)
        #expect(!vm.allowsIcebreakers)
        vm.handleStop()
        await vm.streamTask?.value
    }

    // MARK: - Pagination

    @Test("snapToBottom shows last page of messages")
    @MainActor
    func snapToBottom() throws {
        let (chat, _, _, container) = try makeContext()
        let vm = makeViewModel(chat: chat, container: container)

        // Simulate preloaded state with 50 messages
        vm.window.isPreloaded = true
        vm.window.allPersisted = (0 ..< 50).map { i in
            let msg = Message(role: "user", content: "Message \(i)")
            msg.chat = chat
            return msg
        }
        vm.window.messages = []
        vm.window.windowStartIndex = 0

        vm.window.snapToBottom()

        #expect(vm.window.windowStartIndex == 20) // 50 - pageBudget(30)
        #expect(vm.window.messages.count == 30)
    }

    @Test("hasOlderMessages is true when window doesn't start at 0")
    @MainActor
    func hasOlderMessages() throws {
        let (chat, _, _, container) = try makeContext()
        let vm = makeViewModel(chat: chat, container: container)

        vm.window.isPreloaded = true
        vm.window.windowStartIndex = 10
        #expect(vm.window.hasOlderMessages == true)

        vm.window.windowStartIndex = 0
        #expect(vm.window.hasOlderMessages == false)
    }

    @Test("hasNewerMessages is true when window doesn't reach the end")
    @MainActor
    func hasNewerMessages() throws {
        let (chat, _, _, container) = try makeContext()
        let vm = makeViewModel(chat: chat, container: container)

        vm.window.isPreloaded = true
        vm.window.allPersisted = (0 ..< 50).map { i in
            let msg = Message(role: "user", content: "Message \(i)")
            msg.chat = chat
            return msg
        }
        vm.window.windowStartIndex = 0
        vm.window.messages = Array(repeating: ChatMessage(role: "user", content: "x"), count: 15)

        #expect(vm.window.hasNewerMessages == true) // 0 + 15 < 50

        vm.window.windowStartIndex = 35
        #expect(vm.window.hasNewerMessages == false) // 35 + 15 = 50
    }

    // MARK: - seedTitle

    @Test("seedTitle sets title from first sentence")
    @MainActor
    func seedTitleSetsFromFirstSentence() throws {
        let (chat, _, _, container) = try makeContext()
        let vm = makeViewModel(chat: chat, container: container)
        vm.chat = chat
        chat.title = ""

        vm.seedTitle(from: "Help me plan a trip. I want to go somewhere warm.")

        #expect(chat.title == "Help me plan a trip")
        #expect(chat.titleOrigin == .seeded)
    }

    @Test("seedTitle does not overwrite existing title")
    @MainActor
    func seedTitleDoesNotOverwrite() throws {
        let (chat, _, _, container) = try makeContext()
        let vm = makeViewModel(chat: chat, container: container)
        vm.chat = chat
        chat.title = "Existing Title"

        vm.seedTitle(from: "Something else entirely.")

        #expect(chat.title == "Existing Title")
    }

    // MARK: - generateTitle

    @Test("generateTitle uses chat service to set title")
    @MainActor
    func generateTitleSetsTitle() async throws {
        let (chat, agent, provider, container) = try makeContext()

        Container.shared.reset()
        let fakeChatService = FakeChatService()
        fakeChatService.enqueueTokens(["Trip", " ", "Planning"])
        Container.shared.chatService.register { fakeChatService }
        Container.shared.knowledgeService.register { PreviewKnowledgeService() }
        Container.shared.intentService.register { PreviewIntentService() }

        let vm = ChatViewModel(chatID: chat.id)
        vm.setUp(modelContext: container.mainContext)
        vm.chat = chat
        chat.title = ""
        chat.titleOrigin = .seeded
        vm.window.messages = [
            ChatMessage(role: "user", content: "Plan a trip"),
            ChatMessage(role: "assistant", content: "Where to?"),
        ]

        chat.updatedAt = .distantPast
        try container.mainContext.save()
        let started = Date.now
        await vm.generateTitle(agent: agent, provider: provider, trigger: .appActivated)?.value
        try container.mainContext.save()

        let fresh = ModelContext(container)
        let saved = try #require(ChatLookup.find(chat.id, in: fresh))
        #expect(saved.title == "Trip Planning")
        #expect(saved.titleOrigin == .generated)
        #expect(saved.updatedAt >= started)
    }

    @Test("Deleted chats skip title eligibility and delayed persistence", arguments: [false, true])
    @MainActor
    func deletedChatSkipsPendingWork(saveDeletion: Bool) async throws {
        let (chat, agent, provider, container) = try makeContext()
        let vm = makeViewModel(chat: chat, container: container)
        vm.chat = chat
        let service = SuspendedTitleService()
        Container.shared.chatService.register { service }
        let context = container.mainContext
        try context.save()
        context.delete(chat)
        if saveDeletion { try context.save() }

        #expect(vm.generateTitle(agent: agent, provider: provider, trigger: .callEnded) == nil)
        vm.persistMessage(ChatMessage(role: "user", content: "Late user message"))
        vm.persistMessages([ChatMessage(role: "assistant", content: "Late reply")])
        vm.seedTitle(from: "Late seed")
        vm.handleStop()
        try context.save()

        #expect(try context.fetch(FetchDescriptor<Chat>()).isEmpty)
        #expect(try context.fetch(FetchDescriptor<Message>()).isEmpty)
        #expect(await service.requestCount == 0)
    }

    @Test(
        "Deleting during title generation skips writes and retries",
        arguments: [false, true],
        ["Generated title", ""]
    )
    @MainActor
    func deletedDuringTitleGeneration(saveDeletion: Bool, response: String) async throws {
        let (chat, agent, provider, container) = try makeContext()
        let vm = makeViewModel(chat: chat, container: container)
        vm.chat = chat
        let service = SuspendedTitleService()
        Container.shared.chatService.register { service }
        let context = container.mainContext
        try context.save()

        let task = try #require(vm.generateTitle(
            agent: agent,
            provider: provider,
            trigger: .callEnded
        ))
        await service.waitForRequest()
        context.delete(chat)
        if saveDeletion { try context.save() }
        await service.finish(response)
        await task.value
        try context.save()

        #expect(try context.fetch(FetchDescriptor<Chat>()).isEmpty)
        #expect(await service.requestCount == 1)
    }

    @Test(
        "Title generation preserves edits made during the request",
        arguments: ["Generated title", ""]
    )
    @MainActor
    func titleEditedDuringGeneration(response: String) async throws {
        let (chat, agent, provider, container) = try makeContext()
        let vm = makeViewModel(chat: chat, container: container)
        vm.chat = chat
        let service = SuspendedTitleService()
        Container.shared.chatService.register { service }

        let task = try #require(vm.generateTitle(
            agent: agent,
            provider: provider,
            trigger: .callEnded
        ))
        await service.waitForRequest()
        chat.rename(to: "My title")
        await service.finish(response)
        await task.value

        #expect(chat.title == "My title")
        #expect(chat.titleOrigin == .edited)
        #expect(await service.requestCount == 1)
    }

    @Test("An empty generated title retries once for an existing chat")
    @MainActor
    func emptyTitleRetries() async throws {
        let (chat, agent, provider, container) = try makeContext()
        let vm = makeViewModel(chat: chat, container: container)
        vm.chat = chat
        let service = SuspendedTitleService()
        Container.shared.chatService.register { service }

        let task = try #require(vm.generateTitle(
            agent: agent,
            provider: provider,
            trigger: .callEnded
        ))
        await service.waitForRequest()
        await service.finish("")
        await service.waitForRequest(2)
        await service.finish("Retry title")
        await task.value

        #expect(chat.title == "Retry title")
        #expect(chat.titleOrigin == .generated)
        #expect(await service.requestCount == 2)
    }

    @Test("generateTitle skips if already generated")
    @MainActor
    func generateTitleSkipsIfGenerated() async throws {
        let (chat, agent, provider, container) = try makeContext()
        let vm = makeViewModel(chat: chat, container: container)
        vm.chat = chat
        chat.title = "Already Set"
        chat.titleOrigin = .generated

        let service = FakeChatService()
        service.enqueueTokens(["Unexpected"])
        Container.shared.chatService.register { service }
        await vm.generateTitle(agent: agent, provider: provider, trigger: .callEnded)?.value

        #expect(service.capturedMessages.isEmpty)
        #expect(chat.title == "Already Set")
    }

    @Test("Cancellation and provider failures stop title generation", arguments: [true, false])
    @MainActor
    func interruptedTitle(cancel: Bool) async throws {
        let (chat, agent, provider, container) = try makeContext()
        let vm = makeViewModel(chat: chat, container: container)
        let service = SuspendedTitleService()
        Container.shared.chatService.register { service }
        let original = chat.title
        let task = try #require(vm.generateTitle(
            agent: agent, provider: provider, trigger: .callEnded, model: "selected-model"
        ))
        await service.waitForRequest()
        if cancel {
            task.cancel()
            await service.finish("Late title")
        } else {
            await service.fail()
        }
        await task.value

        #expect(chat.title == original)
        #expect(await service.requestCount == 1)
        #expect(await service.requestedModel == "selected-model")
        #expect(await service.requestedProviderID == provider.id)
        #expect(await service.requestedBaseURL == provider.baseURL)
        #expect(await service.priority == .background)
    }

    // MARK: - Cancellation vs. errors

    @MainActor
    func makeViewModel(
        chat: Chat,
        agent: Agent,
        container: ModelContainer,
        chatService: any ChatService
    ) -> ChatViewModel {
        Container.shared.reset()
        Container.shared.modelContainer.register { container }
        Container.shared.chatService.register { chatService }
        Container.shared.knowledgeService.register { PreviewKnowledgeService() }
        Container.shared.intentService.register { PreviewIntentService() }

        let vm = ChatViewModel(chatID: chat.id)
        vm.setUp(modelContext: container.mainContext)
        vm.chat = chat
        vm.hintComposer = SystemHintComposerAdapter(
            proactivity: agent.proactivity,
            knowledgeService: PreviewKnowledgeService()
        )
        vm.messageText = "Hello"
        return vm
    }

    @Test("New-chat policy reaches dispatch before injected prompts", arguments: [false, true])
    @MainActor
    func newChatEffortReachesDispatch(agentStarted: Bool) async throws {
        let (chat, agent, provider, container) = try makeContext()
        provider.baseURL = "https://api.mistral.ai/v1"
        provider.availableModels = ["mistral-large-4-0"]
        agent.model = "mistral-large-4-0"
        agent.autoModel = true
        chat.title = "Routing test"
        chat.titleOrigin = .edited
        let service = ObservedChatService { _, _, _ in }
        let efforts = OSAllocatedUnfairLock(initialState: [ReasoningEffort?]())
        service.observeEffort = { _, effort in efforts.withLock { $0.append(effort) } }
        service.scripted.enqueueEventStream([.contentDelta("Answer"), .finished(.stop)])
        let vm = makeViewModel(chat: chat, agent: agent, container: container, chatService: service)
        let router = DefaultModelRouter(
            reachability: FakeNetworkReachability(),
            localModelReadiness: { false }
        )
        Container.shared.modelRouter.register { router }
        defer { Container.shared.modelRouter.reset() }
        await vm.preloadAllMessages().value
        if agentStarted {
            vm.continueTurn(
                agent: agent,
                provider: provider,
                space: nil,
                spaces: [],
                mcpServers: []
            )
        } else {
            vm.messageText = "Analyze and compare trade-offs step by step. Explain why."
            vm.send(agent: agent, provider: provider, space: nil, spaces: [], mcpServers: [])
        }
        await vm.streamTask?.value
        #expect(vm.chatError == nil)
        #expect(efforts.withLock { $0 } == [.low])
    }

    @Test("Sending includes full persisted history, tool metadata, and the current request once")
    @MainActor
    func sendPreservesPersistedHistory() async throws {
        let (chat, agent, provider, container) = try makeContext()
        // Keep unrelated title generation from outliving this test's in-memory store.
        chat.title = "History regression"
        chat.titleOrigin = .edited
        let context = container.mainContext
        let texts = (0 ..< 1000).map { "History row \($0)" }
        for (index, text) in texts.enumerated() {
            let message = Message(
                role: index.isMultiple(of: 2) ? "user" : "assistant",
                content: text
            )
            message.timestamp = Date(timeIntervalSince1970: Double(index))
            message.chat = chat
            context.insert(message)
        }
        let call = ToolCall(
            id: "history-call", type: "function",
            function: .init(name: "search_knowledge", arguments: #"{"query":"garden"}"#)
        )
        let toolMessages = [
            ChatMessage(role: "assistant", content: nil, toolCalls: [call]),
            ChatMessage(role: "tool", content: "Garden inspection", toolCallID: call.id),
        ]
        for (index, value) in toolMessages.enumerated() {
            let message = Message.from(value)
            message.timestamp = Date(timeIntervalSince1970: Double(1000 + index))
            message.chat = chat
            context.insert(message)
        }
        try context.save()
        let service = FakeChatService()
        service.enqueueEventStream([.contentDelta("Done"), .finished(.stop)])
        let vm = makeViewModel(chat: chat, agent: agent, container: container, chatService: service)
        await vm.preloadAllMessages().value
        #expect(vm.window.messages.count < texts.count)
        let request = "Current request: review the garden inspection"
        vm.messageText = request

        vm.send(agent: agent, provider: provider, space: nil, spaces: [], mcpServers: [])
        await vm.streamTask?.value

        let sent = service.capturedEventMessages
        #expect(sent.compactMap(\.content).filter { $0.hasPrefix("History row ") } == texts)
        let callIndex = try #require(sent.firstIndex { $0.toolCalls?.first?.id == call.id })
        #expect(sent[callIndex].content == nil)
        #expect(sent[callIndex].toolCalls?.first?.function.arguments == call.function.arguments)
        #expect(sent[callIndex + 1].toolCallID == call.id)
        #expect(sent[callIndex + 1].content == "Garden inspection")
        #expect(sent
            .count(where: { $0.role == "user" && ($0.content ?? "").hasPrefix(request) }) == 1)
        #expect(vm.chatError == nil)
        #expect(!vm.isTurnInProgress)
    }

    @Test(
        "Stopping a preloaded send before dispatch leaves no active turn",
        arguments: [false, true]
    )
    @MainActor
    func stopDuringSendPreparation(allowPreparationToRun: Bool) async throws {
        let (chat, agent, provider, container) = try makeContext()
        let context = container.mainContext
        for index in 0 ..< 1000 {
            let message = Message(
                role: index.isMultiple(of: 2) ? "user" : "assistant",
                content: "History row \(index)"
            )
            message.timestamp = Date(timeIntervalSince1970: Double(index))
            message.chat = chat
            context.insert(message)
        }
        try context.save()
        let service = FakeChatService()
        let vm = makeViewModel(chat: chat, agent: agent, container: container, chatService: service)
        await vm.preloadAllMessages().value

        vm.send(agent: agent, provider: provider, space: nil, spaces: [], mcpServers: [])
        #expect(vm.isTurnInProgress)
        if allowPreparationToRun { await Task.yield() }
        vm.handleStop()
        await vm.streamTask?.value

        #expect(service.capturedEventMessages.isEmpty)
        #expect(service.capturedMessages.isEmpty)
        #expect(!vm.isTurnInProgress)
        #expect(!vm.isStreaming)
        #expect(vm.chatError == nil)
    }

    @Test("A reply completing after deletion cannot recreate the chat", arguments: [false, true])
    @MainActor
    func replyCompletesAfterDeletion(saveDeletion: Bool) async throws {
        let (chat, agent, provider, container) = try makeContext()
        let context = container.mainContext
        try context.save()
        var deleted = false
        let service = ObservedChatService { _, _, _ in
            context.delete(chat)
            if saveDeletion {
                do { try context.save() } catch { Issue.record(error) }
            }
            deleted = true
        }
        service.scripted.enqueueEventStream([.contentDelta("Late reply"), .finished(.stop)])
        let vm = makeViewModel(chat: chat, agent: agent, container: container, chatService: service)
        vm.window.messages = (0 ..< 4).map { _ in ChatMessage(
            role: "assistant",
            content: "Earlier reply"
        ) }

        vm.send(agent: agent, provider: provider, space: nil, spaces: [], mcpServers: [])
        await vm.streamTask?.value
        try context.save()

        #expect(deleted)
        #expect(vm.chatError == nil)
        #expect(!vm.isTurnInProgress)
        #expect(try context.fetch(FetchDescriptor<Chat>()).isEmpty)
        #expect(try context.fetch(FetchDescriptor<Message>()).isEmpty)
        #expect(service.scripted.capturedMessages.isEmpty)
    }

    @Test("a thrown non-cancellation error surfaces as a chatError")
    @MainActor
    func realErrorSetsChatError() async throws {
        let (chat, agent, provider, container) = try makeContext()
        let service = FakeChatService()
        service.throwOnEventStream(URLError(.cannotConnectToHost))
        let vm = makeViewModel(chat: chat, agent: agent, container: container, chatService: service)

        vm.send(agent: agent, provider: provider, space: nil, spaces: [], mcpServers: [])
        await vm.streamTask?.value

        #expect(vm.chatError != nil)
    }

    @Test(
        "Sending during options persists one result through replacement and retry",
        arguments: [false, true]
    )
    @MainActor
    func sendingDuringOptionsKeepsResultsPaired(retry: Bool) async throws {
        let (chat, agent, provider, container) = try makeContext()
        let service = FakeChatService()
        func options(_ id: String) -> [ChatStreamEvent] {
            [.toolCall(ToolCall(
                id: id, type: "function",
                function: .init(
                    name: "present_options",
                    arguments: #"{"options":[{"label":"Continue","description":"Continue"}]}"#
                )
            )), .finished(.toolCalls)]
        }
        service.enqueueEventStreams([
            options("original"), options("replacement"),
            [.contentDelta("Done"), .finished(.stop)],
        ])
        let vm = makeViewModel(chat: chat, agent: agent, container: container, chatService: service)
        vm.window.isPreloaded = true
        defer { vm.handleStop() }
        vm.send(agent: agent, provider: provider, space: nil, spaces: [], mcpServers: [])
        let firstTask = vm.streamTask
        let deadline = ContinuousClock.now + .seconds(5)
        while vm.turnPresentation.pendingOptions?.id != "original", ContinuousClock.now < deadline {
            try await Task.sleep(for: .milliseconds(10))
        }
        try #require(vm.turnPresentation.pendingOptions?.id == "original")
        let oldInteractions = vm.turnInteractions
        vm.messageText = "Something else"
        if retry {
            service.throwOnEventStream(OpenAICompatibleClientError.httpError(400, body: nil))
        }
        vm.send(agent: agent, provider: provider, space: nil, spaces: [], mcpServers: [])
        await firstTask?.value
        if retry {
            await vm.streamTask?.value
            #expect(vm.chatError != nil)
            vm.retryLastTurn(
                agent: agent,
                provider: provider,
                space: nil,
                spaces: [],
                mcpServers: []
            )
        }
        #expect(vm.isTurnInProgress)
        let replacementDeadline = ContinuousClock.now + .seconds(5)
        while vm.turnPresentation.pendingOptions?.id != "replacement",
              ContinuousClock.now < replacementDeadline
        {
            try await Task.sleep(for: .milliseconds(10))
        }
        try #require(vm.turnPresentation.pendingOptions?.id == "replacement")
        let late = await oldInteractions.options(.init(id: "late", question: nil, options: []))
        guard case .dismissed = late
        else { Issue.record("Stale tool opened an interaction"); return }
        #expect(vm.turnPresentation.pendingOptions?.id == "replacement")
        #expect(vm.turnPresentation.isAwaitingUserInteraction)
        #expect(vm.window.allPersisted.count { $0.toolCallID == "original" } == 1)
        #expect(service.capturedEventMessages.count { $0.toolCallID == "original" } == 1)
        try vm.turnPresentation.resolveOptions(
            .selected(label: "Continue"),
            requestID: #require(vm.turnPresentation.pendingOptions).responseID
        )
        await vm.streamTask?.value
        #expect(vm.chatError == nil)
        #expect(!vm.isTurnInProgress)
        #expect(vm.window.allPersisted.count { $0.toolCallID == "original" } == 1)
        #expect(vm.window.allPersisted.count { $0.toolCallID == "replacement" } == 1)
        #expect(service.capturedEventMessages.count { $0.toolCallID == "replacement" } == 1)
    }

    @Test("a cancellation error does not surface as a chatError")
    @MainActor
    func cancellationDoesNotSetChatError() async throws {
        let (chat, agent, provider, container) = try makeContext()
        let service = FakeChatService()
        service.throwOnEventStream(CancellationError())
        let vm = makeViewModel(chat: chat, agent: agent, container: container, chatService: service)

        vm.send(agent: agent, provider: provider, space: nil, spaces: [], mcpServers: [])
        await vm.streamTask?.value

        #expect(vm.chatError == nil)
        #expect(!vm.isStreaming)
        #expect(!vm.isTurnInProgress)
    }

    @Test("setLiveCallError surfaces the error as a chatError")
    @MainActor
    func setLiveCallErrorSetsChatError() throws {
        let (chat, _, _, container) = try makeContext()
        let vm = makeViewModel(chat: chat, container: container)

        vm.setLiveCallError(URLError(.notConnectedToInternet))

        #expect(vm.chatError != nil)
    }

    // MARK: - retryLastTurn

    @Test("retryLastTurn re-runs the trailing user message without appending a duplicate")
    @MainActor
    func retryLastTurnReRunsUserMessage() async throws {
        let (chat, agent, provider, container) = try makeContext()
        let service = FakeChatService()
        service.enqueueEventStream([
            .contentDelta("Hi back"),
            .finished(.stop),
        ])
        let vm = makeViewModel(chat: chat, agent: agent, container: container, chatService: service)

        // Simulate a prior failed turn: a user message sits as the trailing
        // item with no assistant reply after it.
        let userMessage = ChatMessage(role: "user", content: "Hello")
        vm.window.messages = [userMessage]
        vm.window.isPreloaded = true
        vm.window.allPersisted = [Message.from(userMessage)]
        let userCountBefore = vm.window.messages.count(where: { $0.role == "user" })

        vm.retryLastTurn(
            agent: agent, provider: provider, space: nil, spaces: [], mcpServers: []
        )
        await vm.streamTask?.value

        let userCountAfter = vm.window.messages.count(where: { $0.role == "user" })
        #expect(userCountAfter == userCountBefore, "retry must not duplicate the user message")
        #expect(vm.window.messages.last?.role == "assistant")
        #expect(vm.messageText.isEmpty)
    }

    @Test("retry preserves image files and replays the original attachment references")
    @MainActor
    func retryPreservesAttachments() async throws {
        let (chat, agent, provider, container) = try makeContext()
        let service = FakeChatService()
        service.throwOnEventStream(URLError(.cannotConnectToHost))
        let vm = makeViewModel(chat: chat, agent: agent, container: container, chatService: service)
        let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: root) }
        let store = DefaultChatAttachmentStore(root: root)
        Container.shared.chatAttachmentStore.register { store }
        let image = UIGraphicsImageRenderer(size: CGSize(width: 10, height: 10)).image { context in
            UIColor.white.setFill()
            context.fill(CGRect(x: 0, y: 0, width: 10, height: 10))
        }
        let attachment = try store.save(
            imageData: #require(image.jpegData(compressionQuality: 0.9)),
            id: UUID()
        )
        vm.stagedAttachments = [attachment]
        vm.send(agent: agent, provider: provider, space: nil, spaces: [], mcpServers: [])
        await vm.streamTask?.value
        #expect(vm.chatError != nil)
        let original = try #require(vm.window.messages.last)
        service.enqueueEventStream([.contentDelta("I can see the image"), .finished(.stop)])
        vm.retryLastTurn(agent: agent, provider: provider, space: nil, spaces: [], mcpServers: [])
        await vm.streamTask?.value
        #expect(store.load(id: attachment.id) != nil)
        #expect(store.loadThumbnail(id: attachment.id) != nil)
        let replayed = try #require(service.capturedEventMessages
            .last(where: { $0.role == "user" }))
        #expect(replayed.localID == original.localID)
        #expect(vm.window.messages.first(where: { $0.role == "user" })?.attachments?.first?
            .id == attachment.id)
        let rows = try container.mainContext.fetch(FetchDescriptor<Message>())
        #expect(rows.first(where: { $0.role == "user" })?.attachments?.first?.id == attachment.id)
    }

    @Test(
        "continuation after confirmation guidance and a failed response cannot open a connection sheet"
    )
    @MainActor
    func continuationDoesNotCountAsConnectionConsent() async throws {
        let (chat, agent, provider, container) = try makeContext()
        let service = FakeChatService()
        let call = ToolCall(
            id: "connect-health",
            type: "function",
            function: .init(
                name: "activate_skill",
                arguments: #"{"skill_id":"health"}"#
            )
        )
        service.enqueueEventStream([.toolCall(call), .finished(.toolCalls)])
        service.enqueueEventFailure(URLError(.cannotConnectToHost))
        chat.title = "Connection confirmation"
        chat.titleOrigin = .edited
        let vm = makeViewModel(chat: chat, agent: agent, container: container, chatService: service)
        Container.shared.healthService.register { FakeHealthService() }
        DeclinedCapabilities().clear(.health)
        vm.send(agent: agent, provider: provider, space: nil, spaces: [], mcpServers: [])
        await vm.streamTask?.value
        #expect(vm.chatError != nil)
        #expect(service.capturedEventMessages
            .contains {
                $0.role == "tool" && ($0.content?.contains("confirmation_required") ?? false)
            })
        let originalID = try #require(vm.window.messages.first(where: { $0.role == "user" })?
            .localID)
        service.enqueueEventStream([.toolCall(call), .finished(.toolCalls)])
        service.enqueueEventStream([
            .contentDelta("May I open the connection screen?"),
            .finished(.stop),
        ])
        vm.continueTurn(agent: agent, provider: provider, space: nil, spaces: [], mcpServers: [])
        // A broken gate waits on a sheet here; stop it so the regression fails without hanging.
        for _ in 0 ..< 1000 {
            if !vm.isTurnInProgress || vm.turnPresentation.pendingConnection != nil { break }
            try await Task.sleep(for: .milliseconds(10))
        }
        let openedOnRetry = vm.turnPresentation.pendingConnection != nil
        if vm.isTurnInProgress { vm.handleStop() }
        await vm.streamTask?.value
        #expect(!openedOnRetry)
        #expect(vm.window.messages.first(where: { $0.role == "user" })?.localID == originalID)
        #expect(service.capturedEventMessages
            .contains {
                $0.role == "tool" && ($0.content?.contains("confirmation_required") ?? false)
            })

        service.enqueueEventStream([.toolCall(call), .finished(.toolCalls)])
        service.enqueueEventStream([.contentDelta("Okay"), .finished(.stop)])
        vm.messageText = "Yes, open it"
        vm.send(agent: agent, provider: provider, space: nil, spaces: [], mcpServers: [])
        for _ in 0 ..< 1000 {
            if !vm.isTurnInProgress || vm.turnPresentation.pendingConnection != nil { break }
            try await Task.sleep(for: .milliseconds(10))
        }
        #expect(vm.turnPresentation.pendingConnection?.capabilities == [.health])
        try vm.turnPresentation.resolveConnection(
            .cancelled,
            requestID: #require(vm.turnPresentation.pendingConnection).id
        )
        if vm.isTurnInProgress, vm.turnPresentation.pendingConnection != nil { vm.handleStop() }
        await vm.streamTask?.value
    }

    // MARK: - continueTurn

    @Test(
        "recovery continues saved work without resending or duplicate taps",
        arguments: [false, true]
    )
    @MainActor
    func recoveryContinuesSavedWork(credits: Bool) async throws {
        let (chat, agent, provider, container) = try makeContext()
        let service = FakeChatService()
        let call = ToolCall(
            id: "completed",
            type: "function",
            function: .init(name: "read_core", arguments: "{\"core\":\"identity\"}")
        )
        service.enqueueEventStream([.toolCall(call), .finished(.toolCalls)])
        if credits {
            service.enqueueEventFailure(CreditsError.noCreditsRemaining)
        } else {
            service.enqueueEventStreams([[.finished(.stop)], [.finished(.stop)]])
        }
        let vm = makeViewModel(chat: chat, agent: agent, container: container, chatService: service)
        vm.continueTurn(agent: agent, provider: provider, space: nil, spaces: [], mcpServers: [])
        await vm.streamTask?.value
        #expect(vm.chatError?.recovery == (credits ? .purchaseEiginRelayCredits : .continueTurn))
        #expect(vm.window.messages.count(where: { $0.toolCallID == "completed" }) == 1)
        #expect(vm.turnPresentation.committedMessages.isEmpty)
        let userCount = vm.window.messages.count(where: { $0.role == "user" })
        service.enqueueEventStream([.contentDelta("Done."), .finished(.stop)])
        vm.continueTurn(
            agent: agent,
            provider: provider,
            space: nil,
            spaces: [],
            mcpServers: [],
            continuationInstruction: Prompt.Hints.Continuation.interrupted
        )
        vm.continueTurn(
            agent: agent,
            provider: provider,
            space: nil,
            spaces: [],
            mcpServers: [],
            continuationInstruction: Prompt.Hints.Continuation.interrupted
        )
        await vm.streamTask?.value
        #expect(vm.chatError == nil)
        #expect(vm.window.messages.last?.content == "Done.")
        #expect(vm.window.messages.count(where: { $0.role == "user" }) == userCount)
        #expect(vm.window.messages.count(where: { $0.toolCallID == "completed" }) == 1)
        #expect(service.capturedEventMessages.contains { $0.toolCallID == "completed" })
        #expect(!vm.window.messages
            .contains { ($0.content ?? "").contains(Prompt.Hints.Continuation.interrupted) })
    }

    @Test("continueTurn lets the agent answer a seal without a user message")
    @MainActor
    func continueTurnAnswersCommit() async throws {
        let (chat, agent, provider, container) = try makeContext()
        let service = FakeChatService()
        service.enqueueEventStream([
            .contentDelta("Want me to set up that morning rundown now?"),
            .finished(.stop),
        ])
        let vm = makeViewModel(chat: chat, agent: agent, container: container, chatService: service)
        vm.messageText = ""

        let commit = ToolCall(
            id: "commit", type: "function",
            function: .init(name: "finish_onboarding", arguments: "{}")
        )
        let history = [
            ChatMessage(role: "user", content: "Ford it is"),
            ChatMessage(role: "assistant", content: nil, toolCalls: [commit]),
            ChatMessage(
                role: "tool",
                content: "{\"result\":{\"status\":\"committed\"}}",
                toolCallID: "commit"
            ),
        ]
        vm.window.messages = history
        vm.window.allPersisted = history.map { Message.from($0) }
        vm.window.isPreloaded = true
        #expect(vm.awaitsAgentReply)

        vm.continueTurn(agent: agent, provider: provider, space: nil, spaces: [], mcpServers: [])
        await vm.streamTask?.value

        #expect(vm.window.messages.count(where: { $0.role == "user" }) == 1)
        #expect(vm.window.messages.last?.content == "Want me to set up that morning rundown now?")
        #expect(service.capturedEventMessages.last?.role == "tool")
    }

    @Test(
        "initiatives start and explicitly resume without a visible user message",
        arguments: [false, true]
    )
    @MainActor
    func initiativeStartsAndResumesWithoutUserMessage(interrupted: Bool) async throws {
        let (chat, agent, provider, container) = try makeContext()
        let context = container.mainContext
        let schedule = IntentSchedule(content: "News", frequency: .daily, hour: 7, minute: 0)
        let intent = Intent(agentID: agent.id, content: "News", schedules: [schedule])
        let agreement = IntentInitiative(
            intentID: intent.id,
            scheduleID: schedule.id,
            instructions: "Get news",
            notificationBody: "Time for news"
        )
        let delivery = InitiativeDelivery(
            agentID: agent.id,
            spaceID: nil,
            hour: 7,
            minute: 0,
            weekday: nil,
            members: [
                .init(
                    initiativeID: agreement.id,
                    intentID: intent.id,
                    schedule: schedule,
                    instructions: agreement.instructions,
                    body: agreement.notificationBody,
                    revision: agreement.updatedAt
                ),
            ]
        )
        context.insert(intent)
        context.insert(agreement)
        try context.insert(InitiativeRegistration(id: "resume-test", payload: delivery.encoded()))
        context.insert(InitiativeOccurrence(
            id: "resume-occurrence",
            registrationID: "resume-test",
            deliveredAt: .now,
            chatID: chat.id,
            intentIDs: [intent.id]
        ))
        let toolCall = ToolCall(
            id: "already-read",
            type: "function",
            function: .init(name: "web_fetch", arguments: "{}")
        )
        let history: [ChatMessage] = interrupted ? [
            ChatMessage(role: "assistant", content: nil, toolCalls: [toolCall]),
            ChatMessage(
                role: "tool",
                content: "Fetched source already: research release",
                toolCallID: toolCall.id
            ),
            ChatMessage(role: "assistant", content: "Here is the first finding…"),
        ] : []
        let persisted = history.map { message in
            let row = Message.from(message)
            row.chat = chat
            context.insert(row)
            return row
        }
        try context.save()
        if interrupted {
            #expect(try InitiativeConversationService.beginExecution(
                chatID: chat.id, messages: history, context: context
            ))
            InitiativeConversationService.recordOutput(
                persisted[2],
                chatID: chat.id,
                context: context
            )
            try InitiativeConversationService.finishExecution(
                chatID: chat.id,
                completed: false,
                context: context
            )
        }
        let service = FakeChatService()
        service.enqueueEventStream([
            .contentDelta("Continuing from the source already fetched."),
            .finished(.stop),
        ])
        let vm = makeViewModel(chat: chat, agent: agent, container: container, chatService: service)
        await vm.preloadAllMessages().value
        #expect(vm.window.isPreloaded)
        #expect(!vm.allowsIcebreakers)
        #expect(vm.streamTask == nil)
        if interrupted {
            vm.showInitiativeError(InitiativeError.interrupted)
            #expect(vm.canResumeInitiative)
            vm.resumeInitiative(
                agent: agent,
                provider: provider,
                space: nil,
                spaces: [],
                mcpServers: []
            )
        } else {
            #expect(InitiativeConversationService.hasPendingStart(
                chatID: chat.id,
                context: context
            ))
            #expect(try InitiativeConversationService.claimStart(chatID: chat.id, context: context))
            #expect(!vm.allowsIcebreakers)
            vm.continueTurn(
                agent: agent,
                provider: provider,
                space: nil,
                spaces: [],
                mcpServers: []
            )
        }
        await vm.streamTask?.value
        #expect(vm.chatError == nil)
        #expect(!vm.canResumeInitiative)
        #expect(vm.window.messages.last?.content == "Continuing from the source already fetched.")
        if interrupted {
            #expect(service.capturedEventMessages.contains { $0.toolCallID == "already-read" })
        }
        #expect(service.capturedEventMessages.contains { $0.content?.contains("Get news") == true })
        let remaining = try context.fetch(FetchDescriptor<Message>())
        #expect(Set(persisted.map(\.id)).isSubset(of: Set(remaining.map(\.id))))
        #expect(!remaining.contains(where: { $0.role == "user" }))
        #expect(!vm.window.messages.contains(where: { $0.role == "user" }))
        #expect(try context.fetch(FetchDescriptor<InitiativeOccurrence>()).first?
            .completedAt != nil)
    }

    @Test("retryLastTurn is a no-op when the last message is from the assistant")
    @MainActor
    func retryLastTurnNoOpWhenAssistantLast() throws {
        let (chat, agent, provider, container) = try makeContext()
        let service = FakeChatService()
        let vm = makeViewModel(chat: chat, agent: agent, container: container, chatService: service)

        vm.window.messages = [
            ChatMessage(role: "user", content: "Hi"),
            ChatMessage(role: "assistant", content: "Hello there"),
        ]
        let countBefore = vm.window.messages.count

        vm.retryLastTurn(
            agent: agent, provider: provider, space: nil, spaces: [], mcpServers: []
        )

        #expect(vm.window.messages.count == countBefore)
        #expect(vm.messageText == "Hello", "retry on assistant-last must not touch messageText")
    }

    @Test("retryLastTurn is a no-op while a turn is in progress")
    @MainActor
    func retryLastTurnNoOpWhileStreaming() async throws {
        let (chat, agent, provider, container) = try makeContext()
        let service = FakeChatService()
        // A long-running stream that we won't await — keeps the turn in progress.
        service.enqueueEventStream([.contentDelta("…"), .finished(.stop)])
        let vm = makeViewModel(chat: chat, agent: agent, container: container, chatService: service)
        vm.messageText = "Hello"
        vm.send(agent: agent, provider: provider, space: nil, spaces: [], mcpServers: [])

        // Turn in progress; retry should bail out without queuing a new turn.
        // The single user message from `send` is still the last item, and
        // no second assistant turn should be produced.
        #expect(vm.isTurnInProgress)
        let userCountDuringStream = vm.window.messages.count(where: { $0.role == "user" })
        vm.retryLastTurn(
            agent: agent, provider: provider, space: nil, spaces: [], mcpServers: []
        )
        #expect(vm.window.messages.count(where: { $0.role == "user" }) == userCountDuringStream)

        // Clean up.
        vm.handleStop()
        await vm.streamTask?.value
    }

    @Test("retryLastTurn cannot be triggered twice in quick succession")
    @MainActor
    func retryLastTurnGuardsAgainstRapidRetrigger() async throws {
        let (chat, agent, provider, container) = try makeContext()
        let service = FakeChatService()
        service.enqueueEventStream([.contentDelta("Hi back"), .finished(.stop)])
        let vm = makeViewModel(chat: chat, agent: agent, container: container, chatService: service)

        let userMessage = ChatMessage(role: "user", content: "Hello")
        vm.window.messages = [userMessage]
        vm.window.isPreloaded = true
        vm.window.allPersisted = [Message.from(userMessage)]

        // First retry kicks off a turn (isTurnInProgress becomes true inside
        // `send`, synchronously, before the run loop yields). A second retry
        // call before the task completes must be a no-op — no second rewind,
        // no duplicate user message.
        vm.retryLastTurn(
            agent: agent, provider: provider, space: nil, spaces: [], mcpServers: []
        )
        vm.retryLastTurn(
            agent: agent, provider: provider, space: nil, spaces: [], mcpServers: []
        )
        await vm.streamTask?.value

        let userCount = vm.window.messages.count(where: { $0.role == "user" })
        #expect(userCount == 1, "rapid retrigger must not duplicate the user message")
    }

    @Test("retryLastTurn clears chatError before re-running", arguments: [false, true])
    @MainActor
    func retryLastTurnClearsChatError(preloaded: Bool) async throws {
        let (chat, agent, provider, container) = try makeContext()
        let service = FakeChatService()
        // First call fails; second succeeds.
        service.throwOnEventStream(URLError(.cannotConnectToHost))
        service.enqueueEventStream([.contentDelta("ok"), .finished(.stop)])
        let vm = makeViewModel(chat: chat, agent: agent, container: container, chatService: service)

        vm.messageText = "Hello"
        vm.send(agent: agent, provider: provider, space: nil, spaces: [], mcpServers: [])
        await vm.streamTask?.value
        #expect(vm.chatError != nil)

        let original = try #require(vm.window.messages.last)
        if preloaded { await vm.preloadAllMessages().value }

        // The trailing message is the user message (send errored before any
        // assistant content); retry should clear the error and run the turn.
        vm.retryLastTurn(
            agent: agent, provider: provider, space: nil, spaces: [], mcpServers: []
        )
        #expect(vm.chatError == nil)
        await vm.streamTask?.value
        #expect(vm.chatError == nil)
        #expect(vm.window.messages.last?.content == "ok")
        let sentUsers = service.capturedEventMessages.filter { $0.role == "user" }
        #expect(sentUsers.count == 1)
        #expect(sentUsers.first?.localID == original.localID)
        let rows = try container.mainContext.fetch(FetchDescriptor<Message>())
        #expect(rows.count(where: { $0.role == "user" }) == 1)
        #expect(rows.count(where: { $0.role == "assistant" }) == 1)
    }

    @Test("retryLastTurn is a no-op when the trailing user message has empty content")
    @MainActor
    func retryLastTurnNoOpOnEmptyContent() throws {
        let (chat, agent, provider, container) = try makeContext()
        let service = FakeChatService()
        let vm = makeViewModel(chat: chat, agent: agent, container: container, chatService: service)

        vm.window.messages = [ChatMessage(role: "user", content: "   ")]
        let countBefore = vm.window.messages.count

        vm.retryLastTurn(
            agent: agent, provider: provider, space: nil, spaces: [], mcpServers: []
        )

        #expect(vm.window.messages.count == countBefore)
        #expect(vm.messageText == "Hello", "retry on empty content must not touch messageText")
    }

    // MARK: - moveToSpace

    @Test("moveToSpace updates chat spaceID")
    @MainActor
    func moveToSpace() throws {
        let (chat, _, _, container) = try makeContext()
        let vm = makeViewModel(chat: chat, container: container)
        vm.chat = chat

        let space = Space(agentID: chat.agentID)
        container.mainContext.insert(space)
        try container.mainContext.save()
        vm.moveToSpace(space.id)

        #expect(chat.spaceID == space.id)
    }

    @Test("moveToSpace with nil clears space")
    @MainActor
    func moveToSpaceNil() throws {
        let (chat, _, _, container) = try makeContext()
        let vm = makeViewModel(chat: chat, container: container)
        vm.chat = chat
        chat.spaceID = UUID()

        vm.moveToSpace(nil)

        #expect(chat.spaceID == nil)
    }

    // MARK: - stageAttachment

    private func makeAttachment() -> MessageAttachment {
        MessageAttachment(
            id: UUID(),
            kind: .image,
            mimeType: "image/jpeg",
            width: 100,
            height: 100,
            byteCount: 512
        )
    }

    @Test("stageAttachment stages up to the per-message cap")
    @MainActor
    func stageAttachmentUpToCap() throws {
        let (chat, _, _, container) = try makeContext()
        let vm = makeViewModel(chat: chat, container: container)

        for _ in 0 ..< ChatViewModel.maxStagedAttachments {
            #expect(vm.stageAttachment(makeAttachment()) == true)
        }

        #expect(vm.stagedAttachments.count == ChatViewModel.maxStagedAttachments)
    }

    @Test("stageAttachment refuses beyond the per-message cap")
    @MainActor
    func stageAttachmentBeyondCapRefused() throws {
        let (chat, _, _, container) = try makeContext()
        let vm = makeViewModel(chat: chat, container: container)

        for _ in 0 ..< ChatViewModel.maxStagedAttachments {
            vm.stageAttachment(makeAttachment())
        }
        let accepted = vm.stageAttachment(makeAttachment())

        #expect(accepted == false)
        #expect(vm.stagedAttachments.count == ChatViewModel.maxStagedAttachments)
    }
}

extension ChatViewModelTests {
    @Test(
        "Prepared completion commits once or respects stop and deletion",
        arguments: ["complete", "stop", "delete", "delete-saved"]
    )
    @MainActor
    func suspendedCompletion(action: String) async throws {
        let (chat, agent, provider, container) = try makeContext()
        let service = FakeChatService()
        let history = ReasoningHistory(
            origin: ReasoningOrigin(
                providerID: provider.id,
                endpoint: "https://fake.local",
                model: "test-model"
            ),
            format: "test", payload: Data("private trace".utf8),
            visibleText: "Prepared answer", additionalInputTokens: 10
        )
        let call = ToolCall(
            id: "read-before-answer", type: "function",
            function: .init(name: "read_core", arguments: "{\"core\":\"identity\"}")
        )
        service.enqueueEventStream([.toolCall(call), .finished(.toolCalls)])
        service.enqueueEventStream([
            .contentDelta("Prepared answer"),
            .reasoningHistory(history),
            .finished(.stop),
        ])
        let vm = makeViewModel(chat: chat, agent: agent, container: container, chatService: service)
        vm.window.isPreloaded = true
        let gate = MessagePreparationGate()
        vm.prepareMessages = { await gate.prepare($0) }
        defer { gate.release(); vm.handleStop() }
        vm.send(agent: agent, provider: provider, space: nil, spaces: [], mcpServers: [])
        try await gate.waitUntilEntered()
        #expect(vm.isTurnInProgress)
        #expect(!vm.window.messages.contains { $0.role == "assistant" })
        #expect(vm.window.allPersisted.map(\.role) == ["user"])
        #expect(vm.historyForLiveCall() == nil)

        if action == "complete" {
            vm.messageText = "Another question"
            vm.send(agent: agent, provider: provider, space: nil, spaces: [], mcpServers: [])
            #expect(vm.messageText == "Another question")
            #expect(vm.window.messages.map(\.role) == ["user"])
        }
        if action == "stop" { vm.handleStop() }
        if action.hasPrefix("delete") {
            container.mainContext.delete(chat)
            if action == "delete-saved" { try container.mainContext.save() }
        }
        gate.release()
        await vm.streamTask?.value
        try container.mainContext.save()
        let messages = try container.mainContext.fetch(FetchDescriptor<Message>())
        if action.hasPrefix("delete") {
            #expect(messages.isEmpty)
            #expect(!vm.window.messages.contains { $0.role == "assistant" })
        } else {
            #expect(messages
                .count { $0.role == "assistant" && $0.content == "Prepared answer" } == 1)
            #expect(messages.first { $0.content == "Prepared answer" }?.toChatMessage()
                .reasoningHistory == history)
            #expect(vm.window.messages.map(\.role) == ["user", "assistant", "tool", "assistant"])
            #expect(vm.window.allPersisted.map(\.role) == [
                "user",
                "assistant",
                "tool",
                "assistant",
            ])
            #expect(messages.count { $0.toolCallID == call.id } == 1)
            #expect(messages.count { $0.toolCalls?.first?.id == call.id } == 1)
            let callHistory = try #require(vm.historyForLiveCall())
            #expect(callHistory.map(\.role) == ["user", "assistant", "tool", "assistant"])
            #expect(callHistory.last?.reasoningHistory == history)
        }
        if action.hasPrefix("delete") { #expect(vm.historyForLiveCall() == nil) }
        #expect(!vm.isTurnInProgress)
        #expect(vm.chatError == nil)
    }

    @Test("Stopped preparation cannot settle or persist over a replacement turn")
    @MainActor
    func replacementDuringPreparation() async throws {
        let (chat, agent, provider, container) = try makeContext()
        let service = FakeChatService()
        service.enqueueEventStreams([
            [.contentDelta("First answer"), .finished(.stop)],
            [.contentDelta("Second answer"), .finished(.stop)],
        ])
        let vm = makeViewModel(chat: chat, agent: agent, container: container, chatService: service)
        vm.window.isPreloaded = true
        let first = MessagePreparationGate()
        let second = MessagePreparationGate()
        defer { first.release(); second.release(); vm.handleStop() }
        vm.prepareMessages = { await first.prepare($0) }
        vm.send(agent: agent, provider: provider, space: nil, spaces: [], mcpServers: [])
        try await first.waitUntilEntered()
        let predecessor = vm.streamTask
        vm.handleStop()
        vm.prepareMessages = { await second.prepare($0) }
        vm.messageText = "Another question"
        vm.send(agent: agent, provider: provider, space: nil, spaces: [], mcpServers: [])
        try await second.waitUntilEntered()
        first.release()
        await predecessor?.value
        #expect(vm.isTurnInProgress)
        #expect(vm.turnPresentation.throttler.fullText == "Second answer")
        second.release()
        await vm.streamTask?.value
        #expect(vm.window.messages.compactMap(\.content) == [
            "Hello",
            "First answer",
            "Another question",
            "Second answer",
        ])
        #expect(vm.window.allPersisted.map(\.content) == [
            "Hello",
            "First answer",
            "Another question",
            "Second answer",
        ])
        #expect(!vm.isTurnInProgress)
        #expect(vm.chatError == nil)
    }
}

@MainActor
private final class MessagePreparationGate {
    private var continuation: CheckedContinuation<Void, Never>?
    private var entered = false

    func prepare(_ messages: [ChatMessage]) async -> [PreparedMessage] {
        await withCheckedContinuation { continuation in
            self.continuation = continuation
            entered = true
        }
        return await PreparedMessage.prepare(messages)
    }

    func waitUntilEntered() async throws {
        let deadline = ContinuousClock.now + .seconds(10)
        while !entered, ContinuousClock.now < deadline {
            try await Task.sleep(for: .milliseconds(10))
        }
        try #require(entered)
    }

    func release() {
        continuation?.resume()
        continuation = nil
    }
}
