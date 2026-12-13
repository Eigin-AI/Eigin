@testable import Eigin
import EiginSDK
import Foundation
import Testing

private struct StarterProof: AppTransactionProofSource {
    func proof() async throws -> String {
        "verified-proof"
    }
}

@Suite("StarterCreditsService")
struct StarterCreditsServiceTests {
    private func response(credits: Int64 = 200) -> RedeemResponse {
        RedeemResponse(
            token: "starter",
            credits: credits,
            status: .active,
            kind: "starter",
            expiresAt: try! Date(
                "2099-01-31T12:00:00.123456Z",
                strategy: Date.ISO8601FormatStyle(includingFractionalSeconds: true)
            ),
            serverTime: try! Date(
                "2099-01-01T12:00:00.123456Z",
                strategy: Date.ISO8601FormatStyle(includingFractionalSeconds: true)
            )
        )
    }

    @Test func inspectionPersistsRecoveryWithoutClaiming() async throws {
        let relay = FakeRelayClient()
        let keychain = FakeKeychainService()
        let wallets = DefaultCreditWalletManager(relayClient: relay, keychain: keychain)
        let recovered = response(credits: 120)
        relay.checkStarterHandler = { proof in
            #expect(proof == "verified-proof")
            return .wallet(wallet: recovered, serverTime: recovered.serverTime!)
        }
        let service = DefaultStarterCreditsService(
            relay: relay,
            wallets: wallets,
            proofs: StarterProof()
        )
        guard case .wallet(let wallet) = try await service.inspect()
        else { Issue.record("Expected recovery"); return }
        #expect(wallet.credits == 120)
        #expect(wallet.isSpendable)
        #expect(wallet.remainingStarterDays == 30)
        let reloaded = DefaultCreditWalletManager(relayClient: relay, keychain: keychain)
        #expect(reloaded.wallets().first == wallet)
    }

    @Test func claimUsesAppTransactionAndPersistsBeforeReturning() async throws {
        let relay = FakeRelayClient()
        let wallets = DefaultCreditWalletManager(
            relayClient: relay,
            keychain: FakeKeychainService()
        )
        let claimed = response()
        relay.redeemHandler = { kind, proof in
            #expect(kind == .appleAppTransaction)
            #expect(proof == "verified-proof")
            return claimed
        }
        let service = DefaultStarterCreditsService(
            relay: relay,
            wallets: wallets,
            proofs: StarterProof()
        )
        let wallet = try await service.claim()
        #expect(wallets.wallets() == [wallet])
    }

    @Test func exhaustedStarterSurvivesRefreshAndEviction() async throws {
        let relay = FakeRelayClient()
        let wallets = DefaultCreditWalletManager(
            relayClient: relay,
            keychain: FakeKeychainService()
        )
        let restored = response(credits: 0)
        relay.checkStarterHandler = { _ in .wallet(
            wallet: restored,
            serverTime: restored.serverTime!
        ) }
        let service = DefaultStarterCreditsService(
            relay: relay,
            wallets: wallets,
            proofs: StarterProof()
        )
        _ = try await service.inspect()
        wallets.evictEmpty()
        await wallets.refreshBalances()
        #expect(wallets.wallets().count == 1)
        #expect(wallets.spendableWallet() == nil)
    }

    @Test func starterFirstAndInsufficientHoldDoesNotDestroyRemainingBalance() throws {
        let wallets = DefaultCreditWalletManager(
            relayClient: FakeRelayClient(),
            keychain: FakeKeychainService()
        )
        wallets.add(CreditWallet(token: "paid", credits: 500, status: .active, updatedAt: Date()))
        let starter = CreditWallet(response: response())
        try wallets.persist(starter)
        #expect(wallets.spendableWallet()?.token == "starter")
        wallets.walletRejected(token: "starter", reason: .insufficientFunds)
        #expect(wallets.spendableWallet()?.credits == 200)
        wallets.walletRejected(token: "starter", reason: .expired)
        #expect(wallets.spendableWallet()?.token == "paid")
        #expect(wallets.wallets().count == 2)
    }

    @Test func missingExpiryCannotMakeStarterSpendable() throws {
        let wallets = DefaultCreditWalletManager(
            relayClient: FakeRelayClient(),
            keychain: FakeKeychainService()
        )
        try wallets.persist(CreditWallet(
            token: "incomplete",
            credits: 200,
            status: .active,
            updatedAt: Date(),
            kind: "starter"
        ))
        #expect(wallets.spendableWallet() == nil)
    }

    @Test func failedPersistenceDoesNotReportSuccessfulClaim() async throws {
        let relay = FakeRelayClient()
        let wallets = DefaultCreditWalletManager(
            relayClient: relay,
            keychain: PreviewKeychainService()
        )
        let claimed = response()
        relay.redeemHandler = { _, _ in claimed }
        let service = DefaultStarterCreditsService(
            relay: relay,
            wallets: wallets,
            proofs: StarterProof()
        )
        await #expect(throws: CreditsError.persistenceFailed) { try await service.claim() }
    }

    @Test func legacyKeychainSnapshotRemainsSpendableWithoutNewMetadata() {
        let keychain = FakeKeychainService()
        keychain.save(
            key: keychain.creditWalletsKey,
            value: #"[{"token":"legacy","credits":500,"status":"active","updatedAt":0}]"#
        )
        let wallets = DefaultCreditWalletManager(relayClient: FakeRelayClient(), keychain: keychain)
        #expect(wallets.spendableWallet()?.token == "legacy")
        #expect(wallets.spendableWallet()?.expiresAt == nil)
    }

    @Test func lateClaimCannotOverwriteANewerBalanceSnapshot() async throws {
        let relay = FakeRelayClient()
        let wallets = DefaultCreditWalletManager(
            relayClient: relay,
            keychain: FakeKeychainService()
        )
        let old = CreditWallet(response: response(credits: 120))
        wallets.add(old)
        let staleResponse = response()
        relay.redeemHandler = { _, _ in
            var newer = old
            newer.credits = 40
            newer.updatedAt = Date()
            wallets.add(newer)
            return staleResponse
        }
        let service = DefaultStarterCreditsService(
            relay: relay,
            wallets: wallets,
            proofs: StarterProof()
        )
        let result = try await service.claim()
        #expect(result.credits == 40)
        #expect(wallets.spendableWallet()?.credits == 40)
    }

    @Test @MainActor func legacyProfileResumeKeepsInputsAndReturnsToCredits() {
        #expect(OnboardingStep.relayProfile.resumed(
            name: "Rowan",
            hasPriority: true,
            canUseRelay: true
        ) == .relaySetup)
    }
}
