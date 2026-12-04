import EiginSDK
import Factory
import Foundation
import SwiftData

extension ToolRegistry {
    /// All domain tool kits. Each kit owns its tool construction and capabilities.
    ///
    /// `nonisolated(unsafe)` is safe here: the array is an immutable `let` of
    /// metatypes with no shared mutable state.
    nonisolated(unsafe) static let allKits: [any ToolKit.Type] = [
        AgentToolKit.self,
        KnowledgeToolKit.self,
        IntentToolKit.self,
        SkillToolKit.self,
        SpaceToolKit.self,
        ChatToolKit.self,
        WebToolKit.self,
        SystemToolKit.self,
    ]

    /// All built-in capabilities collected from kits + special-purpose tools.
    ///
    /// Integration capabilities (e.g. email) are included statically — derived
    /// from ``BundledIntegrationType/all`` rather than hardcoded per-domain —
    /// so they always show in the permissions UI and resolve correctly for
    /// `AgentPermissionPolicy`, even though the tools themselves only exist in
    /// a turn's tool set when the matching integration is connected. Deduped
    /// by key since two types could one day provide the same capability.
    static let allKitCapabilities: [ToolCapability] =
        allKits.flatMap { $0.capabilities }
            + integrationCapabilities
            + [
                DoneTool.capability,
                BackgroundNotifyTool.capability,
                FinishOnboardingTool.capability,
            ]

    private static var integrationCapabilities: [ToolCapability] {
        var seenKeys = Set<String>()
        return BundledIntegrationType.all.flatMap(\.toolCapabilities)
            .filter { seenKeys.insert($0.key).inserted }
    }

    /// Full chat tool set from all kits.
    @MainActor
    private static func allChatTools(
        context: ToolContext, backgroundKnowledge: (any KnowledgeService)? = nil
    ) -> [any Tool] {
        allKits.flatMap { kit in
            if kit == KnowledgeToolKit.self, let backgroundKnowledge {
                return KnowledgeToolKit.backgroundTools(
                    context: context,
                    knowledgeService: backgroundKnowledge
                )
            }
            return kit.tools(context: context)
        }
    }

    /// Chat tool set filtered by a permission policy and active skills.
    @MainActor
    static func chat(
        compact: Bool = false,
        voiceNames: [String] = [],
        accessPolicy: SpaceAccessPolicy = SpaceAccessPolicy(
            currentSpaceID: nil,
            publicSpaceIDs: []
        ),
        spaceID: UUID? = nil, chatID: UUID? = nil,
        agentID: UUID? = nil,
        permissionPolicy: ToolPermissionPolicy,
        activeSkills: [Skill] = [],
        skillSession: SkillSession? = nil,
        mcpTools: [any Tool] = [],
        mcpSkills: [Skill] = [],
        integrationToolsByCapability: [Capability: [any Tool]] = [:],
        onBrowse: BrowseHandler? = nil,
        onPresentOptions: OptionsHandler? = nil,
        onConnectCapability: ConnectCapabilityHandler? = nil,
        skillConnectionGate: SkillConnectionGate? = nil,
        userMessageID: String? = nil
    ) -> ToolRegistry {
        let context = ToolContext(
            voiceNames: voiceNames,
            accessPolicy: accessPolicy,
            spaceID: spaceID, chatID: chatID, agentID: agentID,
            canPromptUser: (permissionPolicy as? AgentPermissionPolicy)?.canPromptUser ?? true,
            skillSession: skillSession,
            onBrowse: onBrowse,
            onPresentOptions: onPresentOptions,
            onConnectCapability: onConnectCapability,
            skillConnectionGate: skillConnectionGate,
            userMessageID: userMessageID
        )
        return chatCatalog(
            context: context,
            compact: compact,
            permissionPolicy: permissionPolicy,
            activeSkills: activeSkills,
            mcpTools: mcpTools,
            mcpSkills: mcpSkills,
            integrationToolsByCapability: integrationToolsByCapability
        )
        .registry(small: compact)
    }

