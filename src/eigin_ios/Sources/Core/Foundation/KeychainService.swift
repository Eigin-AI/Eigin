import EiginSDK
import Foundation
import Security

/// Secure key-value storage for sensitive data such as API tokens.
protocol KeychainService: Sendable {
    /// Stores a value in the keychain, replacing any existing entry for the same key.
    func save(key: String, value: String)
    /// Retrieves a previously stored value, or `nil` if no entry exists.
    func read(key: String) -> String?
    /// Removes the entry for the given key, if it exists.
    func delete(key: String)
    /// Returns the canonical keychain key for a provider credential: the
    /// provider's API token (suffix `nil`) or a named field of a refreshable
    /// credential (e.g. suffix `access_token`).
    func providerKey(for providerID: UUID, suffix: String?) -> String
    /// Returns the canonical keychain key for an MCP server credential.
    func mcpKey(for serverID: UUID, suffix: String) -> String
    /// Returns the canonical keychain key for an integration credential.
    func integrationKey(for integrationID: UUID, suffix: String) -> String
    /// The keychain key under which the credit-wallet collection is stored as a JSON blob.
    var creditWalletsKey: String { get }
}

extension KeychainService {
    /// The provider's static API-token key.
    func providerKey(for providerID: UUID) -> String {
        providerKey(for: providerID, suffix: nil)
    }
}

/// Implementation of ``KeychainService`` backed by the iOS Keychain (Security framework).
struct DefaultKeychainService: KeychainService {
    private let serviceKey: String

    init(serviceKey: String) {
        self.serviceKey = serviceKey
    }

    func save(key: String, value: String) {
        try? write(key: key, value: value)
    }

    func read(key: String) -> String? {
        try? checkedRead(key: key)
    }

    func delete(key: String) {
        try? remove(key: key)
    }

    private func query(_ key: String) -> [String: Any] {
        [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: serviceKey,
            kSecAttrAccount as String: key,
        ]
    }

    func write(key: String, value: String) throws {
        let match = query(key)
        let attributes = [kSecValueData as String: Data(value.utf8)]
        var status = SecItemUpdate(match as CFDictionary, attributes as CFDictionary)
        if status == errSecItemNotFound {
            var item = match
            item[kSecValueData as String] = Data(value.utf8)
            item[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
            status = SecItemAdd(item as CFDictionary, nil)
        }
        guard status == errSecSuccess else { throw EiginSDK.Host.StorageFailure.Unavailable }
    }

    func checkedRead(key: String) throws -> String? {
        var match = query(key)
        match[kSecReturnData as String] = true
        match[kSecMatchLimit as String] = kSecMatchLimitOne
        var result: AnyObject?
        let status = SecItemCopyMatching(match as CFDictionary, &result)
        if status == errSecItemNotFound { return nil }
        guard status == errSecSuccess, let data = result as? Data, let value = String(
            data: data,
            encoding: .utf8
        ) else { throw EiginSDK.Host.StorageFailure.Unavailable }
        return value
    }

    func remove(key: String) throws {
        let status = SecItemDelete(query(key) as CFDictionary)
        guard status == errSecSuccess || status == errSecItemNotFound
        else { throw EiginSDK.Host.StorageFailure.Unavailable }
    }

    func providerKey(for providerID: UUID, suffix: String?) -> String {
        EiginSDK.Host.account(serviceKey, .provider, providerID, suffix)
    }

    func mcpKey(for serverID: UUID, suffix: String) -> String {
        EiginSDK.Host.account(serviceKey, .mcp, serverID, suffix)
    }

    func integrationKey(for integrationID: UUID, suffix: String) -> String {
        EiginSDK.Host.account(serviceKey, .integration, integrationID, suffix)
    }

    var creditWalletsKey: String {
        EiginSDK.Host.wallets(serviceKey)
    }
}

/// Propagates Keychain errors to the SDK, including protected data being locked.
final class KeychainSecrets: EiginSDK.Host.Secrets {
    let keychain: DefaultKeychainService
    init(keychain: DefaultKeychainService) {
        self.keychain = keychain
    }

    func read(key: String) throws -> String? {
        try keychain.checkedRead(key: key)
    }

    func write(key: String, value: String) throws {
        try keychain.write(key: key, value: value)
    }

    func remove(key: String) throws {
        try keychain.remove(key: key)
    }
}
