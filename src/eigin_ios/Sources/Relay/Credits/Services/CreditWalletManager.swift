import EiginSDK
import Foundation

/// Selects spendable wallets and reconciles snapshots with the relay.
protocol CreditWalletManager: Sendable {
    func wallets() -> [CreditWallet]
    func add(_ wallet: CreditWallet)
    /// Save a recovered wallet before reporting success.
    func persist(_ wallet: CreditWallet) throws
    /// Ignore stale responses if a newer operation already changed this wallet.
    func reconcile(_ wallet: CreditWallet, replacing expected: CreditWallet?) throws -> CreditWallet
    func spendableWallet() -> CreditWallet?
    func evictEmpty()
    func refreshBalances() async
    /// Record a known exhausted balance, retaining starter entitlement history.
    func markExhausted(token: String)
    /// Admission insufficiency does not prove that the balance is zero.
    func walletRejected(
        token: String,
        reason: EiginSDK.Experimental.Inference.EiginRelayWalletRejection
    )
}

struct DefaultCreditWalletManager: CreditWalletManager {
    private let relayClient: any RelayClient
    private let store: CreditWalletStore

    init(relayClient: any RelayClient, keychain: any KeychainService) {
        self.relayClient = relayClient
        store = CreditWalletStore(keychain: keychain)
    }

    func wallets() -> [CreditWallet] {
        store.all().enumerated().sorted { left, right in
            let a = left.element, b = right.element
            if (a.kind == "starter") != (b.kind == "starter") { return a.kind == "starter" }
            if a.kind == "starter", a.expiresAt != b.expiresAt {
                return (a.expiresAt ?? .distantPast) < (b.expiresAt ?? .distantPast)
            }
            return left.offset < right.offset
        }.map(\.element)
    }

    func add(_ wallet: CreditWallet) {
        store.upsert(wallet)
    }

    func persist(_ wallet: CreditWallet) throws {
        try store.persist(wallet)
    }

    func reconcile(
        _ wallet: CreditWallet,
        replacing expected: CreditWallet?
    ) throws -> CreditWallet {
        try store.reconcile(wallet, replacing: expected)
    }

    func spendableWallet() -> CreditWallet? {
        wallets().first { $0.isSpendable }
    }

    func evictEmpty() {
        store.update { $0.removeAll { !$0.isSpendable && $0.kind != "starter" } }
    }

    func refreshBalances() async {
        let snapshot = store.all()
        var updated: [String: CreditWallet] = [:]
        for var wallet in snapshot {
            do {
                try await wallet.refresh(relayClient.balance(token: wallet.token))
                updated[wallet.token] = wallet
            } catch let error as RelayClientError {
                if case .authentication = error {
                    if wallet.kind != "starter" { continue }
                    wallet.status = .closed
                }
                updated[wallet.token] = wallet
            } catch {
                updated[wallet.token] = wallet
            }
        }
        store.update { current in
            current = current.compactMap { wallet in
                // A concurrent redemption or rejection supersedes an older refresh.
                guard snapshot.contains(wallet) else { return wallet }
                guard let result = updated[wallet.token],
                      result.isSpendable || result.kind == "starter" else { return nil }
                return result
            }
        }
    }

    func walletRejected(
        token: String,
        reason: EiginSDK.Experimental.Inference.EiginRelayWalletRejection
    ) {
        store.update { wallets in
            guard let index = wallets.firstIndex(where: { $0.token == token }) else { return }
            switch reason {
            case .insufficientFunds: break
            case .expired: wallets[index].status = .expired
            case .inactive: wallets[index].status = .closed
            }
        }
    }

    func markExhausted(token: String) {
        store.update { wallets in
            if let index = wallets.firstIndex(where: { $0.token == token }),
               wallets[index].kind == "starter"
            {
                wallets[index].credits = 0
            }
            wallets.removeAll { ($0.token == token || !$0.isSpendable) && $0.kind != "starter" }
        }
    }
}