    @MainActor
    static func chatCatalog(
        context: ToolContext,
        compact: Bool = false,
        permissionPolicy: ToolPermissionPolicy,
        activeSkills: [Skill] = [],
        mcpTools: [any Tool] = [],
        mcpSkills: [Skill] = [],
        integrationToolsByCapability: [Capability: [any Tool]] = [:]
    ) -> HostToolCatalog {
        var tools = allChatTools(context: context)
        if compact {
            tools = tools.map { compactVariant(
                $0,
                spaceID: context.spaceID,
                chatID: context.chatID,
                agentID: context.agentID
            ) }
        } else {
            tools += mcpTools
        }
        let activeSkills = context.skillSession
            .map { BundledSkill.alwaysActive + $0.activeSkills } ?? activeSkills

        let activeCapabilities = Set(activeSkills.flatMap {
            $0.requiredCapabilities.union($0.optionalCapabilities)
        })
        var candidates = tools.map { candidate($0, permissionPolicy) }
        if !compact, let session = context.skillSession {
            for handle in session.toolHandles() {
                tools.append(handle.tool)
                candidates.append(candidate(
                    handle.tool,
                    permissionPolicy,
                    integration: handle.integration?.rawValue
                ))
            }
        }
        for capability in activeCapabilities {
            let implementations = integrationToolsByCapability[capability] ?? []
            tools += implementations
            candidates += implementations.map { candidate(
                $0,
                permissionPolicy,
                integration: capability.rawValue
            ) }
        }
        return HostToolCatalog(tools: tools, facts: .init(
            candidates: candidates,
            activeKeys: activeSkills.flatMap { $0.requiredTools.map(\.key) },
            claimedKeys: (BundledSkill.all + mcpSkills).flatMap { $0.requiredTools.map(\.key) },
            activeIntegrations: activeCapabilities.map(\.rawValue)
        ))
    }

    /// Tool set for small-context models (≤16K, e.g. Gemma 4 E2B).
    ///
    /// Curated tool set for small-context (on-device) models.
    ///
    /// Keeps the declaration footprint small and only includes tools the model
    /// can use reliably with simple string parameters: knowledge search and web
    /// access, plus explicitly timed follow-up notifications.
    @MainActor static func smallChat(
        spaceID: UUID? = nil,
        chatID: UUID? = nil,
        agentID: UUID? = nil,
        permissionPolicy: ToolPermissionPolicy,
        activeSkill: Skill? = nil,
        onBrowse: BrowseHandler? = nil
    ) -> ToolRegistry {
        chatCatalog(
            context: ToolContext(
                spaceID: spaceID,
                chatID: chatID,
                agentID: agentID,
                canPromptUser: (permissionPolicy as? AgentPermissionPolicy)?
                    .canPromptUser ?? true,
                onBrowse: onBrowse
            ),
            compact: true, permissionPolicy: permissionPolicy
        ).registry(small: true)
    }

    @MainActor private static func compactVariant(
        _ tool: any Tool,
        spaceID: UUID?,
        chatID: UUID?,
        agentID: UUID?
    ) -> any Tool {
        switch tool {
        case is SearchKnowledgeTool:
            var compact = SearchKnowledgeTool(
                knowledgeService: Container.shared.knowledgeService(),
                spaceID: nil,
                agentID: agentID
            )
            compact.isSmallContext = true
            return compact
        case is GetChatTranscriptTool: return GetChatTranscriptTool(
                spaceID: spaceID,
                currentChatID: chatID
            )
        case is SearchChatTranscriptTool: return SearchChatTranscriptTool(
                spaceID: spaceID,
                currentChatID: chatID
            )
        case var compact as WebSearchTool: compact.isSmallContext = true; return compact
        case var compact as WebFetchTool: compact.isSmallContext = true; return compact
        default: return tool
        }
    }

    @MainActor private static func candidate(
        _ tool: any Tool,
        _ policy: ToolPermissionPolicy,
        integration: String? = nil
    ) -> EiginSDK.Experimental.Agent.ToolCandidate {
        .init(
            name: tool.name,
            keys: tool.capabilities.map(\.key),
            permitted: policy.permissionLevel(for: tool.name) != .never,
            integration: integration
        )
    }

