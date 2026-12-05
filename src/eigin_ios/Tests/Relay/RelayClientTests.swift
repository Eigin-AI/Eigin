@testable import Eigin
import Foundation
import Testing

@Suite("RelayClient", .serialized)
struct RelayClientTests {
    private let base = URL(string: "https://relay.test")!

    private func makeClient() -> DefaultRelayClient {
        DefaultRelayClient(baseURL: base, apiKey: "key", session: FakeURLProtocol.fakeSession())
    }

    @Test func modelStatusUsesAppDeadline() async throws {
        let url = "https://relay.test/v1/models/status"
        FakeURLProtocol.stubResponse(
            for: url,
            data: Data(#"{"generated_at":"2026-01-02T03:04:05Z","models":[]}"#.utf8),
            statusCode: 200
        )
        _ = try await makeClient().modelStatus()
        #expect(FakeURLProtocol.lastRequest(for: url)?.timeoutInterval == 5)
    }

    @Test func notConfiguredWhenMissingKey() async {
        let client = DefaultRelayClient(
            baseURL: base,
            apiKey: nil,
            session: FakeURLProtocol.fakeSession()
        )
        await #expect(throws: RelayClientError.notConfigured) {
            _ = try await client.balance(token: "t")
        }
    }
}
