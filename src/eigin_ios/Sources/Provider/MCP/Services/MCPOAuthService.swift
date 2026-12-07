import EiginSDK
import Foundation

// MARK: - Protocol

protocol MCPOAuthService: Sendable {
    /// Probes server. Returns nil if open, OAuthConfiguration if 401.
    func discoverOAuth(for serverURL: URL) async throws -> OAuthConfiguration?

    /// Full PKCE flow: browser auth -> code exchange -> store tokens in Keychain.
    func authorize(config: OAuthConfiguration, serverID: UUID) async throws -> String

    /// Reads access token, refreshes if expired. Returns nil if no token stored.
    func validToken(for serverID: UUID) async throws -> String?

    /// Deletes all OAuth tokens for a server.
    func clearTokens(for serverID: UUID)
}

// MARK: - Implementation

final class DefaultMCPOAuthService: MCPOAuthService, @unchecked Sendable {
    private let keychainService: any KeychainService
    private let urlSession: URLSession
    private let presentAuthSession: ProviderAuthorization.AuthSession

    init(
        keychainService: any KeychainService,
        urlSession: URLSession = .shared,
        presentAuthSession: @escaping ProviderAuthorization.AuthSession = OAuthBrowserSession
            .presentAuthSession
    ) {
        self.keychainService = keychainService
        self.urlSession = urlSession
        self.presentAuthSession = presentAuthSession
    }

    // MARK: - Discovery

    func discoverOAuth(for serverURL: URL) async throws -> OAuthConfiguration? {
        guard let challenge = try await authChallenge(for: serverURL) else { return nil }
        let metadataURL = resourceMetadataURL(for: serverURL, challenge: challenge)
        let resource = try await fetchResourceMetadata(from: metadataURL)
        let resourceURL = try validatedResourceURL(resource.resource, fallback: serverURL)
        let issuer = try authorizationServer(for: resource)
        let authServerMeta = try await discoverAuthorizationServer(issuer)
        guard let authEndpoint = URL(string: authServerMeta.authorizationEndpoint),
              let tokenEndpoint = URL(string: authServerMeta.tokenEndpoint)
        else {
            throw MCPOAuthError.metadataDiscoveryFailed("Invalid authorization/token endpoint URLs")
        }

        let callback = MCPOAuthCallback.forEndpoint(serverURL)
        let registration = try await registrationIfSupported(
            authServerMeta,
            redirectURI: callback.redirectURI
        )
        return OAuthConfiguration(
            resourceURL: resourceURL,
            authorizationEndpoint: authEndpoint,
            tokenEndpoint: tokenEndpoint,
            clientID: registration?.clientId,
            clientSecret: registration?.clientSecret,
            scopes: authServerMeta.scopesSupported,
            callback: callback
        )
    }

