import EiginSDK
import Foundation

// MARK: - Protocol

/// Handles an OAuth PKCE flow, returning an API key on success.
protocol ProviderAPIKeySignIn: Sendable {
    /// Launches the full OAuth PKCE flow and returns the resulting API key.
    func authenticate() async throws -> String
}

// MARK: - Implementation

struct DefaultProviderAPIKeySignIn: ProviderAPIKeySignIn {
    private let authorizationURL: URL
    private let tokenExchangeURL: URL
    private let urlSession: URLSession

    private static let callbackURL = "https://auth.eigin.ai/callback/"

    init(authorizationURL: URL, tokenExchangeURL: URL, urlSession: URLSession = .shared) {
        self.authorizationURL = authorizationURL
        self.tokenExchangeURL = tokenExchangeURL
        self.urlSession = urlSession
    }

    /// Convenience initializer that reads OAuth URLs from a provider preset.
    init(preset: ProviderPreset, urlSession: URLSession = .shared) {
        self.init(
            authorizationURL: URL(string: preset.oAuthAuthorizationURL!)!,
            tokenExchangeURL: URL(string: preset.oAuthTokenExchangeURL!)!,
            urlSession: urlSession
        )
    }

    func authenticate() async throws -> String {
        // Generate PKCE pair
        let codeVerifier = try EiginSDK.Experimental.OAuth.generateCodeVerifier()
        let codeChallenge = EiginSDK.Experimental.OAuth.generateCodeChallenge(from: codeVerifier)
        let state = try EiginSDK.Experimental.OAuth.generateState()

        // Build authorization URL
        let authURL = buildAuthorizationURL(codeChallenge: codeChallenge, state: state)

        // Present browser — 42futures.com/eigin/callback redirects to eigin://oauth/callback
        // which ASWebAuthenticationSession intercepts.
        let callbackURL: URL
        do {
            callbackURL = try await OAuthBrowserSession.presentAuthSession(url: authURL)
        } catch OAuthBrowserSession.AuthSessionError.userCancelled {
            throw ProviderAPIKeySignInError.userCancelled
        } catch let error as OAuthBrowserSession.AuthSessionError {
            throw ProviderAPIKeySignInError.authorizationFailed(error.localizedDescription)
        }

        return try await handleCallback(
            callbackURL,
            codeVerifier: codeVerifier,
            expectedState: state
        )
    }

    // MARK: - Internal for Testing

    /// Parses and validates the OAuth callback, then exchanges the code for an API key.
    func handleCallback(
        _ url: URL,
        codeVerifier: String,
        expectedState: String
    ) async throws -> String {
        let code: String
        do {
            code = try EiginSDK.Experimental.OAuth.validateCallback(
                url,
                expectedState: expectedState
            )
        } catch EiginSDK.Experimental.OAuth.Failure.Authorization(let reason) {
            throw ProviderAPIKeySignInError.authorizationFailed(reason)
        }

        return try await exchangeCodeForKey(code: code, codeVerifier: codeVerifier)
    }

    // MARK: - Private

    private func buildAuthorizationURL(codeChallenge: String, state: String) -> URL {
        var components = URLComponents(url: authorizationURL, resolvingAgainstBaseURL: false)!
        components.queryItems = [
            URLQueryItem(name: "callback_url", value: Self.callbackURL),
            URLQueryItem(name: "code_challenge", value: codeChallenge),
            URLQueryItem(name: "code_challenge_method", value: "S256"),
            URLQueryItem(name: "state", value: state),
        ]
        guard let url = components.url else {
            fatalError("Failed to build authorization URL from valid components")
        }
        return url
    }

    private func exchangeCodeForKey(code: String, codeVerifier: String) async throws -> String {
        var request = URLRequest(url: tokenExchangeURL)
        request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")

        let body: [String: String] = [
            "code": code,
            "code_verifier": codeVerifier,
            "code_challenge_method": "S256",
        ]
        request.httpBody = try JSONEncoder().encode(body)

        let (data, response) = try await urlSession.data(for: request)
        guard let httpResponse = response as? HTTPURLResponse,
              (200 ... 299).contains(httpResponse.statusCode)
        else {
            throw ProviderAPIKeySignInError.keyExchangeFailed("Server returned an error")
        }

        let decoded = try JSONDecoder().decode(KeyResponse.self, from: data)
        return decoded.key
    }
}

// MARK: - Response Type

private struct KeyResponse: Decodable {
    let key: String
}

// MARK: - Errors

enum ProviderAPIKeySignInError: LocalizedError, Equatable {
    case userCancelled
    case authorizationFailed(String)
    case keyExchangeFailed(String)

    var errorDescription: String? {
        switch self {
        case .userCancelled:
            Localized.Errors.Authentication.cancelled
        case .authorizationFailed(let message):
            String(format: Localized.Errors.Authorization.failedWithReason(message), message)
        case .keyExchangeFailed(let message):
            String(format: Localized.Errors.Provider.apiKeyRetrievalFailed(message), message)
        }
    }
}
