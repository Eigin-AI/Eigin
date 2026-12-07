import EiginSDK
import Foundation

typealias ProviderOAuthConfig = EiginSDK.Experimental.OAuth.Config

extension ProviderOAuthConfig {
    var clientID: String {
        clientId
    }

    var redirectURI: String {
        redirectUri
    }

    init(
        authorizationEndpoint: URL,
        tokenEndpoint: URL,
        clientID: String,
        clientSecret: String? = nil,
        scopes: [String] = [],
        redirectURI: String = ProviderAuthorization.defaultRedirectURI,
        extraAuthorizationParams: [String: String] = [:],
        extraTokenParams: [String: String] = [:]
    ) {
        self.init(
            authorizationEndpoint: authorizationEndpoint.absoluteString,
            tokenEndpoint: tokenEndpoint.absoluteString,
            clientId: clientID,
            clientSecret: clientSecret,
            scopes: scopes,
            redirectUri: redirectURI,
            extraAuthorizationParams: extraAuthorizationParams,
            extraTokenParams: extraTokenParams
        )
    }
}

/// Supplies the app's registered redirect and browser to the SDK.
enum ProviderAuthorization {
    static let defaultRedirectURI = "https://auth.eigin.ai/callback/"
    typealias AuthSession = @MainActor @Sendable (URL, String) async throws -> URL

    static func authorize(
        config: ProviderOAuthConfig,
        callbackScheme: String? = nil,
        urlSession: URLSession = .shared,
        presentAuthSession: @escaping AuthSession = OAuthBrowserSession.presentAuthSession
    ) async throws -> TokenResponse {
        let scheme = callbackScheme ?? URL(string: config.redirectURI)?.scheme ?? "eigin"
        return try await TokenResponse(EiginSDK.Experimental.OAuth
            .authorize(config: config, session: urlSession) { url in
                do { return try await presentAuthSession(url, scheme) }
                catch OAuthBrowserSession.AuthSessionError
                    .failed(let reason)
                {
                    throw EiginSDK.Experimental.OAuth.Failure.Authorization(reason: reason)
                }
            })
    }

    static func refresh(
        refreshToken: String,
        config: ProviderOAuthConfig,
        urlSession: URLSession = .shared
    ) async throws -> TokenResponse {
        try await TokenResponse(EiginSDK.Experimental.OAuth.refresh(
            refreshToken: refreshToken,
            config: config,
            session: urlSession
        ))
    }
}

extension TokenResponse {
    init(_ tokens: EiginSDK.Experimental.OAuth.Tokens) {
        self.init(
            accessToken: tokens.accessToken,
            tokenType: tokens.tokenType,
            expiresIn: tokens.expiresIn.map(Int.init),
            refreshToken: tokens.refreshToken,
            scope: tokens.scope
        )
    }
}
