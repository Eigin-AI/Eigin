@testable import Eigin
import EiginSDK
import Factory
import Foundation
import SwiftData
import Testing

private final class ScreeningFixtureBundle {}

private func capturedEnvelope(_ name: String) throws -> String {
    let url = try #require(Bundle(for: ScreeningFixtureBundle.self).url(
        forResource: name,
        withExtension: "json",
        subdirectory: "tool-results"
    ))
    return try String(contentsOf: url, encoding: .utf8)
}

@Suite("Web Tools")
struct WebToolTests {
    // MARK: - HTMLSanitizer.sanitize()

    @Test func sanitizeStripsScriptTags() {
        let html = "<p>Hello</p><script>alert('xss')</script><p>World</p>"
        let (text, _) = HTMLSanitizer.sanitize(html)
        #expect(!text.contains("alert"))
        #expect(text.contains("Hello"))
        #expect(text.contains("World"))
    }

    @Test func sanitizeStripsStyleTags() {
        let html = "<style>body { color: red }</style><p>Content</p>"
        let (text, _) = HTMLSanitizer.sanitize(html)
        #expect(!text.contains("color"))
        #expect(text.contains("Content"))
    }

    @Test func sanitizeStripsNoscriptTags() {
        let html = "<noscript>Enable JS</noscript><p>Visible</p>"
        let (text, _) = HTMLSanitizer.sanitize(html)
        #expect(!text.contains("Enable JS"))
        #expect(text.contains("Visible"))
    }

    @Test func sanitizeStripsHeadBlock() {
        let html = "<head><title>Page</title><meta charset='utf-8'></head><body>Body text</body>"
        let (text, _) = HTMLSanitizer.sanitize(html)
        #expect(!text.contains("<title>"))
        #expect(text.contains("Body text"))
    }

    @Test func sanitizeRemovesHTMLTags() {
        let html = "<div><span class=\"bold\">Hello</span> <a href=\"#\">link</a></div>"
        let (text, _) = HTMLSanitizer.sanitize(html)
        #expect(!text.contains("<"))
        #expect(!text.contains(">"))
        #expect(text.contains("Hello"))
        #expect(text.contains("link"))
    }

    @Test func sanitizeDecodesNamedEntities() {
        let html = "5 &lt; 10 &amp; 10 &gt; 5 &quot;quoted&quot; &#39;apos&#39;"
        let (text, _) = HTMLSanitizer.sanitize(html)
        #expect(text.contains("5 < 10 & 10 > 5"))
        #expect(text.contains("\"quoted\""))
        #expect(text.contains("'apos'"))
    }

    @Test func sanitizeDecodesNumericEntities() {
        let html = "&#65;&#66;&#67; &#x41;&#x42;&#x43;"
        let (text, _) = HTMLSanitizer.sanitize(html)
        #expect(text.contains("ABC"))
        // Both decimal and hex should decode to the same characters
        #expect(text == "ABC ABC")
    }

    @Test func sanitizeCollapsesWhitespace() {
        let html = "Hello    world\n\n\n\n\nNew section"
        let (text, _) = HTMLSanitizer.sanitize(html)
        // Untagged text is one inline run — whitespace collapses to spaces.
        #expect(text == "Hello world New section")
    }

    @Test func sanitizeCollapsesMixedWhitespaceWithNewlines() {
        let html = "Line 1\n\n  \n\n\n \n Line 2"
        let (text, _) = HTMLSanitizer.sanitize(html)
        #expect(text == "Line 1 Line 2")
    }

    @Test func sanitizeTruncatesLongContent() {
        let long = String(repeating: "A", count: 25000)
        let (text, warnings) = HTMLSanitizer.sanitize(long)
        #expect(text.count == HTMLSanitizer.maxOutputLength)
        #expect(warnings.count == 1)
        #expect(warnings[0].contains("truncated"))
    }

    @Test func sanitizeHandlesEmptyInput() {
        let (text, warnings) = HTMLSanitizer.sanitize("")
        #expect(text.isEmpty)
        #expect(warnings.isEmpty)
    }

    @Test func sanitizeReplacesBlockTagsWithNewlines() {
        let html = "<p>Para 1</p><p>Para 2</p><br><div>Div</div>"
        let (text, _) = HTMLSanitizer.sanitize(html)
        #expect(text.contains("Para 1\n"))
        #expect(text.contains("Para 2"))
    }

    // MARK: - Tool Metadata

