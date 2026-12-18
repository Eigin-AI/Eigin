@preconcurrency import AVFoundation
@preconcurrency import CallKit

/// Owns one CallKit provider generation at a time, registering the next before another call starts.
@MainActor
final class CallManager: NSObject, @preconcurrency CXProviderDelegate, LiveCallControl {
    static let shared = CallManager()

    private(set) var provider: CXProvider
    private(set) var activeCallUUID: UUID?
    private var endingCallUUID: UUID?
    private var configuredCallUUID: UUID?
    private var audioActivated = false
    private var endTask: Task<Void, Never>?
    private let endTimeout: Duration
    private let configureAudio: () throws -> Void
    private let requestTransaction: (CXTransaction, @escaping @Sendable (Error?) -> Void) -> Void
    private let registerProvider: (CXProvider, any CXProviderDelegate) -> Void

    var onAudioActivated: (() -> Void)?
    var onAudioDeactivated: (() -> Void)?
    var onCallEnded: (() -> Void)?
    var onMuteChanged: ((Bool) -> Void)?
    var onFailure: ((Error) -> Void)?

    init(
        endTimeout: Duration = .seconds(15),
        configureAudio: @escaping () throws -> Void = {
            try AVAudioSession.sharedInstance().setCategory(
                .playAndRecord, mode: .default, options: [.defaultToSpeaker, .allowBluetoothHFP]
            )
        },
        requestTransaction: ((CXTransaction, @escaping @Sendable (Error?) -> Void) -> Void)? = nil,
        registerProvider: @escaping (CXProvider, any CXProviderDelegate) -> Void = {
            $0.setDelegate($1, queue: nil)
        }
    ) {
        let controller = CXCallController()
        self.requestTransaction = requestTransaction ?? { controller.request($0, completion: $1) }
        self.configureAudio = configureAudio
        self.registerProvider = registerProvider
        self.endTimeout = endTimeout
        provider = Self.makeProvider()
        super.init()
        registerProvider(provider, self)
    }

    private static func makeProvider() -> CXProvider {
        let config = CXProviderConfiguration()
        config.supportsVideo = false
        config.includesCallsInRecents = false
        config.supportedHandleTypes = [.generic]
        config.maximumCallGroups = 1
        config.maximumCallsPerCallGroup = 1
        return CXProvider(configuration: config)
    }

    func startCall(handle: String) {
        guard activeCallUUID == nil, endingCallUUID == nil, !audioActivated else {
            onFailure?(LiveCallStartupError.callAlreadyActive)
            return
        }
        let uuid = UUID()
        let owner = provider
        activeCallUUID = uuid
        LiveCallAudioDiagnostics.currentCallID = uuid
        LiveCallAudioDiagnostics.record("start requested", callID: uuid)
        let action = CXStartCallAction(call: uuid, handle: CXHandle(type: .generic, value: handle))
        action.isVideo = false
        requestTransaction(CXTransaction(action: action)) { [weak self] error in
            Task { @MainActor [weak self] in
                guard let self, provider === owner else { return }
                LiveCallAudioDiagnostics.record(
                    error == nil ? "start accepted" : "start rejected",
                    callID: uuid
                )
                if let error {
                    AppLogger.error(
                        "Start rejected: \(private: error.localizedDescription)",
                        category: .livecall
                    )
                    failCall(
                        uuid: uuid,
                        error: LiveCallStartupError.callKitStartRejected
                    )
                }
            }
        }
    }

    func endCall() {
        guard let uuid = activeCallUUID else { return }
        let owner = provider
        activeCallUUID = nil
        configuredCallUUID = nil
        endingCallUUID = uuid
        LiveCallAudioDiagnostics.record("end requested", callID: uuid)
        endTask = Task { [weak self, endTimeout] in
            do { try await Task.sleep(for: endTimeout) } catch { return }
            guard let self, provider === owner, endingCallUUID == uuid else { return }
            LiveCallAudioDiagnostics.record("end timeout", callID: uuid)
            provider.reportCall(with: uuid, endedAt: Date(), reason: .failed)
            retireProvider()
        }
        requestTransaction(CXTransaction(
            action: CXEndCallAction(call: uuid)
        )) { [weak self] error in
            Task { @MainActor [weak self] in
                guard let self, provider === owner else { return }
                LiveCallAudioDiagnostics.record(
                    error == nil ? "end accepted" : "end rejected",
                    callID: uuid
                )
                guard error != nil else { return }
                provider.reportCall(with: uuid, endedAt: Date(), reason: .failed)
                retireProvider()
            }
        }
    }

