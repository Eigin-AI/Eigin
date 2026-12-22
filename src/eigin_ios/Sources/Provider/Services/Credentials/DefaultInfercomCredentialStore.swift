import EiginSDK
import Foundation

/// Revokes the remote grant only after local access has ended.
actor DefaultInfercomCredentialStore: InfercomCredentialStoring {
    private let sessions: ProviderSessions
    private let urlSession: URLSession

    init(sessions: ProviderSessions, urlSession: URLSession = .shared) {
        self.sessions = sessions
        self.urlSession = urlSession
    }

    func validAccessToken(providerID: UUID) async -> String? {
        try? await sessions.value.token(
            id: providerID.uuidString,
            kind: .infercom
        )
    }

    func save(_ credential: InfercomCredential, providerID: UUID) async throws {
        try await sessions.value.saveLogin(
            id: providerID.uuidString,
            login: .init(
                kind: .infercom,
                accessToken: credential.apiToken,
                refreshToken: credential.refreshToken,
                expiresAt: credential.expiry.timeIntervalSince1970,
                clientId: nil,
                idToken: nil,
                scope: nil
            )
        )
    }

    func clear(providerID: UUID) async throws {
        try await sessions.value.disconnect(id: providerID.uuidString)
    }

    @discardableResult
    func revokeAndClear(providerID: UUID) async throws -> Task<Void, Never>? {
        guard let token = try await sessions.value.disconnectInfercom(id: providerID.uuidString)
        else { return nil }
        return Task { [urlSession] in
            await InfercomTokenRevocation.perform(refreshToken: token, urlSession: urlSession)
        }
    }
}
