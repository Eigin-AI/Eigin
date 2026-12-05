import Foundation

/// Manages the device's credit wallets: which one to spend, recording exhaustion,
/// eviction of dead wallets, and refreshing balances from the relay.
///
/// Balance handling is lazy: the redeem response seeds the balance, `markExhausted` corrects it
/// on a 402, and `refreshBalances` reconciles on demand.
protocol CreditWalletManager: Sendable {
    /// All wallets currently held on device.
    func wallets() -> [CreditWallet]
    /// Add or update a wallet (dedupe by token).
    func add(_ wallet: CreditWallet)
    /// The first wallet with spendable balance, if any.
    func spendableWallet() -> CreditWallet?
    /// Drop refunded, closed, and zero-balance wallets.
    func evictEmpty()
    /// Reconcile every wallet's balance against the relay, dropping unknown tokens.
    func refreshBalances() async
    /// Records a rejected wallet and evicts it from the spendable collection.
    func markExhausted(token: String)
}

/// Default `CreditWalletManager` backed by a `CreditWalletStore` and the relay.
struct DefaultCreditWalletManager: CreditWalletManager {
    private let relayClient: any RelayClient
    private let store: CreditWalletStore

    init(relayClient: any RelayClient, keychain: any KeychainService) {
        self.relayClient = relayClient
        store = CreditWalletStore(keychain: keychain)
    }

    func wallets() -> [CreditWallet] {
        store.all()
    }

    func add(_ wallet: CreditWallet) {
        store.upsert(wallet)
    }

    func spendableWallet() -> CreditWallet? {
        store.all().first { $0.isSpendable }
    }

    func evictEmpty() {
        store.update { $0.removeAll { !$0.isSpendable } }
    }

    func refreshBalances() async {
        let snapshot = store.all()
        var updated: [String: CreditWallet] = [:]
        for var wallet in snapshot {
            do {
                let balance = try await relayClient.balance(token: wallet.token)
                wallet.credits = Int(balance.credits)
                wallet.status = WalletStatus(balance.status)
                wallet.updatedAt = Date()
                updated[wallet.token] = wallet
            } catch let error as RelayClientError {
                // An unknown/expired token is dropped; transient failures keep the snapshot.
                if case .authentication = error { continue }
                updated[wallet.token] = wallet
            } catch {
                updated[wallet.token] = wallet
            }
        }
        store.update { current in
            current = current.compactMap { wallet in
                // An in-flight redemption or exhaustion supersedes the older balance request.
                guard snapshot.contains(wallet) else { return wallet }
                guard let result = updated[wallet.token], result.isSpendable else { return nil }
                return result
            }
        }
    }

    func markExhausted(token: String) {
        store.update { wallets in wallets.removeAll { $0.token == token || !$0.isSpendable } }
    }
}
