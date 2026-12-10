@testable import Eigin
import Factory
import Foundation
import Testing

@Suite("Live call startup", .serialized) @MainActor
struct LiveCallStartupTests {
    @Test func hangupWhileConnectingChangesPhaseAndIgnoresLateActivation() async throws {
        let fixture = Fixture()
        defer { fixture.close() }
        fixture.start()
        #expect(fixture.call.phase == .connecting)
        try await fixture.waitForStart()
        let lateActivation = fixture.control.onAudioActivated
        fixture.call.stop()
        #expect(fixture.call.phase == .idle)
        lateActivation?()
        #expect(fixture.dictation.startCallCount == 0)
        #expect(fixture.control.ends == 1)
        fixture.call.stop()
        #expect(fixture.control.ends == 1)
    }

    @Test func failedStartEndsAndReportsOnce() async throws {
        let fixture = Fixture()
        defer { fixture.close() }
        fixture.start()
        try await fixture.waitForStart()
        let failure = fixture.control.onFailure
        failure?(LiveCallStartupError.callKitStartRejected)
        failure?(LiveCallStartupError.callKitActionTimeout)
        #expect(fixture.call.phase == .idle)
        #expect(fixture.errors.count == 1)
    }

    @Test func deniedMicrophoneExplainsHowToRecoverWithoutStartingCallKit() async throws {
        let fixture = Fixture(requestMicrophone: { false })
        defer { fixture.close() }
        fixture.start()
        try await fixture.waitForEnd()
        #expect(fixture.control.starts == 0)
        #expect(fixture.errors.first?.localizedDescription == Localized.Errors.LiveCall
            .microphonePermission)
    }

    @Test func missingActivationTimesOut() async throws {
        let fixture = Fixture(timeout: .milliseconds(20))
        defer { fixture.close() }
        fixture.start()
        try await fixture.waitForEnd()
        #expect(fixture.errors.count == 1)
        #expect(fixture.errors.first?.localizedDescription == Localized.Errors.LiveCall
            .audioActivation)
    }

    @Test(arguments: [AppDictationState.error("capture failed"), .idle, .preparing])
    func failedOrStalledDictationEnds(state: AppDictationState) async throws {
        let fixture = Fixture(timeout: .milliseconds(30))
        defer { fixture.close() }
        fixture.dictation.startState = state
        fixture.start()
        try await fixture.waitForStart()
        fixture.control.onAudioActivated?()
        try await fixture.waitForEnd()
        #expect(fixture.errors.count == 1)
        #expect(fixture.errors.first?.localizedDescription == Localized.Errors.LiveCall
            .captureStartup)
    }

    @Test func oldReadinessAndCallbacksCannotAffectNewCall() async throws {
        let fixture = Fixture()
        defer { fixture.close() }
        fixture.dictation.startState = .preparing
        fixture.start()
        try await fixture.waitForStart()
        fixture.control.onAudioActivated?()
        let oldEnd = fixture.control.onCallEnded
        let oldActivation = fixture.control.onAudioActivated
        fixture.call.stop()
        fixture.start()
        oldEnd?()
        oldActivation?()
        fixture.dictation.state = .listening
        try await Task.sleep(for: .milliseconds(80))
        #expect(fixture.call.phase == .connecting)
        #expect(fixture.errors.isEmpty)
    }

    @Test func externalEndWhileConnectingCleansUp() async throws {
        let fixture = Fixture()
        defer { fixture.close() }
        fixture.start()
        try await fixture.waitForStart()
        fixture.control.onCallEnded?()
        #expect(fixture.call.phase == .idle)
        #expect(fixture.errors.isEmpty)
    }

    @Test func deactivationWaitsForActivationBeforeRestartingCapture() async throws {
        let fixture = Fixture()
        defer { fixture.close() }
        fixture.start()
        try await fixture.waitForStart()
        fixture.control.onAudioActivated?()
        #expect(fixture.call.phase == .listening)
        fixture.control.onAudioDeactivated?()
        #expect(fixture.dictation.state == .idle)
        fixture.control.onMuteChanged?(false)
        #expect(fixture.dictation.startCallCount == 1)
        fixture.control.onAudioActivated?()
        #expect(fixture.dictation.startCallCount == 2)
        #expect(fixture.call.phase == .listening)
    }

    @Test(arguments: [false, true])
    func deactivationCancelsReplyAndResumesListening(speaking: Bool) async throws {
        let fixture = Fixture()
        defer { fixture.close() }
        fixture.start()
        try await fixture.waitForStart()
        fixture.control.onAudioActivated?()
        fixture.dictation.transcription = "Hello"
        fixture.call.startProcessingPhase()
        if speaking { fixture.speech.onAudioStarted?() }
        #expect(fixture.call.phase == (speaking ? .speaking : .processing))
        let turn = try #require(fixture.call.streamTask)
        let cancellations = fixture.speech.cancelCount
        fixture.control.onAudioDeactivated?()
        fixture.control.onAudioDeactivated?()
        #expect(fixture.speech.cancelCount == cancellations + 1)
        #expect(turn.isCancelled)
        await turn.value
        #expect(fixture.dictation.startCallCount == 1)
        #expect(fixture.dictation.state == .idle)
        fixture.control.onAudioActivated?()
        #expect(fixture.call.phase == .listening)
        #expect(fixture.dictation.startCallCount == 2)
        #expect(fixture.errors.isEmpty)
    }

    @Test func reactivationTimeoutEndsEstablishedCallOnce() async throws {
        let fixture = Fixture(timeout: .milliseconds(50))
        defer { fixture.close() }
        fixture.start()
        try await fixture.waitForStart()
        fixture.control.onAudioActivated?()
        fixture.control.onAudioDeactivated?()
        let lateActivation = fixture.control.onAudioActivated
        try await fixture.waitForEnd()
        lateActivation?()
        #expect(fixture.errors.count == 1)
        #expect(fixture.dictation.startCallCount == 1)
    }

    @Test(arguments: [false, true])
    func muteWhileReturningToListeningCanBeUnmuted(interrupted: Bool) async throws {
        let fixture = Fixture()
        defer { fixture.close() }
        fixture.start()
        try await fixture.waitForStart()
        fixture.control.onAudioActivated?()
        fixture.dictation.transcription = "Hello"
        fixture.call.startProcessingPhase()
        fixture.speech.onAudioStarted?()
        fixture.dictation.startState = .preparing
        if interrupted { fixture.call.interrupt() } else { fixture.speech.onComplete?() }
        #expect(fixture.dictation.state == .preparing)
        fixture.control.onMuteChanged?(true)
        #expect(fixture.call.phase == .listening)
        fixture.dictation.startState = .listening
        fixture.control.onMuteChanged?(false)
        #expect(fixture.call.phase == .listening)
        #expect(fixture.dictation.state == .listening)
        #expect(fixture.dictation.startCallCount == 3)
        #expect(fixture.errors.isEmpty)
    }

    @Test func pendingDictationRetryCannotCaptureDuringDeactivation() async throws {
        let fixture = Fixture()
        defer { fixture.close() }
        fixture.start()
        try await fixture.waitForStart()
        fixture.control.onAudioActivated?()
        fixture.dictation.state = .error("capture lost")
        let deadline = ContinuousClock.now + .seconds(1)
        while fixture.dictation.state != .idle, ContinuousClock.now < deadline {
            try await Task.sleep(for: .milliseconds(5))
        }
        try #require(fixture.dictation.state == .idle)
        fixture.control.onAudioDeactivated?()
        try await Task.sleep(for: .milliseconds(750))
        #expect(fixture.dictation.startCallCount == 1)
        #expect(fixture.errors.isEmpty)
    }

    @Test func mutedReactivationDoesNotRestartCapture() async throws {
        let fixture = Fixture()
        defer { fixture.close() }
        fixture.start()
        try await fixture.waitForStart()
        fixture.control.onAudioActivated?()
        fixture.control.onAudioDeactivated?()
        fixture.control.onMuteChanged?(true)
        fixture.control.onAudioActivated?()
        #expect(fixture.call.phase == .listening)
        #expect(fixture.dictation.startCallCount == 1)
        fixture.control.onMuteChanged?(false)
        #expect(fixture.dictation.startCallCount == 2)
    }

    @Test func permissionWaitDoesNotConsumeActivationDeadlineAndCanBeCancelled() async throws {
        var release: CheckedContinuation<Bool, Never>?
        let fixture = Fixture(timeout: .milliseconds(10), requestMicrophone: {
            await withCheckedContinuation { release = $0 }
        })
        defer { release?.resume(returning: false); fixture.close() }
        fixture.start()
        try await Task.sleep(for: .milliseconds(50))
        #expect(fixture.call.phase == .connecting)
        #expect(fixture.control.starts == 0)
        fixture.call.stop()
        release?.resume(returning: true)
        release = nil
        try await Task.sleep(for: .milliseconds(20))
        #expect(fixture.control.starts == 0)
        #expect(fixture.errors.isEmpty)
    }
}

