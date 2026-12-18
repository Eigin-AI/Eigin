@testable import EiginSDK
import EiginSDKBindings
import Foundation
import Testing

@Test(arguments: [false, true])
func mcpAuthorizesOnlyTheConfiguredEndpoint(authenticated: Bool) async throws {
    let session = mcpTestSession()
    defer { session.invalidateAndCancel() }
    let path = authenticated ? "protected" : "public"
    let endpoint = try #require(URL(string: "https://mcp.test/\(path)"))
    let token: @Sendable () async throws -> String = { "fixture" }
    let server = FixtureAgent.mcpSession(endpoint: endpoint, namespace: "test", session: session,
                                         canRetry: false, bearerToken: authenticated ? token : nil)
    await #expect(throws: McpError.AuthExpired) { try await server.discover() }
}

@Test func mcpRejectsDifferentPathBeforeLookingUpCredentials() async throws {
    let session = mcpTestSession()
    defer { session.invalidateAndCancel() }
    let endpoint = try #require(URL(string: "https://mcp.test/protected"))
    let transport = MCPHTTPTransport(session: session, endpoint: endpoint) {
        Issue.record("Requested credentials for a different path")
        return "fixture"
    }
    let server = McpSession(endpoint: "https://mcp.test/other", namespace: "test", transport: transport, canRetry: false)
    await #expect(throws: McpError.self) { try await server.discover() }
}

@Test func failedTokenLookupIsDistinctFromServerRejection() async throws {
    let session = mcpTestSession()
    defer { session.invalidateAndCancel() }
    let endpoint = try #require(URL(string: "https://mcp.test/no-request"))
    let server = FixtureAgent.mcpSession(endpoint: endpoint, namespace: "test", session: session, canRetry: false) {
        throw URLError(.userAuthenticationRequired)
    }
    await #expect(throws: McpError.CredentialsUnavailable) { try await server.discover() }
}

@Test func platformErrorCodeAloneCannotSignalMissingCredentials() async throws {
    let session = mcpTestSession()
    defer { session.invalidateAndCancel() }
    let endpoint = try #require(URL(string: "https://mcp.test/platform-error"))
    let server = FixtureAgent.mcpSession(endpoint: endpoint, namespace: "test", session: session, canRetry: false)
    do {
        _ = try await server.discover()
        Issue.record("Expected transport failure")
    } catch McpError.Failed {
        // An unrelated platform code is a transport failure, even if it matches an HTTP status.
    }
}

private func mcpTestSession() -> URLSession {
    let configuration = URLSessionConfiguration.ephemeral
    configuration.protocolClasses = [MCPAuthorizationProtocol.self]
    return URLSession(configuration: configuration)
}

private final class MCPAuthorizationProtocol: URLProtocol, @unchecked Sendable {
    override class func canInit(with _: URLRequest) -> Bool {
        true
    }

    override class func canonicalRequest(for request: URLRequest) -> URLRequest {
        request
    }

    override func startLoading() {
        let url = request.url!
        if url.path == "/platform-error" {
            client?.urlProtocol(self, didFailWithError: NSError(domain: "fixture", code: 401))
            return
        }
        #expect(["/protected", "/public"].contains(url.path))
        let expected = url.path == "/protected" ? "Bearer fixture" : nil
        #expect(request.value(forHTTPHeaderField: "Authorization") == expected)
        let response = HTTPURLResponse(url: url, statusCode: 401, httpVersion: nil, headerFields: nil)!
        client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
        client?.urlProtocolDidFinishLoading(self)
    }

    override func stopLoading() {}
}
