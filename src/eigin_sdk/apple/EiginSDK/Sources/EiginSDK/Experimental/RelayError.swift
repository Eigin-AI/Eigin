import EiginSDKBindings
import Foundation

public extension EiginSDK.Experimental.Relay {
    /// Typed Relay failures shared by hosts of the Apple SDK.
    enum ClientError: LocalizedError, Equatable, Sendable {
        /// Invalid `x-eigin-key` or unknown/expired credit token (401).
        case authentication(String?)
        /// Malformed request, missing field, or unknown product/model (400).
        case invalidRequest(String?)
        /// Balance below the admit floor or wallet not active (402).
        case insufficientCredits(String?)
        /// Per-token or per-IP rate limit, or quota exhausted (429).
        case rateLimit(String?)
        /// Issuing credits would exceed the shared sandbox budget (429).
        case sandboxBudgetExhausted
        /// The lifetime starter budget cannot fund a new allowance.
        case offerUnavailable
        /// Inference not configured upstream (503).
        case serviceUnavailable(String?)
        /// Upstream provider error (502).
        case upstream(String?)
        /// Entitlement proof failed verification on redeem (422).
        case proofVerificationFailed(String?)
        /// Any other non-success status.
        case server(Int, String?)
        /// Response body could not be decoded.
        case decoding
        /// The Relay client configuration is missing or invalid.
        case notConfigured
        /// Transport-level failure.
        case network(String)

        init(_ error: RelayApiError) {
            switch error {
            case let .Authentication(message): self = .authentication(message)
            case let .InvalidRequest(message): self = .invalidRequest(message)
            case .InsufficientCredits, .OfferUnavailable, .SandboxBudgetExhausted:
                self = Self.creditFailure(error)
            case let .RateLimit(message): self = .rateLimit(message)
            case let .ServiceUnavailable(message): self = .serviceUnavailable(message)
            case let .Upstream(message): self = .upstream(message)
            case let .ProofVerificationFailed(message): self = .proofVerificationFailed(message)
            case let .Server(status, message): self = .server(Int(status), message)
            case let .Network(reason): self = .network(reason)
            case .Decoding: self = .decoding
            case .NotConfigured: self = .notConfigured
            }
        }

        private static func creditFailure(_ error: RelayApiError) -> Self {
            switch error {
            case let .InsufficientCredits(message): .insufficientCredits(message)
            case .OfferUnavailable: .offerUnavailable
            case .SandboxBudgetExhausted: .sandboxBudgetExhausted
            default: preconditionFailure("Expected a credit failure")
            }
        }

        public var errorDescription: String? {
            switch self {
            case let .authentication(m): m ?? "Authentication failed"
            case let .invalidRequest(m): m ?? "Invalid request"
            case let .insufficientCredits(m): m ?? "Insufficient credits"
            case .sandboxBudgetExhausted: "Sandbox credit budget exhausted"
            case .offerUnavailable: "Starter offer unavailable"
            case let .rateLimit(m): m ?? "Rate limited"
            case let .serviceUnavailable(m): m ?? "Service unavailable"
            case let .upstream(m): m ?? "Upstream error"
            case let .proofVerificationFailed(m): m ?? "Purchase verification failed"
            case let .server(code, m): m ?? "Server error (\(code))"
            case .decoding: "Could not decode the response"
            case .notConfigured: "Relay is not configured"
            case let .network(m): m
            }
        }
    }
}
