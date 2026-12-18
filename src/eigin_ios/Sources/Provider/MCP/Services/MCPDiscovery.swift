import Foundation

/// One bounded discovery shared by callers with independent cancellation.
@MainActor
final class MCPDiscovery {
    private var waiters: [UUID: CheckedContinuation<String?, Never>] = [:]
    private var outcome: String??
    private var task: Task<Void, Never>?

    func wait(
        for connection: MCPServerConnection,
        onEmpty: @escaping @MainActor () -> Void
    ) async -> String? {
        if let outcome { return outcome }
        let id = UUID()
        return await withTaskCancellationHandler {
            await withCheckedContinuation { continuation in
                waiters[id] = continuation
                if task == nil {
                    task = Task {
                        let outcome: String?? = await withTimeout(duration: .seconds(8)) {
                            do {
                                try await connection.connect()
                                return nil
                            } catch {
                                return error.localizedDescription
                            }
                        }
                        finish(outcome ?? "Connection timed out")
                    }
                }
            }
        } onCancel: {
            Task { @MainActor in
                guard let waiter = self.waiters.removeValue(forKey: id) else { return }
                if self.waiters.isEmpty { onEmpty() }
                waiter.resume(returning: "Disconnected")
            }
        }
    }

    func cancel() {
        task?.cancel()
        finish("Disconnected")
    }

    private func finish(_ error: String?) {
        outcome = .some(error)
        let pending = waiters.values
        waiters.removeAll()
        for waiter in pending {
            waiter.resume(returning: error)
        }
    }
}
