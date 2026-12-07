import EiginSDKBindings
import Foundation

public extension EiginSDK.Experimental {
    /// Portable authorization-code and PKCE operations. Hosts present the browser.
    enum OAuth {
        public typealias Config = OAuthConfig
        public typealias Tokens = OAuthTokens
        public typealias Failure = OAuthError
        /// A short failure description suitable for host presentation.
        public static func message(for failure: Failure) -> String {
            switch failure {
            case let .Authorization(reason): reason
            case let .Token(reason): reason
            case let .RejectedGrant(status): "Grant rejected (HTTP \(status))"
            case .RandomnessUnavailable: "Secure randomness unavailable"
            }
        }

        /// Generate a fresh verifier, failing if secure randomness is unavailable.
        public static func generateCodeVerifier() throws -> String {
            try oauthVerifier()
        }

        /// Generate an unpredictable state for one authorization attempt.
        public static func generateState() throws -> String {
            try oauthState()
        }

        /// Derive an S256 challenge for the supplied verifier.
        public static func generateCodeChallenge(from verifier: String) -> String {
            oauthChallenge(verifier: verifier)
        }

        /// Encode token request form fields.
        public static func formEncode(_ params: [String: String]) -> String {
            oauthForm(params: params)
        }

        /// Build the authorization URL for a host-managed sign-in.
        public static func buildAuthorizationURL(config: Config, codeChallenge: String, state: String) throws -> URL {
            try url(oauthAuthorizationUrl(config: config, challenge: codeChallenge, state: state))
        }

        /// Return the code after validating the callback state.
        public static func validateCallback(_ callback: URL, expectedState: String) throws -> String {
            try oauthCallbackCode(callback: callback.absoluteString, state: expectedState)
        }

        /// One sign-in attempt shared by a host-managed browser and its callback handler.
        public struct Authorization: Sendable {
            private let pending: PendingOAuth
            public let url: URL
            public let state: String

            public init(config: Config) throws {
                pending = try PendingOAuth(config: config)
                url = try OAuth.url(pending.authorizationUrl())
                state = pending.state()
            }

            /// Validate and exchange the callback using this attempt's verifier.
            public func finish(_ callback: URL, session: URLSession = .shared) async throws -> Tokens {
                try await OAuth.perform(session) { try await pending.finish(callback: callback.absoluteString, operation: $0) }
            }
        }

        /// Suspend across the host's browser interaction before validating and exchanging the callback.
        public static func authorize(config: Config, session: URLSession, present: (URL) async throws -> URL) async throws -> Tokens {
            let authorization = try Authorization(config: config)
            let callback = try await present(authorization.url)
            return try await authorization.finish(callback, session: session)
        }

        /// Exchange a validated code with its original verifier.
        public static func exchangeCode(code: String, codeVerifier: String, config: Config, session: URLSession) async throws -> Tokens {
            try await perform(session) { try await oauthExchange(config: config, code: code, verifier: codeVerifier, operation: $0) }
        }

        /// Request fresh tokens from the configured endpoint.
        public static func refresh(refreshToken: String, config: Config, session: URLSession) async throws -> Tokens {
            try await perform(session) { try await oauthRefresh(config: config, refreshToken: refreshToken, operation: $0) }
        }

        /// Refresh a stored credential, including a rotated refresh token when supplied.
        public static func refreshCredential(endpoint: URL, clientID: String, refreshToken: String, extraParameters: [String: String] = [:], session: URLSession = .shared) async throws -> RefreshedOAuthCredential {
            let config = OAuthRefreshConfig(tokenEndpoint: endpoint.absoluteString, clientId: clientID, extraParams: extraParameters)
            return try await perform(session) { try await oauthRefreshCredential(config: config, refreshToken: refreshToken, operation: $0) }
        }

        /// Revoke a refresh token at the provider's revocation endpoint.
        public static func revoke(refreshToken: String, endpoint: URL, clientID: String, session: URLSession = .shared) async throws {
            try await perform(session) { try await oauthRevokeRefreshToken(endpoint: endpoint.absoluteString, clientId: clientID, refreshToken: refreshToken, operation: $0) }
        }

        private static func url(_ value: String) throws -> URL {
            guard let url = URL(string: value) else { throw URLError(.badURL) }
            return url
        }

        private static func perform<T: Sendable>(_ session: URLSession, work: (HttpOperation) async throws -> T) async throws -> T {
            let operation = HttpOperation(transport: URLSessionHTTPTransport(session: session))
            return try await withCancellation(cancel: { operation.cancel() }) { try await work(operation) }
        }
    }
}
