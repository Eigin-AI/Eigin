@testable import Eigin
import Foundation
import Testing

@MainActor @Suite("Onboarding credit eligibility")
struct EiginCreditsModelTests {
    @Test func resumeRequiresNamePriorityAndSpendableCredits() {
        #expect(OnboardingStep(rawValue: "inference") == nil)
        #expect(OnboardingStep.relayProfile.resumed(
            name: "Alex",
            hasPriority: true,
            canUseRelay: false
        ) == .relaySetup)
        #expect(OnboardingStep.conversation.resumed(
            name: "Alex",
            hasPriority: true,
            canUseRelay: true
        ) == .conversation)
        #expect(OnboardingStep.conversation.resumed(
            name: " ",
            hasPriority: false,
            canUseRelay: true
        ) == .name)
        #expect(OnboardingStep.conversation.resumed(
            name: "Alex",
            hasPriority: false,
            canUseRelay: true
        ) == .priority)
    }

    @Test func positiveBalanceDoesNotImplySpendability() {
        let wallets = DefaultCreditWalletManager(
            relayClient: FakeRelayClient(),
            keychain: FakeKeychainService()
        )
        let wallet = CreditWallet(
            token: "refunded",
            credits: 20,
            status: .refunded,
            productID: nil,
            updatedAt: .now
        )
        wallets.add(wallet)
        let model = EiginCreditsModel(walletManager: wallets)
        #expect(model.totalCredits == 0)
        #expect(!model.hasUsableCredits)
        wallets.add(CreditWallet(
            token: "active",
            credits: 10,
            status: .active,
            productID: nil,
            updatedAt: .now
        ))
        #expect(model.checkSpendability())
        wallets.markExhausted(token: "active")
        #expect(!model.checkSpendability())
    }

    @Test func setupBuysOnceAndTopUpsRemainAvailable() async {
        let relay = FakeRelayClient()
        relay.redeemHandler = { _, proof in RedeemResponse(
            token: proof,
            credits: 500,
            status: .active, kind: nil, expiresAt: nil, serverTime: nil
        ) }
        let store = FakeStoreKitPurchaseService()
        store.purchaseProofs = ["first", "second"]
        let wallets = DefaultCreditWalletManager(
            relayClient: relay,
            keychain: FakeKeychainService()
        )
        let model = EiginCreditsModel(
            creditsService: DefaultCreditsService(
                relayClient: relay,
                purchaseService: store,
                walletManager: wallets
            ),
            walletManager: wallets, approval: RelayPurchaseApproval()
        )
        #expect(await model.purchase("pack", onlyIfNeeded: true))
        #expect(model.hasUsableCredits && model.totalCredits == 500)
        #expect(await model.purchase("pack", onlyIfNeeded: true))
        #expect(store.finished == ["first"])
        #expect(await model.purchase("pack"))
        #expect(model.totalCredits == 1000 && store.finished == ["first", "second"])
    }

    @Test func sandboxLimitExplainsRejectedPurchaseAndPartialRestore() async {
        let relay = FakeRelayClient()
        let store = FakeStoreKitPurchaseService()
        store.purchaseProofs = ["new"]
        store.historical = ["new", "existing"]
        relay.redeemHandler = { _, proof in
            guard proof == "existing" else { throw RelayClientError.sandboxBudgetExhausted }
            return RedeemResponse(
                token: proof,
                credits: 500,
                status: .active,
                kind: nil,
                expiresAt: nil,
                serverTime: nil
            )
        }
        let wallets = DefaultCreditWalletManager(
            relayClient: relay,
            keychain: FakeKeychainService()
        )
        let service = DefaultCreditsService(
            relayClient: relay,
            purchaseService: store,
            walletManager: wallets
        )
        let model = EiginCreditsModel(
            creditsService: service,
            walletManager: wallets,
            approval: RelayPurchaseApproval()
        )

        #expect(await !model.purchase("pack"))
        #expect(model.error == Localized.Provider.Eigin.purchaseSandboxLimit)
        #expect(!model.awaitingApproval && store.finished.isEmpty && wallets.wallets().isEmpty)
        #expect(await !model.restorePurchases())
        #expect(model.error == Localized.Provider.Eigin.purchaseSandboxLimit)
        #expect(model.totalCredits == 500 && model.hasUsableCredits)

        store.unfinished = ["new"]
        relay.redeemHandler = { _, proof in RedeemResponse(
            token: proof,
            credits: 500,
            status: .active, kind: nil, expiresAt: nil, serverTime: nil
        ) }
        await service.startOutstandingRedemption()
        #expect(store.finished == ["new"])
        #expect(wallets.wallets().map(\.credits).reduce(0, +) == 1000)
    }

    @Test func pendingAndCancelledPurchasesNeverUnlockSetup() async {
        let relay = FakeRelayClient()
        let store = FakeStoreKitPurchaseService()
        let wallets = DefaultCreditWalletManager(
            relayClient: relay,
            keychain: FakeKeychainService()
        )
        let service = DefaultCreditsService(
            relayClient: relay,
            purchaseService: store,
            walletManager: wallets
        )
        let approval = RelayPurchaseApproval()
        let model = EiginCreditsModel(
            creditsService: service,
            walletManager: wallets,
            approval: approval
        )
        store.purchaseErrors["pack"] = CreditsError.purchasePending
        #expect(await !model.purchase("pack"))
        #expect(model.awaitingApproval && model.error == nil)
        let anotherSession = EiginCreditsModel(
            creditsService: service,
            walletManager: wallets,
            approval: approval
        )
        store.purchaseErrors["pack"] = CreditsError.purchaseCancelled
        #expect(await !anotherSession.purchase("pack"))
        #expect(anotherSession.awaitingApproval)
        #expect(await !anotherSession.restorePurchases())
        #expect(await !model.purchase("pack"))
        #expect(!model.checkSpendability())
        #expect(await !model.restorePurchases())
        wallets.add(CreditWallet(
            token: "approved",
            credits: 500,
            status: .active,
            productID: "pack",
            updatedAt: .now
        ))
        #expect(anotherSession.checkSpendability())
        #expect(!anotherSession.awaitingApproval)
        #expect(model.checkSpendability())
        #expect(!model.awaitingApproval)
        #expect(await !model.purchase("pack"))
        #expect(model.error == nil && !model.awaitingApproval)
    }
}
