@testable import Eigin
import Foundation

/// Scriptable DictationService double for tests.
final class FakeDictationService: LiveCallDictation, @unchecked Sendable {
    var keepSessionActive = false
    var isRecovering = false
    func recover() {}

    var startState: AppDictationState = .listening
    private(set) var startCallCount = 0
    var state: AppDictationState = .idle
    var transcription = ""
    var error: String?
    /// Text returned by `finish()`.
    var finishResult = ""
    /// How long `finish()` takes before returning.
    var finishDelay: Duration = .zero
    private(set) var finishCallCount = 0

    func start() {
        startCallCount += 1
        state = startState
    }

    func stop() {
        state = .idle
    }

    func finish() async -> String {
        finishCallCount += 1
        if finishDelay > .zero {
            try? await Task.sleep(for: finishDelay)
        }
        transcription = finishResult
        state = .idle
        return finishResult
    }

    func setLocale(_ locale: Locale) {}
    func setContextualStrings(_ strings: [String]) {}
}
