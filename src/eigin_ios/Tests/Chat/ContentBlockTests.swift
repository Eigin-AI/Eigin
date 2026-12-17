@testable import Eigin
import Testing

@Suite("Chat display blocks")
struct ContentBlockTests {
    @Test func prewarmsOnlyBlocksDrawnByTheMarkdownRenderer() {
        let reply = "# Title\nIntro\n- first\n---\n```swift\nlet a = 1\n```\n![Map](url)"
        let blocks = ContentBlock.split(reply, messageID: "m")
        let markdown = blocks.filter { $0.kind.usesMarkdownRenderer }
        #expect(markdown.map(\.text) == ["Intro", "- first"])
        #expect(markdown.map(\.id) == ["m-block-1", "m-block-2"])
    }

    @Test func nativeAttributionUsesTheStreamingMessageIdentity() {
        let payload = #"{"type":"attribution","source":"apple-weather"}"#
        let prefix = "Rain\n```eigin\n\(payload)"
        let pending = ContentBlock.split(prefix, messageID: "m", isStreaming: true)
        #expect(pending.map(\.id) == ["m-block-0"])

        let complete = ContentBlock.split(prefix + "\n```", messageID: "m")
        #expect(complete == [
            ContentBlock(id: "m-block-0", kind: .paragraph, text: "Rain", language: nil),
            ContentBlock(
                id: "m-block-1",
                kind: .eigin(source: .appleWeather),
                text: payload,
                language: nil
            ),
        ])
        #expect(complete.last?.kind.usesMarkdownRenderer == false)
    }
}