    /// Space bootstrap tool set.
    @MainActor
    static func spaceBootstrap(
        voiceNames: [String] = [],
        spaceID: UUID? = nil, agentID: UUID? = nil,
        onDone: (@MainActor @Sendable () -> Void)? = nil
    ) -> ToolRegistry {
        let voiceService = Container.shared.voiceService()
        let knowledgeService = Container.shared.knowledgeService()
        let tools: [any Tool] = [
            ReadCoreTool(),
            GetPresentationTool(voiceService: voiceService),
            CreateSpaceTool(),
            DoneTool(onDone: onDone),
            SearchKnowledgeTool(
                knowledgeService: knowledgeService,
                spaceID: spaceID,
                agentID: agentID
            ),
            GetKnowledgeTool(
                knowledgeService: knowledgeService,
                spaceID: spaceID,
                agentID: agentID
            ),
        ]
        return ToolRegistry(tools: tools)
    }

    /// Onboarding conversation tool set.
    ///
    /// Pure conversation: the agent can look up how Eigin works to answer
    /// questions, and commits everything it settled on in one final call. The
    /// commit is only offered once `canCommit`.
    @MainActor
    static func onboarding(
        agentID: UUID,
        userName: String,
        canCommit: Bool = true,
        onCommit: (@MainActor @Sendable (OnboardingCommit) -> Void)? = nil
    ) -> ToolRegistry {
        let knowledgeService = Container.shared.knowledgeService()
        var tools: [any Tool] = [
            SearchKnowledgeTool(
                knowledgeService: knowledgeService,
                spaceID: nil,
                agentID: agentID
            ),
            GetKnowledgeTool(
                knowledgeService: knowledgeService,
                spaceID: nil,
                agentID: agentID
            ),
        ]
        if canCommit {
            tools.append(FinishOnboardingTool(
                userName: userName,
                knowledgeService: knowledgeService,
                onCommit: onCommit
            ))
        }
        return ToolRegistry(tools: tools)
    }

    /// Background prompt tool set.
    @MainActor
    static func background(
        accessPolicy: SpaceAccessPolicy = SpaceAccessPolicy(
            currentSpaceID: nil,
            publicSpaceIDs: []
        ),
        permissionPolicy: (any ToolPermissionPolicy)? = nil,
        agentID: UUID? = nil,
        additionalTools: [any Tool] = [],
        preparationOnly: Bool = false,
        knowledgeService: (any KnowledgeService)? = nil,
        modelContainer: ModelContainer? = nil,
        skillSession: SkillSession? = nil,
        onSignal: @escaping @Sendable (BackgroundToolSignal) -> Void
    ) -> ToolRegistry {
        let context = ToolContext(
            accessPolicy: accessPolicy,
            agentID: agentID,
            canPromptUser: false,
            skillSession: skillSession
        )
        var tools = allChatTools(context: context, backgroundKnowledge: knowledgeService)

        // Background uses its own notification tool and only reads intents.
        let excludedFromBackground: Set<String> = [
            FollowUpTool.capability.key,
            AddIntentTool.capability.key,
            UpdateIntentTool.capability.key,
            ResolveIntentTool.capability.key,
            SetInitiativesTool.toolName, CancelInitiativeTool.toolName,
        ]
        tools += additionalTools
        if preparationOnly {
            tools.append(SavePreparationTool(
                modelContainer: modelContainer ?? Container.shared.modelContainer(),
                knowledgeService: knowledgeService ?? Container.shared.knowledgeService(),
                accessPolicy: accessPolicy
            ))
            tools.removeAll { !PreparationToolPolicy.allows($0.name) }
        }
        tools.removeAll { excludedFromBackground.contains($0.name) }

        // Filter to only .always permission tools
        let alwaysTools = tools.filter { tool in
            if let policy = permissionPolicy {
                return policy.permissionLevel(for: tool.name) == .always
            }
            let caps = ToolRegistry.capabilities(for: tool.name)
            return caps.contains { $0.defaultPermissionLevel == .always }
        }

        var result = alwaysTools
        if !preparationOnly {
            let validator = NotificationSpacingValidator(container: modelContainer ?? Container
                .shared.modelContainer())
            result.append(BackgroundNotifyTool(validateSpacing: { date, now in
                try validator.validate(date: date, now: now)
            }, onSignal: onSignal))
        }
        return ToolRegistry(tools: result, coordinatesKnowledge: knowledgeService != nil)
    }
}