    private func failCall(uuid: UUID, error: Error) {
        guard activeCallUUID == uuid else { return }
        AppLogger.error(
            "Call setup failed: \(private: error.localizedDescription)",
            category: .livecall
        )
        provider.reportCall(with: uuid, endedAt: Date(), reason: .failed)
        retireProvider()
        onFailure?(error)
    }

    /// Invalidation gives UUID-less audio callbacks an identity that cannot belong to the next
    /// call.
    private func retireProvider() {
        endTask?.cancel()
        endTask = nil
        activeCallUUID = nil
        configuredCallUUID = nil
        endingCallUUID = nil
        audioActivated = false
        provider.setDelegate(nil, queue: nil)
        provider.invalidate()
        provider = Self.makeProvider()
        registerProvider(provider, self)
    }

    /// Remove callbacks when their owning service finishes cleanup.
    func clearCallbacks() {
        LiveCallAudioDiagnostics.currentCallID = nil
        onAudioActivated = nil
        onAudioDeactivated = nil
        onCallEnded = nil
        onMuteChanged = nil
        onFailure = nil
    }

    func providerDidReset(_ provider: CXProvider) {
        guard provider === self.provider else { return }
        LiveCallAudioDiagnostics.record("provider reset", callID: activeCallUUID)
        retireProvider()
        onCallEnded?()
    }

    func provider(_ provider: CXProvider, perform action: CXStartCallAction) {
        guard provider === self.provider, activeCallUUID == action.callUUID else {
            action.fail()
            return
        }
        do { try configureAudio() }
        catch {
            AppLogger.error(
                "Audio configuration failed: \(private: error.localizedDescription)",
                category: .livecall
            )
            action.fail()
            failCall(
                uuid: action.callUUID,
                error: LiveCallStartupError.audioConfigurationFailed
            )
            return
        }
        configuredCallUUID = action.callUUID
        LiveCallAudioDiagnostics.record("configured", callID: action.callUUID)
        let update = CXCallUpdate()
        update.remoteHandle = action.handle
        update.localizedCallerName = action.handle.value
        update.hasVideo = false
        update.supportsDTMF = false
        update.supportsHolding = false
        update.supportsGrouping = false
        update.supportsUngrouping = false
        provider.reportCall(with: action.callUUID, updated: update)
        provider.reportOutgoingCall(with: action.callUUID, startedConnectingAt: Date())
        action.fulfill()
    }

    func provider(_ provider: CXProvider, perform action: CXEndCallAction) {
        guard provider === self.provider,
              activeCallUUID == action.callUUID || endingCallUUID == action.callUUID
        else {
            action.fail()
            return
        }
        LiveCallAudioDiagnostics.record("end action", callID: action.callUUID)
        let externallyEnded = activeCallUUID == action.callUUID
        action.fulfill()
        retireProvider()
        if externallyEnded { onCallEnded?() }
    }

    func provider(_ provider: CXProvider, perform action: CXSetMutedCallAction) {
        guard provider === self.provider, activeCallUUID == action.callUUID else {
            action.fail()
            return
        }
        onMuteChanged?(action.isMuted)
        action.fulfill()
    }

    func provider(_ provider: CXProvider, timedOutPerforming action: CXAction) {
        guard provider === self.provider, let action = action as? CXCallAction else { return }
        LiveCallAudioDiagnostics.record("action timeout", callID: action.callUUID)
        if endingCallUUID == action.callUUID {
            provider.reportCall(with: action.callUUID, endedAt: Date(), reason: .failed)
            retireProvider()
        } else {
            failCall(
                uuid: action.callUUID,
                error: LiveCallStartupError.callKitActionTimeout
            )
        }
    }

    func provider(_ provider: CXProvider, didActivate audioSession: AVAudioSession) {
        guard provider === self.provider else { return }
        audioActivated = true
        LiveCallAudioDiagnostics.record("activated", callID: activeCallUUID)
        guard let activeCallUUID, configuredCallUUID == activeCallUUID,
              endingCallUUID == nil else { return }
        provider.reportOutgoingCall(with: activeCallUUID, connectedAt: Date())
        onAudioActivated?()
    }

    func provider(_ provider: CXProvider, didDeactivate audioSession: AVAudioSession) {
        guard provider === self.provider else { return }
        audioActivated = false
        LiveCallAudioDiagnostics.record("deactivated", callID: activeCallUUID)
        guard activeCallUUID != nil else { return }
        onAudioDeactivated?()
    }
}
