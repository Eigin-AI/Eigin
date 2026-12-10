@preconcurrency import AVFoundation

/// Applies speaker fallback at call entry and accessory removal without changing ordinary route
/// choices.
@MainActor
final class LiveCallSpeakerRouting {
    struct Route {
        var inputs: [AVAudioSession.Port]
        var outputs: [AVAudioSession.Port]
        var availableInputs: [AVAudioSession.Port]

        var needsSpeaker: Bool {
            let externalInput = (inputs + availableInputs).contains { $0 != .builtInMic }
            let externalOutput = outputs
                .contains { $0 != .builtInReceiver && $0 != .builtInSpeaker }
            return outputs.contains(.builtInReceiver) && !externalInput && !externalOutput
        }
    }

    private let route: () -> Route
    private let override: (AVAudioSession.PortOverride) throws -> Void
    private var ownsOverride = false
    private var awaitingSpeakerNotification = false
    private var activated = false

    init(
        route: @escaping () -> Route = {
            let session = AVAudioSession.sharedInstance()
            return Route(
                inputs: session.currentRoute.inputs.map(\.portType),
                outputs: session.currentRoute.outputs.map(\.portType),
                availableInputs: (session.availableInputs ?? []).map(\.portType)
            )
        },
        override: @escaping (AVAudioSession.PortOverride) throws -> Void = {
            try AVAudioSession.sharedInstance().overrideOutputAudioPort($0)
        }
    ) {
        self.route = route
        self.override = override
    }

    func activate() {
        guard !activated else { return }
        activated = true
        applyFallback()
    }

    func routeChanged(_ reason: AVAudioSession.RouteChangeReason) {
        guard activated else { return }
        switch reason {
        case .newDeviceAvailable:
            if ownsOverride { apply(.none) }
        case .oldDeviceUnavailable:
            applyFallback()
        case .override:
            // Consume our speaker notification; later route gestures belong to the user.
            if !awaitingSpeakerNotification || !route().outputs.contains(.builtInSpeaker) {
                ownsOverride = false
            }
            awaitingSpeakerNotification = false
        default:
            break
        }
    }

    func stop() {
        // CallKit owns deactivation; do not change another call's session during teardown.
        ownsOverride = false
        awaitingSpeakerNotification = false
        activated = false
    }

    private func applyFallback() {
        if route().needsSpeaker { apply(.speaker) }
    }

    private func apply(_ value: AVAudioSession.PortOverride) {
        do {
            awaitingSpeakerNotification = value == .speaker
            ownsOverride = value == .speaker
            try override(value)
            LiveCallAudioDiagnostics.record("speaker override=\(value.rawValue)")
        } catch {
            ownsOverride = false
            awaitingSpeakerNotification = false
            AppLogger.warning(
                "Speaker routing failed: \(private: error.localizedDescription)",
                category: .livecall
            )
        }
    }
}
