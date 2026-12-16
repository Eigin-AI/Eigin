@testable import Eigin
import Foundation
import SwiftData
import Testing

@Suite("AI consent")
struct AIConsentTests {
    private let openAI = "https://api.openai.com/v1"

    private func makeStore() -> DefaultAIConsentStore {
        DefaultAIConsentStore(defaults: UserDefaults(suiteName: UUID().uuidString)!)
    }

    private func send(to baseURL: String, store: some AIConsentStore) async throws {
        let service = DefaultChatService(
            keychainService: FakeKeychainService(),
            providerCredentialResolver: StubProviderCredentialResolver(
                chatGPT: StubChatGPTCredentialStore()
            ),
            consentStore: store
        )
        _ = try await service.chatCompletionStream(
            baseURL: baseURL,
            providerID: UUID(),
            messages: [ChatMessage(role: "user", content: "Hi")],
            model: "gpt-test"
        )
    }

    @Test func refusesCloudProviderNotYetAllowed() async {
        await #expect(throws: AIConsentError.notAllowed) {
            try await send(to: openAI, store: makeStore())
        }
    }

    @Test @MainActor func sendsOnceProviderIsAllowed() async {
        let store = makeStore()
        store.allow(baseURL: openAI)

        // Past the gate, the request stops at the missing key instead.
        await #expect(throws: ChatServiceError.self) {
            try await send(to: openAI, store: store)
        }
    }

    @Test @MainActor func allowingOneProviderLeavesOthersAsking() {
        let store = makeStore()
        store.allow(baseURL: openAI)

        #expect(!store.needsConsent(baseURL: openAI))
        #expect(store.needsConsent(baseURL: ProviderPreset.relayBaseURL))
    }

    @Test @MainActor func consentSurvivesRelaunch() throws {
        let defaults = try #require(UserDefaults(suiteName: UUID().uuidString))
        DefaultAIConsentStore(defaults: defaults).allow(baseURL: openAI)

        #expect(DefaultAIConsentStore(defaults: defaults).isAllowed(baseURL: openAI))
    }

    @MainActor private func makeContainer() throws -> ModelContainer {
        try ModelContainer(
            for: Schema(SchemaV16.models, version: SchemaV16.versionIdentifier),
            configurations: ModelConfiguration(isStoredInMemoryOnly: true)
        )
    }

    @Test @MainActor func onlyLastRemovalRequiresFreshConsent() throws {
        let container = try makeContainer()
        let context = container.mainContext
        let defaults = UserDefaults.isolated()
        let store = DefaultAIConsentStore(defaults: defaults)
        let existingReader = DefaultAIConsentStore(defaults: defaults)
        let first = Provider(name: "First", baseURL: openAI)
        let second = Provider(name: "Second", baseURL: openAI)
        let other = Provider(name: "First", baseURL: openAI + "/other")
        for provider in [first, second, other] {
            context.insert(provider)
            store.allow(baseURL: provider.baseURL)
        }
        try context.save()

        try store.removeProvider(first, from: context)
        try store.removeProvider(first, from: context)
        #expect(!existingReader.needsConsent(baseURL: openAI))
        try store.removeProvider(second, from: context)
        try store.removeProvider(second, from: context)
        #expect(existingReader.needsConsent(baseURL: openAI))
        let remaining = try context.fetch(FetchDescriptor<Provider>())
        #expect(remaining.map(\.id) == [other.id])
        context.insert(Provider(name: "First", baseURL: openAI))
        try context.save()

        let relaunched = DefaultAIConsentStore(defaults: defaults)
        relaunched.pruneOrphans(in: context)
        #expect(relaunched.needsConsent(baseURL: openAI))
        #expect(!relaunched.needsConsent(baseURL: other.baseURL))
    }

    @Test @MainActor func launchClearsOrphansBeforeReconnection() throws {
        let container = try makeContainer()
        let context = container.mainContext
        let defaults = UserDefaults.isolated()
        let relay = ProviderPreset.relayBaseURL
        context.insert(Provider(name: "Relay", baseURL: relay))
        try context.save()
        // A legacy removal or interrupted defaults write left a stale address.
        defaults.set([openAI, relay], forKey: StorageKey.aiConsent)
        let store = DefaultAIConsentStore(defaults: defaults)
        store.pruneOrphans(in: context)
        store.pruneOrphans(in: context)
        context.insert(Provider(name: "Reconnected", baseURL: openAI))
        #expect(store.needsConsent(baseURL: openAI))
        #expect(!store.needsConsent(baseURL: relay))
    }

    @Test @MainActor func allowingAfterFetchFailureRetriesVerification() throws {
        let container = try makeContainer()
        let context = container.mainContext
        context.insert(Provider(name: "Existing", baseURL: openAI))
        try context.save()
        let store = DefaultAIConsentStore(defaults: .isolated()) { container.mainContext }
        store.allow(baseURL: openAI)
        store.allow(baseURL: ProviderPreset.relayBaseURL)
        store.reconcile(activeAddresses: nil)
        #expect(store.needsConsent(baseURL: openAI))
        #expect(store.needsConsent(baseURL: ProviderPreset.relayBaseURL))

        let fresh = "https://example.org/v1"
        store.allow(baseURL: fresh)
        #expect(!store.needsConsent(baseURL: fresh))
        #expect(!store.needsConsent(baseURL: openAI))
        #expect(store.needsConsent(baseURL: ProviderPreset.relayBaseURL))
        store.reconcile(activeAddresses: [])
        #expect(store.needsConsent(baseURL: openAI))
    }

    @Test func onDeviceModelNeverAsks() {
        #expect(!makeStore().needsConsent(baseURL: "local://"))
    }
}
