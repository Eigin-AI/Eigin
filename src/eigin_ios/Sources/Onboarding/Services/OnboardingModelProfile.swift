import Foundation

/// Temporary model choice for all first-conversation calls, independent of saved preferences.
enum OnboardingModelProfile {
    static var current: ModelProfile {
        ModelProfile(profile: .european)
    }
}
