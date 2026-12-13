@testable import Eigin
import EiginSDK
import Foundation
import Testing

private struct OnboardingProof: AppTransactionProofSource {
    func proof() async throws -> String {
        "proof"
    }
}

@Suite("OnboardingCreditsModel") @MainActor
struct OnboardingCreditsModelTests {
    private func setup(_ relay: FakeRelayClient, claimTimeout: Duration = .seconds(30))
        -> (OnboardingCreditsModel, DefaultCreditWalletManager)
    {
        let wallets = DefaultCreditWalletManager(
            relayClient: relay,
            keychain: FakeKeychainService()
        )
        let starter = DefaultStarterCreditsService(
            relay: relay,
            wallets: wallets,
            proofs: OnboardingProof()
        )
        return (
            OnboardingCreditsModel(
                starter: starter,
                wallets: wallets,
                relay: relay,
                claimTimeout: claimTimeout
            ),
            wallets
        )
    }

    @Test func inspectionShowsOfferWithoutClaimingAndFailureCanRetry() async {
        let relay = FakeRelayClient()
        let (model, _) = setup(relay)
        await model.refresh()
        #expect(model.state == .unavailable)
        guard case .failed(let failure) = model.inspectionFailure
        else { Issue.record("Missing failure"); return }
        #expect(failure as? RelayClientError == .notConfigured)
        relay.checkStarterHandler = { _ in
            .available(
                available: .init(credits: 200, validitySeconds: 2_592_000),
                serverTime: try! Date("2026-01-01T00:00:00Z", strategy: .iso8601)
            )
        }
        await model.refresh()
        #expect(model.state == .available(StarterCreditOffer(
            credits: 200,
            validitySeconds: 2_592_000
        )))
        #expect(model.inspectionFailure == nil)
        #expect(!model.isWorking)
    }

    @Test(arguments: [RelayClientError.offerUnavailable, .notConfigured, .decoding])
    func claimFailureFallsBackToGetCreditsWithoutInlineError(failure: RelayClientError) async {
        let relay = FakeRelayClient()
        let (model, wallets) = setup(relay)
        model.acquisitionCompleted(offer: StarterCreditOffer(
            credits: 200,
            validitySeconds: 2_592_000
        ))
        relay.redeemHandler = { _, _ in throw failure }

        await model.claim()

        #expect(model.state == .unavailable)
        #expect(model.error == nil)
        #expect(!model.isWorking)
        #expect(!model.isClaiming)
        #expect(wallets.wallets().isEmpty)
    }

    @Test func claimTimeoutFallsBackToGetCreditsWithoutInlineError() async {
        let relay = FakeRelayClient()
        let (model, _) = setup(relay, claimTimeout: .milliseconds(5))
        model.acquisitionCompleted(offer: StarterCreditOffer(
            credits: 200,
            validitySeconds: 2_592_000
        ))
        relay.redeemHandler = { _, _ in
            try await Task.sleep(for: .seconds(5))
            throw RelayClientError.notConfigured
        }

        await model.claim()

        #expect(model.state == .unavailable)
        #expect(model.error == nil)
        #expect(!model.isWorking)
        #expect(!model.isClaiming)
    }

    @Test func purchasedWalletContinuesWithoutAppleInspection() async throws {
        let relay = FakeRelayClient()
        let (model, wallets) = setup(relay)
        wallets.add(CreditWallet(token: "paid", credits: 500, status: .active, updatedAt: Date()))
        relay.balanceHandler = { _ in BalanceResponse(
            credits: 400,
            status: .active,
            kind: nil,
            expiresAt: nil,
            serverTime: nil
        ) }
        await model.refresh()
        #expect(model.state == .purchased)
        try await model.prepareContinue()
        #expect(wallets.spendableWallet()?.credits == 400)
    }

    @Test func continueRefreshKeepsTheReadyState() async throws {
        let relay = FakeRelayClient()
        let (model, wallets) = setup(relay)
        let wallet = CreditWallet(token: "paid", credits: 500, status: .active, updatedAt: .now)
        wallets.add(wallet)
        model.acquisitionCompleted(wallet: wallet)
        relay.balanceHandler = { _ in
            await MainActor.run {
                #expect(model.state == .purchased)
                #expect(!model.isWorking)
                #expect(!model.isClaiming)
            }
            return BalanceResponse(
                credits: 400,
                status: .active,
                kind: nil,
                expiresAt: nil,
                serverTime: nil
            )
        }

        try await model.prepareContinue()

        #expect(model.state == .purchased)
        #expect(wallets.spendableWallet()?.credits == 400)
    }

    @Test func continueRequiresSuccessfulRefreshRatherThanCachedCredit() async {
        let relay = FakeRelayClient()
        let (model, wallets) = setup(relay)
        wallets.add(CreditWallet(token: "paid", credits: 500, status: .active, updatedAt: Date()))
        await #expect(throws: RelayClientError.notConfigured) { try await model.prepareContinue() }
        #expect(wallets.spendableWallet()?.credits == 500)
    }

    @Test func inspectionTimeoutLeavesARecoverablePurchaseEntry() async {
        let relay = FakeRelayClient()
        let wallets = DefaultCreditWalletManager(
            relayClient: relay,
            keychain: FakeKeychainService()
        )
        let starter = DefaultStarterCreditsService(
            relay: relay,
            wallets: wallets,
            proofs: OnboardingProof()
        )
        let model = OnboardingCreditsModel(
            starter: starter,
            wallets: wallets,
            relay: relay,
            inspectionTimeout: .milliseconds(5)
        )
        relay.checkStarterHandler = { _ in
            try await Task.sleep(for: .seconds(5))
            return .available(
                available: .init(credits: 200, validitySeconds: 2_592_000),
                serverTime: try! Date("2026-01-01T00:00:00Z", strategy: .iso8601)
            )
        }
        await model.refresh()
        #expect(model.state == .unavailable)
        #expect(!model.isWorking)
        guard case .timeout = model.inspectionFailure
        else { Issue.record("Expected timeout"); return }
    }

    @Test func cancelledInspectionDoesNotApplyOffer() async {
        let relay = FakeRelayClient()
        let (model, _) = setup(relay)
        relay.checkStarterHandler = { _ in
            try await Task.sleep(for: .milliseconds(50))
            return .available(
                available: .init(credits: 200, validitySeconds: 2_592_000),
                serverTime: try! Date("2026-01-01T00:00:00Z", strategy: .iso8601)
            )
        }
        let pending = Task { await model.refresh() }
        while !model.isWorking {
            await Task.yield()
        }
        model.cancel()
        await pending.value
        #expect(model.state != .available(StarterCreditOffer(
            credits: 200,
            validitySeconds: 2_592_000
        )))
        #expect(!model.isWorking)
    }

    @Test(arguments: [true, false])
    func purchaseWinsOverDelayedInspection(notifyAcquisition: Bool) async throws {
        let relay = FakeRelayClient()
        let (model, wallets) = setup(relay)
        let gate = DelayedStarterInspection()
        relay.checkStarterHandler = { _ in await gate.wait() }
        let pending = Task { await model.refresh() }
        while await !(gate.started) {
            await Task.yield()
        }
        let store = FakeStoreKitPurchaseService()
        store.purchaseProofs = ["purchase"]
        relay.redeemHandler = { _, _ in
            RedeemResponse(
                token: "paid",
                credits: 500,
                status: .active,
                kind: nil,
                expiresAt: nil,
                serverTime: nil
            )
        }
        let purchases = DefaultCreditsService(
            relayClient: relay,
            purchaseService: store,
            walletManager: wallets
        )
        let purchased = try await purchases.purchaseCredits(productID: "pack")
        if notifyAcquisition { model.acquisitionCompleted(wallet: purchased) }
        await gate.release()
        await pending.value
        #expect(model.state == .purchased)
        #expect(wallets.spendableWallet()?.token == "paid")
        #expect(!model.isWorking)
    }

    @Test func lateInspectionCannotReplaceANewerClaim() async throws {
        let relay = FakeRelayClient()
        let (model, wallets) = setup(relay)
        relay.checkStarterHandler = { _ in DelayedStarterInspection.offer }
        await model.refresh()
        let gate = DelayedStarterInspection()
        relay.checkStarterHandler = { _ in await gate.wait() }
        let pending = Task { await model.refresh() }
        while await !(gate.started) {
            await Task.yield()
        }
        model.cancel()
        relay.redeemHandler = { _, _ in
            RedeemResponse(
                token: "claimed",
                credits: 200,
                status: .active,
                kind: "starter",
                expiresAt: try! Date("2099-01-31T00:00:00Z", strategy: .iso8601),
                serverTime: try! Date("2099-01-01T00:00:00Z", strategy: .iso8601)
            )
        }
        await model.claim()
        let wallet = try #require(wallets.spendableWallet())
        await gate.release()
        await pending.value
        #expect(model.state == .ready(wallet))
        #expect(wallets.wallets() == [wallet])
        #expect(wallet.token == "claimed")
    }

    @Test(arguments: [false, true])
    func restoreRecoversOfferAfterInspectionFailureWithoutClaiming(failedHistory: Bool) async {
        let relay = FakeRelayClient()
        let (model, wallets) = setup(relay)
        await model.refresh()
        relay.checkStarterHandler = { _ in DelayedStarterInspection.offer }
        let starter = DefaultStarterCreditsService(
            relay: relay,
            wallets: wallets,
            proofs: OnboardingProof()
        )
        let store = FakeStoreKitPurchaseService()
        if failedHistory { store.historical = ["unrecoverable-purchase"] }
        let service = DefaultCreditsService(
            relayClient: relay,
            purchaseService: store,
            walletManager: wallets,
            starterService: starter
        )
        let purchaseModel = EiginCreditsModel(
            creditsService: service,
            walletManager: wallets,
            approval: RelayPurchaseApproval()
        )
        #expect(await purchaseModel.restorePurchases(acceptStarterOffer: true))
        model.acquisitionCompleted(offer: purchaseModel.restoredStarterOffer)
        #expect(model.state == .available(StarterCreditOffer(
            credits: 200,
            validitySeconds: 2_592_000
        )))
        #expect(model.inspectionFailure == nil)
        #expect(wallets.wallets().isEmpty)
        #expect(purchaseModel.error == nil)
    }

    @Test func cachedStarterRemainsUnverifiedWhenOffline() async throws {
        let relay = FakeRelayClient()
        let (model, wallets) = setup(relay)
        let cached = try CreditWallet(response: RedeemResponse(
            token: "cached", credits: 200, status: .active, kind: "starter",
            expiresAt: Date("2099-01-31T00:00:00Z", strategy: .iso8601), serverTime: Date(
                "2099-01-01T00:00:00Z",
                strategy: .iso8601
            )
        ))
        wallets.add(cached)
        await model.refresh()
        #expect(model.state == .unavailable)
        #expect(model.inspectionFailure != nil)
        #expect(wallets.wallets() == [cached])
        await #expect(throws: RelayClientError.notConfigured) { try await model.prepareContinue() }
    }

    @Test func missingStarterValidityCannotBecomeAnOffer() async {
        let relay = FakeRelayClient()
        let (model, wallets) = setup(relay)
        relay.checkStarterHandler = { _ in
            .available(
                available: .init(credits: 75, validitySeconds: nil),
                serverTime: try! Date("2099-01-01T00:00:00Z", strategy: .iso8601)
            )
        }
        await model.refresh()
        #expect(model.state == .unavailable)
        #expect(wallets.wallets().isEmpty)
        guard case .failed(let failure) = model.inspectionFailure
        else { Issue.record("Expected invalid offer failure"); return }
        #expect(failure as? RelayClientError == .decoding)
    }

    @Test func configuredOfferTermsSurviveInspectionAndClaim() async throws {
        let relay = FakeRelayClient()
        let (model, wallets) = setup(relay)
        relay.checkStarterHandler = { _ in
            .available(
                available: .init(credits: 75, validitySeconds: 604_800),
                serverTime: try! Date("2099-01-01T00:00:00Z", strategy: .iso8601)
            )
        }
        await model.refresh()
        #expect(model.state == .available(StarterCreditOffer(
            credits: 75,
            validitySeconds: 604_800
        )))
        relay.redeemHandler = { _, _ in
            RedeemResponse(
                token: "configured",
                credits: 75,
                status: .active,
                kind: "starter",
                expiresAt: try! Date("2099-01-08T00:00:00Z", strategy: .iso8601),
                serverTime: try! Date("2099-01-01T00:00:00Z", strategy: .iso8601)
            )
        }
        await model.claim()
        let wallet = try #require(wallets.spendableWallet())
        #expect(model.state == .ready(wallet))
        #expect(wallet.credits == 75)
        #expect(wallet.remainingStarterDays == 7)
    }

    @Test func providerSeparatesPurchasedCreditsAndStarterValidity() throws {
        let relay = FakeRelayClient()
        let (_, wallets) = setup(relay)
        wallets.add(CreditWallet(token: "paid", credits: 500, status: .active, updatedAt: .now))
        let starter = try CreditWallet(response: RedeemResponse(
            token: "starter",
            credits: 120,
            status: .active,
            kind: "starter",
            expiresAt: Date("2099-01-21T00:00:00Z", strategy: .iso8601),
            serverTime: Date("2099-01-01T00:00:00Z", strategy: .iso8601)
        ))
        wallets.add(starter)
        let model = EiginCreditsModel(walletManager: wallets, approval: RelayPurchaseApproval())
        #expect(model.totalCredits == 620)
        #expect(model.purchasedCredits == 500)
        #expect(model.starterWallets == [starter])
        #expect(model.starterWallets.first?.remainingStarterDays == 20)
    }
}

private actor DelayedStarterInspection {
    static let offer = SDKRelay.CreditCheck.available(
        available: .init(credits: 200, validitySeconds: 2_592_000),
        serverTime: try! Date("2026-01-01T00:00:00Z", strategy: .iso8601)
    )
    private var continuation: CheckedContinuation<SDKRelay.CreditCheck, Never>?
    private(set) var started = false

    func wait() async -> SDKRelay.CreditCheck {
        await withCheckedContinuation {
            continuation = $0
            started = true
        }
    }

    func release() {
        continuation?.resume(returning: Self.offer)
        continuation = nil
    }
}
