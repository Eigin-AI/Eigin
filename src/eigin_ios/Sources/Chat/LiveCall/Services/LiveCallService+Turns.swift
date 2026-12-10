import Factory
import SwiftData

/// Conversation preparation, tool execution, and streaming speech.
extension LiveCallService {
    /// Asks to connect what a skill needs over the call, but only while the
    /// call is on screen: in the background there is no one to ask, so
    /// activation says so rather than recording a no.
    private var connectHandler: ConnectCapabilityHandler? {
        guard isForegrounded else { return nil }
        let invocation = turnPresentation
        return { [weak self, weak invocation] request in
            guard let self, let invocation, turnPresentation === invocation, isForegrounded,
                  !Task.isCancelled else { return .cancelled }
            return await invocation.requestConnection(request)
        }
    }

    // MARK: - Skills

    @MainActor
    private func loadActiveSkills(agent: Agent) -> [Skill] {
        guard let chat = fetchChat(agent: agent) else { return [] }
        let connected = Container.shared.integrationManager()
            .connectedCapabilities(integrations: fetchEnabledIntegrations())
        return SkillCatalog.activeSkills(
            for: chat,
            mcpServers: mcpServers,
            connectedCapabilities: connected
        )
    }

    @MainActor
    private func fetchChat(agent: Agent) -> Chat? {
        guard let chatID, let context = agent.modelContext else { return nil }
        let targetChatID = chatID
        var descriptor = FetchDescriptor<Chat>(
            predicate: #Predicate { $0.id == targetChatID }
        )
        descriptor.fetchLimit = 1
        return (try? context.fetch(descriptor))?.first
    }

    /// Enabled integrations used when preparing the next turn.
    @MainActor
    private func fetchEnabledIntegrations() -> [Integration] {
        guard let agent, let context = agent.modelContext else { return [] }
        return ((try? context.fetch(FetchDescriptor<Integration>())) ?? []).filter(\.isEnabled)
    }

    // MARK: - Chat

    /// Reconsiders the model on call entry and retains call preferences throughout the turn.
    private func routedModel(
        agent: Agent, provider: Provider, chatID: UUID?, messages: [ChatMessage]
    ) async -> (String, RouteRequest?) {
        guard let request = RouteRequest(
            agent: agent,
            provider: provider,
            messages: messages,
            conversationID: chatID,
            lastUserMessage: messages.last(where: { $0.role == "user" })?.content,
            interaction: .call,
            interactionID: callManager.activeCallUUID
        )
        else {
            return (agent.model, nil)
        }
        await Container.shared.relayModelStatusCache().prepare(for: request)
        let route = await modelRouter.resolve(request)
        guard route.staysOn(providerID: provider.id) else { return (agent.model, request) }
        return (route.model, request)
    }

    func sendMessage(_ text: String) {
        guard let agent, let provider else { return }
        guard let policy = permissionPolicy else { return }
        let chatService = Container.shared.chatService()
        guard let hintComposer else { return }

        let userMessage = ChatMessage(role: "user", content: text)
        if let chatID {
            skillConnectionGate.beginUserTurn(chatID: chatID, messageID: userMessage.localID)
        }
        messages.append(userMessage)
        onPersist?([userMessage])

        // Reset streaming TTS for next turn
        speech.reset()
        speech.voiceIdentifier = agent.voiceIdentifier

        // Build a policy with dynamic canPromptUser based on foreground state
        let livePolicy = AgentPermissionPolicy(
            builtInGrants: policy.builtInGrants,
            discoveredGrants: policy.discoveredGrants,
            chatGrants: policy.chatGrants,
            canPromptUser: isForegrounded
        )

        turnPresentation = ChatTurnPresentation(
            throttler: PassthroughThrottler(), permissionPolicy: livePolicy
        )
        configureTurnCallbacks()

        let invocation = turnPresentation
        startTurn { [weak self] in
            guard let self else { return }

            // Preserve call preferences through dispatch and tool continuations.
            let (routedModel, routing) = await routedModel(
                agent: agent, provider: provider, chatID: chatID, messages: messages
            )

            let activeSkills = loadActiveSkills(agent: agent)

            let turn = try await MessagePipeline.prepareTurn(
                messages: messages, agent: agent, model: routedModel, space: space,
                permissionPolicy: policy,
                spaceID: spaceID, chatID: chatID,
                integrations: fetchEnabledIntegrations(),
                activeSkills: activeSkills,
                activeFlow: fetchChat(agent: agent)?.activeFlow,
                hintComposer: hintComposer,
                mode: .liveCall,
                hasSpaces: false,
                onConnectCapability: connectHandler,
                skillConnectionGate: skillConnectionGate,
                userMessageID: userMessage.localID
            )
            try Task.checkCancellation()

            let apiMessages = turn.apiMessages

            let refreshTools = toolRefresh(
                turn,
                agent: agent,
                policy: policy,
                userMessageID: userMessage.localID
            )

            do {
                let produced = try await ChatTurnHost.run(
                    presenting: invocation,
                    refreshTools: refreshTools,
                    messages: apiMessages,
                    tools: turn.registry.definitions,
                    agent: agent, provider: provider,
                    chatService: chatService, toolExecutor: turn.registry,
                    cacheKey: chatID?.uuidString,
                    model: routedModel,
                    routing: routing,
                    conversationID: chatID
                )
                finishTurn(produced, from: invocation)
            } catch is CancellationError {
                // Stopped by user
            } catch {
                guard !Task.isCancelled, turnPresentation === invocation else {
                    // The user interrupted the turn (taking a turn cancels the
                    // in-flight request), which surfaces as URLError.cancelled
                    // rather than Swift's CancellationError. interrupt() already
                    // handles teardown and restarts listening — nothing to do.
                    return
                }
                AppLogger.error(
                    "Live call chat error: \(private: error.localizedDescription)",
                    category: .livecall
                )
                let checkpoint = turnPresentation.buildCheckpoint()
                messages.append(contentsOf: checkpoint)
                onPersist?(checkpoint)
                turnPresentation.settle()
                endCallWithError(error)
            }
        }
    }

