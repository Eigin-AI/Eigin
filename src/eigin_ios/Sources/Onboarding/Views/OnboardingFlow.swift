import Factory
import SwiftData
import SwiftUI

/// Carries setup choices into the first conversation and resumes the last valid step.
struct OnboardingFlow: View {
    @Environment(\.modelContext) private var modelContext

    @AppStorage(StorageKey.onboardingStep) private var stepRaw = OnboardingStep.welcome.rawValue
    @AppStorage(StorageKey.onboardingComplete) private var onboardingComplete = false
    @AppStorage(StorageKey.onboardingUserName) private var userName = ""
    @AppStorage(StorageKey.onboardingPriority) private var priorityRaw = ""

    @Injected(\.creditWalletManager) private var wallets
    @Injected(\.aiConsentStore) private var consent
    @Injected(\.relayProfileStore) private var preference
    @Query(sort: \Provider.createdAt) private var providers: [Provider]
    @Query private var agents: [Agent]

    @State private var conversationProvider: Provider?
    @State private var conversationModel = ""
    /// Up from when the keyboard starts showing until it has fully hidden.
    @State private var keyboardShown = false
    /// A step waiting for the keyboard to leave.
    @State private var pendingStep: OnboardingStep?

    private var step: OnboardingStep {
        OnboardingStep(rawValue: stepRaw) ?? .welcome
    }

    private var priority: OnboardingPriority? {
        OnboardingPriority(rawValue: priorityRaw)
    }

    var body: some View {
        ZStack {
            if step.isSetupScreen {
                OnboardingScaffold(
                    progress: step.avatarProgress,
                    // Welcome is a moment: the avatar picks up from the launch
                    // screen at full power with no ring, rises, then speaks. The
                    // ring appears from the next step on.
                    showsProgress: step != .welcome,
                    entrance: step == .welcome,
                    turnID: step.rawValue,
                    title: speech.title,
                    text: speech.text,
                    titleDelay: step == .welcome
                        ? OnboardingTiming.welcomeTitleDelay
                        : OnboardingTiming.turnTitleDelay
                ) {
                    setupContent
                }
            } else if step == .conversation, let provider = conversationProvider,
                      !conversationModel.isEmpty
            {
                OnboardingChat(
                    provider: provider,
                    model: conversationModel,
                    name: userName,
                    priority: priority,
                    onComplete: { onboardingComplete = true },
                    onBack: { advanceTo(.relayProfile) }
                )
            }
        }
        .task { validateStep() }
        .onReceive(NotificationCenter.default
            .publisher(for: UIResponder.keyboardWillShowNotification))
        { _ in
            keyboardShown = true
        }
        .onReceive(NotificationCenter.default
            .publisher(for: UIResponder.keyboardDidHideNotification))
        { _ in
            keyboardShown = false
            applyPendingStep()
        }
    }

    // MARK: - Setup content

    @ViewBuilder private var setupContent: some View {
        switch step {
        case .welcome:
            OnboardingWelcome(onBegin: { advanceTo(.name) })

        case .name:
            OnboardingNameScreen(name: $userName, onContinue: { advanceTo(.priority) })

        case .priority:
            OnboardingPriorityScreen { selected in
                priorityRaw = selected.rawValue
                advanceTo(.relaySetup)
            }

        case .relaySetup:
            OnboardingRelaySetup { advanceTo(.relayProfile) }

        case .relayProfile:
            RelayProfileScreen(provider: ensureRelayProvider) { profile, provider in
                guard wallets.spendableWallet() != nil,
                      !consent.needsConsent(baseURL: provider.baseURL)
                else { advanceTo(.relaySetup); return }
                let eligible = ModelProfile(profile: profile).models(
                    available: provider.availableModels,
                    enabled: provider.enabledModels
                )
                guard let model = KnownModelCatalog.bestModel(from: eligible) ?? eligible.first
                else { return }
                preference.select(profile)
                conversationProvider = provider
                conversationModel = model
                advanceTo(.conversation)
            }

        case .conversation:
            EmptyView()
        }
    }

    // MARK: - Navigation

    /// Moves to `next`. With the keyboard up, it leaves first, so the screen has
    /// settled before it fades out.
    private func advanceTo(_ next: OnboardingStep) {
        guard keyboardShown else {
            stepRaw = next.rawValue
            return
        }
        pendingStep = next
        UIApplication.shared.sendAction(
            #selector(UIResponder.resignFirstResponder), to: nil, from: nil, for: nil
        )
        // Fallback in case the keyboard never reports hiding.
        Task {
            try? await Task.sleep(for: OnboardingTiming.keyboardSettleLimit)
            applyPendingStep()
        }
    }

    private func applyPendingStep() {
        guard let pendingStep else { return }
        self.pendingStep = nil
        stepRaw = pendingStep.rawValue
    }

    // MARK: - Agent speech

    /// The line the avatar "speaks" on the current setup step: a faded-in title
    /// and a streamed body. Personalized with the name gathered so far.
    private var speech: (title: String, text: String) {
        let name = userName.trimmingCharacters(in: .whitespacesAndNewlines)
        switch step {
        case .welcome:
            return (
                Localized.Onboarding.Flow.Welcome.title,
                Localized.Onboarding.Flow.Welcome.text
            )
        case .name:
            return (
                Localized.Onboarding.Flow.Name.title,
                Localized.Onboarding.Flow.Name.text
            )
        case .priority:
            let title = name.isEmpty
                ? Localized.Onboarding.Flow.Priority.title
                : Localized.Onboarding.Flow.Priority.titleWithName(name)
            return (title, Localized.Onboarding.Flow.Priority.text)
        case .relayProfile:
            return (Localized.Relay.Preference.title, Localized.Relay.Preference.text)
        case .relaySetup:
            return (
                Localized.Onboarding.Flow.Inference.title,
                Localized.Onboarding.Flow.Inference.text
            )
        case .conversation:
            return ("", "")
        }
    }

    // MARK: - Inference setup

    /// Returns the existing Eigin relay provider or creates one. Mirrors
    /// `ContentView.ensureEiginProvider`, which does not run during onboarding.
    @discardableResult
    private func ensureRelayProvider() -> Provider {
        if let existing = providers.first(where: { ProviderPreset.isRelay($0.baseURL) }) {
            return existing
        }
        let provider = Provider(name: "Eigin", baseURL: ProviderPreset.relayBaseURL)
        modelContext.insert(provider)
        return provider
    }

    // MARK: - Resume

    /// On resume, fall back to an earlier step if required state is missing.
    private func validateStep() {
        if let agent = agents.first, agent.bootstrapComplete {
            onboardingComplete = true
            return
        }

        let resumed = step.resumed(
            name: userName,
            hasPriority: priority != nil,
            canUseRelay: wallets.spendableWallet() != nil && !consent
                .needsConsent(baseURL: ProviderPreset.relayBaseURL)
        )
        guard step == resumed else { advanceTo(resumed); return }
        if step == .conversation {
            let relay = ensureRelayProvider()
            let eligible = ModelProfile.active.models(
                available: relay.availableModels,
                enabled: relay.enabledModels
            )
            guard let model = KnownModelCatalog.bestModel(from: eligible) ?? eligible.first
            else { advanceTo(.relayProfile); return }
            conversationProvider = relay
            conversationModel = model
        }
    }
}
