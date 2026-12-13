import Foundation

/// A redeemed credit wallet held on device. A device may hold several — one per purchase —
/// and spends from whichever still has balance. Persisted in the Keychain via
/// ``CreditWalletStore``; the relay remains the source of truth for the live balance.
struct CreditWallet: Codable, Identifiable, Equatable, Sendable {
    /// Opaque bearer token (`eict_…`) returned by redeem. Stable for a given purchase.
    let token: String
    /// Last known whole-credit balance.
    var credits: Int
    var status: WalletStatus
    /// The IAP product this wallet was redeemed from, when known.
    var productID: String?
    /// When the local snapshot was last updated from the relay.
    var updatedAt: Date
    /// Missing on legacy, non-expiring wallets.
    var kind: String? = nil
    var expiresAt: Date? = nil
    /// Relay time relative to the device clock when refreshed.
    var serverTimeOffset: TimeInterval? = nil

    var id: String {
        token
    }

    /// Whether this wallet can currently be spent against.
    var isSpendable: Bool {
        guard status == .active, credits > 0 else { return false }
        if kind == "starter", expiresAt == nil { return false }
        guard let expiresAt else { return true }
        let now = Date()
        guard now >= updatedAt else { return false }
        return now.addingTimeInterval(serverTimeOffset ?? 0) < expiresAt
    }
}

/// Persisted spendability in the Keychain wallet snapshot.
enum WalletStatus: String, Codable, Sendable {
    case active, refunded, closed, expired

    init(_ status: SDKRelay.WalletStatus) {
        switch status {
        case .active: self = .active
        case .refunded: self = .refunded
        case .closed: self = .closed
        case .expired: self = .expired
        }
    }
}