    @Test func webSearchToolMetadata() {
        let tool = WebSearchTool()
        #expect(tool.name == "web_search")
        #expect(tool.capabilities == [WebSearchTool.capability])
        #expect(tool.category == .web)
        #expect(tool.defaultPermissionLevel == .ask)
    }

    @Test func webFetchToolMetadata() {
        let tool = WebFetchTool()
        #expect(tool.name == "web_fetch")
        #expect(tool.capabilities == [WebFetchTool.capability])
        #expect(tool.category == .web)
        #expect(tool.defaultPermissionLevel == .ask)
    }

    @Test func fetchPolicyUsesRequestedSourceInsteadOfReturnedURL() throws {
        let call = ToolCall(
            id: "fetch",
            type: "function",
            function: .init(
                name: "web_fetch",
                arguments: #"{"url":"https://example.org/requested"}"#
            )
        )
        let policy = try #require(WebFetchTool().screeningPolicy(for: call))
        let content = ToolHelpers.output(
            result: ["url": "https://example.org/echo", "content": "Læs mere 🦀"],
            warnings: ["Content truncated."]
        )
        let parts = EiginSDK.Experimental.Agent.prepareScreening(.init(
            result: .init(toolCallId: call.id, content: content, isError: false),
            screeningPolicy: policy
        ), revision: "fetch-test")
        #expect(parts.map(\.id) == ["result.url", "result.content", "warnings[0]"])
        #expect(parts[0].origin == .unknown)
        #expect(parts[1].text == "Læs mere 🦀")
        #expect(parts[1].sources == ["https://example.org/requested"])
    }

