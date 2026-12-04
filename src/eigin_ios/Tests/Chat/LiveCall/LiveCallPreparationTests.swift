@testable import Eigin
import Factory
import Foundation
import Testing

@Suite("Live call preparation") @MainActor
struct LiveCallPreparationTests {
    @Test func interruptedUtteranceCannotFinishSpeechOrPersistAfterReplacement() async throws {
        let speech = RecordingCallSpeech()
        let dictation = FakeDictationService()
        let call = LiveCallService(dictation: dictation)
        let provider = Provider(name: "Test", baseURL: "https://fake.local")
        let agent = Agent(name: "Wren", providerID: provider.id, model: "test")
        var release: CheckedContinuation<Void, Never>?
        let service = ObservedChatService { index, _, _ in
            if index == 0 {
                await withCheckedContinuation { release = $0 }
            }
        }
        service.scripted.enqueueEventStreams([
            [.contentDelta("Second reply"), .finished(.stop)],
            [
                .contentDelta("Late first reply"),
                .finished(.stop),
            ],
        ])
        Container.shared.speechService.register { @MainActor in speech }
        Container.shared.chatService.register { service }
        Container.shared.knowledgeService.register { PreviewKnowledgeService() }
        Container.shared.intentService.register { PreviewIntentService() }
        defer {
            release?.resume()
            call.stop()
            Container.shared.speechService.reset(); Container.shared.chatService.reset()
            Container.shared.knowledgeService.reset(); Container.shared.intentService.reset()
        }
        var persisted: [[ChatMessage]] = []
        call.configureConversation(.init(
            agent: agent,
            provider: provider,
            messages: [],
            permissionPolicy: .init(
                builtInGrants: [:],
                discoveredGrants: [:],
                chatGrants: [],
                canPromptUser: true
            ),
            chatID: nil,
            spaceID: nil,
            space: nil,
            mcpServers: [],
            integrations: [],
            onPersist: { persisted.append($0) }
        ))
        dictation.transcription = "First"
        call.startProcessingPhase()
        let old = try #require(call.streamTask)
        let deadline = ContinuousClock.now + .seconds(5)
        while release == nil,
              ContinuousClock.now < deadline
        {
            try await Task.sleep(for: .milliseconds(5))
        }
        try #require(release != nil)
        call.interrupt()
        dictation.transcription = "Second"
        call.startProcessingPhase()
        await call.streamTask?.value
        release?.resume(); release = nil
        await old.value
        #expect(persisted.map { $0.compactMap(\.content) } == [
            ["First"],
            ["Second"],
            ["Second reply"],
        ])
        #expect(speech.finished == ["Second reply"])
    }

    @Test func interruptionDuringPreparationDoesNotTriggerErrorFarewell() async {
        let (entered, signal) = AsyncStream<Void>.makeStream()
        Container.shared.speechService.register { @MainActor in PreviewSpeechService() }
        defer { Container.shared.speechService.reset() }
        let call = LiveCallService(dictation: FakeDictationService())
        call.configureForPreview(phase: .processing)
        let attempt = call.startTurn {
            signal.yield(())
            try await Task.sleep(for: .seconds(60))
            Issue.record("Interrupted preparation reached dispatch")
        }
        for await _ in entered {
            break
        }
        call.interrupt()
        await attempt.value
        #expect(call.phase == .listening)
        #expect(call.error == nil)
        call.stop()
    }
}

@MainActor private final class RecordingCallSpeech: SpeechService {
    var finished: [String] = []
    var speakingText = ""
    var isSpeaking = false
    var isPreparingEngine = false
    var isBuffering = false
    var currentText: String?
    var voiceIdentifier: String?
    var onComplete: (() -> Void)?
    var onAudioStarted: (() -> Void)?
    func feedDelta(_ delta: String) {
        speakingText += delta
    }

    func finish() {
        finished.append(speakingText)
    }

    func reset() {
        speakingText = ""
    }

    func cancel() {
        reset()
    }

    func speak(_ text: String) {}
    func stop() {}
    func flushSegment() {}
    func waitUntilPlaybackDrains(timeout: TimeInterval) async {}
    func markAudioEnded() {}
    func recover() {}
    func prepare() {}
}
