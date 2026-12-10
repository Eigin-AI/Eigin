@preconcurrency import AVFoundation

/// Audio configuration snapshots without device names, identifiers, or spoken content.
@MainActor
enum LiveCallAudioDiagnostics {
    static var currentCallID: UUID?

    static func record(_ event: String, callID: UUID? = nil) {
        let session = AVAudioSession.sharedInstance()
        let inputs = session.currentRoute.inputs.map(\.portType.rawValue).joined(separator: ",")
        let outputs = session.currentRoute.outputs.map(\.portType.rawValue).joined(separator: ",")
        let available = (session.availableInputs ?? []).map(\.portType.rawValue)
            .joined(separator: ",")
        let preferred = session.preferredInput?.portType.rawValue ?? "none"
        let id = (callID ?? currentCallID)?.uuidString ?? "none"
        AppLogger.info(
            "Call audio \(public: event) id=\(public: id) category=\(public: session.category.rawValue) mode=\(public: session.mode.rawValue) options=\(public: session.categoryOptions.rawValue) inputs=\(public: inputs) outputs=\(public: outputs) available=\(public: available) preferred=\(public: preferred) rate=\(public: session.sampleRate) inputChannels=\(public: session.inputNumberOfChannels) outputChannels=\(public: session.outputNumberOfChannels)",
            category: .livecall
        )
    }
}
