@preconcurrency import AVFoundation
@preconcurrency import CallKit
@testable import Eigin
import Testing

@Suite("CallManager lifecycle", .serialized) @MainActor
struct CallManagerTests {
    enum Failure: CaseIterable {
        case rejectedStart, configuration, startTimeout, reset, rejectedEnd, endTimeout,
             endActionTimeout
    }

    @Test(arguments: Failure.allCases)
    func terminalFailuresReleaseOwnershipAndPermitRestart(failure: Failure) async throws {
        let fixture = CallManagerFixture()
        defer { fixture.close() }
        let oldProvider = fixture.manager.provider
        let start = try fixture.start()
        switch failure {
        case .rejectedStart:
            fixture.operations.completions[0](CallManagerFixture.Failure.injected)
        case .configuration:
            fixture.operations.failConfiguration = true
            fixture.manager.provider(oldProvider, perform: start)
        case .startTimeout:
            fixture.manager.provider(oldProvider, timedOutPerforming: start)
        case .reset:
            fixture.manager.providerDidReset(oldProvider)
            #expect(fixture.ends == 1)
        case .rejectedEnd, .endTimeout, .endActionTimeout:
            fixture.manager.endCall()
            if failure == .rejectedEnd {
                fixture.operations.completions.last?(CallManagerFixture.Failure.injected)
            } else if failure == .endActionTimeout {
                let action = try #require(fixture.operations.transactions.last?.actions.first)
                fixture.manager.provider(oldProvider, timedOutPerforming: action)
            }
        }
        try await fixture.waitForRetirement(of: oldProvider)
        #expect(fixture.manager.activeCallUUID == nil)
        #expect(fixture
            .failures ==
            ([Failure.rejectedStart, .configuration, .startTimeout].contains(failure) ? 1 : 0))
        fixture.operations.failConfiguration = false
        let next = try fixture.start()
        fixture.manager.provider(fixture.manager.provider, perform: next)
        fixture.manager.provider(fixture.manager.provider, didActivate: .sharedInstance())
        #expect(fixture.manager.activeCallUUID == next.callUUID)
        #expect(fixture.activations == 1)
    }

    @Test func retiredProviderCannotDeliverAudioOrActionsToReplacementCall() async throws {
        let fixture = CallManagerFixture()
        defer { fixture.close() }
        let first = try fixture.start()
        let retired = fixture.manager.provider
        fixture.manager.provider(retired, perform: first)
        fixture.manager.endCall()
        let end = try #require(fixture.operations.transactions.last?.actions
            .first as? CXEndCallAction)
        fixture.manager.provider(retired, perform: end)
        let next = try fixture.start()
        fixture.manager.provider(fixture.manager.provider, perform: next)
        fixture.manager.provider(retired, didActivate: .sharedInstance())
        fixture.manager.provider(retired, didDeactivate: .sharedInstance())
        fixture.manager.providerDidReset(retired)
        fixture.manager.provider(retired, perform: CXEndCallAction(call: first.callUUID))
        fixture.operations.completions[0](CallManagerFixture.Failure.injected)
        await Task.yield()
        #expect(fixture.activations == 0)
        #expect(fixture.deactivations == 0)
        #expect(fixture.failures == 0)
        #expect(fixture.ends == 0)
        #expect(fixture.manager.activeCallUUID == next.callUUID)
        fixture.manager.provider(fixture.manager.provider, didActivate: .sharedInstance())
        #expect(fixture.activations == 1)
    }

    @Test func externalEndRetiresActivatedProvider() throws {
        let fixture = CallManagerFixture()
        defer { fixture.close() }
        let start = try fixture.start()
        let owner = fixture.manager.provider
        fixture.manager.provider(owner, perform: start)
        fixture.manager.provider(owner, didActivate: .sharedInstance())
        fixture.manager.provider(owner, perform: CXEndCallAction(call: start.callUUID))
        #expect(fixture.ends == 1)
        #expect(fixture.manager.activeCallUUID == nil)
        #expect(fixture.manager.provider !== owner)
        _ = try fixture.start()
    }
}

@MainActor private final class CallManagerFixture {
    enum Failure: Error { case injected }

    final class Operations {
        var failConfiguration = false
        var transactions: [CXTransaction] = []
        var completions: [@Sendable (Error?) -> Void] = []
    }

    let operations = Operations()
    let manager: CallManager
    var activations = 0
    var deactivations = 0
    var failures = 0
    var ends = 0

    init() {
        let operations = operations
        manager = CallManager(
            endTimeout: .milliseconds(20),
            configureAudio: { if operations.failConfiguration { throw Failure.injected } },
            requestTransaction: {
                operations.transactions.append($0); operations.completions.append($1)
            },
            registerProvider: { _, _ in }
        )
        manager.onAudioActivated = { [weak self] in self?.activations += 1 }
        manager.onAudioDeactivated = { [weak self] in self?.deactivations += 1 }
        manager.onFailure = { [weak self] _ in self?.failures += 1 }
        manager.onCallEnded = { [weak self] in self?.ends += 1 }
    }

    func start() throws -> CXStartCallAction {
        manager.startCall(handle: "Test")
        return try #require(operations.transactions.last?.actions.first as? CXStartCallAction)
    }

    func waitForRetirement(of provider: CXProvider) async throws {
        let deadline = ContinuousClock.now + .seconds(2)
        while manager.provider === provider, ContinuousClock.now < deadline {
            try await Task.sleep(for: .milliseconds(5))
        }
        try #require(manager.provider !== provider)
    }

    func close() {
        manager.clearCallbacks()
        manager.providerDidReset(manager.provider)
    }
}
