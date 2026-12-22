import EiginSDK
import Foundation

/// Storage contract shared by every refreshable provider credential used by
/// the inference path: hand out a valid access token, clear on sign-out.
/// Credentials differ per provider (ChatGPT's carries an ID token and issued
/// client ID; Infercom's is the exchanged API token), so the save path and
/// the credential-specific reads are typed sub-protocols
/// (``ChatGPTCredentialStoring`` / ``InfercomCredentialStoring``), not members
/// here — the stores never meet except through this contract.
protocol ProviderCredentialStoring: Sendable {
    /// A valid access token for this provider, refreshing first when needed.
    /// `nil` when nothing is stored or the refresh failed — terminal refresh
    /// failures clear the store, which is the durable "sign in again" signal.
    func validAccessToken(providerID: UUID) async -> String?
    /// Clears all stored credential data for the provider.
    func clear(providerID: UUID) async throws
}

/// The ChatGPT-specific members: SIWC saves a validated ID token and issues
/// per-install identifiers the sign-in flow reads back.
protocol ChatGPTCredentialStoring: ProviderCredentialStoring {
    func save(_ credential: ChatGPTCredential, providerID: UUID) async throws
    func clientID(providerID: UUID) async -> String?
    func idToken(providerID: UUID) async -> String?
    /// The stable per-install host ID sent as `ext_agent_host_id`.
    func hostID() async -> String?
}

/// The Infercom-specific members: save the exchanged credential, and revoke
/// the refresh token server-side on sign-out (no logout endpoint exists).
protocol InfercomCredentialStoring: ProviderCredentialStoring {
    func save(_ credential: InfercomCredential, providerID: UUID) async throws
    /// Clears locally and returns the outstanding best-effort remote revocation.
    @discardableResult func revokeAndClear(providerID: UUID) async throws -> Task<Void, Never>?
}

/// Interactive login and installation identity remain on iOS.
actor DefaultChatGPTCredentialStore: ChatGPTCredentialStoring {
    let hostIDKey: String
    private let keychain: any KeychainService
    private let sessions: ProviderSessions

    init(keychain: any KeychainService, serviceKey: String, sessions: ProviderSessions) {
        self.keychain = keychain
        self.sessions = sessions
        hostIDKey = EiginSDK.Host.chatGPTInstallation(serviceKey)
    }

    func validAccessToken(providerID: UUID) async -> String? {
        try? await sessions.value.token(id: providerID.uuidString, kind: .chatGpt)
    }

    func save(_ credential: ChatGPTCredential, providerID: UUID) async throws {
        try await sessions.value.saveLogin(
            id: providerID.uuidString,
            login: .init(
                kind: .chatGpt,
                accessToken: credential.accessToken,
                refreshToken: credential.refreshToken,
                expiresAt: credential.expiry.timeIntervalSince1970,
                clientId: credential.clientID,
                idToken: credential.idToken,
                scope: credential.scopes.joined(separator: " ")
            )
        )
    }

    func clear(providerID: UUID) async throws {
        try await sessions.value.disconnect(id: providerID.uuidString)
    }

    func clientID(providerID: UUID) -> String? {
        read(providerID, .clientId)
    }

    func idToken(providerID: UUID) -> String? {
        read(providerID, .idToken)
    }

    func hostID() -> String? {
        if let stored = keychain.read(key: hostIDKey) {
            // iOS emits uppercase UUIDs; RFC 9562 §5.4 (cited by SIWC) is
            // lowercase, and OpenAI refuses to finalize a grant to a
            // non-conforming host ID. Normalize in place once.
            let normalized = stored.lowercased()
            if normalized != stored {
                keychain.save(key: hostIDKey, value: normalized)
            }
            return normalized
        }
        let created = "urn:uuid:\(UUID().uuidString.lowercased())"
        keychain.save(key: hostIDKey, value: created)
        return created
    }

    private func read(_ providerID: UUID, _ field: EiginSDK.Host.Field) -> String? {
        keychain.read(key: keychain.providerKey(
            for: providerID,
            suffix: EiginSDK.Host.suffix(field)
        ))
    }
}
