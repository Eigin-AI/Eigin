import Factory
import Foundation
import SwiftData
import Synchronization

/// Which cloud AI providers the user has allowed Eigin to share data with.
///
/// Records sharing an exact address share consent until the last is removed.
/// On-device models never need it.
protocol AIConsentStore: Sendable {
    /// Whether conversations may be sent to the provider at `baseURL`.
    func isAllowed(baseURL: String) -> Bool
    /// Records that the user allowed sharing with the provider at `baseURL`.
    @MainActor func allow(baseURL: String)
    /// Revokes approval for a single address.
    func revoke(baseURL: String)
    /// Keep approvals for active addresses. An unavailable list suspends sharing.
    func reconcile(activeAddresses: Set<String>?)
}

extension AIConsentStore {
    /// Removes the provider. If it is the last at this address, revokes consent first.
    @MainActor func removeProvider(_ provider: Provider, from context: ModelContext) throws {
        guard provider.modelContext != nil, !provider.isDeleted else { return }
        let address = provider.baseURL
        let providers = try context.fetch(FetchDescriptor<Provider>())
        if !providers.contains(where: { $0.id != provider.id && $0.baseURL == address }) {
            revoke(baseURL: address)
        }
        context.delete(provider)
    }

    /// Clear legacy or interrupted removals before any address can be reused.
    @MainActor func pruneOrphans(in context: ModelContext) {
        let active = try? Set(context.fetch(FetchDescriptor<Provider>()).map(\.baseURL))
        reconcile(activeAddresses: active)
    }

    /// Whether the user must be asked before anything is sent to `baseURL`.
    func needsConsent(baseURL: String) -> Bool {
        !ProviderPreset.isLocal(baseURL) && !isAllowed(baseURL: baseURL)
    }
}

/// Raised instead of sending when the provider has not been allowed yet.
enum AIConsentError: LocalizedError {
    case notAllowed

    var errorDescription: String? {
        "Sharing with this AI provider has not been allowed."
    }
}

/// Keeps consent in `UserDefaults`, outside the SwiftData schema.
final class DefaultAIConsentStore: AIConsentStore {
    private let suspended = Mutex(false)
    private let providerContext: @MainActor @Sendable () -> ModelContext
    private nonisolated(unsafe) let defaults: UserDefaults

    init(
        defaults: UserDefaults = .standard,
        providerContext: @escaping @MainActor @Sendable () -> ModelContext = {
            Container.shared.modelContainer().mainContext
        }
    ) {
        self.providerContext = providerContext
        self.defaults = defaults
    }

    func isAllowed(baseURL: String) -> Bool {
        suspended.withLock { !$0 && allowed().contains(baseURL) }
    }

    @MainActor func allow(baseURL: String) {
        if suspended.withLock({ $0 }) {
            pruneOrphans(in: providerContext())
        }
        suspended.withLock { blocked in
            guard !blocked else { return }
            save(allowed().union([baseURL]))
        }
    }

    func revoke(baseURL: String) {
        suspended.withLock { _ in
            save(allowed().subtracting([baseURL]))
        }
    }

    func reconcile(activeAddresses: Set<String>?) {
        suspended.withLock { blocked in
            blocked = activeAddresses == nil
            guard let activeAddresses else { return }
            let current = allowed()
            let remaining = current.intersection(activeAddresses)
            if current != remaining { save(remaining) }
        }
    }

    private func save(_ addresses: Set<String>) {
        defaults.set(addresses.sorted(), forKey: StorageKey.aiConsent)
    }

    private func allowed() -> Set<String> {
        Set(defaults.stringArray(forKey: StorageKey.aiConsent) ?? [])
    }
}
