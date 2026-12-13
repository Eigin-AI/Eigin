import Foundation
import StoreKit

/// Allowlisted failure categories and system codes, without error payloads.
struct StarterCreditFailure: Sendable {
    enum Kind: String, Sendable {
        case cancelled, network, authentication, decoding, persistence, storekit, unexpected
        case timeout, appStore = "app_store", appleMediaServices = "apple_media_services"
        case notConfigured = "not_configured", proofUnverified = "proof_unverified"
        case proofRejected = "proof_rejected", invalidRequest = "invalid_request"
        case insufficientCredits = "insufficient_credits", rateLimited = "rate_limited"
        case offerUnavailable = "offer_unavailable", sandboxBudget = "sandbox_budget"
        case serviceUnavailable = "service_unavailable", upstream, server
    }

    let kind: Kind
    var code: Int?

    init(_ error: any Error) {
        if error is CancellationError {
            self.init(kind: .cancelled)
        } else if let relay = error as? RelayClientError {
            self = Self.relay(relay)
        } else if let storekit = error as? StoreKitError {
            self = Self.storekit(storekit)
        } else if let credits = error as? CreditsError {
            self = Self.credits(credits)
        } else {
            self = Self.system(error)
        }
    }

    private init(kind: Kind, code: Int? = nil) {
        self.kind = kind
        self.code = code
    }

    private static func relay(_ error: RelayClientError) -> Self {
        switch error {
        case .authentication, .invalidRequest, .insufficientCredits, .rateLimit,
             .sandboxBudgetExhausted, .offerUnavailable, .proofVerificationFailed:
            requestFailure(error)
        case .serviceUnavailable, .upstream, .server:
            serverFailure(error)
        case .decoding, .notConfigured, .network:
            clientFailure(error)
        }
    }

    private static func requestFailure(_ error: RelayClientError) -> Self {
        let kind: Kind = switch error {
        case .authentication: .authentication
        case .invalidRequest: .invalidRequest
        case .insufficientCredits: .insufficientCredits
        case .rateLimit: .rateLimited
        case .sandboxBudgetExhausted: .sandboxBudget
        case .offerUnavailable: .offerUnavailable
        case .proofVerificationFailed: .proofRejected
        default: .unexpected
        }
        return Self(kind: kind)
    }

    private static func serverFailure(_ error: RelayClientError) -> Self {
        switch error {
        case .serviceUnavailable: Self(kind: .serviceUnavailable)
        case .upstream: Self(kind: .upstream)
        case .server(let status, _): serverResponse(status)
        default: Self(kind: .unexpected)
        }
    }

    private static func serverResponse(_ status: Int) -> Self {
        Self(kind: .server, code: (100 ... 599).contains(status) ? status : nil)
    }

    private static func clientFailure(_ error: RelayClientError) -> Self {
        switch error {
        case .decoding: Self(kind: .decoding)
        case .notConfigured: Self(kind: .notConfigured)
        case .network: Self(kind: .network)
        default: Self(kind: .unexpected)
        }
    }

    private static func storekit(_ error: StoreKitError) -> Self {
        switch error {
        case .userCancelled: Self(kind: .cancelled)
        case .networkError(let underlying): system(underlying)
        case .systemError(let underlying): system(underlying)
        default: Self(kind: .storekit)
        }
    }

    private static func credits(_ error: CreditsError) -> Self {
        switch error {
        case .purchaseVerificationFailed: Self(kind: .proofUnverified)
        case .persistenceFailed: Self(kind: .persistence)
        case .purchaseCancelled: Self(kind: .cancelled)
        default: Self(kind: .unexpected)
        }
    }

    private static func system(_ error: any Error) -> Self {
        let error = error as NSError
        let kind: Kind
        switch error.domain {
        case "ASDErrorDomain": kind = .appStore
        case "AMSErrorDomain": kind = .appleMediaServices
        case SKErrorDomain: kind = .storekit
        case NSURLErrorDomain: return network(error)
        default: return Self(kind: .unexpected)
        }
        return Self(kind: kind, code: error.code)
    }

    private static func network(_ error: NSError) -> Self {
        let kind: Kind = switch error.code {
        case NSURLErrorCancelled: .cancelled
        case NSURLErrorTimedOut: .timeout
        default: .network
        }
        return Self(kind: kind, code: error.code)
    }
}
