import EiginSDK
import Foundation

/// Authorization for connection checks outside generation. Generation resolves in the SDK.
enum ProviderCredentials {
    static func apiToken(
        baseURL: String,
        providerID: UUID,
        sessions: ProviderSessions
    ) async throws -> String {
        if ProviderPreset.isLocal(baseURL) || ProviderPreset.isRelay(baseURL) { return "" }
        let kind: EiginSDK.Host.Credential = if ProviderPreset
            .isChatGPTSubscription(baseURL) { .chatGpt }
        else if ProviderPreset.isInfercomSignIn(baseURL) { .infercom }
        else { .apiKey }
        return try await sessions.value.token(id: providerID.uuidString, kind: kind)
    }
}

/// Runs blocking Keychain writes away from the UI actor.
enum ProviderKey {
    static func save(_ value: String, id: UUID, sessions: ProviderSessions) async throws {
        try await sessions.value.saveApiKey(id: id.uuidString, value: value)
    }

    static func remove(id: UUID, sessions: ProviderSessions) async throws {
        try await sessions.value.disconnect(id: id.uuidString)
    }
}
