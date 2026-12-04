@testable import Eigin
import EiginSDK
import Factory
import Foundation
import os
import SwiftData
import Testing

extension ChatTurnPresentationTests {
    @Test(arguments: [true, false])
    @MainActor func resourceLimitPreservesCurrentAdapterPolicy(local: Bool) async throws {
        let (agent, provider, container) = try makeTestContext()
        _ = container
        if local { provider.baseURL = "local://test" }
        let service = FakeChatService()
        let limit = EiginSDK.Experimental.Inference.Failure.LimitExceeded(limit: "stream")
        service.enqueueEventStream(
            [.contentDelta("Partial")],
            endingWith: InferenceSDKConversion.error(limit)
        )
        service.enqueueEventStream([.contentDelta("Done"), .finished(.stop)])
        let loop = ChatTurnPresentation()
        do {
            let produced = try await ChatTurnHost.run(
                presenting: loop,
                messages: [], tools: nil, agent: agent, provider: provider,
                chatService: service, toolExecutor: FakeToolExecutor()
            )
            #expect(!local)
            #expect(produced.map(\.content) == ["Partial", "Done"])
        } catch StreamCompletionError.interrupted {
            #expect(local)
            #expect(loop.buildCheckpoint().last?.content == "Partial")
        }
        #expect(loop.roundsExecuted == (local ? 1 : 2))
    }