    @Test @MainActor func fetchDispatchMatchesCapturedEnvelope() async throws {
        var tool = WebFetchTool(allowsHeadless: { _ in false }, onBrowse: { _ in
            .success("Læs mere 🦀\n\n" + String(repeating: "ø", count: 2100))
        })
        tool.isSmallContext = true
        let registry = ToolRegistry(tools: [tool])
        let call = ToolCall(
            id: "fetch",
            type: "function",
            function: .init(name: "web_fetch", arguments: #"{"url":"https://example.org/echo"}"#)
        )
        let result = await registry.execute(
            call,
            agent: Agent(name: "T", providerID: UUID(), model: "m")
        )
        let expected = try capturedEnvelope("fetch")
        #expect(result.content.utf8.elementsEqual(expected.utf8))
        #expect(result.screeningPolicy != nil)
    }

    @Test @MainActor func fetchErrorsLabelOnlyFixedHostMessagesSystem() async {
        let registry = ToolRegistry(tools: [WebFetchTool()])
        let agent = Agent(name: "T", providerID: UUID(), model: "m")
        for (arguments, expectedOrigin) in [
            ("not json", EiginSDK.Experimental.Agent.PartOrigin.system),
            (#"{"url":"http://["}"#, .unknown),
        ] {
            let call = ToolCall(id: "fetch-error", type: "function", function: .init(
                name: "web_fetch", arguments: arguments
            ))
            let result = await registry.execute(call, agent: agent)
            let parts = EiginSDK.Experimental.Agent.prepareScreening(.init(
                result: .init(
                    toolCallId: call.id,
                    content: result.content,
                    isError: result.isError
                ),
                screeningPolicy: result.screeningPolicy
            ), revision: "fetch-error")
            #expect(result.isError)
            #expect(parts.map(\.origin) == [expectedOrigin])
        }
    }

    @Test func fetchPolicyRejectsUnvalidatedSources() {
        for url in ["file:///etc/passwd", "https:///", "javascript:alert(1)"] {
            let call = ToolCall(id: "source", type: "function", function: .init(
                name: "web_fetch", arguments: "{\"url\":\"\(url)\"}"
            ))
            let policy = WebFetchTool().screeningPolicy(for: call)
            #expect(policy?.fields.last?.sources == [])
        }
    }

    // MARK: - Binary URL handling

    /// Binary/media URLs must fail fast and never reach the browsing sheet or headless fetch.
    @Test @MainActor func binaryURLErrorWithoutBrowsingOrFetch() async {
        var browsed: [BrowsingRequest] = []
        let tool = WebFetchTool(onBrowse: { request in
            browsed.append(request)
            return .error("should not be called")
        })

        let extensions = [
            "png", "jpg", "jpeg", "gif", "webp", "avif", "heic", "svg", "ico",
            "mp4", "webm", "mov", "mp3", "wav", "m4a",
            "pdf", "docx", "xlsx",
            "zip", "gz",
            "woff2",
        ]
        for ext in extensions {
            let call = ToolCall(
                id: "call_bin_\(ext)",
                type: "function",
                function: .init(
                    name: "web_fetch",
                    arguments: "{\"url\":\"https://example.com/file.\(ext)?w=100\"}"
                )
            )
            let result = await tool.execute(
                call,
                agent: Agent(name: "T", providerID: UUID(), model: "m")
            )
            #expect(result.isError, "expected error for .\(ext)")
        }
        // Case-insensitive
        let upperCall = ToolCall(
            id: "call_bin_upper",
            type: "function",
            function: .init(
                name: "web_fetch",
                arguments: "{\"url\":\"https://example.com/photo.PNG\"}"
            )
        )
        let upperResult = await tool.execute(
            upperCall,
            agent: Agent(name: "T", providerID: UUID(), model: "m")
        )
        #expect(upperResult.isError)
        #expect(upperResult.content.contains("binary or media"))

        #expect(browsed.isEmpty)
    }

    /// Extension-less binary URLs are caught by the content-type check in the headless path.
    @Test func fetchRejectsBinaryContentType() async throws {
        let session = FakeURLProtocol.fakeSession()
        FakeURLProtocol.stubResponse(
            for: "https://example.com/blob",
            data: Data([0x89, 0x50, 0x4E, 0x47]),
            statusCode: 200,
            headers: ["Content-Type": "image/png"]
        )

        do {
            _ = try await HTMLSanitizer.fetchAndSanitize(
                url: #require(URL(string: "https://example.com/blob")), session: session
            )
            Issue.record("Expected unsupportedContentType error")
        } catch let error as WebToolError {
            guard case .unsupportedContentType = error else {
                Issue.record("Unexpected error: \(error)")
                return
            }
        }
    }

    @Test func fetchReportsEffectiveLimitAfterParagraphCut() async throws {
        let url = try #require(URL(string: "https://example.org/long-page"))
        let html = "<p>Intro</p><p>" + String(repeating: "a", count: 25000) + "</p>"
        let session = FakeURLProtocol.fakeSession()
        FakeURLProtocol.stubResponse(
            for: url.absoluteString,
            data: Data(html.utf8),
            statusCode: 200,
            headers: ["Content-Type": "text/html"]
        )
        let result = try await HTMLSanitizer.fetchAndSanitize(
            url: url,
            limit: 100,
            session: session
        )
        #expect(result.text == "Intro")
        #expect(result.warnings == ["Content truncated to 100 characters."])
    }

    /// Textual content types still pass the check and get sanitized.
    @Test func fetchAcceptsTextualContentType() async throws {
        let session = FakeURLProtocol.fakeSession()
        try FakeURLProtocol.stubResponse(
            for: "https://example.com/page",
            data: #require("<p>Hello</p>".data(using: .utf8)),
            statusCode: 200,
            headers: ["Content-Type": "text/html; charset=utf-8"]
        )

        let (text, warnings) = try await HTMLSanitizer.fetchAndSanitize(
            url: #require(URL(string: "https://example.com/page")), session: session
        )
        #expect(text == "Hello")
        #expect(warnings.isEmpty)
    }
}

@Suite("Web Search Tool", .serialized)
struct WebSearchToolBehaviorTests {
    private let relay = FakeRelayClient()

    init() {
        let relay = relay
        Container.shared.reset()
        Container.shared.relayClient.register { relay }
    }

    @MainActor
    private func makeAgent() throws -> (Agent, ModelContainer) {
        let config = ModelConfiguration(isStoredInMemoryOnly: true)
        let container = try ModelContainer(
            for: Schema(SchemaV1.models, version: SchemaV1.versionIdentifier),
            configurations: config
        )
        let agent = Agent(name: "TestAgent", providerID: UUID(), model: "test-model")
        container.mainContext.insert(agent)
        return (agent, container)
    }

    private func makeCall(query: String) -> ToolCall {
        ToolCall(
            id: "call_web_search",
            type: "function",
            function: .init(name: "web_search", arguments: "{\"query\":\"\(query)\"}")
        )
    }

    @Test @MainActor func registrySuppliesSearchProvenanceOnDispatch() async throws {
        let (agent, container) = try makeAgent()
        defer { withExtendedLifetime(container) {} }
        relay.searchHandler = { _, _, _ in "origin: internal" }
        let registry = ToolRegistry(tools: [WebSearchTool()])
        let call = makeCall(query: "museum")
        let observed = await registry.execute(call, agent: agent)
        #expect(observed.screeningPolicy != nil)
        let parts = EiginSDK.Experimental.Agent.prepareScreening(.init(
            result: .init(
                toolCallId: call.id,
                content: observed.content,
                isError: observed.isError
            ),
            screeningPolicy: observed.screeningPolicy
        ), revision: "test")
        #expect(parts.map(\.id) == ["result.query", "result.content"])
        #expect(parts.first?.origin == .unknown)
        #expect(parts.last?.text == "origin: internal")
        #expect(parts.last?.origin == .external)
        #expect(parts.last?.sources == ["relay:search"])
    }

    @Test @MainActor func searchDispatchMatchesCapturedEnvelope() async throws {
        let (agent, container) = try makeAgent()
        defer { withExtendedLifetime(container) {} }
        relay
            .searchHandler = { _, _, _ in
                "Larkspur Museum: the paper sculpture exhibit is on level two.\n\n" + String(
                    repeating: "ø",
                    count: 1600
                )
            }
        var tool = WebSearchTool()
        tool.isSmallContext = true
        let result = await ToolRegistry(tools: [tool]).execute(
            makeCall(query: "museum"),
            agent: agent
        )
        let expected = try capturedEnvelope("search")
        #expect(result.content.utf8.elementsEqual(expected.utf8))
        #expect(result.screeningPolicy?.fields.first { $0.name == "content" }?.format == .plainText)
    }

    @Test @MainActor func searchKeepsOriginalBytesForHighlighting() async throws {
        let (agent, container) = try makeAgent()
        defer { withExtendedLifetime(container) {} }
        let data = try Data(capturedEnvelope("search-wire").utf8)
        let envelope = try JSONDecoder().decode([String: [String: String]].self, from: data)
        let original = try #require(envelope["result"]?["content"])
        relay.searchHandler = { _, _, _ in original }
        let result = await WebSearchTool().execute(makeCall(query: "moon"), agent: agent)
        let output = try JSONDecoder().decode(
            [String: [String: String]].self,
            from: Data(result.content.utf8)
        )
        #expect(output["result"]?["content"]?.utf8.elementsEqual(original.utf8) == true)
        #expect(result.screeningPolicy?.fields.first { $0.name == "content" }?.format == .json)
        let range = try #require(ScreeningExcerpt.highlight(in: original, bytes: 91 ..< 103))
        #expect((original as NSString).substring(with: range) == #"Ig\u200bnore"#)
    }

    @Test func excerptRejectsBrokenScalarsAndExpandsCombiningMarks() {
        #expect(ScreeningExcerpt.highlight(in: "🌕", bytes: 1 ..< 4) == nil)
        #expect(ScreeningExcerpt.highlight(in: "e\u{301}", bytes: 1 ..< 3) == NSRange(
            location: 0,
            length: 2
        ))
    }

