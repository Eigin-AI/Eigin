@testable import Eigin
import Foundation
import Testing

@Suite("Provider connection attempts")
struct ChatServiceRetryTests {
    private let base = "https://\(UUID().uuidString.lowercased()).example.test/v1"
    private let id = UUID()
    private let keychain = FakeKeychainService()

    private func send() async throws -> String {
        let sessions = testProviderSessions(keychain)
        try await ProviderKey.save("key", id: id, sessions: sessions)
        let consent = DefaultAIConsentStore(defaults: .isolated())
        await consent.allow(baseURL: base)
        let chat = DefaultChatService(sessions: sessions, consentStore: consent)
        let stream = try await chat.chatCompletionStream(
            baseURL: base,
            providerID: id,
            messages: [ChatMessage(role: "user", content: "Hi")],
            model: "test"
        )
        var output = ""
        for try await delta in stream {
            output += delta
        }
        return output
    }

    private func enqueue(_ status: Int) {
        let body = status == 200 ?
            "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"ok\"}}]}\n\ndata: [DONE]\n\n" :
            "{}"
        FakeURLProtocol.enqueueResponse(
            for: base + "/chat/completions",
            data: Data(body.utf8),
            statusCode: status
        )
    }

    @Test(arguments: [429, 500]) func retriesBeforeOutput(status: Int) async throws {
        enqueue(status)
        enqueue(200)
        #expect(try await send() == "ok")
    }

    @Test func rejectionClearsOnlyTheSentKey() async {
        enqueue(401)
        enqueue(200)
        await #expect(throws: OpenAICompatibleClientError.self) { _ = try await send() }
        #expect(keychain.read(key: keychain.providerKey(for: id)) == nil)
    }

    @Test func stopsAfterThreeAttempts() async {
        for _ in 0 ..< 3 {
            enqueue(500)
        }
        enqueue(200)
        await #expect(throws: OpenAICompatibleClientError.self) { _ = try await send() }
    }

    @Test func offlineFailureSurfacesImmediately() async {
        FakeURLProtocol.stubError(
            for: base + "/chat/completions",
            error: URLError(.notConnectedToInternet)
        )
        await #expect(throws: URLError.self) { _ = try await send() }
    }
}
