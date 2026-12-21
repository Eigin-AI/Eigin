import Foundation

/// Serializes native generation and scopes the tool runner to the active request.
final class GemmaGenerationSession: Sendable {
    private let gate = LiteRTSessionGate()

    func stream(
        runner: InlineToolRunner?,
        generate: @escaping @Sendable (AsyncThrowingStream<String, Error>.Continuation) async throws
            -> Void
    ) -> AsyncThrowingStream<String, Error> {
        let (stream, continuation) = AsyncThrowingStream<String, Error>.makeStream()
        let priority = LocalGeneration.priority
        let cancellation = GemmaGenerationCancellation()
        let task = Task {
            let acquired = await gate.acquire(priority: priority) { cancellation.cancel() }
            guard acquired else {
                continuation.finish(throwing: CancellationError())
                return
            }
            GemmaToolBridgeRunner.current = runner
            var failure: Error?
            do {
                try Task.checkCancellation()
                try await generate(continuation)
            } catch {
                failure = error
            }
            GemmaToolBridgeRunner.current = nil
            await gate.release()
            continuation.finish(throwing: Task.isCancelled ? CancellationError() : failure)
        }
        cancellation.install(task)
        continuation.onTermination = { _ in cancellation.cancel() }
        return stream
    }
}

/// Remembers cancellation that arrives before the worker handle is installed.
private final class GemmaGenerationCancellation: @unchecked Sendable {
    private let lock = NSLock()
    private var cancelled = false
    private var task: Task<Void, Never>?

    func install(_ task: Task<Void, Never>) {
        let cancelled = lock.withLock {
            self.task = task
            return self.cancelled
        }
        if cancelled { task.cancel() }
    }

    func cancel() {
        let task = lock.withLock {
            cancelled = true
            return self.task
        }
        task?.cancel()
    }
}
