import Factory
import SwiftUI

extension RelayProfile {
    var label: String {
        switch self {
        case .european: Localized.Relay.Preference.european
        case .claude: Localized.Relay.Preference.claude
        case .chatgpt: Localized.Relay.Preference.chatgpt
        }
    }

    fileprivate var detail: String {
        switch self {
        case .european: Localized.Relay.Preference.europeanDetail
        case .claude: Localized.Relay.Preference.claudeDetail
        case .chatgpt: Localized.Relay.Preference.chatgptDetail
        }
    }

    fileprivate var variant: AppVisualCardVariant {
        switch self {
        case .european: .european
        case .claude: .warm
        case .chatgpt: .soft
        }
    }

    fileprivate var icon: Image {
        switch self {
        case .european: Iconography.Illustration.europeanStars
        case .claude: Iconography.Provider.anthropic
        case .chatgpt: Iconography.Provider.openai
        }
    }
}

/// First-chat preference selection after consent and a spendable wallet.
struct RelayProfileScreen: View {
    let provider: () -> Provider
    let onSelect: (RelayProfile, Provider) -> Void
    @Injected(\.providerModelRefresher) private var refresher
    @State private var relay: Provider?
    @State private var loading = true
    @State private var failed = false
    @State private var showPrivacy = false

    var body: some View {
        VStack {
            if loading { ProgressView() }
            else if let relay, !failed, !RelayProfile.offered(by: relay).isEmpty {
                OnboardingCardCarousel(items: RelayProfile
                    .offered(by: relay))
                { profile, width, height in
                    AppVisualCard(
                        profile == .european ? Localized.Relay.Preference.goEuropean : profile
                            .label,
                        explainer: profile.detail,
                        symbol: profile.icon,
                        variant: profile.variant,
                        width: width,
                        height: height
                    ) { onSelect(profile, relay) }
                }
            } else {
                Text(failed ? Localized.Relay.Preference.loadFailed : Localized.Relay.Preference
                    .empty)
                AppButton(Localized.Common.Actions.retry) { Task { await load() } }
            }
            Button { showPrivacy = true } label: {
                Label { Text(Localized.Relay.Privacy.title) } icon: {
                    Iconography.Functional.lock.resizable().frame(
                        width: 14,
                        height: 14
                    )
                }
            }
        }
        .task { await load() }
        .appSheet(
            isPresented: $showPrivacy,
            title: Localized.Relay.Privacy.title,
            description: Localized.Relay.Privacy.text,
            fitsContent: true
        ) {
            AppRowsGroup(rows: [
                AppRowSpec(
                    title: Localized.Relay.Privacy.retention,
                    description: Localized.Relay.Privacy.retentionDetail,
                    icon: Iconography.Functional.lock,
                    accessory: .none
                ),
                AppRowSpec(
                    title: Localized.Relay.Privacy.training,
                    description: Localized.Relay.Privacy.trainingDetail,
                    icon: Iconography.Functional.sparkles,
                    accessory: .none
                ),
            ]).padding(.horizontal, Spacing.n16)
        }
    }

    private func load() async {
        loading = true
        defer { loading = false }
        let relay = provider()
        self.relay = relay
        do { try await refresher.refresh(relay); failed = false } catch { failed = true }
    }
}
