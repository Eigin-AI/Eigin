import SwiftUI

/// CallKit startup, activation, and terminal cleanup.
extension LiveCallService {
    // MARK: - Public API

    func start(context: LiveCallContext) {
        guard !ownsCall else { return }
        callGeneration += 1
        ownsCall = true
        callStartedAt = .now
        isMuted = false
        audioActive = false
        phase = .connecting
        configureConversation(context)

        UIApplication.shared.isIdleTimerDisabled = true
        soundManager.preparePlayers()

        // Watch for Bluetooth/headphone/car route changes for the whole call
        // and rebuild the active audio graph when they settle.
        routeCoordinator.onRecover = { [weak self] in
            self?.handleRouteRecovery()
        }
        routeCoordinator.onRouteChange = { [weak self] reason in
            guard let self, ownsCall, audioActive else { return }
            speakerRouting.routeChanged(reason)
        }
        routeCoordinator.start()

        // Wire up callbacks on the shared CallManager for this session.
        let generation = callGeneration
        callManager.onAudioActivated = { [weak self] in
            guard let self, callGeneration == generation, ownsCall else { return }
            handleAudioActivated()
        }
        callManager.onAudioDeactivated = { [weak self] in
            guard let self, callGeneration == generation, ownsCall else { return }
            handleAudioDeactivated()
        }
        callManager.onFailure = { [weak self] error in
            guard let self, callGeneration == generation, ownsCall else { return }
            failStartup(error)
        }
        callManager.onCallEnded = { [weak self] in
            guard let self, callGeneration == generation, ownsCall else { return }
            handleCallEnded()
        }
        callManager.onMuteChanged = { [weak self] muted in
            guard let self, callGeneration == generation, ownsCall else { return }
            handleMuteChanged(muted)
        }

        // CallKit will activate the audio session and call us back
        // via onAudioActivated, where we begin listening.
        let name = "\(context.agent.emoji) \(context.agent.name)"
        AppLogger.info(
            "Live call starting with agent \(public: context.agent.name)", category: .livecall
        )
        startupTask = Task { [weak self] in
            guard let self else { return }
            let granted = await requestMicrophone()
            guard !Task.isCancelled, ownsCall, callGeneration == generation else { return }
            guard granted else {
                failStartup(LiveCallStartupError.microphonePermissionDenied)
                return
            }
            waitForActivation()
            callManager.startCall(handle: name)
        }
    }

    func stop() {
        AppLogger.info("Live call stopping", category: .livecall)
        callGeneration += 1
        startupTask?.cancel()
        startupTask = nil
        readinessTask?.cancel()
        readinessTask = nil
        dictationRetryTask?.cancel()
        dictationRetryTask = nil
        let hadCall = ownsCall
        ownsCall = false
        audioActive = false
        silenceTask?.cancel()
        silenceTask = nil
        dictation.stop()
        speech.cancel()
        soundManager.stopAll()
        streamTask?.cancel()
        turnPresentation.onContentDelta = nil
        turnPresentation.onSegmentEnd = nil
        turnPresentation.beforeToolCall = nil
        turnPresentation.afterToolCall = nil
        turnPresentation.abort()
        turnPresentation.settle()

        phase = .idle
        isEndingCall = false
        UIApplication.shared.isIdleTimerDisabled = false

        routeCoordinator.stop()
        speakerRouting.stop()
        if hadCall {
            callManager.clearCallbacks()
            callManager.endCall()
        }
    }

    /// Interrupts the agent during processing or speaking and returns to listening.
    func interrupt() {
        guard phase == .processing || phase == .speaking else { return }
        Haptics.medium()

        turnPresentation.onContentDelta = nil
        turnPresentation.onSegmentEnd = nil
        turnPresentation.beforeToolCall = nil
        turnPresentation.afterToolCall = nil
        speech.cancel()
        soundManager.stopAll()
        streamTask?.cancel()

        let checkpoint = turnPresentation.stop()
        if !checkpoint.isEmpty {
            messages.append(contentsOf: checkpoint)
        }
        turnPresentation.settle()

        startListeningPhase()
    }

    // MARK: - CallKit Callbacks

    private func handleAudioActivated() {
        guard !audioActive else { return }
        audioActive = true
        speakerRouting.activate()
        startupTask?.cancel()
        startupTask = nil
        if phase == .connecting || phase == .listening {
            startListeningPhase()
        }
    }

    private func handleAudioDeactivated() {
        guard audioActive else { return }
        audioActive = false
        dictationRetryTask?.cancel()
        dictationRetryTask = nil
        readinessTask?.cancel()
        readinessTask = nil
        silenceTask?.cancel()
        dictation.stop()
        soundManager.stopAll()
        // Preserve the interrupted turn's checkpoint; resume listening on activation.
        if phase == .speaking || phase == .processing {
            interrupt()
        }
        waitForActivation()
    }

    private func waitForActivation() {
        startupTask?.cancel()
        let generation = callGeneration
        startupTask = Task { [weak self, startupTimeout] in
            do { try await Task.sleep(for: startupTimeout) } catch { return }
            guard let self, ownsCall, callGeneration == generation, !audioActive else { return }
            failStartup(LiveCallStartupError.audioActivationTimeout)
        }
    }

    func failStartup(_ error: Error) {
        guard ownsCall else { return }
        if let startup = error as? LiveCallStartupError {
            AppLogger.error("Live call failed at \(public: startup.rawValue)", category: .livecall)
        }
        let reportError = onError
        stop()
        reportError?(error)
    }

    private func handleCallEnded() {
        AppLogger.info("Call ended externally by CallKit", category: .livecall)
        stop()
    }

    // MARK: - Audio Route Recovery

    /// Rebuild the active phase's audio graph without changing the selected route.
    private func handleRouteRecovery() {
        guard ownsCall, audioActive else { return }
        switch phase {
        case .listening:
            AppLogger.info("Route changed — recovering dictation", category: .livecall)
            dictation.recover()
        case .speaking:
            AppLogger.info("Route changed — recovering speech", category: .livecall)
            speech.recover()
        case .processing, .idle, .connecting:
            break
        }
    }

    private func handleMuteChanged(_ muted: Bool) {
        isMuted = muted
        if muted {
            dictationRetryTask?.cancel()
            dictationRetryTask = nil
            let wasStartingListening = readinessTask != nil
            readinessTask?.cancel()
            readinessTask = nil
            dictation.stop()
            if audioActive, wasStartingListening || phase == .connecting { phase = .listening }
        } else if phase == .listening, !ownsCall || audioActive {
            startListeningPhase()
        }
    }
}
