@testable import Eigin
import Foundation

@MainActor
final class FakeLiveCallSpeech: SpeechService {
    var isSpeaking = false
    var isPreparingEngine = false
    var isBuffering = false
    var currentText: String?
    var voiceIdentifier: String?
    var speakingText = ""
    var onComplete: (() -> Void)?
    var onAudioStarted: (() -> Void)?
    private(set) var cancelCount = 0

    func cancel() {
        cancelCount += 1
    }

    func speak(_ text: String) {}
    func stop() {}
    func feedDelta(_ delta: String) {}
    func flushSegment() {}
    func waitUntilPlaybackDrains(timeout: TimeInterval) async {}
    func markAudioEnded() {}
    func finish() {}
    func reset() {}
    func recover() {}
    func prepare() {}
}
