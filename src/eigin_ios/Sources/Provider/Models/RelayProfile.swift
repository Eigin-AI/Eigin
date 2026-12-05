import EiginSDK
import Factory
import Foundation
import Observation
import SwiftData

typealias RelayProfile = EiginSDK.ModelCatalog.RelayProfile
typealias ModelProfile = EiginSDK.ModelCatalog.Profile

extension RelayProfile {
    @MainActor static func offered(by provider: Provider?) -> [Self] {
        guard let provider else { return [] }
        return allCases.filter { !ModelProfile(profile: $0).models(
            available: provider.availableModels,
            enabled: provider.enabledModels
        ).isEmpty }
    }
}

/// The saved ID is retained even when a newer app wrote an unknown preference.
@MainActor @Observable
final class RelayProfileStore {
    private let defaults: UserDefaults
    private(set) var id: String
    var current: RelayProfile? {
        RelayProfile(rawValue: id)
    }

    init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
        id = defaults.string(forKey: StorageKey.relayProfile) ?? RelayProfile.european.rawValue
    }

    func select(_ profile: RelayProfile) {
        defaults.set(profile.rawValue, forKey: StorageKey.relayProfile)
        id = profile.rawValue
    }
}

/// A turn keeps its preference across retries and tool continuations.
extension ModelProfile {
    init(profile: RelayProfile?) {
        self = profile?.modelProfile ?? Self(families: [])
    }

    @TaskLocal static var turn: ModelProfile?

    @MainActor static var active: Self {
        turn ?? Self(profile: Container.shared.relayProfileStore().current)
    }

    @MainActor static func configured(for baseURL: String) -> Self? {
        ProviderPreset.isRelay(baseURL) ? active : nil
    }

    func eligibleModels(
        in provider: RoutingProvider,
        requirements: RouteRequirements = .init()
    ) -> [String] {
        models(
            available: provider.availableModels,
            enabled: provider.enabledModels,
            needsTools: requirements.needsToolCalling,
            needsVision: requirements.needsVision
        )
    }

    /// Check auxiliary calls too: these have no prepared routing inventory.
    @MainActor static func validate(providerID: UUID, model: String) throws {
        guard !active.models(available: [model], enabled: [model]).isEmpty
        else { throw NoEligibleRelayModel() }
        let providers = try Container.shared.modelContainer().mainContext
            .fetch(FetchDescriptor<Provider>(predicate: #Predicate { $0.id == providerID }))
        guard let provider = providers.first, ProviderPreset.isRelay(provider.baseURL),
              active.models(
                  available: provider.availableModels,
                  enabled: provider.enabledModels
              ).contains(model) else { throw NoEligibleRelayModel() }
    }
}

struct NoEligibleRelayModel: LocalizedError {
    var errorDescription: String? {
        Localized.Relay.Preference.unavailable
    }
}
