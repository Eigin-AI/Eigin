import Foundation

/// Refreshes the ChatGPT credential for the registered client and resource.
enum ChatGPTTokenRefresh {
    static func perform(
        refreshToken: String,
        clientID: String?,
        urlSession: URLSession
    ) async throws -> RefreshedCredentialTokens {
        try await ProviderCredentialRefresh.perform(
            endpoint: ChatGPTSignInConstants.tokenURL,
            clientID: clientID ?? ChatGPTSignInConstants.registrationClientID,
            refreshToken: refreshToken,
            extraParameters: ["resource": ChatGPTSignInConstants.resource],
            urlSession: urlSession
        )
    }
}
