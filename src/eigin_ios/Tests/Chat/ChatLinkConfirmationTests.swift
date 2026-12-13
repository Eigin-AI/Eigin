@testable import Eigin
import Foundation
import Testing

@MainActor
@Suite("Chat link confirmation")
struct ChatLinkConfirmationTests {
    @Test(arguments: [
        "https://example.com/path?token=abc#section",
        "http://example.com:8080/path",
        "mailto:person@example.com?subject=Hello",
        "tel:+4512345678",
        "sms:+4512345678?body=Hello",
        "shortcuts://run-shortcut?name=Example",
        "shortcuts://open-shortcut?name=Example",
    ])
    func requiresConfirmation(destination: String) throws {
        let url = try #require(URL(string: destination))
        let confirmation = ChatLinkConfirmation()
        var opened: [URL] = []

        #expect(confirmation.request(url))
        #expect(confirmation.pending == url)
        #expect(opened.isEmpty)

        confirmation.confirm { opened.append($0) }
        #expect(opened == [url])
        #expect(confirmation.pending == nil)
        confirmation.confirm { opened.append($0) }
        #expect(opened == [url])
    }

    @Test func cancelDoesNotDispatch() throws {
        let confirmation = ChatLinkConfirmation()
        let url = try #require(URL(string: "https://example.com"))
        var opened: [URL] = []
        confirmation.request(url)
        confirmation.cancel()
        confirmation.confirm { opened.append($0) }
        #expect(confirmation.pending == nil)
        #expect(opened.isEmpty)
    }

    @Test(arguments: [
        "eigin://open", "eigin://new-chat", "eigin://dictation-chat",
        "eigin://live-call-chat", "eigin://photo-chat",
        "ai.eigin://oauth/callback?code=untrusted",
        "javascript:alert(1)", "data:text/html,test", "file:///etc/hosts",
        "unknown://example.com", "relative/path", "https:///path", "https:",
        "https://user:password@example.com", "https://example.com:99999",
        "mailto:", "tel:", "sms:", "shortcuts://unknown-action",
        "shortcuts://run-shortcut", "shortcuts://open-shortcut",
        "shortcuts://run-shortcut?name=", "shortcuts://open-shortcut?name=",
        "shortcuts://run-shortcut?name=%20", "shortcuts://run-shortcut?name",
        "shortcuts://run-shortcut?name=One&name=Two",
    ])
    func rejectsUnsupportedDestinations(destination: String) throws {
        let url = try #require(URL(string: destination))
        let confirmation = ChatLinkConfirmation()
        var opened: [URL] = []
        #expect(!confirmation.request(url))
        #expect(confirmation.pending == nil)
        confirmation.confirm { opened.append($0) }
        #expect(opened.isEmpty)
    }

    @Test func pendingDestinationCannotBeReplaced() throws {
        let confirmation = ChatLinkConfirmation()
        let disclosed = try #require(URL(string: "https://disclosed.example"))
        let replacement = try #require(URL(string: "https://replacement.example"))
        #expect(confirmation.request(disclosed))
        #expect(!confirmation.request(replacement))
        var opened: URL?
        confirmation.confirm { opened = $0 }
        #expect(opened == disclosed)
        #expect(confirmation.request(replacement))
    }

    @Test func preservesCompleteEncodedDestination() throws {
        let destination = "https://actual.example/a%2Fb?next=https%3A%2F%2Fother.example&value="
            + String(repeating: "abc%20", count: 300) + "#fragment"
        let url = try #require(URL(string: destination))
        let confirmation = ChatLinkConfirmation()
        confirmation.request(url)
        #expect(confirmation.pending?.absoluteString == destination)
        var opened: URL?
        confirmation.confirm { opened = $0 }
        #expect(opened?.absoluteString == destination)
    }
}
