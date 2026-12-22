import EiginSDKBindings
import Foundation

/// Adapts asynchronous platform effects to synchronous UniFFI callbacks.
final class RequestHostAdapter: RequestHost, @unchecked Sendable {
    func reported(report: RequestReport?, result: RoutingResult) {
        services.reported(report, result)
    }

    private typealias Inference = EiginSDK.Experimental.Inference
    private let services: Inference.RequestServices
    private let lock = NSLock()
    private var operations: [UInt64: RequestWork] = [:]

    init(services: EiginSDK.Experimental.Inference.RequestServices) {
        self.services = services
    }

    private func run(_ id: UInt64, body: @escaping @Sendable () async -> Void) {
        let work = RequestWork()
        lock.withLock { operations[id] = work }
        work.launch { [weak self] in
            await body()
            _ = self?.lock.withLock { self?.operations.removeValue(forKey: id) }
        }
    }

    func validate(operationId: UInt64, candidateId _: UInt64, model: String, completion: RequestUnitCallback) {
        run(operationId) { [services] in
            do {
                try await services.validate(model)
                try Task.checkCancellation()
                let provider = try await services.prepare()
                try Task.checkCancellation()
                _ = completion.prepared(provider: provider)
            } catch { completion.fail(error: requestHostError(error)) }
        }
    }

    /// Only browser hosts open streams outside the SDK.
    func startCandidate(operationId _: UInt64, candidateId _: UInt64, model _: String, effort _: CatalogReasoningEffort?, completion: RequestUnitCallback) {
        completion.fail(error: .Inference(.Cancelled))
    }

    func read(operationId _: UInt64, candidateId _: UInt64, completion: RequestEventCallback) {
        completion.fail(error: .Inference(.Cancelled))
    }

    func cancelCandidate(candidateId _: UInt64) {}

    func refreshCatalog(operationId: UInt64, providerId: String, completion: RequestInventoryCallback) {
        run(operationId) { [services] in
            let inventory = await services.refreshCatalog(providerId)
            _ = completion.succeed(inventory: inventory)
        }
    }

    func refreshHealth(operationId: UInt64, providerId: String, completion: RequestHealthCallback) {
        run(operationId) { [services] in
            let observations = await services.refreshHealth(providerId)
            _ = completion.succeed(observations: observations)
        }
    }

    func cancelOperation(operationId: UInt64) {
        lock.withLock { operations.removeValue(forKey: operationId) }?.cancel()
    }

    func wallTime() -> Double {
        services.now().timeIntervalSince1970
    }
}