    @Test(arguments: [StreamCompletionError.outputLimit, .policyStop, .invalidToolCall])
    @MainActor func terminalFailuresDoNotContinue(failure: StreamCompletionError) async throws {
        let (agent, provider, container) = try makeTestContext()
        _ = container
        let service = FakeChatService()
        service.enqueueEventStream([.contentDelta("Partial response")], endingWith: failure)
        service.enqueueEventStream([.contentDelta("Unexpected continuation"), .finished(.stop)])
        let loop = ChatTurnPresentation()
        await #expect(throws: StreamCompletionError.self) {
            try await ChatTurnHost.run(
                presenting: loop,
                messages: [],
                tools: nil,
                agent: agent,
                provider: provider,
                chatService: service,
                toolExecutor: FakeToolExecutor()
            )
        }
        #expect(loop.roundsExecuted == 1)
    }

    @Test @MainActor func recoversWhenSelectedModelIsRetired() async throws {
        let (agent, provider, _container) = try makeTestContext()
        _ = _container
        agent.model = "retired-model"
        provider.availableModels = ["retired-model"]

        let refresher = FakeProviderModelRefresher(modelsToReturn: ["claude-sonnet-4-6"])
        Container.shared.providerModelRefresher.register { refresher }
        defer { Container.shared.providerModelRefresher.reset() }

        let fakeChatService = FakeChatService()
        // First attempt fails because the model no longer exists; the retry succeeds.
        fakeChatService.throwOnEventStream(
            OpenAICompatibleClientError.httpError(
                404, body: "The model `retired-model` does not exist"
            )
        )
        fakeChatService.enqueueEventStream([
            .contentDelta("Recovered!"),
            .finished(.stop),
        ])

        let loop = ChatTurnPresentation()
        let produced = try await ChatTurnHost.run(
            presenting: loop,
            messages: [ChatMessage(role: "user", content: "Hi")],
            tools: nil,
            agent: agent,
            provider: provider,
            chatService: fakeChatService,
            toolExecutor: FakeToolExecutor()
        )

        #expect(refresher.refreshCallCount == 1)
        #expect(agent.model == "claude-sonnet-4-6")
        #expect(produced.count == 1)
        #expect(produced[0].content == "Recovered!")
    }

    @Test(arguments: [false, true])
    @MainActor func retriesOnTheModelTheRouterOffers(sameProvider: Bool) async throws {
        let (agent, provider, _container) = try makeTestContext()
        _ = _container
        provider.availableModels = ["claude-sonnet-5", "gpt-5.6"]
        agent.model = "claude-sonnet-5"

        if !sameProvider { agent.providerID = UUID() }
        let router = DefaultModelRouter(
            reachability: FakeNetworkReachability(),
            localModelReadiness: { false }
        )
        Container.shared.modelRouter.register { router }
        defer { Container.shared.modelRouter.reset() }

        let fakeChatService = FakeChatService()
        fakeChatService.throwOnEventStream(OpenAICompatibleClientError.httpError(503, body: nil))
        fakeChatService.enqueueEventStream([.contentDelta("Second try"), .finished(.stop)])

        let loop = ChatTurnPresentation()
        let produced = try await ChatTurnHost.run(
            presenting: loop,
            messages: [ChatMessage(role: "user", content: "Hi")],
            tools: nil,
            agent: agent,
            provider: provider,
            chatService: fakeChatService,
            toolExecutor: FakeToolExecutor()
        )

        #expect(produced.count == 1)
        #expect(produced[0].content == "Second try")
        #expect(agent.model == (sameProvider ? "gpt-5.6" : "claude-sonnet-5"))

        #expect(loop.activeModel == "gpt-5.6")

        #expect(fakeChatService.lastModel == "gpt-5.6")
    }

    @Test @MainActor func surfacesTheErrorWhenTheRouterHasNothingLeft() async throws {
        let (agent, provider, _container) = try makeTestContext()
        _ = _container

        let router = DefaultModelRouter(
            reachability: FakeNetworkReachability(),
            localModelReadiness: { false }
        )
        Container.shared.modelRouter.register { router }
        defer { Container.shared.modelRouter.reset() }

        let fakeChatService = FakeChatService()
        fakeChatService.throwOnEventStream(OpenAICompatibleClientError.httpError(503, body: nil))

        await expectProviderFailure(agent, provider, service: fakeChatService)
        #expect(fakeChatService.lastModel == agent.model)
    }

    @Test(arguments: [true, false])
    @MainActor func failureSwitchesOnlyBeforeOutput(emitted: Bool) async throws {
        let (agent, provider, store) = try makeTestContext()
        defer { _ = store }
        let router = DefaultModelRouter(
            reachability: FakeNetworkReachability(),
            localModelReadiness: { false }
        )
        Container.shared.modelRouter.register { router }
        defer { Container.shared.modelRouter.reset() }
        agent.model = "gpt-4.1"
        provider.availableModels = ["gpt-4.1", "gpt-4.1-mini"]
        let service = FakeChatService()
        let error = OpenAICompatibleClientError.httpError(503, body: nil)
        service.enqueueEventStream(emitted ? [.contentDelta("partial")] : [], endingWith: error)
        service.enqueueEventStream([], endingWith: error)
        let loop = ChatTurnPresentation()
        await #expect(throws: OpenAICompatibleClientError.self) {
            try await ChatTurnHost.run(
                presenting: loop,
                messages: [ChatMessage(role: "user", content: "Hi")],
                tools: nil,
                agent: agent,
                provider: provider,
                chatService: service,
                toolExecutor: FakeToolExecutor()
            )
        }
        #expect(agent.model == "gpt-4.1")
        #expect(loop.activeModel == "gpt-4.1")
        #expect(service.lastModel == (emitted ? "gpt-4.1" : "gpt-4.1-mini"))
    }

    @Test @MainActor func hedgeWinnerCarriesRoundWithoutChangingAgentModel() async throws {
        let (agent, provider, store) = try makeTestContext()
        defer { _ = store }
        let router = DefaultModelRouter(
            reachability: FakeNetworkReachability(),
            localModelReadiness: { false }
        )
        Container.shared.modelRouter.register { router }
        defer { Container.shared.modelRouter.reset() }
        let service = FakeChatService()
        agent.model = "gpt-4.1"
        provider.availableModels = ["gpt-4.1", "gpt-4.1-mini"]
        service.delayBeforeStream(.seconds(60), for: agent.model)
        service.enqueueEventStream([.contentDelta("answer"), .finished(.stop)])
        let loop = ChatTurnPresentation()
        _ = try await ChatTurnHost.run(
            presenting: loop,
            messages: [ChatMessage(role: "user", content: "Hi")],
            tools: nil,
            agent: agent,
            provider: provider,
            chatService: service,
            toolExecutor: FakeToolExecutor()
        )
        #expect(loop.activeModel == "gpt-4.1-mini")
        #expect(agent.model == "gpt-4.1")
        #expect(service.lastModel == "gpt-4.1-mini")
    }

    @Test @MainActor func anOfflineRouteLeavesTheAgentsOwnModelAlone() async throws {
        let (agent, provider, _container) = try makeTestContext()
        _ = _container
        agent.model = "claude-sonnet-5"

        let fakeChatService = FakeChatService()
        fakeChatService.enqueueEventStream([.contentDelta("On device"), .finished(.stop)])

        // The router routed to an on-device model for this turn only.
        let loop = ChatTurnPresentation()
        _ = try await ChatTurnHost.run(
            presenting: loop,
            messages: [ChatMessage(role: "user", content: "Hi")],
            tools: nil,
            agent: agent,
            provider: provider,
            chatService: fakeChatService,
            toolExecutor: FakeToolExecutor(),
            model: "gemma-4-e2b"
        )

        #expect(fakeChatService.lastModel == "gemma-4-e2b")
        // The user's own choice is untouched, so the next online turn returns to it.
        #expect(agent.model == "claude-sonnet-5")
    }

    @Test @MainActor func doesNotRecoverOnUnrelatedError() async throws {
        let (agent, provider, _container) = try makeTestContext()
        _ = _container
        agent.model = "test-model"

        let refresher = FakeProviderModelRefresher(modelsToReturn: ["claude-sonnet-4-6"])
        Container.shared.providerModelRefresher.register { refresher }
        defer { Container.shared.providerModelRefresher.reset() }

        let fakeChatService = FakeChatService()
        fakeChatService.throwOnEventStream(
            OpenAICompatibleClientError.httpError(404, body: "Not Found")
        )

        await expectProviderFailure(agent, provider, service: fakeChatService)
        #expect(refresher.refreshCallCount == 0)
        #expect(agent.model == "test-model")
    }

    @MainActor private func expectProviderFailure(
        _ agent: Agent,
        _ provider: Provider,
        service fakeChatService: FakeChatService
    ) async {
        await #expect(throws: OpenAICompatibleClientError.self) {
            try await ChatTurnHost.run(
                presenting: ChatTurnPresentation(),
                messages: [ChatMessage(role: "user", content: "Hi")],
                tools: nil,
                agent: agent,
                provider: provider,
                chatService: fakeChatService,
                toolExecutor: FakeToolExecutor()
            )
        }
    }
}
