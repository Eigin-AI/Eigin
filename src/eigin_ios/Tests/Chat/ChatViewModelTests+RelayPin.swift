@testable import Eigin
import Factory
import Foundation
import os
import SwiftData
import Testing

extension ChatViewModelTests {
    @MainActor @Test(arguments: [
        false,
        true,
    ]) func relayPinSurvivesFallbackAcrossToolRoundsAndNextTurn(retirePin: Bool) async throws {
        let (chat, agent, provider, container) = try makeContext()
        let european = "mistral/mistral-medium-2604", pin = "claude-sonnet-5"
        provider.baseURL = ProviderPreset.relayBaseURL
        provider.availableModels = [pin, european]
        provider.enabledModels = provider.availableModels
        agent.autoModel = false
        let savedPin = retirePin ? european : pin
        agent.model = savedPin
        container.mainContext.insert(AgentToolGrant(
            agentID: agent.id,
            capability: ReadCoreTool.capability,
            level: .always
        ))
        chat.titleOrigin = .edited
        let store = RelayProfileStore(defaults: .isolated())
        let service = ObservedChatService { index, _, _ in
            guard index == 0 else { return }
            store.select(.claude)
            if retirePin {
                provider.availableModels = [pin, "corti/corti-s1"]
                provider.enabledModels = provider.availableModels
            }
        }
        let models = OSAllocatedUnfairLock(initialState: [String]())
        service.observeEffort = { model, _ in models.withLock { $0.append(model) } }
        let vm = makeViewModel(chat: chat, agent: agent, container: container, chatService: service)
        Container.shared.relayProfileStore.register { store }
        Container.shared.modelRouter.register { DefaultModelRouter(
            reachability: FakeNetworkReachability(),
            localModelReadiness: { false }
        ) }
        defer { Container.shared.relayProfileStore.reset(); Container.shared.modelRouter.reset() }
        service.scripted.enqueueEventStream([
            .toolCall(ToolCall(
                id: "first",
                type: "function",
                function: .init(name: "read_core", arguments: #"{"core":"identity"}"#)
            )),
            .finished(.toolCalls),
        ])
        for _ in 0 ..< 2 {
            service.scripted.enqueueEventStream([
                .contentDelta("Answer"),
                .finished(.stop),
            ])
        }
        for text in ["Hello", "Again"] {
            vm.messageText = text
            vm.send(agent: agent, provider: provider, space: nil, spaces: [], mcpServers: [])
            await vm.streamTask?.value
            #expect(vm.chatError == nil)
            #expect(agent.model == savedPin && !agent.autoModel)
        }
        #expect(models.withLock { $0 } == [european, retirePin ? "corti/corti-s1" : european, pin])
        try container.mainContext.save()
        let saved = try #require(ModelContext(container).fetch(FetchDescriptor<Agent>()).first)
        #expect(saved.model == savedPin && !saved.autoModel)
    }
}
