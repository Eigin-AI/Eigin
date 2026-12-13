import Foundation
import StoreKit

/// StoreKit boundary for the app/account entitlement, separate from purchases.
protocol AppTransactionProofSource: Sendable {
    func proof() async throws -> String
}

struct StoreKitAppTransactionProofSource: AppTransactionProofSource {
    func proof() async throws -> String {
        let result = try await AppTransaction.shared
        guard case .verified(let transaction) = result
        else { throw CreditsError.purchaseVerificationFailed }
        let environment = switch transaction.environment {
        case .production: "production"
        case .sandbox: "sandbox"
        case .xcode: "xcode"
        default: "unknown"
        }
        AppLogger.info(
            "Starter credits verified proof environment=\(public: environment)",
            category: .onboarding
        )
        return result.jwsRepresentation
    }
}

/// Server-owned terms for an unclaimed starter allowance.
struct StarterCreditOffer: Equatable, Sendable {
    let credits: Int
    let validitySeconds: Int

    var validityDays: Int {
        Int(ceil(Double(validitySeconds) / 86400))
    }
}

/// A checked offer or an already persisted wallet. Unavailable never implies network failure.
enum StarterCreditAvailability: Sendable {
    case available(StarterCreditOffer)
    case wallet(CreditWallet)
    case unavailable
}

protocol StarterCreditsService: Sendable {
    func inspect() async throws -> StarterCreditAvailability
    func claim() async throws -> CreditWallet
}

struct DefaultStarterCreditsService: StarterCreditsService {
    let relay: any RelayClient
    let wallets: any CreditWalletManager
    var proofs: any AppTransactionProofSource = StoreKitAppTransactionProofSource()
    var diagnostics = StarterCreditDiagnostics()

    func inspect() async throws -> StarterCreditAvailability {
        let previous = wallets.wallets()
        let proof = try await diagnostics.run(.inspect, .proof) { try await proofs.proof() }
        try Task.checkCancellation()
        let result = try await diagnostics
            .run(.inspect, .relay) { try await relay.checkStarter(proof: proof) }
        try Task.checkCancellation()
        return try await diagnostics.run(.inspect, .response) { try availability(
            result,
            previous: previous
        ) }
    }

    private func availability(
        _ result: SDKRelay.CreditCheck,
        previous: [CreditWallet]
    ) throws -> StarterCreditAvailability {
        switch result {
        case .available(let offer, _):
            guard let seconds = offer.validitySeconds, seconds > 0,
                  offer.credits > 0 else { throw RelayClientError.decoding }
            diagnostics.report(.inspect, .response, .available)
            return .available(StarterCreditOffer(
                credits: Int(offer.credits),
                validitySeconds: Int(seconds)
            ))
        case .wallet(let response, _):
            let wallet = try persist(response, previous: previous, operation: .inspect)
            diagnostics.report(.inspect, .response, .recovered)
            return .wallet(wallet)
        case .unavailable:
            diagnostics.report(.inspect, .response, .unavailable)
            return .unavailable
        }
    }

    func claim() async throws -> CreditWallet {
        let previous = wallets.wallets()
        let proof = try await diagnostics.run(.claim, .proof) { try await proofs.proof() }
        try Task.checkCancellation()
        let response = try await diagnostics.run(.claim, .relay) {
            try await relay.redeem(type: .appleAppTransaction, proof: proof)
        }
        // A cancelled or lost claim is recovered by the next inspection.
        try Task.checkCancellation()
        return try await diagnostics.run(.claim, .response) { try persist(
            response,
            previous: previous,
            operation: .claim
        ) }
    }

    private func persist(
        _ response: RedeemResponse,
        previous: [CreditWallet],
        operation: StarterCreditDiagnostics.Operation
    ) throws -> CreditWallet {
        let wallet = CreditWallet(response: response)
        guard wallet.kind == "starter",
              wallet.expiresAt != nil else { throw RelayClientError.decoding }
        let resolved = try wallets.reconcile(
            wallet,
            replacing: previous.first { $0.token == wallet.token }
        )
        diagnostics.report(operation, .wallet, resolved.isSpendable ? .ready : .unavailable)
        return resolved
    }
}
