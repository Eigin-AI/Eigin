import Foundation

extension CreditWallet {
    /// Build a snapshot retaining server expiry and clock offset.
    init(response: RedeemResponse, productID: String? = nil, now: Date = Date()) {
        self.init(
            token: response.token,
            credits: Int(response.credits),
            status: WalletStatus(response.status),
            productID: productID,
            updatedAt: now
        )
        kind = response.kind
        expiresAt = response.expiresAt
        serverTimeOffset = response.serverTime.map { $0.timeIntervalSince(now) }
    }

    /// Reconcile metadata without turning a starter wallet into a legacy wallet.
    mutating func refresh(_ response: BalanceResponse, now: Date = Date()) {
        credits = Int(response.credits)
        status = WalletStatus(response.status)
        kind = response.kind ?? kind
        if let expiry = response.expiresAt { expiresAt = expiry }
        serverTimeOffset = response.serverTime
            .map { $0.timeIntervalSince(now) } ?? serverTimeOffset
        updatedAt = now
    }

    var remainingStarterDays: Int {
        guard let expiresAt else { return 0 }
        return max(
            0,
            Int(ceil(expiresAt
                    .timeIntervalSince(Date().addingTimeInterval(serverTimeOffset ?? 0)) / 86400))
        )
    }
}
