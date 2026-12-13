import Factory
import SwiftUI

/// Acquires credits first; permission to share is requested only before chat.
struct OnboardingRelaySetup: View {
    let onUseCloud: () async throws -> Void
    @Environment(\.scenePhase) private var scenePhase
    @Environment(\.colors) private var colors
    @Injected(\.gemmaModelManager) private var gemmaManager: any GemmaModelManaging
    @Injected(\.aiConsentStore) private var consentStore
    @State private var creditsModel = EiginCreditsModel()
    @State private var starter = OnboardingCreditsModel()
    @State private var showRelayConsent = false
    @State private var showCredits = false
    @State private var showDownload = false
    @State private var showDetails = false
    @State private var connecting = false
    @State private var request: Task<Void, Never>?

    private var busy: Bool {
        starter.isWorking || connecting
    }

    private var offersAction: Bool {
        guard gemmaManager.isSupported else { return false }
        return switch gemmaManager.state {
        case .notDownloaded, .failed, .unavailable: true
        default: false
        }
    }

    private var primaryLabel: String {
        if starter.isClaiming { return Localized.Onboarding.Starter.claiming }
        if starter.isWorking || starter
            .state == .checking { return Localized.Onboarding.Starter.checking }
        return switch starter.state {
        case .available: Localized.Onboarding.Starter.claim
        case .ready, .purchased: Localized.Onboarding.Inference.continueButton
        case .checking: Localized.Onboarding.Starter.checking
        case .unavailable: Localized.Relay.Credits.get
        }
    }

    var body: some View {
        VStack(spacing: Spacing.n16) {
            Spacer()
            status.frame(minHeight: 144, alignment: .bottom)
            if let error = starter.error {
                Text(error).typography(Typography.description)
                    .foregroundStyle(colors.text.standard.muted)
            }
            AppButton(primaryLabel) { primaryAction() }
                .disabled(busy || starter.state == .checking)
            AppButton(Localized.Onboarding.Starter.download, variant: .secondary) {
                showDownload = true
            }
        }
        .task { await starter.refresh() }
        .onDisappear { request?.cancel(); starter.cancel() }
        .onChange(of: scenePhase) {
            if scenePhase == .active, !busy { request = Task { await starter.refresh() } }
        }
        .appSheet(
            isPresented: $showRelayConsent,
            title: AIConsentContent.Recipient.relay.title,
            description: AIConsentContent.Recipient.relay.description,
            fitsContent: true
        ) {
            AIConsentContent(
                recipient: .relay,
                onAllow: {
                    consentStore.allow(baseURL: ProviderPreset.relayBaseURL)
                    showRelayConsent = false
                    continueWithEigin()
                },
                onDecline: { showRelayConsent = false }
            ).padding(.horizontal, Spacing.n16)
        }
        .appSheet(
            isPresented: $showCredits,
            title: Localized.Relay.Credits.get,
            description: Localized.Provider.Eigin.getCreditsDescription,
            fitsContent: true,
            onDismiss: {
                if creditsModel.restoredStarterOffer == nil {
                    request = Task { await starter.refresh(superseding: true) }
                }
            }
        ) {
            GetCreditsSheetContent(model: creditsModel, onlyIfNeeded: true) {
                starter.acquisitionCompleted(
                    wallet: creditsModel.acquiredWallet,
                    offer: creditsModel.restoredStarterOffer
                )
                showCredits = false
            }
        }
        .appSheet(
            isPresented: $showDetails,
            title: Localized.Onboarding.Starter.detailsTitle,
            description: Localized.Onboarding.Starter.detailsIntro,
            fitsContent: true
        ) {
            StarterCreditDetails(validity: starterValidity).padding(.horizontal, Spacing.n16)
        }
        .appSheet(
            isPresented: $showDownload,
            title: Localized.Onboarding.Inference.offlineSheetTitle,
            description: gemmaManager.isSupported
                ? Localized.Onboarding.Inference.offlineSheetDescription
                : Localized.Provider.Local.unsupportedDescription,
            detents: [.medium], fitsContent: true
        ) { offlineSheet }
    }

