import Factory
import SwiftUI

/// Drives the Eigin credits screen: the summed balance and the purchasable catalog.
///
/// The relay client, ``CreditsService``, and ``CreditWalletManager`` do no caching or request
/// deduplication, so this model owns it. The catalog loads once per screen lifetime and the balance
/// refreshes only on entry, on deliberate pull-to-refresh, or foregrounding. A redemption already
/// carries the current wallet balance.
@Observable @MainActor
final class EiginCreditsModel {
    private let creditsService: any CreditsService
    private let walletManager: any CreditWalletManager

    /// Summed balance across wallets. Local-first: seeded immediately from the locally persisted
    /// wallets on init, then reconciled against the relay on refresh.
    private(set) var totalCredits = 0
    private(set) var purchasedCredits = 0
    private(set) var starterWallets: [CreditWallet] = []
    private(set) var restoredStarterOffer: StarterCreditOffer?
    private(set) var acquiredWallet: CreditWallet?
    private(set) var hasUsableCredits = false

    @discardableResult
    func checkSpendability() -> Bool {
        hasUsableCredits = walletManager.spendableWallet() != nil
        if let pendingWallets = approval.wallets,
           walletManager.wallets()
           .contains(where: { $0.isSpendable && !pendingWallets.contains($0.token) })
        {
            approval.wallets = nil
        }
        return hasUsableCredits
    }

    private(set) var products: [PurchasableCredit] = []
    private(set) var hasLoadedProducts = false
    private(set) var isRefreshing = false
    private let approval: RelayPurchaseApproval
    var awaitingApproval: Bool {
        approval.wallets != nil
    }

    private(set) var purchasingID: String?
    private(set) var isRestoring = false
    var error: String?

    var isPurchasing: Bool {
        purchasingID != nil
    }

    init(
        creditsService: any CreditsService = Container.shared.creditsService(),
        walletManager: any CreditWalletManager = Container.shared.creditWalletManager(),
        approval: RelayPurchaseApproval = Container.shared.relayPurchaseApproval()
    ) {
        self.approval = approval
        self.creditsService = creditsService
        self.walletManager = walletManager
        // Show the last-known balance instantly; the network refresh on entry corrects it.
        totalCredits = cachedBalance()
        checkSpendability()
    }

    /// Called once when the screen appears: refresh the balance and load the catalog.
    func onAppear() async {
        await refresh()
        await loadProductsIfNeeded()
    }

    /// Reconcile every wallet against the relay and sum the result. Guarded so rapid re-entry or a
    /// pull-to-refresh mid-flight can't stack requests.
    func refresh() async {
        guard !isRefreshing else { return }
        isRefreshing = true
        defer { isRefreshing = false }
        await walletManager.refreshBalances()
        totalCredits = cachedBalance()
        checkSpendability()
    }

    /// Sum of the locally persisted wallet balances — the last value reconciled from the relay.
    private func cachedBalance() -> Int {
        let usable = walletManager.wallets().filter(\.isSpendable)
        starterWallets = usable.filter { $0.kind == "starter" }
        purchasedCredits = usable.filter { $0.kind != "starter" }.reduce(0) { $0 + $1.credits }
        return purchasedCredits + starterWallets.reduce(0) { $0 + $1.credits }
    }

    /// Load the purchasable catalog the first time only — it changes rarely.
    func loadProductsIfNeeded() async {
        guard !hasLoadedProducts else { return }
        await loadProducts()
    }

    private func loadProducts() async {
        error = nil
        do {
            products = try await creditsService.availableProducts()
            hasLoadedProducts = true
        } catch {
            self.error = Self.userMessage(
                for: error,
                fallback: Localized.Provider.Eigin.purchaseRetry
            )
        }
    }

    /// Restore past purchases and refresh the balance. Returns `true` when wallets were restored
    /// without
    /// hitting the sandbox limit. Otherwise the sheet stays open to explain the outcome.
    func restorePurchases(acceptStarterOffer: Bool = false) async -> Bool {
        guard !isRestoring, !isPurchasing else { return false }
        isRestoring = true
        restoredStarterOffer = nil
        acquiredWallet = nil
        error = nil
        defer { isRestoring = false }
        do {
            let restoration = try await creditsService.restorePurchases()
            await refresh()
            acquiredWallet = restoration.wallets.first(where: \.isSpendable)
            if acceptStarterOffer, let availability = restoration.starter,
               case .available(let offer) = availability
            {
                restoredStarterOffer = offer
                return true
            }
            if let failure = restoration.failure { throw failure }
            guard !restoration.wallets.isEmpty else {
                error = Localized.Provider.Eigin.nothingToRestore
                return false
            }
            return true
        } catch {
            // A partial restore may already have persisted spendable wallets.
            totalCredits = cachedBalance()
            checkSpendability()
            // No purchase is in flight on this path, so the pending-recovery copy would
            // claim something untrue; a neutral retry line is the honest fallback.
            self.error = Self.userMessage(
                for: error,
                fallback: Localized.Provider.Eigin.purchaseRetry
            )
            return false
        }
    }

    /// Buy a product and read the redeemed balance. Returns `true` on success so the caller can
    /// dismiss.
    /// Guarded so only one operation runs at a time — a purchase and a restore must not interleave.
    func purchase(_ productID: String, onlyIfNeeded: Bool = false) async -> Bool {
        if onlyIfNeeded, checkSpendability() { return true }
        guard purchasingID == nil, !isRestoring, !awaitingApproval else { return false }
        let previousWallets = Set(walletManager.wallets().map(\.token))
        restoredStarterOffer = nil
        acquiredWallet = nil
        purchasingID = productID
        error = nil
        defer { purchasingID = nil }
        do {
            acquiredWallet = try await creditsService.purchaseCredits(productID: productID)
            totalCredits = cachedBalance()
            checkSpendability()
            return true
        } catch CreditsError.purchasePending {
            approval.wallets = previousWallets
            return false
        } catch CreditsError.purchaseCancelled {
            // Expected user outcomes, not failures worth surfacing.
            return false
        } catch {
            self.error = Self.userMessage(for: error)
            return false
        }
    }

    /// Plain, calm copy per failure class. A config problem must not read like the user's
    /// connection failure, and an interrupted purchase must not read as lost money:
    /// unfinished transactions are redeemed automatically at the next launch. Call sites
    /// without a purchase in flight pick their own neutral fallback.
    private static func userMessage(
        for error: Error,
        fallback: String = Localized.Provider.Eigin.purchasePendingRecovery
    ) -> String {
        switch error {
        case CreditsError.productNotFound:
            Localized.Provider.Eigin.purchaseUnavailable
        case CreditsError.purchaseVerificationFailed, RelayClientError.proofVerificationFailed:
            Localized.Provider.Eigin.purchaseVerification
        case RelayClientError.sandboxBudgetExhausted:
            Localized.Provider.Eigin.purchaseSandboxLimit
        case RelayClientError.serviceUnavailable:
            Localized.Provider.Eigin.purchaseOutage
        case RelayClientError.network:
            Localized.Provider.Eigin.purchaseNetwork
        default:
            fallback
        }
    }
}

/// Shared while StoreKit approval is pending, including across screen navigation.
@MainActor @Observable final class RelayPurchaseApproval {
    var wallets: Set<String>?
}
