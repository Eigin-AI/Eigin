import Foundation

/// Keychain-backed persistence for the credit-wallet collection.
/// Mutations of the shared keychain blob are serialized across store instances.
///
/// The whole collection is stored as a single JSON blob under
/// `KeychainService.creditWalletsKey` (the keychain holds only strings). This is an internal
/// helper of ``DefaultCreditWalletManager``, not a DI-registered service — it is constructed
/// from the injected `KeychainService` and unit-tested directly with a fake keychain.
struct CreditWalletStore: Sendable {
    private static let lock = NSLock()
    private let keychain: any KeychainService

    init(keychain: any KeychainService) {
        self.keychain = keychain
    }

    /// All stored wallets, in insertion order. Empty if none or if the blob is unreadable.
    func all() -> [CreditWallet] {
        Self.lock.withLock { read() }
    }

    private func read() -> [CreditWallet] {
        guard let json = keychain.read(key: keychain.creditWalletsKey),
              let data = json.data(using: .utf8),
              let wallets = try? JSONDecoder().decode([CreditWallet].self, from: data)
        else {
            return []
        }
        return wallets
    }

    /// Overwrite the entire collection.
    func replaceAll(_ wallets: [CreditWallet]) {
        Self.lock.withLock { write(wallets) }
    }

    func update(_ change: (inout [CreditWallet]) -> Void) {
        Self.lock.withLock {
            var wallets = read()
            change(&wallets)
            write(wallets)
        }
    }

    private func write(_ wallets: [CreditWallet]) {
        guard let data = try? JSONEncoder().encode(wallets),
              let json = String(data: data, encoding: .utf8)
        else {
            return
        }
        keychain.save(key: keychain.creditWalletsKey, value: json)
    }

    /// Insert a wallet, or update the existing one with the same token (dedupe by token).
    func upsert(_ wallet: CreditWallet) {
        update { wallets in
            if let index = wallets.firstIndex(where: { $0.token == wallet.token }) {
                wallets[index] = wallet
            } else {
                wallets.append(wallet)
            }
        }
    }

    /// Persist and verify the wallet before showing a successful acquisition.
    func persist(_ wallet: CreditWallet) throws {
        try Self.lock.withLock {
            var wallets = read()
            if let index = wallets.firstIndex(where: { $0.token == wallet.token }) {
                wallets[index] = wallet
            } else {
                wallets.append(wallet)
            }
            write(wallets)
            guard read().contains(wallet) else { throw CreditsError.persistenceFailed }
        }
    }

    /// Apply a remote response only if its starting snapshot is still current.
    func reconcile(
        _ wallet: CreditWallet,
        replacing expected: CreditWallet?
    ) throws -> CreditWallet {
        try Self.lock.withLock {
            var wallets = read()
            let current = wallets.first { $0.token == wallet.token }
            guard current == expected else {
                if let current { return current }
                throw CreditsError.persistenceFailed
            }
            if let index = wallets.firstIndex(where: { $0.token == wallet.token }) {
                wallets[index] = wallet
            } else {
                wallets.append(wallet)
            }
            write(wallets)
            guard read().contains(wallet) else { throw CreditsError.persistenceFailed }
            return wallet
        }
    }

    /// Remove the wallet with the given token, if present.
    func remove(token: String) {
        update { $0.removeAll { $0.token == token } }
    }
}
