import EiginSDKBindings
import Foundation

/// Bridges scoped host work to the SDK's single-use completion handles.
final class SystemHintHostAdapter: SystemHintHost, @unchecked Sendable {
    typealias SDK = EiginSDK.Experimental.SystemHints
    private let host: any SDK.Host
    private let lock = NSLock()
    private var work: [UInt64: RequestWork] = [:]

    init(_ host: any SDK.Host) {
        self.host = host
    }

    func startRead(operationId: UInt64, scope: SDK.Scope, request: SDK.DataRequest, completion: SystemHintReadCompletion) {
        start(operationId: operationId, run: { [host] in
            try await host.read(scope: scope, request: request)
        }, succeed: { completion.succeed(response: $0) }, fail: { completion.fail(message: $0) })
    }

    func startEffect(operationId: UInt64, scope: SDK.Scope, effect: SDK.Effect, completion: SystemHintEffectCompletion) {
        start(operationId: operationId, run: { [host] in
            try await host.perform(scope: scope, effect: effect)
        }, succeed: { completion.succeed(response: $0) }, fail: { completion.fail(message: $0) })
    }

    func cancelRequest(operationId: UInt64) {
        let entry = lock.withLock { work.removeValue(forKey: operationId) }
        entry?.cancel()
    }

    private func start<Value: Sendable>(
        operationId: UInt64,
        run: @escaping @Sendable () async throws -> Value,
        succeed: @escaping @Sendable (Value) -> Bool,
        fail: @escaping @Sendable (String) -> Bool
    ) {
        let entry = RequestWork()
        lock.withLock { work[operationId] = entry }
        entry.launch { [self] in
            defer { _ = lock.withLock { work.removeValue(forKey: operationId) } }
            do {
                try Task.checkCancellation()
                let response = try await run()
                try Task.checkCancellation()
                _ = succeed(response)
            } catch { _ = fail(String(describing: error)) }
        }
    }
}
