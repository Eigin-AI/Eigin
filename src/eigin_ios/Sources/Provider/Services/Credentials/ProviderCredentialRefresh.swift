import EiginSDK
import Foundation

/// Maps SDK token rotation and grant rejection into the credential store's lifecycle.
enum ProviderCredentialRefresh {
    static func perform(
        endpoint: URL,
        clientID: String,
        refreshToken: String,
        extraParameters: [String: String] = [:],
        urlSession: URLSession
    ) async throws -> RefreshedCredentialTokens {
        do {
            let result = try await EiginSDK.Experimental.OAuth.refreshCredential(
                endpoint: endpoint,
                clientID: clientID,
                refreshToken: refreshToken,
                extraParameters: extraParameters,
                session: urlSession
            )
            return RefreshedCredentialTokens(
                accessToken: result.accessToken,
                refreshToken: result.refreshToken,
                expiresIn: result.expiresIn,
                scope: result.scope
            )
        } catch EiginSDK.Experimental.OAuth.Failure.RejectedGrant(let status) {
            throw CredentialRefreshError.terminal("Grant rejected (HTTP \(status))")
        } catch let error as EiginSDK.Experimental.OAuth.Failure {
            throw CredentialRefreshError.transient(EiginSDK.Experimental.OAuth.message(for: error))
        }
    }
}
