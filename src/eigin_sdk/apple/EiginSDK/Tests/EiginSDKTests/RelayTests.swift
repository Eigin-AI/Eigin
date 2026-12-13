import EiginSDK
import Foundation
import Testing

@Test func relayReturnsBalancesAndTypedFailures() async throws {
    let configuration = URLSessionConfiguration.ephemeral
    configuration.protocolClasses = [WalletProtocol.self]
    let session = URLSession(configuration: configuration)
    defer { session.invalidateAndCancel() }
    let relay = try EiginSDK.Experimental.Relay.Client(baseURL: #require(URL(string: "https://relay.test")), apiKey: "key", session: session)
    let balance = try await relay.balance(token: "valid")
    #expect(balance.credits == 7)
    await #expect(throws: EiginSDK.Experimental.Relay.ClientError.authentication("expired")) {
        _ = try await relay.balance(token: "expired")
    }
    let starter = try await relay.balance(token: "starter")
    let expiry = try #require(starter.expiresAt)
    let serverTime = try #require(starter.serverTime)
    #expect(abs(expiry.timeIntervalSince(serverTime) - (7 * 86400 + 0.123456)) < 0.000001)
    #expect(balance.expiresAt == nil)
    let creditFailures: [(String, EiginSDK.Experimental.Relay.ClientError)] = [
        ("insufficient", .insufficientCredits("rejected")),
        ("unavailable", .offerUnavailable),
        ("sandbox", .sandboxBudgetExhausted),
    ]
    for (token, failure) in creditFailures {
        await #expect(throws: failure) { _ = try await relay.balance(token: token) }
    }
}

private final class WalletProtocol: URLProtocol, @unchecked Sendable {
    override class func canInit(with _: URLRequest) -> Bool {
        true
    }

    override class func canonicalRequest(for request: URLRequest) -> URLRequest {
        request
    }

    override func startLoading() {
        let (status, body) = Self.response(for: request.value(forHTTPHeaderField: "Authorization"))
        let response = HTTPURLResponse(url: request.url!, statusCode: status, httpVersion: nil, headerFields: nil)!
        client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: Data(body.utf8))
        client?.urlProtocolDidFinishLoading(self)
    }

    private static func response(for authorization: String?) -> (Int, String) {
        switch authorization {
        case "Bearer valid": (200, #"{"status":"active","credits":7}"#)
        case "Bearer starter": (200, #"{"status":"active","credits":75,"kind":"starter","expires_at":"2027-01-08T12:00:00.123456+02:00","server_time":"2027-01-01T10:00:00Z"}"#)
        case "Bearer insufficient": (402, #"{"error":{"type":"insufficient_credits","message":"rejected"}}"#)
        case "Bearer unavailable": (409, #"{"error":{"type":"offer_unavailable"}}"#)
        case "Bearer sandbox": (429, #"{"error":{"type":"sandbox_budget_exhausted"}}"#)
        default: (401, #"{"error":{"type":"authentication_error","message":"expired"}}"#)
        }
    }

    override func stopLoading() {}
}
