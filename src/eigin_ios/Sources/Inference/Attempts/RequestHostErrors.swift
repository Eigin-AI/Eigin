import EiginSDK
import Foundation

/// Retains original app errors while Rust carries their routing classification and identity.
final class RequestHostErrors: @unchecked Sendable {
    private typealias SDK = EiginSDK.Experimental.Inference
    private let lock = NSLock()
    private var errors: [String: any Error] = [:]

    private var providerError: @Sendable (SDK.Failure) -> any Error = {
        InferenceSDKConversion.error($0)
    }

    func mapProviderErrors(
        _ convert: @escaping @Sendable (EiginSDK.Experimental.Inference.Failure) -> any Error
    ) {
        lock.withLock { providerError = convert }
    }

    func encode(_ error: any Error) -> EiginSDK.Experimental.Inference.RequestFailure {
        if error is CancellationError { return .Inference(.Cancelled) }
        let id = UUID().uuidString
        lock.withLock { errors[id] = error }
        return .Host(
            id: id, message: error.localizedDescription,
            failure: RoutingSDKConversion.failure(RoutingFailure(from: error))
        )
    }

    func restore(_ error: any Error) -> any Error {
        guard let failure = error as? SDK.RequestFailure else { return error }
        switch failure {
        case .Host(let id, _, _):
            return lock.withLock { errors[id] } ?? failure
        case .Inference(let underlying), .Classified(let underlying, _):
            let convert = lock.withLock { providerError }
            return convert(underlying)
        default: return Self.executionError(failure)
        }
    }

    private static func executionError(_ failure: SDK.RequestFailure) -> any Error {
        switch failure {
        case .Host, .Inference, .Classified: failure
        case .NoEligibleModel: NoEligibleRelayModel()
        case .FirstEventTimeout: FirstEventTimeout()
        case .NoUsefulOutput: StreamEndedWithoutUsefulOutput()
        case .BufferOverflow: PreWinnerBufferOverflow()
        case .InvalidToolCall: StreamCompletionError.invalidToolCall
        case .MissingReply: TurnCompletionError.missingReply
        }
    }
}
