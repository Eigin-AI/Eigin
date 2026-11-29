import EiginSDK
import Foundation
import Testing

private typealias SDK = EiginSDK.Experimental.SystemHints

private actor EffectHost: SDK.Host {
    var started = false
    var cancelled = false

    func read(scope _: SDK.Scope, request: SDK.DataRequest) async throws -> SDK.DataResult {
        guard case .guidanceHistory = request else {
            Issue.record("Unexpected read")
            return .guidanceHistory(entries: nil)
        }
        return .guidanceHistory(entries: [])
    }

    func perform(scope _: SDK.Scope, effect _: SDK.Effect) async throws -> SDK.EffectResult {
        started = true
        do { try await Task.sleep(for: .seconds(60)) }
        catch { cancelled = true; throw error }
        return .guidanceRecorded(accepted: true)
    }
}

@Suite("System hint effects")
struct SystemHintEffectsTests {
    @Test func cancellationReachesTheEffectTaskAndReleasesTheComposer() async throws {
        let composer = try SDK.Composer(full: [.chatGuidance], small: [])
        var turn = SDK.Turn(
            conversation: .init(
                scope: .init(agentId: "agent", spaceId: nil), chatId: nil,
                messages: [.init(role: .assistant, content: "Hello")], space: nil,
                interaction: .init(language: nil, mode: nil, vocabulary: nil)
            ),
            runtime: .init(now: 100, profile: .full, locale: "en", environment: nil, model: nil),
            agent: .init(skills: nil, intents: nil, guidance: .init(
                bootstrapComplete: true, hasSpaces: true, isReactive: false,
                proactivityDecided: true, capabilities: [.coreDocuments]
            )),
            sources: .init(knowledge: false, initiatives: false)
        )
        let host = EffectHost()
        let input = turn
        let task = Task { try await composer.compose(input, host: host) }
        for _ in 0 ..< 1000 {
            if await host.started { break }
            try await Task.sleep(for: .milliseconds(1))
        }
        #expect(await host.started)
        task.cancel()
        do { _ = try await task.value; Issue.record("Cancelled effect succeeded") }
        catch SDK.Failure.Cancelled {}
        catch is CancellationError {}
        for _ in 0 ..< 1000 {
            if await host.cancelled { break }
            try await Task.sleep(for: .milliseconds(1))
        }
        #expect(await host.cancelled)
        turn.agent.guidance = nil
        #expect(try await composer.compose(turn, host: host) == nil)
    }
}
