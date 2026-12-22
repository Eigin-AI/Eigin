import Foundation

/// Serializes task installation with cancellation without invoking callbacks under its lock.
final class RequestWork: @unchecked Sendable {
    private let lock = NSLock()
    private var cancelled = false
    private var task: Task<Void, Never>?

    func launch(
        onCancelled: @Sendable () -> Void = {},
        _ body: @escaping @Sendable () async -> Void
    ) {
        let launched = lock.withLock {
            guard !cancelled else { return false }
            task = Task { await body() }
            return true
        }
        if !launched { onCancelled() }
    }

    func cancel() {
        let task = lock.withLock {
            cancelled = true
            let value = self.task
            self.task = nil
            return value
        }
        task?.cancel()
    }
}
