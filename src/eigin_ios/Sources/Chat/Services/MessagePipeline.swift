import EiginSDK
import Factory
import Foundation
import SwiftData

/// Adapts local state and executable tools for SDK preparation across chat, calls and watch.
enum MessagePipeline {
    /// Compaction tuning for capable models (the summarisation path).
    enum Compaction {
        /// Context windows at or above this size use ``largeWindowThreshold``.
        static let largeWindowLimit: Int = 500_000

        /// Trigger for windows at or above ``largeWindowLimit``.
        static let largeWindowThreshold: Double = 0.25

        /// Trigger for windows below ``largeWindowLimit``. At 25%, a 300k
        /// model would compact after only 75k tokens; 50% keeps 150k of
        /// conversation before summarising.
        static let smallWindowThreshold: Double = 0.5

        /// Context usage ratio at which summarisation triggers. Large windows
        /// trigger earlier (in fraction terms): they have enough headroom, and
        /// long contexts cost more and rot attention earlier.
        static func threshold(for contextWindow: Int) -> Double {
            contextWindow >= largeWindowLimit ? largeWindowThreshold : smallWindowThreshold
        }

        /// Fraction of the context window kept verbatim after a summary, so
        /// what just happened survives compaction at full fidelity. Scales
        /// with the window: a 128k model retains ~6.4k tokens, a 32k model
        /// ~1.6k.
        static let retainedFraction: Double = 0.05

        /// Minimum recent turns (user message + everything after it) kept
        /// verbatim, even when they exceed ``retainedFraction``.
        static let minimumRetainedTurns = 2
    }

    /// Compaction tuning for small-context on-device models. They can't afford
    /// a summarisation call; the oldest messages are dropped instead, with
    /// hysteresis so the kept prefix — and the on-device KV cache — stays
    /// stable between trims.
    enum SmallContext {
        /// Context windows at or below this size use the sliding window.
        static let windowLimit: Int = 16000

        /// When kept history exceeds the budget, it is trimmed back to this
        /// fraction of it in one step, so the boundary only moves occasionally
        /// instead of every turn.
        static let slidingWindowLowWaterFraction: Double = 0.5

        /// Fraction of the window usable as input budget. The character-based
        /// token estimator can undercount up to 2x for multilingual
        /// SentencePiece models (e.g. Gemma/Danish), so truncate well before
        /// the real limit to leave the engine headroom.
        static let inputSafetyFactor: Double = 0.75
    }

    struct TurnInputs {
        let apiMessages: [ChatMessage]
        /// Original history order used to retain stored rows through compaction.
        let historyMessageIDs: [String]
        let registry: ToolRegistry
        let skillSession: SkillSession
        let estimatedTokens: Int
        let contextWindow: Int
        let compactToolRefresh: Bool
        let isSmallContext: Bool
    }

    // MARK: - Turn Preparation

