import Foundation

/// Fixed diagnostic fields; proofs, credentials and error descriptions never enter the event.
struct StarterCreditDiagnostics: Sendable {
    enum Operation: String, Sendable {
        case inspect, claim, refresh
    }

    enum Stage: String, Sendable {
        case proof, relay, response, operation, wallet
    }

    enum Outcome: String, Sendable {
        case started, succeeded, available, unavailable, recovered, ready, failed, cancelled,
             timeout
    }

    struct Event: Sendable {
        let operation: Operation
        let stage: Stage
        let outcome: Outcome
        var failure: StarterCreditFailure?

        var message: LogMessage {
            "Starter credits operation=\(public: operation.rawValue) stage=\(public: stage.rawValue) outcome=\(public: outcome.rawValue) failure=\(public: failure?.kind.rawValue ?? "none") code=\(public: failure?.code.map(String.init) ?? "none")"
        }
    }

    var record: @Sendable (Event) -> Void = { event in
        switch event.outcome {
        case .failed, .timeout:
            AppLogger.warning(event.message, category: .onboarding)
        default:
            AppLogger.info(event.message, category: .onboarding)
        }
    }

    func report(_ operation: Operation, _ stage: Stage, _ outcome: Outcome) {
        record(Event(operation: operation, stage: stage, outcome: outcome))
    }

    func run<Value: Sendable>(
        _ operation: Operation,
        _ stage: Stage,
        work: @Sendable () async throws -> Value
    ) async throws -> Value {
        report(operation, stage, .started)
        do {
            let value = try await work()
            report(operation, stage, .succeeded)
            return value
        } catch {
            failed(operation, stage, error)
            throw error
        }
    }

    func failed(_ operation: Operation, _ stage: Stage, _ error: any Error) {
        let failure = StarterCreditFailure(error)
        record(Event(
            operation: operation,
            stage: stage,
            outcome: failure.kind == .cancelled ? .cancelled : .failed,
            failure: failure
        ))
    }
}
