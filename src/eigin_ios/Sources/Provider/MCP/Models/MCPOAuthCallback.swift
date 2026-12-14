import Foundation

/// Redirect registered with the server and the scheme completing browser authentication.
struct MCPOAuthCallback: Sendable {
    let redirectURI: String
    let callbackScheme: String

    static let app = MCPOAuthCallback(
        redirectURI: "ai.eigin://oauth/callback", callbackScheme: "ai.eigin"
    )

    static let httpsRedirect = MCPOAuthCallback(
        redirectURI: ProviderAuthorization.defaultRedirectURI, callbackScheme: "eigin"
    )

    /// Uses the preset callback for known endpoints and HTTPS for custom servers.
    static func forEndpoint(_ endpoint: URL) -> MCPOAuthCallback {
        guard let components = URLComponents(url: endpoint, resolvingAgainstBaseURL: false),
              components.scheme?.lowercased() == "https",
              let host = components.host?.lowercased(),
              components.user == nil, components.password == nil,
              components.query == nil, components.fragment == nil
        else { return .httpsRedirect }
        guard let preset = MCPPreset.all.first(where: {
            $0.endpoint.scheme?.lowercased() == components.scheme?.lowercased()
                && $0.endpoint.host?.lowercased() == host
                && ($0.endpoint.port ?? 443) == (components.port ?? 443)
        }) else { return .httpsRedirect }
        return preset.oauthCallback ?? .app
    }
}