    /// Prepares the inputs for a single chat turn.
    @MainActor
    static func prepareTurn(
        messages: [ChatMessage],
        agent: Agent,
        // The model the turn will run on, which is the agent's own unless the router
        // routed elsewhere. Sizes the prompt budget and picks the tool registry.
        model: String? = nil,
        space: Space?,
        permissionPolicy: AgentPermissionPolicy,
        spaceID: UUID?,
        chatID: UUID? = nil,
        integrations: [Integration] = [],
        activeSkills: [Skill] = [],
        activeFlow: FlowState? = nil,
        hintComposer: SystemHintComposerAdapter,
        mode: InteractionMode,
        hasSpaces: Bool,
        onBrowse: BrowseHandler? = nil,
        onPresentOptions: OptionsHandler? = nil,
        onConnectCapability: ConnectCapabilityHandler? = nil,
        skillConnectionGate: SkillConnectionGate? = nil,
        userMessageID: String? = nil
    ) async throws -> TurnInputs {
        try Task.checkCancellation()
        if let chatID {
            try InitiativeConversationService.validateTurn(
                chatID: chatID,
                messages: messages,
                context: ModelContext(Container.shared.modelContainer())
            )
        }
        let turnModel = model ?? agent.model
        let profile = EiginSDK.Experimental.Agent.profile(model: turnModel)
        let integrationManager = Container.shared.integrationManager()

        let (accessPolicy, provider) = turnScope(agent: agent, spaceID: spaceID)

        let skillSession = SkillSession(
            chatID: chatID, permissionPolicy: permissionPolicy, accessPolicy: accessPolicy,
            agentID: agent.id,
            connectionRequest: SkillConnectionRequest(
                chatID: chatID, onConnectCapability: onConnectCapability,
                capabilityDeclines: DeclinedCapabilities(), connectionGate: skillConnectionGate,
                userMessageID: userMessageID
            ),
            isSmallContext: profile.small
        )
        await skillSession.prepareActiveSkills(agent: agent, initialSkills: activeSkills)
        try Task.checkCancellation()
        let mcpSkills = skillSession.mcpSkills(context: agent.modelContext)

        let activeIntents = try await prepareKnowledgeAndIntents(
            agentID: agent.id,
            spaceID: spaceID,
            accessPolicy: accessPolicy
        )
        let languageManager = Container.shared.languageManager()
        let (recommended, other) = Container.shared.voiceService()
            .voices(for: languageManager.currentLanguage)
        let voiceNames = (recommended + other).map(\.name)

        // Combine always-active skills with any additionally activated skills
        let allActiveSkills = BundledSkill.alwaysActive + skillSession.activeSkills
            .filter { !$0.alwaysActive }

        // Build tool registry
        let catalog = ToolRegistry.chatCatalog(
            context: ToolContext(
                voiceNames: voiceNames,
                accessPolicy: accessPolicy,
                spaceID: spaceID,
                chatID: chatID,
                agentID: agent.id,
                canPromptUser: permissionPolicy.canPromptUser,
                skillSession: skillSession,
                onBrowse: onBrowse,
                onPresentOptions: onPresentOptions,
                onConnectCapability: onConnectCapability,
                skillConnectionGate: skillConnectionGate,
                userMessageID: userMessageID
            ),
            compact: profile.small, permissionPolicy: permissionPolicy,
            activeSkills: allActiveSkills, mcpSkills: mcpSkills
        )

        let hintInput = SystemHintInput(
            agentID: agent.id,
            bootstrapComplete: agent.bootstrapComplete,
            hasSpaces: hasSpaces,
            messages: [],
            space: space
                .map { SpaceSnapshot(
                    id: $0.id,
                    name: $0.name,
                    emoji: $0.emoji,
                    instructions: $0.instructions
                ) },
            spaceID: spaceID,
            language: languageManager.currentLanguage,
            mode: mode,
            vocabulary: mode == .text
                ? []
                : Container.shared.vocabularyStore().entries(agentName: agent.name),
            activeIntents: activeIntents,
            activeSkills: allActiveSkills,
            availableSkills: BundledSkill.all + mcpSkills,
            connectedCapabilities: integrationManager
                .connectedCapabilities(integrations: integrations),
            declinedCapabilities: DeclinedCapabilities().declined,
            activeFlow: activeFlow,
            unavailableSkills: skillSession.unavailableSkills,
            provider: provider,
            modelID: turnModel,
            isSmallContext: profile.small,
            chatID: chatID
        )
        let prepared = try await hintComposer.prepareTurn(
            hintInput,
            agent: agent,
            history: messages,
            catalog: catalog.facts
        )
        return finalizeTurn(
            prepared,
            history: messages,
            registry: catalog.bind(prepared.tools, small: profile.small),
            skillSession: skillSession,
            profile: profile,
            reasoningOrigin: ReasoningOrigin.destination(
                providerID: agent.providerID, baseURL: provider.baseURL, model: turnModel
            )
        )
    }

