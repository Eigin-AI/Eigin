@testable import Eigin
import EiginSDK
import Foundation
import StoreKit
import Synchronization
import Testing

private struct DiagnosticProof: AppTransactionProofSource {
    var failure: (any Error)?

    func proof() async throws -> String {
        if let failure { throw failure }
        return "PRIVATE-PROOF"
    }
}

private final class RecordedStarterEvents: Sendable {
    private let storage = Mutex<[StarterCreditDiagnostics.Event]>([])

    func record(_ event: StarterCreditDiagnostics.Event) {
        storage.withLock { $0.append(event) }
    }

    var events: [StarterCreditDiagnostics.Event] {
        storage.withLock { $0 }
    }

    var text: String {
        events.map { $0.message.fullDescription }.joined(separator: "\n")
    }
}

@Suite("Starter credit diagnostics")
struct StarterCreditDiagnosticsTests {
    private func setup(persistenceFails: Bool = false)
        -> (DefaultStarterCreditsService, FakeRelayClient, RecordedStarterEvents)
    {
        let relay = FakeRelayClient()
        let keychain: any KeychainService = persistenceFails ? PreviewKeychainService() :
            FakeKeychainService()
        let wallets = DefaultCreditWalletManager(relayClient: relay, keychain: keychain)
        let events = RecordedStarterEvents()
        let service = DefaultStarterCreditsService(
            relay: relay,
            wallets: wallets,
            proofs: DiagnosticProof(),
            diagnostics: StarterCreditDiagnostics(record: { events.record($0) })
        )
        return (service, relay, events)
    }

    @Test func proofFailureIsVisibleBeforeAnyRelayRequest() async {
        var (service, _, events) = setup()
        service.proofs = DiagnosticProof(failure: StoreKitError.systemError(NSError(
            domain: "ASDErrorDomain", code: 509,
            userInfo: [NSLocalizedDescriptionKey: "PRIVATE-ACCOUNT"]
        )))

        await #expect(throws: (any Error).self) { try await service.inspect() }

        #expect(events.events.count == 2)
        #expect(events.events.last?.stage == .proof)
        #expect(events.events.last?.outcome == .failed)
        #expect(events.events.last?.failure?.kind == .appStore)
        #expect(events.events.last?.failure?.code == 509)
        #expect(!events.text.contains("PRIVATE"))
    }

    @Test(arguments: [true, false])
    func inspectionReportsAvailabilityWithoutLoggingProofOrReason(available: Bool) async throws {
        let (service, relay, events) = setup()
        relay.checkStarterHandler = { _ in
            if available {
                return .available(
                    available: .init(credits: 75, validitySeconds: 604_800),
                    serverTime: .now
                )
            }
            return .unavailable(unavailable: .init(reason: "PRIVATE-REASON"), serverTime: .now)
        }

        _ = try await service.inspect()

        #expect(events.events.contains { $0.stage == .proof && $0.outcome == .succeeded })
        #expect(events.events.contains { $0.stage == .relay && $0.outcome == .started })
        #expect(events.events.contains { $0.outcome == (available ? .available : .unavailable) })
        #expect(!events.text.contains("PRIVATE"))
    }

    @Test(arguments: [(RelayClientError, StarterCreditFailure.Kind, Int?)]([
        (.authentication("PRIVATE"), .authentication, nil),
        (.invalidRequest("PRIVATE"), .invalidRequest, nil),
        (.insufficientCredits("PRIVATE"), .insufficientCredits, nil),
        (.rateLimit("PRIVATE"), .rateLimited, nil),
        (.sandboxBudgetExhausted, .sandboxBudget, nil),
        (.offerUnavailable, .offerUnavailable, nil),
        (.serviceUnavailable("PRIVATE"), .serviceUnavailable, nil),
        (.upstream("PRIVATE"), .upstream, nil),
        (.proofVerificationFailed("PRIVATE"), .proofRejected, nil),
        (.server(500, "PRIVATE"), .server, 500),
        (.server(999_999_999, "PRIVATE"), .server, nil),
        (.decoding, .decoding, nil),
        (.notConfigured, .notConfigured, nil),
        (.network("PRIVATE"), .network, nil),
    ]))
    func relayFailuresDiscardServerMessages(
        error: RelayClientError,
        kind: StarterCreditFailure.Kind,
        code: Int?
    ) async {
        let (service, relay, events) = setup()
        relay.checkStarterHandler = { _ in throw error }

        await #expect(throws: (any Error).self) { try await service.inspect() }

        #expect(events.events.last?.stage == .relay)
        #expect(events.events.last?.failure?.kind == kind)
        #expect(events.events.last?.failure?.code == code)
        #expect(!events.text.contains("PRIVATE"))
    }

    @Test func unknownSystemErrorsDoNotExposeTheirDomainOrCode() async {
        var (service, _, events) = setup()
        service.proofs = DiagnosticProof(failure: NSError(
            domain: "PRIVATE-DOMAIN", code: 123_456_789,
            userInfo: [NSLocalizedDescriptionKey: "PRIVATE-DETAIL"]
        ))

        await #expect(throws: (any Error).self) { try await service.inspect() }

        #expect(events.events.last?.failure?.kind == .unexpected)
        #expect(events.events.last?.failure?.code == nil)
        #expect(!events.text.contains("PRIVATE"))
    }

    @Test(arguments: [false, true], [Int64(0), 75])
    func recoveryAndClaimNeverLogWalletCredentials(claim: Bool, credits: Int64) async throws {
        let (service, relay, events) = setup()
        let response = walletResponse(credits: credits)
        relay.checkStarterHandler = { _ in .wallet(wallet: response, serverTime: .now) }
        relay.redeemHandler = { _, _ in response }

        if claim { _ = try await service.claim() }
        else { _ = try await service.inspect() }

        #expect(events.events.last?.stage == .response)
        #expect(events.events.last?.outcome == .succeeded)
        #expect(events.events
            .contains { $0.stage == .wallet && $0.outcome == (credits > 0 ? .ready : .unavailable)
            })
        #expect(!events.text.contains("PRIVATE"))
    }

    @Test func persistenceFailureFollowsSuccessfulRelayResponse() async {
        let (service, relay, events) = setup(persistenceFails: true)
        let response = walletResponse()
        relay.redeemHandler = { _, _ in response }

        await #expect(throws: CreditsError.persistenceFailed) { try await service.claim() }

        #expect(events.events.contains { $0.stage == .relay && $0.outcome == .succeeded })
        #expect(events.events.last?.stage == .response)
        #expect(events.events.last?.failure?.kind == .persistence)
        #expect(!events.text.contains("PRIVATE"))
    }

    private func walletResponse(credits: Int64 = 75) -> RedeemResponse {
        RedeemResponse(
            token: "PRIVATE-TOKEN", credits: credits, status: .active, kind: "starter",
            expiresAt: Date.now.addingTimeInterval(604_800), serverTime: .now
        )
    }
}
