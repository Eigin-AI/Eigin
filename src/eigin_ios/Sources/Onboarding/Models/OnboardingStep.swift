import Foundation

/// Steps in the first-launch onboarding flow.
///
/// The setup steps (`welcome`...`relayProfile`) share the persistent avatar via
/// ``OnboardingScaffold``. `conversation` is the chat phase.
enum OnboardingStep: String {
    case welcome
    case name
    case priority
    case relaySetup
    case relayProfile
    case conversation

    /// Resume at the earliest missing prerequisite, keeping completed setup inputs.
    func resumed(name: String, hasPriority: Bool, canUseRelay: Bool) -> Self {
        guard self != .welcome, self != .name else { return self }
        guard !name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return .name }
        guard hasPriority else { return .priority }
        if self == .relayProfile { return .relaySetup }
        if self == .conversation, !canUseRelay { return .relaySetup }
        return self
    }

    /// Coarse fill for the persistent avatar during setup. The conversation
    /// phase drives the fill the rest of the way from the assessment.
    var avatarProgress: Double {
        switch self {
        case .welcome: 0.05
        case .name: 0.14
        case .priority: 0.23
        case .relaySetup: 0.32
        case .relayProfile: 0.41
        case .conversation: 0.5
        }
    }

    /// Whether this step is part of the avatar-backed setup sequence.
    var isSetupScreen: Bool {
        switch self {
        case .welcome, .name, .priority, .relaySetup, .relayProfile: true
        case .conversation: false
        }
    }
}
