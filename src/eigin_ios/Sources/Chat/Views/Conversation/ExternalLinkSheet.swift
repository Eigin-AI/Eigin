import SwiftUI

/// Shared confirmation for destinations chosen by chat content.
struct ExternalLinkSheet: View {
    let url: URL
    let onOpen: () -> Void
    let onCancel: () -> Void

    @State private var expanded = false
    @Environment(\.colors) private var colors
    @Environment(\.horizontalSizeClass) private var sizeClass

    var body: some View {
        AppFittedSheet(
            header: {
                AppSheetHeader(title: Localized.ImageCard.leaveTitle, description: summary)
            },
            primary: {
                VStack(alignment: .leading, spacing: Spacing.n16) {
                    disclosure
                    VStack(spacing: Spacing.n8) {
                        AppButton(Localized.ImageCard.openLink, action: onOpen)
                        AppButton(
                            Localized.ImageCard.stayHere,
                            variant: .secondary,
                            action: onCancel
                        )
                    }
                    .padding(.horizontal, Spacing.n16)
                }
            }
        )
    }

    private var disclosure: some View {
        VStack(alignment: .leading, spacing: Spacing.n8) {
            Button {
                expanded.toggle()
            } label: {
                HStack(spacing: Spacing.n8) {
                    Text(expanded ? Localized.ChatLink.hide : Localized.ChatLink.show)
                    Image(systemName: expanded ? "chevron.up" : "chevron.down")
                }
                .typography(Typography.tag)
                .foregroundStyle(colors.text.standard.muted)
                .padding(.vertical, Spacing.n12)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .transaction { transaction in
                transaction.animation = nil
                transaction.disablesAnimations = true
            }

            if expanded {
                Text(verbatim: url.absoluteString)
                    .typography(Typography.code)
                    .foregroundStyle(colors.text.standard.base)
                    .lineLimit(6)
                    .truncationMode(.tail)
                    .textSelection(.enabled)
                    .accessibilityLabel(Text(verbatim: url.absoluteString))
                    .fixedSize(horizontal: false, vertical: true)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .environment(\.layoutDirection, .leftToRight)
            }
        }
        .padding(
            .horizontal,
            sizeClass == .regular
                ? Sizing.PageLayout.HeaderGrouping.Px.tablet
                : Sizing.PageLayout.HeaderGrouping.Px.mobile
        )
    }

    private var summary: String {
        switch url.scheme?.lowercased() {
        case "mailto": Localized.ChatLink.mail(url.path(percentEncoded: false))
        case "sms": Localized.ChatLink.message(url.path(percentEncoded: false))
        case "tel": Localized.ChatLink.call(url.path(percentEncoded: false))
        case "shortcuts": shortcutSummary
        default: Localized.ImageCard.leaveDescription(webDestination)
        }
    }

    private var webDestination: String {
        let host = url.host(percentEncoded: true) ?? ""
        let port = url.port.map { ":\($0)" } ?? ""
        let prefix = url.scheme?.lowercased() == "http" ? "http://" : ""
        return prefix + host + port
    }

    private var shortcutSummary: String {
        let components = URLComponents(url: url, resolvingAgainstBaseURL: false)
        let name = components?.queryItems?.first { $0.name == "name" }?.value ?? ""
        return url.host == "run-shortcut"
            ? Localized.ChatLink.runShortcut(name)
            : Localized.ChatLink.openShortcut(name)
    }
}

extension EnvironmentValues {
    @Entry var requestChatLink: ((URL) -> Bool)? = nil
}

/// Captures the original dispatcher outside the chat-only interception boundary.
private struct ChatLinkConfirmationModifier: ViewModifier {
    @Environment(\.openURL) private var openURL
    @Environment(\.requestChatLink) private var inheritedRequest
    @State private var confirmation = ChatLinkConfirmation()

    func body(content: Content) -> some View {
        if inheritedRequest != nil {
            content
        } else {
            confirmedContent(content)
        }
    }

    private func confirmedContent(_ content: Content) -> some View {
        content
            .environment(\.requestChatLink, confirmation.request)
            .environment(\.openURL, OpenURLAction { url in
                confirmation.request(url) ? .handled : .discarded
            })
            .sheet(isPresented: Binding(
                get: { confirmation.pending != nil },
                set: { if !$0 { confirmation.cancel() } }
            )) {
                if let url = confirmation.pending {
                    ExternalLinkSheet(
                        url: url,
                        onOpen: { confirmation.confirm { openURL($0) } },
                        onCancel: confirmation.cancel
                    )
                }
            }
    }
}

extension View {
    /// Requires explicit confirmation before chat content opens a URL.
    func confirmChatLinks() -> some View {
        modifier(ChatLinkConfirmationModifier())
    }
}
