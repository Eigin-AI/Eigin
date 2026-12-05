@testable import Eigin
import Foundation
import SwiftData
import Testing

@Suite("Relay model preferences") @MainActor
struct RelayPreferenceTests {
    private let european = "mistral/mistral-medium-2604"
    private let excluded = "z-ai/glm-5.3"
    private let claude = "claude-sonnet-5"

    @Test func preferenceChangesDoNotAlterEarlierSnapshots() {
        let defaults = UserDefaults.isolated()
        let store = RelayProfileStore(defaults: defaults)
        let turn = ModelProfile(profile: store.current)
        store.select(.claude)
        let next = ModelProfile(profile: RelayProfileStore(defaults: defaults).current)
        let served = [claude, european, excluded, "unknown"]
        #expect(turn.models(available: served, enabled: served) == [european])
        #expect(next.models(available: served, enabled: served) == [claude])
        #expect(next.models(available: [], enabled: served).isEmpty)
        #expect(next.models(available: served, enabled: []).isEmpty)
        defaults.set("future-family", forKey: StorageKey.relayProfile)
        #expect(RelayProfileStore(defaults: defaults).current == nil)
    }

    @Test func missingPinUsesAutoWithoutWritingBackAndReturnsWhenAvailable() throws {
        let container = try ModelContainer(
            for: Schema(SchemaV16.models, version: SchemaV16.versionIdentifier),
            configurations: ModelConfiguration(isStoredInMemoryOnly: true)
        )
        let provider = Provider(name: "Relay", baseURL: ProviderPreset.relayBaseURL)
        provider.availableModels = [excluded, claude, european]
        provider.enabledModels = provider.availableModels
        container.mainContext.insert(provider)
        let agent = Agent(name: "Test", providerID: provider.id, model: claude)
        agent.autoModel = false
        container.mainContext.insert(agent)
        func route(_ profile: RelayProfile) throws -> RouteRequest {
            try #require(RouteRequest(
                agent: agent,
                provider: provider,
                requirements: RouteRequirements(modelProfile: profile.modelProfile)
            ))
        }
        let fallback = try route(.european)
        #expect(fallback.isAuto)
        #expect(fallback.requirements.modelProfile == RelayProfile.european.modelProfile)
        #expect(agent.model == claude && !agent.autoModel)
        let restored = try route(.claude)
        #expect(!restored.isAuto && restored.currentModel == claude)
        agent.model = "mistral-medium-3-5"
        let alias = try route(.european)
        #expect(!alias.isAuto && alias.currentModel == european)
        #expect(agent.model == "mistral-medium-3-5")
    }

    @Test func retiredRevisionIsNotAnAliasOfAServedSibling() {
        let preference = ModelProfile(profile: .claude)
        let pin = "claude-sonnet-5-20261101", sibling = "claude-sonnet-5-20261201"
        #expect(KnownModelCatalog.lookup(pin)?.pattern == KnownModelCatalog.lookup(sibling)?
            .pattern)
        #expect(preference.servedPin(pin, in: [sibling]) == nil)
    }

    @Test func imageRequestOmitsTextOnlyEuropeanModels() {
        let models = ["corti/corti-s1", "corti/corti-s1-mini", claude]
        let inventory = RoutingProvider(
            id: UUID(),
            name: "Relay",
            baseURL: ProviderPreset.relayBaseURL,
            availableModels: models,
            enabledModels: models
        )
        let filtered = ModelProfile(profile: .european).eligibleModels(
            in: inventory,
            requirements: RouteRequirements(needsVision: true)
        )
        #expect(filtered == ["corti/corti-s1-mini"])
    }

    @Test func emptyCatalogRefreshPreventsTransportFromOpening() async throws {
        let provider = Provider(name: "Relay", baseURL: ProviderPreset.relayBaseURL)
        provider.availableModels = [european]; provider.enabledModels = [european]
        let refresher = DefaultProviderModelRefresher(
            keychainService: FakeKeychainService(),
            fetchModels: { _, _ in [] }
        )
        try await refresher.refresh(provider)
        #expect(provider.availableModels.isEmpty && provider.enabledModels.isEmpty)
        let service = FakeChatService()
        await #expect(throws: NoEligibleRelayModel.self) {
            let attempt = try await InferenceAttemptCoordinator(modelRouter: FakeModelRouter())
                .open(
                    chatService: service,
                    host: provider.baseURL,
                    hostID: provider.id,
                    model: european,
                    messages: [],
                    tools: nil,
                    cacheKey: nil,
                    routing: {
                        RouteRequest(
                            currentProviderID: provider.id,
                            currentModel: european,
                            isAuto: false,
                            requirements: $0,
                            providers: [RoutingProvider(provider)]
                        )
                    }
                )
            for try await _ in attempt.stream {}
        }
        #expect(service.lastModel == nil)
    }

    @Test func auxiliaryAndSessionCallsRejectModelsOutsideTheTurnProfile() async {
        let consent = DefaultAIConsentStore(defaults: .isolated())
        let host = ProviderPreset.relayBaseURL
        consent.allow(baseURL: host)
        let service = DefaultChatService(
            keychainService: FakeKeychainService(),
            providerCredentialResolver: StubProviderCredentialResolver(
                chatGPT: StubChatGPTCredentialStore()
            ),
            consentStore: consent
        )
        await ModelProfile.$turn.withValue(ModelProfile(profile: .european)) {
            await #expect(throws: NoEligibleRelayModel.self) {
                _ = try await service.chatCompletionStream(
                    baseURL: host,
                    providerID: UUID(),
                    messages: [],
                    model: claude
                )
            }
            await #expect(throws: NoEligibleRelayModel.self) {
                _ = try await service.inferenceSession(
                    baseURL: host,
                    providerID: UUID(),
                    messages: [],
                    model: excluded,
                    tools: nil,
                    cacheKey: nil,
                    inlineToolRunner: nil,
                    reasoningEffort: nil
                )
            }
        }
    }
}
