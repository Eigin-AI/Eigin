#if DEBUG || EIGIN_DEV
import Foundation

/// In-memory `ProviderCredentialStoring` for tests: returns a canned access
/// token and records the credentials saved through it.
final class StubChatGPTCredentialStore: ChatGPTCredentialStoring, @unchecked Sendable {
    private let lock = NSLock()
    /// Token handed out by `validAccessToken`; `nil` simulates an unusable
    /// credential (cleared, failed refresh, or never signed in).
    var stubbedToken: String? = "stub-access-token"
    private var savedCredentials: [UUID: ChatGPTCredential] = [:]

    func validAccessToken(providerID _: UUID) async -> String? {
        lock.withLock { stubbedToken }
    }

    func save(_ credential: ChatGPTCredential, providerID: UUID) async {
        lock.withLock { savedCredentials[providerID] = credential }
    }

    func clear(providerID: UUID) async {
        lock.withLock { savedCredentials[providerID] = nil }
    }

    func clientID(providerID: UUID) async -> String? {
        lock.withLock { savedCredentials[providerID]?.clientID }
    }

    func idToken(providerID: UUID) async -> String? {
        lock.withLock { savedCredentials[providerID]?.idToken }
    }

    func hostID() async -> String? {
        "urn:uuid:stub"
    }
}

final class StubInfercomCredentialStore: InfercomCredentialStoring, @unchecked Sendable {
    private let lock = NSLock()
    var stubbedToken: String? = "stub-infercom-token"
    private var savedCredentials: [UUID: InfercomCredential] = [:]
    private var cleared: Set<UUID> = []
    private var revoked: Set<UUID> = []

    func validAccessToken(providerID _: UUID) async -> String? {
        lock.withLock { stubbedToken }
    }

    func save(_ credential: InfercomCredential, providerID: UUID) async {
        lock.withLock { savedCredentials[providerID] = credential }
    }

    func clear(providerID: UUID) async {
        lock.withLock {
            savedCredentials[providerID] = nil
            cleared.insert(providerID)
        }
    }

    func revokeAndClear(providerID: UUID) async -> Task<Void, Never>? {
        await clear(providerID: providerID)
        lock.withLock { revoked.insert(providerID) }
        return nil
    }

    func savedCredential(providerID: UUID) -> InfercomCredential? {
        lock.withLock { savedCredentials[providerID] }
    }

    var revokedProviderIDs: Set<UUID> {
        lock.withLock { revoked }
    }
}
#endif