    @ViewBuilder private var status: some View {
        if starter.isWorking || starter.state == .checking {
            Color.clear.frame(height: 0)
        } else {
            switch starter.state {
            case .available(let offer):
                notice(
                    title: Localized.Onboarding.Starter.offerTitle("\(offer.credits)"),
                    body: Localized.Onboarding.Starter.offerBody
                )
            case .ready(let wallet):
                notice(
                    title: Localized.Onboarding.Starter.readyTitle("\(wallet.credits)"),
                    body: Localized.Onboarding.Starter
                        .readyBody("\(wallet.remainingStarterDays)")
                )
            default: Color.clear.frame(height: 0)
            }
        }
    }

    private var starterValidity: String {
        switch starter.state {
        case .available(let offer): Localized.Onboarding.Starter.expiryBody("\(offer.validityDays)")
        case .ready(let wallet): Localized.Onboarding.Starter
            .remainingValidity("\(wallet.remainingStarterDays)")
        default: Localized.Onboarding.Starter.expiryGeneral
        }
    }

    private func notice(title: String, body: String) -> some View {
        Button { showDetails = true } label: { AppNotice(tone: .info, title: title, body: body) }
            .buttonStyle(.plain)
    }

    private func primaryAction() {
        guard !busy else { return }
        switch starter.state {
        case .available: request = Task { await starter.claim() }
        case .unavailable: showCredits = true
        case .ready, .purchased:
            if consentStore.needsConsent(baseURL: ProviderPreset.relayBaseURL) {
                showRelayConsent = true
            } else { continueWithEigin() }
        case .checking: break
        }
    }

    private func continueWithEigin() {
        guard !connecting else { return }
        connecting = true
        starter.error = nil
        request = Task {
            defer { connecting = false }
            do {
                try await starter.prepareContinue()
                try await onUseCloud()
            } catch {
                guard !Task.isCancelled else { return }
                starter.error = error is NoEligibleRelayModel
                    ? Localized.Relay.Preference.unavailable : Localized.Provider.Eigin
                    .purchaseRetry
            }
        }
    }

    private var offlineSheet: some View {
        VStack(spacing: Spacing.n24) {
            if gemmaManager.isSupported { AssetRow(asset: gemmaManager, showsAction: false) }
            Text(gemmaManager.isSupported ? Localized.Onboarding.Inference.offlineSheetText
                : Localized.Provider.Local.hardwareGuidance)
                .typography(Typography.description)
                .foregroundStyle(colors.text.standard.muted)
                .fixedSize(horizontal: false, vertical: true)
            if offersAction {
                AppButton(gemmaManager.state == .notDownloaded ? Localized.Common.Actions
                    .download : Localized.Common.Actions.retry)
                {
                    Haptics.light()
                    Task { await gemmaManager.download() }
                }
            } else {
                AppButton(Localized.Onboarding.Inference.continueButton) { showDownload = false }
            }
        }.padding(.horizontal, Spacing.n24)
    }
}

private struct StarterCreditDetails: View {
    let validity: String

    var body: some View {
        AppRowsGroup(rows: [
            AppRowSpec(
                title: Localized.Onboarding.Starter.privacyTitle,
                description: Localized.Onboarding.Starter.privacyBody,
                icon: Iconography.Functional.lock,
                accessory: .none
            ),
            AppRowSpec(
                title: Localized.Onboarding.Starter.agentTitle,
                description: Localized.Onboarding.Starter.agentBody,
                icon: Iconography.Functional.avatar,
                accessory: .none
            ),
            AppRowSpec(
                title: Localized.Onboarding.Starter.expiryTitle,
                description: validity,
                icon: Iconography.Functional.timer,
                accessory: .none
            ),
        ])
    }
}
