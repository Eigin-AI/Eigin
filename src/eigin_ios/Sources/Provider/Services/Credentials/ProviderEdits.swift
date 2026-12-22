import Foundation
import Observation

/// Removing a provider supersedes discovery and waits for any active credential write.
@MainActor
@Observable
final class ProviderEdits {
    private final class Reconnect {
        var write: Task<Void, Error>?
    }

    private(set) var isRemoving = false
    private var active: Reconnect?

    func reconnect(
        discover: () async throws -> [String],
        save: @escaping @MainActor () async throws -> Void
    ) async throws -> [String] {
        guard !isRemoving, active == nil else { throw CancellationError() }
        let attempt = Reconnect()
        active = attempt
        defer { if active === attempt { active = nil } }

        let models = try await discover()
        try Task.checkCancellation()
        guard active === attempt else { throw CancellationError() }

        let write = Task { try await save() }
        attempt.write = write
        try await write.value
        guard active === attempt else { throw CancellationError() }
        return models
    }

    func remove(_ clear: () async throws -> Void) async throws {
        guard !isRemoving else { throw CancellationError() }
        isRemoving = true
        let write = active?.write
        active = nil

        _ = await write?.result
        do {
            try await clear()
        } catch {
            isRemoving = false
            throw error
        }
    }
}