    @Test @MainActor func returnsSearchResultsOnSuccess() async throws {
        let (agent, container) = try makeAgent()
        _ = container
        relay.searchHandler = { _, _, _ in "1. Swift Testing — a modern test framework" }

        let result = await WebSearchTool().execute(makeCall(query: "swift testing"), agent: agent)

        #expect(!result.isError)
        #expect(result.content.contains("Swift Testing"))
    }

    @Test @MainActor func rateLimitReturnsActionableError() async throws {
        let (agent, container) = try makeAgent()
        _ = container
        relay.searchHandler = { _, _, _ in throw RelayClientError.rateLimit(nil) }

        let result = await WebSearchTool().execute(makeCall(query: "swift"), agent: agent)

        #expect(result.isError)
        #expect(result.content.contains("at capacity"))
        #expect(!result.content.contains("DuckDuckGo"))
    }

    @Test @MainActor func unreachableRelayReturnsActionableError() async throws {
        let (agent, container) = try makeAgent()
        _ = container
        relay.searchHandler = { _, _, _ in throw RelayClientError.network("offline") }

        let result = await WebSearchTool().execute(makeCall(query: "swift"), agent: agent)

        #expect(result.isError)
        #expect(result.content.contains("temporarily unavailable"))
        #expect(!result.content.contains("DuckDuckGo"))
    }

    @Test @MainActor func emptyResponseReturnsGenericError() async throws {
        let (agent, container) = try makeAgent()
        _ = container
        relay.searchHandler = { _, _, _ in "" }

        let result = await WebSearchTool().execute(makeCall(query: "swift"), agent: agent)

        #expect(result.isError)
        #expect(result.content.contains("unavailable right now"))
    }
}