    @MainActor private static func turnScope(
        agent: Agent,
        spaceID: UUID?
    ) -> (SpaceAccessPolicy, ProviderSnapshot) {
        let accessPolicy: SpaceAccessPolicy
        var providerSnapshot: ProviderSnapshot?
        if let context = agent.modelContext {
            let publicSpaces = (try? context.fetch(FetchDescriptor<Space>(
                predicate: #Predicate { $0.isPrivate == false }
            ))) ?? []
            let publicSpaceIDs = Set(publicSpaces.map(\.id))
            accessPolicy = SpaceAccessPolicy(
                currentSpaceID: spaceID,
                publicSpaceIDs: publicSpaceIDs
            )

            let targetProviderID = agent.providerID
            if let provider = try? context.fetch(FetchDescriptor<Provider>(
                predicate: #Predicate { $0.id == targetProviderID }
            )).first {
                providerSnapshot = ProviderSnapshot(name: provider.name, baseURL: provider.baseURL)
            }
        } else {
            accessPolicy = SpaceAccessPolicy(currentSpaceID: spaceID, publicSpaceIDs: [])
        }

        return (accessPolicy, providerSnapshot ?? ProviderSnapshot(name: "Unknown", baseURL: ""))
    }

    @MainActor private static func prepareKnowledgeAndIntents(
        agentID: UUID,
        spaceID: UUID?,
        accessPolicy: SpaceAccessPolicy
    ) async throws -> [IntentSnapshot] {
        // Prime the knowledge service with the access policy so public space knowledge is
        // visible
        let knowledgeService = Container.shared.knowledgeService()
        try? await knowledgeService.rebuild(
            spaceID: spaceID,
            agentID: agentID,
            accessPolicy: accessPolicy
        )

        // Fetch active intents
        let intentService = Container.shared.intentService()
        let activeIntents = await (try? intentService.activeIntents(
            agentID: agentID,
            limit: 5,
            accessPolicy: accessPolicy
        )) ?? []

        try Task.checkCancellation()

        return activeIntents
    }

    @MainActor private static func finalizeTurn(
        _ prepared: EiginSDK.Experimental.Agent.Prepared,
        history messages: [ChatMessage],
        registry: ToolRegistry,
        skillSession: SkillSession,
        profile: EiginSDK.Experimental.Agent.ModelProfile,
        reasoningOrigin: ReasoningOrigin?
    ) -> TurnInputs {
        let apiMessages = prepared.messages.map { MessagePreparationSDKConversion.restore(
            $0,
            history: messages
        ) }
        // Token estimation
        let estimatedTokens = TokenEstimator.estimateRequest(
            messages: apiMessages.map { $0.reasoningScoped(to: reasoningOrigin) },
            toolDefinitions: registry.definitions
        )

        AppLogger.debug(
            "Pipeline: ~\(public: estimatedTokens)/\(public: profile.contextWindow) tokens, \(public: apiMessages.count) messages",
            category: .chat
        )

        return TurnInputs(
            apiMessages: apiMessages,
            historyMessageIDs: messages.map(\.localID),
            registry: registry,
            skillSession: skillSession,
            estimatedTokens: estimatedTokens,
            contextWindow: Int(profile.contextWindow),
            compactToolRefresh: prepared.compactToolRefresh,
            isSmallContext: profile.small
        )
    }

    // MARK: - Compaction

    struct CompactionResult {
        let apiMessages: [ChatMessage]
        let summary: ChatMessage?
        /// Whether the chat's needsCompaction flag should remain set (for retry on next turn).
        let needsCompaction: Bool
    }

