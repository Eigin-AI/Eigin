import EiginSDKBindings

public extension EiginSDK.ModelCatalog {
    /// A hard allowlist of catalog families, applicable to any provider's inventory.
    struct Profile: Sendable, Equatable {
        public let families: [Family]

        public init(families: [Family]) {
            self.families = families
        }

        /// The served, enabled candidates that also meet the requested capabilities.
        public func models(available: [String], enabled: [String], needsTools: Bool = false, needsVision: Bool = false) -> [String] {
            profileModels(available: available, enabled: enabled, requirements: .init(modelFamilies: families, needsTools: needsTools, needsVision: needsVision, promptTokens: nil))
        }

        /// Matches an exact served pin or a single unambiguous alias for the same revision.
        public func servedPin(_ pin: String, in models: [String]) -> String? {
            EiginSDK.ModelCatalog.servedPin(pin, in: models)
        }
    }

    /// Stable family profiles offered for Relay connections.
    enum RelayProfile: String, CaseIterable, Sendable, Identifiable {
        case european, claude, chatgpt
        public var id: String {
            rawValue
        }

        public var modelProfile: Profile {
            Profile(families: relayProfileFamilies(profileId: rawValue))
        }
    }
}
