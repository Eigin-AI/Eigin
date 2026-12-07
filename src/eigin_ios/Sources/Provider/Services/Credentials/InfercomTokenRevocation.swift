import EiginSDK
import Foundation

/// Revokes the Infercom login refresh token before the host drops its stored credentials.
enum InfercomTokenRevocation {
    static func perform(refreshToken: String, urlSession: URLSession) async {
        try? await EiginSDK.Experimental.OAuth.revoke(
            refreshToken: refreshToken,
            endpoint: InfercomSignInConstants.revocationEndpoint,
            clientID: InfercomSignInConstants.clientID,
            session: urlSession
        )
    }
}
