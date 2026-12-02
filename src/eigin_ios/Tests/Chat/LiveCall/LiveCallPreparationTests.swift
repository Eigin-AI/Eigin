@testable import Eigin
import Factory
import Foundation
import Testing

@Suite("Live call preparation") @MainActor
struct LiveCallPreparationTests {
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
