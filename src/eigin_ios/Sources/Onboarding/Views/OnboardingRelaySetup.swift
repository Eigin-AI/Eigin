import Factory
import SwiftUI

struct OnboardingRelaySetup: View {
    let onUseCloud: () -> Void
    @Environment(\.scenePhase) private var scenePhase

    @Environment(\.colors) private var colors
    @Injected(\.gemmaModelManager) private var gemmaManager: any GemmaModelManaging
    @Injected(\.aiConsentStore) private var consentStore
    @State private var creditsModel = EiginCreditsModel()

    @State private var showRelayConsent = false
    @State private var showCredits = false
    @State private var showDownload = false
    /// Whether the sheet offers an action while nothing is under way: a first
    /// download, or another go after a failure or a blocked attempt. Only
    /// supported hardware can retry a blocked attempt.
    private var offersAction: Bool {
        guard gemmaManager.isSupported else { return false }
        return switch gemmaManager.state {
        case .notDownloaded, .failed, .unavailable: true
        default: false
        }
    }

    private var offersFirstDownload: Bool {
        gemmaManager.state == .notDownloaded
    }

    var body: some View {
        VStack(spacing: Spacing.n16) {
            Spacer()

            if !creditsModel.hasUsableCredits {
                Button { showDownload = true } label: {
                    Text(Localized.Onboarding.Inference.offlineLink)
                        .typography(Typography.navTab)
                        .foregroundStyle(colors.text.standard.link)
                }
                .buttonStyle(.plain)

            } else {
                AppNotice(
                    tone: .info,
                    title: Localized.Relay.Credits.balance("\(creditsModel.totalCredits)"),
                    body: Localized.Relay.Credits.ready
                )
            }
            AppButton(creditsModel.hasUsableCredits ? Localized.Onboarding.Inference
                .continueButton : Localized.Relay.Credits.get) { useEigin() }
        }
        .onChange(of: scenePhase) {
            if scenePhase == .active { Task { await creditsModel.refresh() } }
        }
        .task { await creditsModel.onAppear() }
        .appSheet(
            isPresented: $showRelayConsent,
            title: AIConsentContent.Recipient.relay.title,
            description: AIConsentContent.Recipient.relay.description,
            fitsContent: true,
            onDismiss: {
                if !consentStore
                    .needsConsent(baseURL: ProviderPreset.relayBaseURL) { continueWithEigin() }
            }
        ) {
            AIConsentContent(
                recipient: .relay,
                onAllow: {
                    consentStore.allow(baseURL: ProviderPreset.relayBaseURL)
                    showRelayConsent = false
                },
                onDecline: { showRelayConsent = false }
            )
            .padding(.horizontal, Spacing.n16)
        }
        .appSheet(
            isPresented: $showCredits,
            title: Localized.Relay.Credits.get,
            description: Localized.Provider.Eigin.getCreditsDescription,
            fitsContent: true,
            onDismiss: { if creditsModel.checkSpendability() { onUseCloud() } }
        ) {
            GetCreditsSheetContent(model: creditsModel, onlyIfNeeded: true) {
                guard creditsModel.checkSpendability()
                else { creditsModel.error = Localized.Relay.Credits.notSpendable; return }
                showCredits = false
            }
        }
        .onChange(of: creditsModel.hasUsableCredits) { _, spendable in
            if spendable, showCredits, !creditsModel.isRestoring,
               creditsModel.error == nil { showCredits = false }
        }
        .appSheet(
            isPresented: $showDownload,
            title: Localized.Onboarding.Inference.offlineSheetTitle,
            description: gemmaManager.isSupported
                ? Localized.Onboarding.Inference.offlineSheetDescription
                : Localized.Provider.Local.unsupportedDescription,
            detents: [.medium],
            fitsContent: true
        ) {
            offlineSheet
        }
    }

    /// Uses Eigin Cloud, once sharing with the relay is allowed.
    private func useEigin() {
        if consentStore.needsConsent(baseURL: ProviderPreset.relayBaseURL) {
            showRelayConsent = true
        } else {
            continueWithEigin()
        }
    }

    /// Proceeds straight away when the user already has credits; otherwise
    /// presents the credits sheet to get some first.
    private func continueWithEigin() {
        if creditsModel.checkSpendability() {
            onUseCloud()
        } else {
            showCredits = true
        }
    }

    /// Explains local availability and offers downloads only on supported devices.
    private var offlineSheet: some View {
        VStack(spacing: Spacing.n24) {
            if gemmaManager.isSupported {
                AssetRow(asset: gemmaManager, showsAction: false)
            }

            Text(
                gemmaManager.isSupported
                    ? Localized.Onboarding.Inference.offlineSheetText
                    : Localized.Provider.Local.hardwareGuidance
            )
            .typography(Typography.description)
            .foregroundStyle(colors.text.standard.muted)
            .fixedSize(horizontal: false, vertical: true)

            if offersAction {
                AppButton(
                    offersFirstDownload
                        ? Localized.Common.Actions.download
                        : Localized.Common.Actions.retry
                ) {
                    Haptics.light()
                    Task { await gemmaManager.download() }
                }
            } else {
                AppButton(Localized.Onboarding.Inference.continueButton) {
                    showDownload = false
                }
            }
        }
        .padding(.horizontal, Spacing.n24)
    }
}

#Preview {
    OnboardingScaffold(
        progress: OnboardingStep.relaySetup.avatarProgress,
        title: Localized.Onboarding.Flow.Inference.title,
        text: Localized.Onboarding.Flow.Inference.text
    ) {
        OnboardingRelaySetup(onUseCloud: {})
    }
    .resolveTheme()
}