    /// Commits only the utterance that still owns audio and presentation.
    private func finishTurn(_ produced: [ChatMessage], from invocation: ChatTurnPresentation) {
        guard !Task.isCancelled, turnPresentation === invocation else { return }
        messages.append(contentsOf: produced)
        onPersist?(produced)
        turnPresentation.settle()
        turnPresentation.onContentDelta = nil
        speech.finish()
    }

    private func configureTurnCallbacks() {
        turnPresentation.onChatGrant = { [weak self] capabilities in
            guard let self else { return }
            if var p = permissionPolicy {
                p.grantForChat(capabilities)
                permissionPolicy = p
            }
            onChatGrant?(capabilities)
        }
        turnPresentation.onContentDelta = { [weak self] delta in
            guard let self, phase == .processing || phase == .speaking else { return }
            // Keep voice in sync so mid-turn changes (via SetPresentationTool) take effect.
            speech.voiceIdentifier = agent?.voiceIdentifier
            speech.feedDelta(delta)
        }
        turnPresentation.onSegmentEnd = { [weak self] in
            guard let self, phase == .processing || phase == .speaking else { return }
            // Speak the pre-tool prose now instead of waiting for the whole
            // turn; open the stream again when the next round streams in.
            speech.flushSegment()
        }
        turnPresentation.beforeToolCall = { [weak self] toolName in
            guard let self else { return }
            // Let the agent finish speaking before the tool UI appears.
            await speech.waitUntilPlaybackDrains(timeout: Self.preToolSpeechWait)
            // The drain also resumes on cancel/reset during teardown — don't
            // touch phase or sound after a hangup or interrupt.
            guard !Task.isCancelled, phase == .processing || phase == .speaking
            else { return }
            speech.markAudioEnded()
            // Thinking starts now for every tool. Prompted tools stay silent —
            // the permission beep is the cue; the waiting sound joins once the
            // request is granted (afterToolCall).
            let willPrompt = permissionPolicy?.permissionLevel(for: toolName) == .ask
            guard willPrompt == false else {
                phase = .processing
                return
            }
            startThinkingPhase()
        }
        turnPresentation.afterToolCall = { [weak self] in
            guard let self else { return }
            // Back to thinking for the next round's model latency. The next
            // block's onAudioStarted flips us back to speaking.
            guard phase == .processing || phase == .speaking else { return }
            startThinkingPhase()
        }
    }

    private func toolRefresh(
        _ turn: MessagePipeline.TurnInputs,
        agent: Agent,
        policy: AgentPermissionPolicy,
        userMessageID: String
    ) -> ChatTurnHost.ToolRefresh {
        let connect = connectHandler
        return { [weak self] in
            guard let self else {
                return (tools: turn.registry.definitions, executor: turn.registry)
            }
            await turn.skillSession.prepareActiveSkills(agent: agent)
            let updatedSkills = turn.skillSession.activeSkills
            let updatedRegistry = ToolRegistry.chat(
                compact: turn.compactToolRefresh,
                spaceID: spaceID, chatID: chatID,
                agentID: agent.id,
                permissionPolicy: policy,
                activeSkills: BundledSkill.alwaysActive
                    + updatedSkills.filter { !$0.alwaysActive },
                skillSession: turn.skillSession,
                mcpSkills: turn.skillSession.mcpSkills(context: agent.modelContext),
                onConnectCapability: connect,
                skillConnectionGate: skillConnectionGate,
                userMessageID: userMessageID
            )
            return (tools: updatedRegistry.definitions, executor: updatedRegistry)
        }
    }

    /// Runs preparation and dispatch under the task cancelled by call interruption.
    @discardableResult
    func startTurn(_ operation: @escaping @MainActor () async throws -> Void) -> Task<Void, Never> {
        let task = Task { [weak self] in
            do {
                try Task.checkCancellation()
                try await operation()
            } catch {
                guard !Task.isCancelled else { return }
                self?.endCallWithError(error)
            }
        }
        streamTask = task
        return task
    }

    /// Ends the call gracefully after a non-recoverable error: speaks a canned
    /// localized farewell, surfaces the error to the parent chat, and hangs up
    /// once the farewell finishes (or after a watchdog timeout, whichever
    /// comes first).
    private func endCallWithError(_ error: Error) {
        guard phase != .idle else { return }

        silenceTask?.cancel()
        silenceTask = nil
        dictation.stop()
        soundManager.stopAll()
        turnPresentation.abort()
        turnPresentation.onContentDelta = nil
        turnPresentation.onSegmentEnd = nil
        turnPresentation.beforeToolCall = nil
        turnPresentation.afterToolCall = nil

        onError?(error)
        isEndingCall = true

        phase = .speaking
        speech.reset()
        speech.voiceIdentifier = agent?.voiceIdentifier
        speech.feedDelta(Localized.Voice.errorFarewell)
        speech.finish()

        Task { @MainActor [weak self] in
            try? await Task.sleep(for: .seconds(Self.errorFarewellWatchdogDuration))
            guard let self, isEndingCall else { return }
            stop()
        }
    }
}
