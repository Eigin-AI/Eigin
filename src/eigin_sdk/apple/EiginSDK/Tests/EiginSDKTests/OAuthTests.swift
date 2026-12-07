import EiginSDK
import Foundation
import Testing

@Test func exchangesCallbackFromHostBrowser() async throws {
    typealias OAuth = EiginSDK.Experimental.OAuth
    let settings = URLSessionConfiguration.ephemeral
    settings.protocolClasses = [TokenEndpoint.self]
    let session = URLSession(configuration: settings)
    defer { session.invalidateAndCancel() }
    let config = OAuth.Config(authorizationEndpoint: "https://id.test/authorize", tokenEndpoint: "https://id.test/token", clientId: "client", clientSecret: nil, scopes: [], redirectUri: "app://callback", extraAuthorizationParams: [:], extraTokenParams: [:])
    let tokens = try await OAuth.authorize(config: config, session: session) { url in
        let items = URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems
        let state = try #require(items?.first { $0.name == "state" }?.value)
        return try #require(URL(string: "app://callback?state=\(state)&code=code"))
    }
    #expect(tokens.accessToken == "access")
}

private final class TokenEndpoint: URLProtocol, @unchecked Sendable {
    override class func canInit(with request: URLRequest) -> Bool {
        request.url?.host == "id.test"
    }

    override class func canonicalRequest(for request: URLRequest) -> URLRequest {
        request
    }

    override func startLoading() {
        let response = HTTPURLResponse(url: request.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
        client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: Data(#"{"access_token":"access","token_type":"Bearer"}"#.utf8))
        client?.urlProtocolDidFinishLoading(self)
    }

    override func stopLoading() {}
}
