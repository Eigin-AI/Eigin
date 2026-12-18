import Foundation

/// Supplies host credentials for an MCP handshake, including reconnects.
protocol MCPAuthProvider: Sendable {
    var bearerToken: (@Sendable () async throws -> String)? { get }
}

/// Servers without credentials cannot retry with a fresh token.
struct NoAuthProvider: MCPAuthProvider {
    let bearerToken: (@Sendable () async throws -> String)? = nil
}

/// Keeps Keychain lookup and refresh scoped to the configured server.
struct OAuthAuthProvider: MCPAuthProvider {
    let oauthService: any MCPOAuthService
    let serverID: UUID

    var bearerToken: (@Sendable () async throws -> String)? {
        { try await currentToken() }
    }

    private func currentToken() async throws -> String {
        guard let token = try await oauthService.validToken(for: serverID), !token.isEmpty else {
            throw MCPServerConnection.ConnectionError.authExpired
        }
        return token
    }
}
