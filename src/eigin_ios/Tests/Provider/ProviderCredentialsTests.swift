@testable import Eigin
import EiginSDK
import Foundation
import Testing

@Suite("Provider credentials")
struct ProviderCredentialsTests {
    @Test(arguments: ["eigin-relay://", "local://"])
    func keylessProvidersDoNotReadStorage(url: String) async throws {
        let sessions = ProviderSessions { throw CancellationError() }
        #expect(try await ProviderCredentials.apiToken(
            baseURL: url,
            providerID: UUID(),
            sessions: sessions
        ) == "")
    }

    @Test func probesObserveKeyReplacementAndDisconnect() async throws {
        let id = UUID()
        let sessions = testProviderSessions(FakeKeychainService())
        func probe() async throws -> String {
            try await ProviderCredentials.apiToken(
                baseURL: "https://example.test",
                providerID: id,
                sessions: sessions
            )
        }
        try await ProviderKey.save("key", id: id, sessions: sessions)
        #expect(try await probe() == "key")
        try await ProviderKey.remove(id: id, sessions: sessions)
        await #expect(throws: EiginSDK.Host.StorageFailure.self) { _ = try await probe() }
    }

    @Test func infercomSignInAndStaticEndpointUseSeparateCredentials() async throws {
        let id = UUID()
        let sessions = testProviderSessions(FakeKeychainService())
        let store = DefaultInfercomCredentialStore(sessions: sessions)
        try await store.save(
            .init(
                apiToken: "exchanged",
                refreshToken: "refresh",
                expiry: .now.addingTimeInterval(3600)
            ),
            providerID: id
        )
        #expect(try await ProviderCredentials.apiToken(
            baseURL: ProviderPreset.infercomSignInBaseURL,
            providerID: id,
            sessions: sessions
        ) == "exchanged")
        await #expect(throws: EiginSDK.Host.StorageFailure.self) {
            _ = try await ProviderCredentials.apiToken(
                baseURL: InfercomSignInConstants.apiBaseURL,
                providerID: id,
                sessions: sessions
            )
        }
    }

    @MainActor
    @Test func removalDuringModelDiscoveryDoesNotRestoreTheLogin() async throws {
        let edits = ProviderEdits()
        let id = UUID()
        let sessions = testProviderSessions(FakeKeychainService())
        try await ProviderKey.save("previous", id: id, sessions: sessions)
        let (started, signal) = AsyncStream<Void>.makeStream()
        let (response, release) = AsyncStream<[String]>.makeStream()
        let reconnect = Task {
            try await edits.reconnect {
                signal.yield(())
                for await models in response {
                    return models
                }
                return []
            } save: {
                try await ProviderKey.save("late", id: id, sessions: sessions)
            }
        }
        for await _ in started {
            break
        }
        try await edits.remove { try await ProviderKey.remove(id: id, sessions: sessions) }
        release.yield(["model"])
        await #expect(throws: CancellationError.self) { _ = try await reconnect.value }
        await #expect(throws: EiginSDK.Host.StorageFailure.self) {
            _ = try await sessions.value.token(
                id: id.uuidString,
                kind: .apiKey
            )
        }
    }

    @MainActor
    @Test func removalWaitsForAnActiveCredentialWrite() async throws {
        let edits = ProviderEdits()
        let id = UUID()
        let sessions = testProviderSessions(FakeKeychainService())
        let (started, signal) = AsyncStream<Void>.makeStream()
        let (ready, release) = AsyncStream<Void>.makeStream()
        let reconnect = Task {
            try await edits.reconnect { ["model"] } save: {
                signal.yield(())
                for await _ in ready {
                    break
                }
                try await ProviderKey.save("late", id: id, sessions: sessions)
            }
        }
        for await _ in started {
            break
        }

        let removal = Task {
            try await edits.remove { try await ProviderKey.remove(id: id, sessions: sessions) }
        }
        while !edits.isRemoving {
            await Task.yield()
        }
        release.yield(())
        try await removal.value

        await #expect(throws: CancellationError.self) { _ = try await reconnect.value }
        await #expect(throws: EiginSDK.Host.StorageFailure.self) {
            _ = try await sessions.value.token(id: id.uuidString, kind: .apiKey)
        }
    }

    @Test func chatGptProbeUsesSignedInLogin() async throws {
        let id = UUID()
        let keychain = FakeKeychainService()
        let sessions = testProviderSessions(keychain)
        let store = DefaultChatGPTCredentialStore(
            keychain: keychain,
            serviceKey: "test",
            sessions: sessions
        )
        try await store.save(
            .init(
                clientID: "client",
                accessToken: "signed-in",
                refreshToken: "refresh",
                idToken: "identity",
                expiry: .now.addingTimeInterval(3600),
                scopes: []
            ),
            providerID: id
        )
        #expect(try await ProviderCredentials.apiToken(
            baseURL: "openai-chatgpt://",
            providerID: id,
            sessions: sessions
        ) == "signed-in")
    }
}
