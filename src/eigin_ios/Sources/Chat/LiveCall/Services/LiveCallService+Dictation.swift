import Factory
import Foundation

/// Capture readiness, listening transitions, and silence detection.
extension LiveCallService {
    // MARK: - Phase Transitions

    func startListeningPhase() {
        dictationRetryTask?.cancel()
        dictationRetryTask = nil
        readinessTask?.cancel()
        readinessTask = nil
        if ownsCall, !audioActive {
            if phase != .connecting { phase = .listening }
            return
        }
        Haptics.light()
        transcription = ""

        lastTranscription = ""
        lastTranscriptionUpdate = .now
        dictationRetries = 0
        soundManager.stop(.waiting)
        soundManager.play(.dictationStarted)

        dictation.stop()
        configureDictationContext()
        if !isMuted {
            dictation.start()
        }
        startSilenceDetection()

        if isMuted || dictation.state == .listening {
            phase = .listening
        } else {
            waitForDictationReadiness()
        }
    }

    private func configureDictationContext() {
        let lang = Container.shared.languageManager().currentLanguage
        dictation.setLocale(Locale(identifier: lang.speechLocaleIdentifier))
        if let agent {
            let store = Container.shared.vocabularyStore()
            dictation.setContextualStrings(store.allWords(agentName: agent.name))
        }
    }

    private func waitForDictationReadiness() {
        let generation = callGeneration
        let deadline = ContinuousClock.now + startupTimeout
        readinessTask = Task { [weak self] in
            while !Task.isCancelled {
                guard let self, callGeneration == generation else { return }
                switch dictation.state {
                case .listening:
                    readinessTask = nil
                    phase = .listening
                    return
                case .error:
                    failStartup(LiveCallStartupError.dictationStartupFailed)
                    return
                case .idle:
                    failStartup(LiveCallStartupError.dictationStoppedDuringStartup)
                    return
                default:
                    break
                }
                if ContinuousClock.now >= deadline {
                    failStartup(LiveCallStartupError.dictationStartupTimeout)
                    return
                }
                do { try await Task.sleep(for: .milliseconds(50)) } catch { return }
            }
        }
    }

    func startProcessingPhase() {
        silenceTask?.cancel()
        silenceTask = nil

        let text = dictation.transcription.trimmingCharacters(in: .whitespacesAndNewlines)
        dictation.stop()

        guard !text.isEmpty else {
            startListeningPhase()
            return
        }

        Haptics.medium()
        phase = .processing
        transcription = text

        soundManager.play(.dictationStopped)
        soundManager.play(.waiting, loops: 25)

        sendMessage(text)
    }

    func startSpeakingPhase() {
        Haptics.medium()
        phase = .speaking
        soundManager.stop(.waiting)
    }

    /// Thinking state while tools run and the next model round warms up, so
    /// the silence reads as "working" instead of dead air. The waiting sound
    /// only starts if it isn't already looping — re-entry from different tool
    /// boundaries must not restart the cue.
    func startThinkingPhase() {
        phase = .processing
        if !soundManager.isPlaying(.waiting) {
            soundManager.play(.waiting, loops: 25)
        }
    }

    // MARK: - Silence Detection

    private func startSilenceDetection() {
        silenceTask?.cancel()
        // Use Task.sleep in a MainActor-isolated loop instead of DispatchSourceTimer.
        // Task.sleep is scheduled through Swift concurrency's cooperative thread pool
        // and is not subject to the same GCD timer coalescing that throttles timers
        // when the app is backgrounded, even during an active CallKit audio session.
        silenceTask = Task { @MainActor [weak self] in
            while !Task.isCancelled {
                self?.checkSilence()
                try? await Task.sleep(for: .milliseconds(200))
            }
        }
    }

    private func checkSilence() {
        guard phase == .listening, !ownsCall || audioActive else { return }

        if dictation.isRecovering {
            monitorRecovery()
            return
        }
        recoveringStartedAt = nil
        if case .error(let message) = dictation.state {
            handleDictationError(message)
            return
        }

        let current = dictation.transcription
        transcription = current

        if current != lastTranscription {
            lastTranscription = current
            lastTranscriptionUpdate = .now
        } else if !current.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
                  Date.now.timeIntervalSince(lastTranscriptionUpdate) >= responseSpeed
                  .silenceThreshold
        {
            startProcessingPhase()
        }
    }

    private func monitorRecovery() {
        if recoveringStartedAt == nil {
            recoveringStartedAt = .now
        }
        // Keep the turn alive while recovery is genuinely in progress.
        lastTranscriptionUpdate = .now
        // Only give up if recovery is wedged well past the retry ladder —
        // surface it as an error rather than silently proceeding deaf.
        if let started = recoveringStartedAt,
           Date.now.timeIntervalSince(started) >= Self.recoveryTimeout
        {
            recoveringStartedAt = nil
            AppLogger.error("Audio route recovery timed out", category: .livecall)
            error = Localized.Voice.recoveryFailed
            stop()
        }
    }

    private func handleDictationError(_ message: String) {
        if dictationRetries < maxDictationRetries {
            dictationRetries += 1
            AppLogger.warning(
                "Dictation error, retry \(public: dictationRetries)/\(public: maxDictationRetries): \(private: message)",
                category: .livecall
            )
            dictation.stop()
            let delay = min(2.0, 0.3 + Double(dictationRetries) * 0.3)
            dictationRetryTask?.cancel()
            let generation = callGeneration
            dictationRetryTask = Task { @MainActor [weak self] in
                do { try await Task.sleep(for: .seconds(delay)) } catch { return }
                guard let self, callGeneration == generation, phase == .listening,
                      ownsCall, audioActive, !isMuted else { return }
                dictation.start()
            }
        } else {
            AppLogger.error(
                "Dictation failed after \(public: maxDictationRetries) retries: \(private: message)",
                category: .livecall
            )
            error = message
            stop()
        }
    }
}
