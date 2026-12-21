import EiginSDK
import Factory
import Foundation
import SwiftData

/// Adapts local state and executable tools for SDK preparation across chat, calls and watch.
enum MessagePipeline {
    struct TurnInputs {
        let apiMessages: [ChatMessage]
        let registry: ToolRegistry
        let refreshTools: ChatTurnHost.ToolRefresh
        let estimatedTokens: Int
        let contextWindow: Int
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
        let messages = try validatedHistory(messages, chatID: chatID, agentID: agent.id)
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

        let toolContext = ToolContext(
            voiceNames: voiceNames, accessPolicy: accessPolicy,
            spaceID: spaceID, chatID: chatID, agentID: agent.id,
            canPromptUser: permissionPolicy.canPromptUser, skillSession: skillSession,
            onBrowse: onBrowse, onPresentOptions: onPresentOptions,
            onConnectCapability: onConnectCapability,
            skillConnectionGate: skillConnectionGate, userMessageID: userMessageID
        )
        let catalog = ToolRegistry.chatCatalog(
            context: toolContext, compact: profile.small,
            permissionPolicy: permissionPolicy, mcpSkills: mcpSkills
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
            refreshTools: TurnTools.refresh(
                context: toolContext, session: skillSession, agent: agent,
                compact: prepared.compactToolRefresh
            ),
            profile: profile,
            reasoningOrigin: ReasoningOrigin.destination(
                providerID: agent.providerID, baseURL: provider.baseURL, model: turnModel
            )
        )
    }

    @MainActor private static func validatedHistory(
        _ messages: [ChatMessage], chatID: UUID?, agentID: UUID
    ) throws -> [ChatMessage] {
        guard let chatID else { return try RequestHistory.messages(messages) }
        let context = ModelContext(Container.shared.modelContainer())
        try InitiativeConversationService.validateTurn(
            chatID: chatID,
            messages: messages,
            context: context
        )
        return try RequestHistory.messages(
            messages,
            chatID: chatID,
            agentID: agentID,
            context: context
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
        refreshTools: @escaping ChatTurnHost.ToolRefresh,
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
            registry: registry,
            refreshTools: refreshTools,
            estimatedTokens: estimatedTokens,
            contextWindow: Int(profile.contextWindow),
            isSmallContext: profile.small
        )
    }
}