    /// Compacts everything except the recent messages when usage warrants it
    /// (see ``Compaction``), resuming from `[system, summary, retained…]`.
    /// Summarisation runs in-conversation (see ``CompactionService``).
    ///
    /// Callers should update their `needsCompaction` flag from the result.
    static func compactIfNeeded(
        apiMessages: [ChatMessage],
        historyMessageIDs: [String]? = nil,
        estimatedTokens: Int,
        contextWindow: Int,
        needsCompaction: Bool = false,
        baseURL: String,
        providerID: UUID,
        model: String,
        chatService: any ChatService,
        tools: [ToolDefinition]? = nil,
        cacheKey: String? = nil,
        onProgress: (@Sendable (CompactionPhase) -> Void)? = nil
    ) async -> CompactionResult {
        let reasoningOrigin = ReasoningOrigin.destination(
            providerID: providerID, baseURL: baseURL, model: model
        )
        let history = CompactionHistory(messages: apiMessages, reasoningOrigin: reasoningOrigin)
        if contextWindow <= SmallContext.windowLimit {
            return slidingWindow(
                history: history,
                estimatedTokens: estimatedTokens,
                contextWindow: contextWindow,
                model: model
            )
        }
        guard shouldCompact(
            estimatedTokens: estimatedTokens,
            contextWindow: contextWindow,
            retry: needsCompaction
        ) else {
            return CompactionResult(apiMessages: apiMessages, summary: nil, needsCompaction: false)
        }

        AppLogger.info(
            "Compaction triggered — tokens: \(public: estimatedTokens)/\(public: contextWindow), emergency: \(public: estimatedTokens > contextWindow)",
            category: .chat
        )

        guard let selection = selectCompaction(
            history,
            storedIDs: historyMessageIDs,
            contextWindow: contextWindow
        ) else {
            return CompactionResult(apiMessages: apiMessages, summary: nil, needsCompaction: false)
        }

        AppLogger.info(
            "Compacting \(public: selection.coveredCount) messages, retaining \(public: selection.retained.count)",
            category: .chat
        )

        // Same tools and cache key as the turn itself, so the summarise request
        // keeps the turn's provider cache prefix byte-identical.
        let outcome = await CompactionService.compact(
            apiMessages: apiMessages,
            coveredCount: selection.coveredCount,
            retainedCount: selection.retained.count,
            contextWindow: contextWindow,
            tools: tools,
            cacheKey: cacheKey,
            baseURL: baseURL,
            providerID: providerID,
            model: model,
            chatService: chatService,
            onProgress: onProgress
        )

        return resolveCompaction(
            outcome,
            selection: selection,
            tools: tools,
            contextWindow: contextWindow
        )
    }

    private struct CompactionSelection {
        let history: CompactionHistory
        let retained: [ChatMessage]
        let storedIDs: [String]
        let coveredCount: Int
    }

    private static func selectCompaction(
        _ history: CompactionHistory,
        storedIDs: [String]?,
        contextWindow: Int
    ) -> CompactionSelection? {
        let conversation = Array(history.messages.dropFirst())
        guard conversation.count > 1 else { return nil }
        let retained = retainedTail(
            conversation,
            budgetMessages: history.budgetConversation,
            contextWindow: contextWindow
        )
        let covered = conversation.count - retained.count
        guard covered > 0 else { return nil }
        return CompactionSelection(
            history: history,
            retained: retained,
            storedIDs: storedIDs ?? conversation.map(\.localID),
            coveredCount: covered
        )
    }

    private static func resolveCompaction(
        _ outcome: CompactionService.Outcome,
        selection: CompactionSelection,
        tools: [ToolDefinition]?,
        contextWindow: Int
    ) -> CompactionResult {
        let apiMessages = selection.history.messages
        let retained = selection.retained
        if outcome.droppedAllCovered {
            return compactionFallback(
                messages: [apiMessages[0]] + retained,
                reasoningOrigin: selection.history.reasoningOrigin,
                tools: tools,
                contextWindow: contextWindow
            )
        }

        guard let summary = outcome.summary else {
            return CompactionResult(apiMessages: apiMessages, summary: nil, needsCompaction: true)
        }

        let summaryMessage = storedSummary(
            summary,
            historyIDs: selection.storedIDs,
            retained: retained
        )

        AppLogger.info("Summary stored (\(public: summary.count) chars)", category: .chat)

        return CompactionResult(
            apiMessages: [apiMessages[0], summaryMessage] + retained,
            summary: summaryMessage, needsCompaction: false
        )
    }

    private struct CompactionHistory {
        let messages: [ChatMessage]
        let reasoningOrigin: ReasoningOrigin?

        var budgetConversation: [ChatMessage] {
            messages.dropFirst().map { $0.reasoningScoped(to: reasoningOrigin) }
        }
    }

