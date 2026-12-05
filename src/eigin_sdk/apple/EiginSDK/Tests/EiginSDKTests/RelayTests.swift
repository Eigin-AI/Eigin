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
}

private final class WalletProtocol: URLProtocol, @unchecked Sendable {
    override class func canInit(with _: URLRequest) -> Bool {
        true
    }

    override class func canonicalRequest(for request: URLRequest) -> URLRequest {
        request
    }

    override func startLoading() {
        let valid = request.value(forHTTPHeaderField: "Authorization") == "Bearer valid"
        let response = HTTPURLResponse(url: request.url!, statusCode: valid ? 200 : 401, httpVersion: nil, headerFields: nil)!
        let body = valid ? #"{"status":"active","credits":7}"# : #"{"error":{"type":"authentication_error","message":"expired"}}"#
        client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: Data(body.utf8))
        client?.urlProtocolDidFinishLoading(self)
    }

    override func stopLoading() {}
}
