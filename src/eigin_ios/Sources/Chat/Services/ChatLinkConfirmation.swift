import Foundation
import Observation

/// Validates chat destinations and opens them only after explicit confirmation.
@MainActor @Observable
final class ChatLinkConfirmation {
    private(set) var pending: URL?

    /// Stages a supported destination without navigating or fetching it.
    @discardableResult
    func request(_ url: URL) -> Bool {
        guard pending == nil, Self.isSupported(url) else { return false }
        pending = url
        return true
    }

    /// Dismisses the pending destination without opening it.
    func cancel() {
        pending = nil
    }

    /// Consumes the disclosed destination before dispatching it once.
    func confirm(open: (URL) -> Void) {
        guard let url = pending else { return }
        pending = nil
        open(url)
    }

    private static func isSupported(_ url: URL) -> Bool {
        guard let scheme = url.scheme?.lowercased(),
              let components = URLComponents(url: url, resolvingAgainstBaseURL: false),
              url.baseURL == nil
        else { return false }
        switch scheme {
        case "http", "https":
            return isWebDestination(components)
        case "mailto", "tel", "sms":
            return components.host == nil && !components.path.isEmpty
        case "shortcuts":
            return isNamedShortcut(components)
        default:
            // Chat cannot trigger app routes, OAuth callbacks, files, or unknown handlers.
            return false
        }
    }

    private static func isWebDestination(_ components: URLComponents) -> Bool {
        guard let host = components.host, !host.isEmpty,
              !host.contains(where: { $0.isWhitespace }),
              components.user == nil, components.password == nil
        else { return false }
        return components.port.map { (1 ... 65535).contains($0) } ?? true
    }

    private static func isNamedShortcut(_ components: URLComponents) -> Bool {
        guard components.host == "run-shortcut" || components.host == "open-shortcut",
              let names = components.queryItems?.filter({ $0.name == "name" }),
              names.count == 1, let name = names.first?.value
        else { return false }
        return !name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }
}
