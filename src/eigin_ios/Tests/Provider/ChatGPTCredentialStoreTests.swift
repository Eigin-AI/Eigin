@testable import Eigin
import Foundation
import Testing

@Suite("ChatGPTCredentialStore", .serialized)
struct ChatGPTCredentialStoreTests {
    private let keychain = FakeKeychainService()
    private let providerID = UUID()

    private func makeStore() -> DefaultChatGPTCredentialStore {
        DefaultChatGPTCredentialStore(
            keychain: keychain,
            serviceKey: "test",
            sessions: testProviderSessions(keychain)
        )
    }

    private func save(_ store: DefaultChatGPTCredentialStore, expiry: Date) async throws {
        try await store.save(
            .init(
                clientID: "oaiapp_test",
                accessToken: "first",
                refreshToken: "rot-1",
                idToken: "id-jwt",
                expiry: expiry,
                scopes: []
            ),
            providerID: providerID
        )
    }

    @Test func validAccessTokenSkipsRefreshWhenNotExpired() async throws {
        let store = makeStore()
        try await save(store, expiry: .now.addingTimeInterval(3600))
        #expect(await store.validAccessToken(providerID: providerID) == "first")
    }

    @Test func malformedExpiryRefreshesAndRotates() async throws {
        let store = makeStore()
        try await save(store, expiry: .distantPast)
        keychain.save(
            key: keychain.providerKey(for: providerID, suffix: "token_expiry"),
            value: "bad-date"
        )
        let url = ChatGPTSignInConstants.tokenURL.absoluteString
        FakeURLProtocol.stubResponse(
            for: url,
            data: Data(#"{"access_token":"new","refresh_token":"rot-2","expires_in":3600}"#.utf8),
            statusCode: 200
        )
        #expect(await store.validAccessToken(providerID: providerID) == "new")
        #expect(keychain
            .read(key: keychain.providerKey(for: providerID, suffix: "refresh_token")) == "rot-2")
        let form = try String(
            decoding: #require(FakeURLProtocol.lastRequestBody(for: url)),
            as: UTF8.self
        )
        #expect(form.contains("client_id=oaiapp_test"))
        #expect(form.contains("refresh_token=rot-1"))
    }

    @Test(arguments: [400, 429, 503]) func onlyRejectedGrantClearsLogin(status: Int) async throws {
        let store = makeStore()
        try await save(store, expiry: .distantPast)
        let body = status == 400 ? #"{"error":"invalid_grant"}"# : "{}"
        FakeURLProtocol.stubResponse(
            for: ChatGPTSignInConstants.tokenURL.absoluteString,
            data: Data(body.utf8),
            statusCode: status
        )
        #expect(await store.validAccessToken(providerID: providerID) == nil)
        #expect(await store.clientID(providerID: providerID) == "oaiapp_test")
        #expect(await store.idToken(providerID: providerID) == "id-jwt")
        let token = keychain.read(key: keychain.providerKey(
            for: providerID,
            suffix: "refresh_token"
        ))
        #expect(token == (status == 400 ? nil : "rot-1"))
    }

    @Test func hostIDIsStableAcrossCalls() async {
        let store = makeStore()
        let first = await store.hostID()
        let second = await store.hostID()
        #expect(first != nil)
        #expect(first == second)
        #expect(first?.hasPrefix("urn:uuid:") == true)
        // RFC 9562 §5.4 — lowercase; OpenAI rejects uppercase host IDs.
        #expect(first == first?.lowercased())
    }

    @Test func hostIDNormalizesLegacyUppercaseUUIDs() async {
        let store = makeStore()
        await keychain.save(
            key: store.hostIDKey,
            value: "urn:uuid:62667209-DC9E-4240-88F2-BD9305A72DD0"
        )

        let hostID = await store.hostID()

        #expect(hostID == "urn:uuid:62667209-dc9e-4240-88f2-bd9305a72dd0")
        #expect(await store.hostID() == hostID)
    }
}