    private static func shouldCompact(
        estimatedTokens: Int,
        contextWindow: Int,
        retry: Bool
    ) -> Bool {
        if estimatedTokens > contextWindow { return true }
        let threshold = Int(Double(contextWindow) * Compaction.threshold(for: contextWindow))
        if retry { return estimatedTokens >= threshold / 2 }
        return estimatedTokens > threshold
    }

    private static func storedSummary(
        _ summary: String,
        historyIDs: [String],
        retained: [ChatMessage]
    ) -> ChatMessage {
        var summaryMessage = ChatMessage(
            role: "system",
            content: "Summary of earlier conversation:\n\n\(summary)"
        )
        summaryMessage.isCompactionSummary = true
        // Retention counts stored rows, including duplicates removed from the request.
        let retainedIDs = Set(retained.map(\.localID))
        let boundary = historyIDs.firstIndex(where: retainedIDs.contains) ?? historyIDs.endIndex
        summaryMessage.compactionRetainedMessageCount = historyIDs.distance(
            from: boundary,
            to: historyIDs.endIndex
        )

        return summaryMessage
    }

    private static func slidingWindow(
        history: CompactionHistory,
        estimatedTokens: Int,
        contextWindow: Int,
        model: String
    ) -> CompactionResult {
        // Reserve space for generation output so the KV cache doesn't
        // evict the system prompt during generation.
        let maxOutput = KnownModelCatalog.lookup(model)?.maxOutput ?? 256
        let inputBudget = Int(Double(contextWindow - maxOutput) * SmallContext
            .inputSafetyFactor)
        guard estimatedTokens > inputBudget else {
            return CompactionResult(
                apiMessages: history.messages,
                summary: nil,
                needsCompaction: false
            )
        }
        let systemPrompt = history.messages.first!
        let systemTokens = TokenEstimator.estimate(systemPrompt.content ?? "") + 4
        let highMark = max(inputBudget - systemTokens, 0)
        let lowMark = Int(Double(highMark) * SmallContext.slidingWindowLowWaterFraction)
        let conversationMessages = history.budgetConversation
        let truncated = CompactionService.windowedForBudget(
            messages: conversationMessages,
            highMark: highMark,
            lowMark: lowMark
        )
        AppLogger.info(
            "Sliding window: kept \(public: truncated.count)/\(public: conversationMessages.count) messages (budget \(public: highMark), low-water \(public: lowMark))",
            category: .chat
        )
        return CompactionResult(
            apiMessages: [systemPrompt] + history.messages.suffix(truncated.count),
            summary: nil,
            needsCompaction: false
        )
    }

    private static func retainedTail(
        _ conversationMessages: [ChatMessage],
        budgetMessages: [ChatMessage],
        contextWindow: Int
    ) -> [ChatMessage] {
        let retainedBudget = Int(Double(contextWindow) * Compaction.retainedFraction)
        let retainedCount = CompactionService.retainedTail(
            messages: budgetMessages,
            tokenBudget: retainedBudget,
            minimumTurns: Compaction.minimumRetainedTurns
        ).count
        var retained = Array(conversationMessages.suffix(retainedCount))
        // Degenerate conversation with no user turn anywhere — still keep the
        // newest message out of the summary so the payload ends on a model
        // reply the conversation can continue from.
        if retained.isEmpty {
            retained = [conversationMessages.last!]
        }
        return retained
    }

    private static func compactionFallback(
        messages: [ChatMessage],
        reasoningOrigin: ReasoningOrigin?,
        tools: [ToolDefinition]?,
        contextWindow: Int
    ) -> CompactionResult {
        // Minimum-turn retention can itself blow the window-fit budget —
        // warn when the fallback payload still exceeds what fits.
        let fallbackTokens = TokenEstimator.estimateRequest(
            messages: messages
                .map { $0.reasoningScoped(to: reasoningOrigin) },
            toolDefinitions: tools ?? []
        )
        if fallbackTokens > contextWindow {
            AppLogger.warning(
                "Compaction fallback exceeds the window (\(public: fallbackTokens)/\(public: contextWindow))",
                category: .chat
            )
        }
        return CompactionResult(
            apiMessages: messages,
            summary: nil, needsCompaction: false
        )
    }
}
