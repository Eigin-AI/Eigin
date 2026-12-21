import EiginSDK
import Foundation
import Testing

private typealias Conversation = EiginSDK.Experimental.Conversation

@Suite("Experimental conversation bindings")
struct ConversationTests {
    private func message(_ role: String, _ text: String?) -> Conversation.Message {
        .init(sourceIndex: nil, role: role, content: text, name: nil, toolCallId: nil,
              toolCalls: nil, attachments: nil, providerMetadata: nil, reasoningHistory: nil,
              isCompactionSummary: false, compactionRetainedMessageCount: nil)
    }

    @Test @MainActor func generatesTitleFromSeedThroughRetry() async throws {
        let empty = Conversation.TitleState(text: "", origin: .none)
        let seed = try #require(Conversation.seedTitle(empty, text: "Trip! Where?"))
        #expect(seed == "Trip")
        let current = Conversation.TitleState(text: seed, origin: .seeded)
        var requests: [Conversation.TitleRequest] = []
        var saved: [String] = []
        await Conversation.generateTitle(
            trigger: .appActivated,
            messages: [.init(role: "user", content: "Trip! Where?")],
            state: { current },
            stream: { request in
                requests.append(request)
                return AsyncThrowingStream { stream in
                    if request.isRetry {
                        stream.yield("'Summer ")
                        stream.yield("trip'")
                    }
                    stream.finish()
                }
            },
            save: { saved.append($0) }
        )
        #expect(requests.map(\.user) == ["Trip! Where?", "Trip! Where?"])
        #expect(requests.first?.system != requests.last?.system)
        #expect(saved == ["Summer trip"])
    }

    @Test @MainActor func titleFailureDiscardsPartialOutput() async {
        var attempts = 0
        await Conversation.generateTitle(
            trigger: .callEnded, messages: [],
            state: { .init(text: "Seed", origin: .seeded) },
            stream: { _ in
                attempts += 1
                return AsyncThrowingStream { stream in
                    stream.yield("Partial")
                    stream.finish(throwing: CancellationError())
                }
            },
            save: { _ in Issue.record("Saved a failed completion") }
        )
        #expect(attempts == 1)
    }

    @Test func splitsStreamingSnapshotsAndTransfersMetadata() {
        let prefix = "# Vejr\n[![Kort](map)](link)\n"
        let text = prefix + "![alt](url"
        let blocks = Conversation.splitContentBlocks(text, messageID: "🌦️", isStreaming: true)
        #expect(blocks.map(\.id) == ["🌦️-block-0", "🌦️-block-1"])
        #expect(blocks.map(\.kind) == [.heading(level: .h1), .image(src: "map", alt: "Kort", href: "link")])
        let complete = Conversation.splitContentBlocks(text, messageID: "🌦️")
        #expect(Array(complete.prefix(2)) == blocks)
        #expect(complete.last?.text == "![alt](url")
        #expect(complete.last?.kind == .paragraph)
    }

    @Test func headingDepthReachesTheRendererAcrossLineEndings() {
        let reply = "# One\r\n## Two\r### Three\n#### Four\n##### Five\n###### Six"
        let blocks = Conversation.splitContentBlocks(reply, messageID: "m")
        let levels: [Conversation.HeadingLevel] = blocks.compactMap {
            guard case let .heading(level) = $0.kind else { return nil }
            return level
        }
        #expect(levels.map(\.rawValue) == [1, 2, 3, 4, 5, 6])
    }

    @Test func attributionRangesReferToOriginalLinesBeforeDeduplication() {
        let marker = "```eigin\n{\"type\":\"attribution\",\"source\":\"apple-weather\"}\n```"
        let reply = "Regn ☔️\n\n\(marker)\n\(marker)"
        let blocks = Conversation.splitContentBlocks(reply, messageID: "m")
        #expect(blocks.map(\.kind) == [.paragraph, .eigin(source: .appleWeather)])
        let markers = Conversation.attributionMarkers(in: reply)
        #expect(markers.map(\.startLine) == [2, 5])
        #expect(markers.map(\.endLine) == [5, 8])
        #expect(markers.map(\.source) == [.appleWeather, .appleWeather])
    }

    @Test func preparesValuesAcrossBindingsWithoutLosingMetadata() throws {
        var user = message("user", "question")
        user.attachments = [.init(id: "opaque-reference", kind: "image", mimeType: "image/png", width: Int64.max, height: nil, byteCount: 100)]
        user.providerMetadata = [:]
        var assistant = message("assistant", "answer")
        assistant.reasoningHistory = .init(
            origin: .init(providerId: "opaque-provider", endpoint: "endpoint", model: "model"),
            format: "opaque", payload: Data([0, 255]), visibleText: "answer", additionalInputTokens: 42
        )
        let selected = try Conversation.select([user, assistant])
        #expect(selected.messages[1].sourceIndex == 1)
        let output = Conversation.prepare(selected, options: .init(systemPrompt: "system", systemHint: .init(sections: ["hint"]), supportsVision: true))
        #expect(output.map(\.message.role) == ["system", "user", "assistant"])
        #expect(output[1].origin == .history(sourceIndex: 0))
        #expect(output[1].message.attachments == user.attachments)
        #expect(output[1].message.providerMetadata == [:])
        #expect(output[2].message.providerMetadata == nil)
        #expect(output[2].message.reasoningHistory == assistant.reasoningHistory)
        #expect(user.content == "question")
        let hinted = Conversation.appendHint(.init(sections: ["paging"]), to: output)
        #expect(hinted[1].message.content == "question\n\n<system_hint>\nhint\n</system_hint>\n\n<system_hint>\npaging\n</system_hint>")
        #expect(hinted[2].message.reasoningHistory == assistant.reasoningHistory)
    }

    @Test func summarySelectionAndErrorsCrossBindings() throws {
        var summary = message("system", "memory")
        summary.isCompactionSummary = true
        summary.compactionRetainedMessageCount = Int64.max
        let selected = try Conversation.select([message("user", "retained"), summary])
        #expect(selected.messages.count == 1)
        #expect(selected.summary == "memory")
        let output = Conversation.prepare(selected, options: .init(systemPrompt: "system", systemHint: nil, supportsVision: false))
        #expect(output[1].origin == .summary)
        #expect(output[2].origin == .summaryAcknowledgement)
        summary.compactionRetainedMessageCount = Int64.min
        #expect(throws: Conversation.PreparationError.self) {
            try Conversation.select([summary])
        }
    }
}

extension ConversationTests {
    @Test func longHistoryPreparationPreservesOrdering() throws {
        let history = (0 ..< 1000).map { index in
            message(index.isMultiple(of: 2) ? "user" : "assistant", "\(index):" + String(repeating: "x", count: 1000))
        }
        let selected = try Conversation.select(history)
        let output = Conversation.prepare(selected, options: .init(systemPrompt: "system", systemHint: .init(sections: ["hint"]), supportsVision: true))
        #expect(output.count == 1001)
        #expect(output.last?.origin == .history(sourceIndex: 999))
    }
}
