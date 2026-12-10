@testable import Eigin
import Foundation

/// Controllable system-call boundary for lifecycle tests.
@MainActor
final class FakeLiveCallControl: LiveCallControl {
    var activeCallUUID: UUID?
    var onAudioActivated: (() -> Void)?
    var onAudioDeactivated: (() -> Void)?
    var onCallEnded: (() -> Void)?
    var onMuteChanged: ((Bool) -> Void)?
    var onFailure: ((Error) -> Void)?
    private(set) var starts = 0
    private(set) var ends = 0
    func startCall(handle: String) {
        starts += 1
    }

    func endCall() {
        ends += 1
    }

    func clearCallbacks() {
        onAudioActivated = nil
        onAudioDeactivated = nil
        onCallEnded = nil
        onMuteChanged = nil
        onFailure = nil
    }
}
