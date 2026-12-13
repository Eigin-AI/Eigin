import EiginSDK

/// Supplies local wallet credentials while the SDK owns inference failover.
final class EiginRelayWalletAdapter: EiginSDK.Experimental.Inference.EiginRelayWalletSource {
    let manager: any CreditWalletManager

    init(manager: any CreditWalletManager) {
        self.manager = manager
    }

    func nextToken(excluded: [String]) throws -> String? {
        manager.wallets().first { $0.isSpendable && !excluded.contains($0.token) }?.token
    }

    func walletRejected(
        token: String,
        reason: EiginSDK.Experimental.Inference.EiginRelayWalletRejection
    ) throws {
        manager.walletRejected(token: token, reason: reason)
        Task { await manager.refreshBalances() }
    }
}
