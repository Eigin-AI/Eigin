import Foundation

/// CallKit boundary owned by one live-call session at a time.
@MainActor
protocol LiveCallControl: AnyObject {
    var activeCallUUID: UUID? { get }
    var onAudioActivated: (() -> Void)? { get set }
    var onAudioDeactivated: (() -> Void)? { get set }
    var onCallEnded: (() -> Void)? { get set }
    var onMuteChanged: ((Bool) -> Void)? { get set }
    var onFailure: ((Error) -> Void)? { get set }
    func startCall(handle: String)
    func endCall()
    func clearCallbacks()
}

/// Startup failed before a working audio path was available.
enum LiveCallStartupError: String, LocalizedError {
    case microphonePermissionDenied = "microphone permission denied"
    case audioActivationTimeout = "audio activation timeout"
    case callAlreadyActive = "call already active"
    case dictationStartupFailed = "dictation startup failed"
    case dictationStoppedDuringStartup = "dictation stopped during startup"
    case dictationStartupTimeout = "dictation startup timeout"
    case callKitStartRejected = "CallKit start rejected"
    case audioConfigurationFailed = "audio configuration failed"
    case callKitActionTimeout = "CallKit action timeout"

    var errorDescription: String? {
        switch self {
        case .microphonePermissionDenied: Localized.Errors.LiveCall.microphonePermission
        case .audioActivationTimeout: Localized.Errors.LiveCall.audioActivation
        case .callAlreadyActive: Localized.Errors.LiveCall.alreadyActive
        case .dictationStartupFailed, .dictationStoppedDuringStartup, .dictationStartupTimeout:
            Localized.Errors.LiveCall.captureStartup
        case .callKitStartRejected, .audioConfigurationFailed, .callKitActionTimeout:
            Localized.Errors.LiveCall.setupFailed
        }
    }
}
