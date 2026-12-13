import Foundation

extension RoutingFailure {
    /// Classifies a client error into the shape routing cares about.
    ///
    /// ``notTheModelsFault`` is the distinction that matters: switching models on a bad
    /// key or an empty wallet just spends more of the user's money failing the same way.
    init(from error: Error) {
        switch error {
        case is PreWinnerBufferOverflow: self = .preAnswerBufferLimit
        case is FirstEventTimeout: self = .timedOut
        case let error as OpenAICompatibleClientError: self = Self.from(error)
        case let error as RelayClientError: self = Self.from(error)
        case let error as URLError: self = Self.from(error)
        default: self = .notTheModelsFault
        }
    }

    private static func from(_ error: URLError) -> RoutingFailure {
        switch error.code {
        case .notConnectedToInternet, .cannotFindHost, .networkConnectionLost,
             .dataNotAllowed, .internationalRoamingOff: .offline
        case .timedOut: .timedOut
        case .cannotConnectToHost, .badServerResponse: .providerOverloaded
        default: .notTheModelsFault
        }
    }

    private static func from(_ error: OpenAICompatibleClientError) -> RoutingFailure {
        if error.isModelNotFound { return .modelNotFound }
        guard case .httpError(let code, _) = error else {
            // Invalid URL or unparseable response: configuration, not the model.
            return .notTheModelsFault
        }
        if code == 429 || (500 ... 599).contains(code) { return .providerOverloaded }
        return .notTheModelsFault
    }

    private static func from(_ error: RelayClientError) -> RoutingFailure {
        switch error {
        case .rateLimit, .serviceUnavailable, .upstream:
            .providerOverloaded
        case .server(let code, _):
            (500 ... 599).contains(code) ? .providerOverloaded : .notTheModelsFault
        case .network:
            .offline
        case .authentication, .invalidRequest, .insufficientCredits, .proofVerificationFailed,
             .decoding, .notConfigured, .sandboxBudgetExhausted, .offerUnavailable:
            .notTheModelsFault
        }
    }

    /// Whether this failure should count against the model's health.
    var blamesModel: Bool {
        switch self {
        case .modelNotFound, .providerOverloaded, .timedOut: true
        case .offline, .notTheModelsFault, .preAnswerBufferLimit: false
        }
    }
}