@MainActor private final class Fixture {
    let control = FakeLiveCallControl()
    let dictation = FakeDictationService()
    let speech = FakeLiveCallSpeech()
    let call: LiveCallService
    var errors: [Error] = []

    init(
        timeout: Duration = .seconds(2),
        requestMicrophone: @escaping @MainActor () async -> Bool = { true }
    ) {
        let speech = speech
        Container.shared.speechService.register { @MainActor in speech }
        call = LiveCallService(
            dictation: dictation, callManager: control,
            startupTimeout: timeout, requestMicrophone: requestMicrophone
        )
    }

    func start() {
        let provider = Provider(name: "Test", baseURL: "https://fake.local")
        call.start(context: .init(
            agent: Agent(name: "Test", providerID: provider.id, model: "test"),
            provider: provider, messages: [],
            permissionPolicy: .init(
                builtInGrants: [:], discoveredGrants: [:], chatGrants: [], canPromptUser: false
            ),
            chatID: nil, spaceID: nil, space: nil, mcpServers: [], integrations: [],
            onError: { [weak self] in self?.errors.append($0) }
        ))
    }

    func waitForStart() async throws {
        let deadline = ContinuousClock.now + .seconds(2)
        while control.starts == 0, ContinuousClock.now < deadline {
            try await Task.sleep(for: .milliseconds(1))
        }
        try #require(control.starts > 0)
    }

    func waitForEnd() async throws {
        let deadline = ContinuousClock.now + .seconds(2)
        while call.phase != .idle, ContinuousClock.now < deadline {
            try await Task.sleep(for: .milliseconds(5))
        }
        #expect(call.phase == .idle)
    }

    func close() {
        call.stop()
        Container.shared.speechService.reset()
    }
}