    private func authChallenge(for serverURL: URL) async throws -> String? {
        // Probe the server with a POST to see if it requires auth
        var probeRequest = URLRequest(url: serverURL)
        probeRequest.httpMethod = "POST"
        probeRequest.setValue("application/json", forHTTPHeaderField: "Content-Type")
        // Send a minimal JSON-RPC request body so the server has something to parse
        probeRequest.httpBody = Data(#"{"jsonrpc":"2.0","method":"initialize","id":1}"#.utf8)

        let (_, probeResponse) = try await urlSession.data(for: probeRequest)
        guard let response = probeResponse as? HTTPURLResponse,
              response.statusCode == 401 else { return nil }
        return response.value(forHTTPHeaderField: "WWW-Authenticate") ?? ""
    }

    private func resourceMetadataURL(for serverURL: URL, challenge: String) -> URL {
        if let value = extractBearerParam(from: challenge, name: "resource_metadata"),
           let url = URL(string: value)
        {
            return url
        }
        return protectedResourceMetadataURL(for: serverURL)
    }

    private func fetchResourceMetadata(from url: URL) async throws -> ProtectedResourceMetadata {
        // Fetch Protected Resource Metadata
        let (resourceData, resourceResponse) = try await urlSession.data(from: url)
        do {
            return try JSONDecoder().decode(
                ProtectedResourceMetadata.self,
                from: resourceData
            )
        } catch {
            let status = (resourceResponse as? HTTPURLResponse)?.statusCode ?? 0
            throw MCPOAuthError.metadataDiscoveryFailed(
                describeFailure(
                    status: status,
                    body: resourceData,
                    context: "protected resource metadata"
                )
            )
        }
    }

    private func validatedResourceURL(_ resource: String?, fallback: URL) throws -> URL {
        // Preserve the resource identifier spelling advertised by the server.
        guard let resource else { return fallback }
        guard let url = URL(string: resource),
              let scheme = url.scheme?.lowercased(),
              ["https", "http"].contains(scheme),
              let host = url.host, !host.isEmpty,
              url.fragment == nil
        else {
            throw MCPOAuthError.metadataDiscoveryFailed("Invalid OAuth resource URL")
        }
        return url
    }

    private func authorizationServer(for resourceMeta: ProtectedResourceMetadata) throws -> URL {
        guard let authServers = resourceMeta.authorizationServers, !authServers.isEmpty else {
            throw MCPOAuthError.noAuthorizationServers
        }

        guard let authServerBase = URL(string: authServers[0]) else {
            throw MCPOAuthError.metadataDiscoveryFailed("Invalid authorization server URL")
        }

        return authServerBase
    }

    private func discoverAuthorizationServer(_ issuer: URL) async throws
        -> AuthorizationServerMetadata
    {
        // Fetch Authorization Server Metadata (RFC 8414), fallback to OpenID Configuration
        do {
            return try await fetchAuthServerMetadata(issuer: issuer)
        } catch let error as MCPOAuthError {
            throw error
        } catch {
            throw MCPOAuthError.metadataDiscoveryFailed(
                "Authorization server metadata fetch failed: \(error.localizedDescription)"
            )
        }
    }

    private func registrationIfSupported(
        _ metadata: AuthorizationServerMetadata,
        redirectURI: String
    ) async throws -> ClientRegistrationResponse? {
        guard let endpoint = metadata.registrationEndpoint,
              let url = URL(string: endpoint) else { return nil }
        // Request the same scopes as the authorization step.
        return try await registerClient(
            at: url,
            scopes: metadata.scopesSupported,
            redirectURI: redirectURI
        )
    }

    // MARK: - Authorization

    func authorize(config: OAuthConfiguration, serverID: UUID) async throws -> String {
        guard let clientID = config.clientID else {
            throw MCPOAuthError.authorizationFailed("Client credentials are required")
        }

        // HTTPS passthrough callbacks complete on their app scheme.
        let flowConfig = ProviderOAuthConfig(
            authorizationEndpoint: config.authorizationEndpoint,
            tokenEndpoint: config.tokenEndpoint,
            clientID: clientID,
            clientSecret: config.clientSecret,
            scopes: config.scopes ?? [],
            redirectURI: config.callback.redirectURI,
            extraAuthorizationParams: ["resource": config.resourceURL.absoluteString],
            extraTokenParams: ["resource": config.resourceURL.absoluteString]
        )

        let tokenResponse: TokenResponse
        do {
            tokenResponse = try await ProviderAuthorization.authorize(
                config: flowConfig,
                callbackScheme: config.callback.callbackScheme,
                urlSession: urlSession,
                presentAuthSession: presentAuthSession
            )
        } catch OAuthBrowserSession.AuthSessionError.userCancelled {
            throw MCPOAuthError.userCancelled
        } catch let error as EiginSDK.Experimental.OAuth.Failure {
            throw MCPOAuthError.authorizationFailed(EiginSDK.Experimental.OAuth.message(for: error))
        }

        // Store tokens in Keychain
        storeTokens(tokenResponse, config: config, serverID: serverID)

        return tokenResponse.accessToken
    }

    // MARK: - Token Validation

    func validToken(for serverID: UUID) async throws -> String? {
        guard let accessToken = readKeychain(serverID: serverID, suffix: "access_token") else {
            return nil
        }

        // Check expiry
        if let expiryString = readKeychain(serverID: serverID, suffix: "token_expiry"),
           let expiry = ISO8601DateFormatter().date(from: expiryString)
        {
            if expiry.timeIntervalSinceNow > 60 {
                // Token still valid (>60s remaining)
                return accessToken
            }
        } else {
            // No expiry stored — assume token is valid
            return accessToken
        }

        // Token expired — try refresh
        guard let refreshToken = readKeychain(serverID: serverID, suffix: "refresh_token"),
              let tokenEndpointString = readKeychain(serverID: serverID, suffix: "token_endpoint"),
              let tokenEndpoint = URL(string: tokenEndpointString),
              let clientID = readKeychain(serverID: serverID, suffix: "client_id")
        else {
            // Can't refresh — clear stale tokens
            clearTokens(for: serverID)
            return nil
        }

        let clientSecret = readKeychain(serverID: serverID, suffix: "client_secret")
        let resource = readKeychain(serverID: serverID, suffix: "resource")

        let refreshConfig = ProviderOAuthConfig(
            authorizationEndpoint: tokenEndpoint, // not used for refresh
            tokenEndpoint: tokenEndpoint,
            clientID: clientID,
            clientSecret: clientSecret,
            extraTokenParams: resource.map { ["resource": $0] } ?? [:]
        )
        let tokenResponse: TokenResponse
        do {
            tokenResponse = try await ProviderAuthorization.refresh(
                refreshToken: refreshToken,
                config: refreshConfig,
                urlSession: urlSession
            )
        } catch let error as EiginSDK.Experimental.OAuth.Failure {
            throw MCPOAuthError.tokenRefreshFailed(EiginSDK.Experimental.OAuth.message(for: error))
        }

        // Re-store with updated tokens — reconstruct a minimal config for storage
        let config = OAuthConfiguration(
            resourceURL: URL(string: resource ?? "")!,
            authorizationEndpoint: tokenEndpoint, // not used for storage
            tokenEndpoint: tokenEndpoint,
            clientID: clientID,
            clientSecret: clientSecret,
            scopes: nil
        )
        storeTokens(tokenResponse, config: config, serverID: serverID)

        return tokenResponse.accessToken
    }

    // MARK: - Cleanup

    func clearTokens(for serverID: UUID) {
        for suffix in MCPServer.keychainSuffixes {
            keychainService.delete(key: keychainService.mcpKey(for: serverID, suffix: suffix))
        }
    }

    // MARK: - Private Helpers

    private func fetchAuthServerMetadata(issuer: URL) async throws -> AuthorizationServerMetadata {
        // Upgrade to HTTPS — issuers from authorization_servers may advertise http://
        var httpsIssuer = issuer
        if issuer.scheme == "http", var components = URLComponents(
            url: issuer,
            resolvingAgainstBaseURL: false
        ) {
            components.scheme = "https"
            httpsIssuer = components.url ?? issuer
        }

        // Try RFC 8414 first, then OpenID Configuration (per MCP spec)
        var lastFailure: String?
        for url in [
            authServerMetadataURL(for: httpsIssuer),
            httpsIssuer.appendingPathComponent(".well-known/openid-configuration"),
        ] {
            do {
                let meta = try await fetchAndDecode(AuthorizationServerMetadata.self, from: url)
                return meta.upgradingHTTP()
            } catch {
                lastFailure = error.localizedDescription
            }
        }

        throw MCPOAuthError.metadataDiscoveryFailed(
            "Could not fetch authorization server metadata: \(lastFailure ?? "unknown error")"
        )
    }

    private func registerClient(
        at endpoint: URL,
        scopes: [String]?,
        redirectURI: String
    ) async throws -> ClientRegistrationResponse {
        var request = URLRequest(url: endpoint)
        request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")

        var body: [String: Any] = [
            "client_name": "Eigin",
            "redirect_uris": [redirectURI],
            "grant_types": ["authorization_code", "refresh_token"],
            "token_endpoint_auth_method": "none",
        ]
        if let scopes, !scopes.isEmpty {
            body["scope"] = scopes.joined(separator: " ")
        }
        request.httpBody = try JSONSerialization.data(withJSONObject: body)

        let (data, response) = try await urlSession.data(for: request)
        guard let httpResponse = response as? HTTPURLResponse,
              (200 ... 299).contains(httpResponse.statusCode)
        else {
            let status = (response as? HTTPURLResponse)?.statusCode ?? 0
            throw MCPOAuthError.registrationFailed(
                describeFailure(status: status, body: data, context: "client registration")
            )
        }

        return try JSONDecoder().decode(ClientRegistrationResponse.self, from: data)
    }

    /// Human-readable failure detail from a metadata/registration response.
    /// These bodies contain no secrets (no tokens are involved), so they are
    /// safe to show and log.
    private func describeFailure(status: Int, body: Data, context: String) -> String {
        let bodyText = String(data: body, encoding: .utf8) ?? ""
        let trimmed = bodyText.trimmingCharacters(in: .whitespacesAndNewlines)
        let capped = trimmed.count > 300 ? "\(trimmed.prefix(300))…" : trimmed
        if capped.isEmpty {
            return "HTTP \(status) during \(context)"
        }
        return "HTTP \(status) during \(context): \(capped)"
    }

    private func storeTokens(
        _ response: TokenResponse,
        config: OAuthConfiguration,
        serverID: UUID
    ) {
        saveKeychain(serverID: serverID, suffix: "access_token", value: response.accessToken)

        if let refreshToken = response.refreshToken {
            saveKeychain(serverID: serverID, suffix: "refresh_token", value: refreshToken)
        }

        if let expiresIn = response.expiresIn {
            let expiry = Date.now.addingTimeInterval(TimeInterval(expiresIn))
            saveKeychain(
                serverID: serverID,
                suffix: "token_expiry",
                value: ISO8601DateFormatter().string(from: expiry)
            )
        }

        saveKeychain(
            serverID: serverID,
            suffix: "token_endpoint",
            value: config.tokenEndpoint.absoluteString
        )
        if let clientID = config.clientID {
            saveKeychain(serverID: serverID, suffix: "client_id", value: clientID)
        }

        if let secret = config.clientSecret {
            saveKeychain(serverID: serverID, suffix: "client_secret", value: secret)
        }

        saveKeychain(
            serverID: serverID,
            suffix: "resource",
            value: config.resourceURL.absoluteString
        )
    }

    // MARK: - Keychain Helpers

    private func readKeychain(serverID: UUID, suffix: String) -> String? {
        keychainService.read(key: keychainService.mcpKey(for: serverID, suffix: suffix))
    }

    private func saveKeychain(serverID: UUID, suffix: String, value: String) {
        keychainService.save(
            key: keychainService.mcpKey(for: serverID, suffix: suffix),
            value: value
        )
    }

    // MARK: - Network Helpers

    private func fetchAndDecode<T: Decodable>(_ type: T.Type, from url: URL) async throws -> T {
        let (data, response) = try await urlSession.data(from: url)
        if let http = response as? HTTPURLResponse, !(200 ... 299).contains(http.statusCode) {
            throw MCPOAuthError.metadataDiscoveryFailed(
                describeFailure(
                    status: http.statusCode,
                    body: data,
                    context: "metadata at \(url.absoluteString)"
                )
            )
        }
        return try JSONDecoder().decode(type, from: data)
    }
}

// MARK: - URL Helpers

/// Constructs `/.well-known/oauth-protected-resource` URL from a server origin.
private func protectedResourceMetadataURL(for serverURL: URL) -> URL {
    var components = URLComponents(url: serverURL, resolvingAgainstBaseURL: false)!
    components.path = "/.well-known/oauth-protected-resource"
    components.query = nil
    components.fragment = nil
    return components.url!
}

/// Constructs RFC 8414 authorization server metadata URL.
/// Handles path-based issuers per RFC 8414 Section 3.
private func authServerMetadataURL(for issuer: URL) -> URL {
    var components = URLComponents(url: issuer, resolvingAgainstBaseURL: false)!
    let path = components.path
    if path.isEmpty || path == "/" {
        components.path = "/.well-known/oauth-authorization-server"
    } else {
        // RFC 8414: insert .well-known before the path
        components.path = "/.well-known/oauth-authorization-server\(path)"
    }
    components.query = nil
    components.fragment = nil
    return components.url!
}

/// Parses a named parameter from a `WWW-Authenticate: Bearer ...` header value.
private func extractBearerParam(from header: String, name: String) -> String? {
    // Match: name="value" or name=value
    let pattern = #"\b"# + NSRegularExpression.escapedPattern(for: name) + #"="?([^",\s]+)"?"#
    guard let regex = try? NSRegularExpression(pattern: pattern),
          let match = regex.firstMatch(
              in: header,
              range: NSRange(header.startIndex..., in: header)
          ),
          let range = Range(match.range(at: 1), in: header)
    else {
        return nil
    }
    return String(header[range])
}
