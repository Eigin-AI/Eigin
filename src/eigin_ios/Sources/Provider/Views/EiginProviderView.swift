import Factory
import SwiftData
import SwiftUI

/// The Eigin Relay screen: the balance as the first fact, what the relay is,
/// and the one button that buys more.
///
/// Reached from the permanent Eigin Relay row in ``ConnectionsView``. An
/// empty account is the one state that stops Eigin working, so the header
/// says so and the button below answers it — the notice never carries its own
/// action beyond being a shortcut to it.
struct EiginProviderView: View {
    @Environment(\.colors) private var colors
    @Environment(\.dismiss) private var dismiss
    @Query private var providers: [Provider]
    @Injected(\.relayProfileStore) private var preference
    @Injected(\.providerModelRefresher) private var refresher
    private var relay: Provider? {
        providers.first { ProviderPreset.isRelay($0.baseURL) }
    }

    @State private var model = EiginCreditsModel()
    @State private var showPurchase = false
    @State private var showInfo = false

    var body: some View {
        VStack(spacing: 0) {
            AppNavigationHeader(
                title: Localized.Provider.Eigin.title,
                leading: {
                    AppActionButton(
                        icon: Iconography.Functional.Arrow.left,
                        variant: .open,
                        size: .medium,
                        action: { dismiss() }
                    )
                }
            )
            GeometryReader { viewport in
                SoftEdgeScrollView {
                    relayContent.frame(minHeight: viewport.size.height)
                }
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(colors.surface.standard.base.ignoresSafeArea())
        .toolbar(.hidden, for: .navigationBar)
        .animation(Animations.smooth, value: model.totalCredits)
        .task { await model.onAppear() }
        .task(id: relay?.id) { if let relay { _ = try? await refresher.refresh(relay) } }
        .appSheet(
            isPresented: $showPurchase,
            title: Localized.Provider.Eigin.getCreditsTitle,
            description: Localized.Provider.Eigin.getCreditsDescription,
            detents: [.medium, .large]
        ) {
            GetCreditsSheetContent(model: model) { showPurchase = false }
        }
        .appSheet(
            isPresented: $showInfo,
            title: Localized.Provider.Eigin.infoTitle,
            description: Localized.Provider.Eigin.infoDescription,
            fitsContent: true
        ) {
            EiginRelayInfoSheetContent()
        }
    }

    private var relayContent: some View {
        VStack(spacing: 0) {
            VStack(spacing: Sizing.PageLayout.gap) {
                AppIdentityHeader(
                    name: Localized.Provider.Eigin.title,
                    kind: Localized.Provider.Eigin.rowSubtitle,
                    state: connectionState,
                    status: statusLabel
                ) {
                    AppBrandAvatar(size: 64)
                }

                if let notice { notice }

                facts
            }

            Spacer(minLength: Spacing.n16)

            AppButton(Localized.Provider.Eigin.getMoreCredits, variant: .spot) {
                showPurchase = true
            }
        }
        .padding(.horizontal, Spacing.n16)
        .padding(.top, Spacing.n8)
        .padding(.bottom, Spacing.n16)
    }

    // MARK: - Credit state

    /// Empty is yours to fix (the button answers it); low is a heads-up;
    /// anything else is simply up.
    private enum CreditState {
        case empty
        case runningLow
        case fine
    }

    private var creditState: CreditState {
        switch model.totalCredits {
        case ..<1: .empty
        case ..<100: .runningLow
        default: .fine
        }
    }

    private var connectionState: ConnectionState {
        creditState == .empty ? .attention : .connected
    }

    private var statusLabel: String {
        switch creditState {
        case .empty: Localized.Provider.Relay.Status.outOfCredits
        default: Localized.Provider.Relay.Status.ready
        }
    }

    /// The notice raises the problem; the screen's primary button answers it.
    private var notice: AppNotice? {
        switch creditState {
        case .empty:
            AppNotice(
                tone: .warning,
                title: Localized.Provider.Relay.Notice.pausedTitle,
                body: Localized.Provider.Relay.Notice.pausedBody,
                action: { showPurchase = true }
            )
        case .runningLow:
            AppNotice(
                tone: .info,
                title: Localized.Provider.Relay.Notice.runningLowTitle,
                body: Localized.Provider.Relay.Notice.runningLowBody
            )
        case .fine:
            nil
        }
    }

    // MARK: - Facts

    private var facts: some View {
        let offered = RelayProfile.offered(by: relay)
        let starterCredits = model.starterWallets.reduce(0) { $0 + $1.credits }
        return AppContentGroup {
            if starterCredits > 0 {
                AppRow(AppRowSpec(
                    title: Localized.Provider.Relay.Facts.starterCredits,
                    value: "\(starterCredits)",
                    accessory: .none
                ))
                RowHairline()
            }
            AppRow(AppRowSpec(
                title: Localized.Provider.Relay.Facts.purchasedCredits,
                value: "\(model.purchasedCredits)",
                accessory: .none
            ))
            RowHairline()
            AppOptionPicker(
                title: Localized.Relay.Preference.label,
                variant: .open,
                description: preference.current?.label ?? preference.id,
                options: offered.map { AppOption($0.label, value: $0.rawValue) },
                selection: preference.id
            ) { id in
                if let profile = RelayProfile(rawValue: id),
                   RelayProfile.offered(by: relay).contains(profile) { preference.select(profile) }
            }
            if !offered.contains(where: { $0 == preference.current }) {
                AppRow(AppRowSpec(
                    title: Localized.Common.Actions.retry,
                    description: Localized.Relay.Preference.unavailable,
                    action: { Task { if let relay { _ = try? await refresher.refresh(relay) } } }
                ))
            }
            RowHairline()
            AppRow(AppRowSpec(
                title: Localized.Provider.Relay.Facts.howItWorks,
                tone: .muted,
                action: { showInfo = true }
            ))
        }
    }
}

#Preview {
    NavigationStack {
        EiginProviderView()
    }
    .previewEnvironment()
}
