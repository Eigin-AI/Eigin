import EiginSDK
import Foundation
import Testing

private typealias SDK = EiginSDK.Experimental.SystemHints

func hintTurn(knowledge: Bool = false) -> EiginSDK.Experimental.SystemHints.Turn {
    .init(
        conversation: .init(
            scope: .init(agentId: "agent", spaceId: nil), chatId: nil,
            messages: [.init(role: .user, content: "tell me about alice")], space: nil,
            interaction: .init(language: "Danish", mode: .text, vocabulary: nil)
        ),
        runtime: .init(now: 100, profile: .full, locale: "en", environment: nil, model: nil),
        agent: .init(skills: nil, intents: nil, guidance: nil),
        sources: .init(knowledge: knowledge, initiatives: false)
    )
}

private struct EmptyHintProvider: SDK.Host {
    func read(scope _: SDK.Scope, request _: SDK.DataRequest) async throws -> SDK.DataResult {
        Issue.record("Disconnected host should not read context")
        return .knowledge(snapshot: nil)
    }
}

actor SuspendedHintProvider: EiginSDK.Experimental.SystemHints.Host {
    var started = false
    var cancelled = false
    func read(scope _: EiginSDK.Experimental.SystemHints.Scope, request _: EiginSDK.Experimental.SystemHints.DataRequest) async throws -> EiginSDK.Experimental.SystemHints.DataResult {
        started = true
        do { try await Task.sleep(for: .seconds(60)) }
        catch { cancelled = true; throw error }
        return .knowledge(snapshot: nil)
    }
}

@Suite("System hint composition")
struct SystemHintsTests {
    @Test func partialHostProducesOrderedOutputAndRetainsModeState() async throws {
        let composer = try SDK.Composer(full: [.language, .interactionMode], small: [])
        let first = try await composer.compose(hintTurn(), host: EmptyHintProvider())
        #expect(first?.render() == "<system_hint>\n## Language\n\nThe user prefers you speak in Danish.\n\n## Interaction mode\n\nThe user is in text chat. You may use formatting, markdown, lists, and code blocks as appropriate.\n</system_hint>")
        let second = try await composer.compose(hintTurn(), host: EmptyHintProvider())
        #expect(second?.render().hasSuffix("User is in text chat.\n</system_hint>") == true)
    }

    @Test func cancellationStopsReadsAndReleasesComposer() async throws {
        let composer = try SDK.Composer(full: [.relatedKnowledge], small: [])
        let provider = SuspendedHintProvider()
        let task = Task { try await composer.compose(hintTurn(knowledge: true), host: provider) }
        for _ in 0 ..< 1000 {
            if await provider.started { break }
            try await Task.sleep(for: .milliseconds(1))
        }
        #expect(await provider.started)
        do {
            _ = try await composer.compose(hintTurn(), host: EmptyHintProvider())
            Issue.record("Overlapping composition must fail")
        } catch SDK.Failure.Busy {}
        task.cancel()
        do { _ = try await task.value; Issue.record("Cancelled composition succeeded") }
        catch SDK.Failure.Cancelled {}
        catch is CancellationError {}
        for _ in 0 ..< 1000 {
            if await provider.cancelled { break }
            try await Task.sleep(for: .milliseconds(1))
        }
        #expect(await provider.cancelled)
        let next = try await composer.compose(hintTurn(), host: EmptyHintProvider())
        #expect(next == nil)
    }

    @Test func customRolesStayDistinctFromUserMessages() async throws {
        let composer = try SDK.Composer(full: [.relatedKnowledge], small: [])
        for name in ["provider:critic", "User", "Assistant"] {
            let role = SDK.messageRole(name)
            #expect(role == .other(value: name))
            var turn = hintTurn(knowledge: true)
            turn.conversation.messages = [.init(role: role, content: "tell me about alice")]
            let hint = try await composer.compose(turn, host: EmptyHintProvider())
            #expect(hint == nil)
        }
    }

    @Test func duplicateSectionsAreRejected() throws {
        #expect(throws: SDK.Failure.self) { try SDK.Composer(full: [.language, .language], small: []) }
    }
}
