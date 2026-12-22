import EiginSDK
import Foundation
import Synchronization

private typealias SDK = EiginSDK.Experimental.Inference

/// Runs scripts through the native host adapter and the SDK's request driver.
protocol ScriptedRequestProviding: ChatService {}

extension ScriptedRequestProviding {
    func providerPreparation(
        _ request: ProviderSessionInput,
        profile: ModelProfile?,
        errors: RequestHostErrors
    ) -> EiginSDK.Experimental.Inference.PrepareProvider {
        let failures = ScriptedFailures()
        errors.mapProviderErrors { failures.restore($0) }
        let runtime = SDK.Local { input, _ in
            do {
                let session = try await ModelProfile.$turn.withValue(profile) {
                    try await self.inferenceSession(
                        baseURL: request.baseURL,
                        providerID: request.providerID,
                        messages: request.messages,
                        model: input.model,
                        tools: request.tools,
                        cacheKey: request.cacheKey,
                        inlineToolRunner: request.inlineToolRunner,
                        reasoningEffort: input.reasoningEffort
                            .flatMap(ReasoningEffort.init(rawValue:))
                    )
                }
                return .init(next: {
                    do { return try await session.next() }
                    catch { throw failures.encode(error) }
                }, cancel: { session.cancel() })
            } catch { throw failures.encode(error) }
        }
        let input = SDK.Input(
            model: "", messages: [], tools: nil, reasoningEffort: nil, promptCacheKey: nil,
            modelFamily: nil, isRelay: false, reasoningOrigin: nil, textOnly: false
        )
        let provider = runtime.prepared(input: input)
        return { provider }
    }
}

/// Rust classifies network errors. Other scripted failures round-trip by request-local ID.
private final class ScriptedFailures: Sendable {
    private let originals = Mutex<[String: any Error]>([:])

    func encode(_ error: any Error) -> SDK.Failure {
        switch error {
        case is CancellationError: return .Cancelled
        case OpenAICompatibleClientError.httpError(let status, let body):
            return .Http(status: UInt16(clamping: status), body: body)
        case let error as URLError:
            return .Transport(
                reason: error.localizedDescription,
                domain: NSURLErrorDomain,
                code: Int64(error.errorCode)
            )
        default:
            let id = UUID().uuidString
            originals.withLock { $0[id] = error }
            return .LocalUnavailable(code: id, reason: error.localizedDescription)
        }
    }

    func restore(_ failure: SDK.Failure) -> any Error {
        if case .LocalUnavailable(let id, _) = failure,
           let original = originals.withLock({ $0[id] })
        {
            return original
        }
        return InferenceSDKConversion.error(failure)
    }
}
