import Factory
import Foundation
import SwiftData
import SwiftUI

/// Orchestrates chat state: messaging, streaming, pagination, compaction, and persistence.
@Observable @MainActor
final class ChatViewModel {
    // MARK: - Configuration

    let chatID: UUID

    // MARK: - Dependencies

    private var modelContext: ModelContext!
    @ObservationIgnored
    var prepareMessages: @MainActor ([ChatMessage]) async -> [PreparedMessage] = {
        await PreparedMessage.prepare($0)
    }

    private var voiceService: any VoiceService {
        Container.shared.voiceService()
    }

    private var dictationService: any DictationService {
        Container.shared.dictationService()
    }

    private var languageManager: LanguageManager {
        Container.shared.languageManager()
    }

    private var attachmentStore: any ChatAttachmentStoring {
        Container.shared.chatAttachmentStore()
    }

    // MARK: - State

    var chat: Chat?
    var messageText = ""
    var window = MessageWindow()
    private let skillConnectionGate = SkillConnectionGate()
    var turnPresentation = ChatTurnPresentation()
    var streamTask: Task<Void, Never>?
    typealias TurnInteractions = (
        browse: BrowseHandler,
        options: OptionsHandler,
        connect: ConnectCapabilityHandler
    )

    /// Binds native interaction requests to the turn that created its tool registry.
    var turnInteractions: TurnInteractions {
        let owner = activeTurnID
        let active: @MainActor @Sendable () -> ChatTurnPresentation? = { [weak self] in
            guard let self, let owner, activeTurnID == owner, !Task.isCancelled else { return nil }
            return turnPresentation
        }
        return (
            { await active()?.requestBrowsing($0) ?? .cancelled },
            { await active()?.presentOptions($0) ?? .dismissed },
            { await active()?.requestConnection($0) ?? .cancelled }
        )
    }

    private var activeTurnID: UUID?
    private(set) var chatError: ConnectionError?
    /// True from the moment a turn is kicked off (user send or retry) until the
    /// stream task completes. Covers the gap before the throttler enters
    /// `.waiting`, during which `isStreaming` is still false — used to hide the
    /// retry footer and guard against duplicate retriggers.
    private(set) var isTurnInProgress = false
    var hintComposer: SystemHintComposerAdapter?
    private var backgroundGuard: BackgroundTaskGuard?

    /// Images staged in the composer, waiting to be attached to the next sent message.
    var stagedAttachments: [MessageAttachment] = []

    /// Maximum number of images a single message can carry. Keeps request
    /// payloads bounded and avoids cluttering the chat feed with a large gallery.
    static let maxStagedAttachments = 4

    private var didLoad = false
    private var isInitiativeChat = false

    // MARK: - Computed

    /// Suggestions belong to user-started chats before a turn begins.
    var allowsIcebreakers: Bool {
        window.isPreloaded && !isInitiativeChat && !isTurnInProgress
    }

    var isStreaming: Bool {
        turnPresentation.phase == .waiting || turnPresentation.phase == .streaming
    }

    var chatItems: [ChatItem] {
        ChatItem.buildItems(
            from: window.messages + turnPresentation.committedMessages,
            turnPresentation: turnPresentation,
            chatError: chatError
        )
    }

    /// Whether the agent still owes the chat its first word: the history ends on
    /// an onboarding commit nothing has answered yet. Checked over the tail of
    /// the persisted history, which always holds the commit's call and result
    /// as an adjacent pair.
    var awaitsAgentReply: Bool {
        window.isPreloaded
            && FinishOnboardingTool
            .isUnansweredCommit(window.allPersisted.suffix(8).map { $0.toChatMessage() })
    }

    /// Lets the agent speak first when the history ends on a commit it hasn't
    /// answered: a turn on the history as it stands, with no new user message.
    func continueTurnIfAgentOwesReply(
        agent: Agent,
        provider: Provider,
        space: Space?,
        spaces: [Space],
        mcpServers: [MCPServer],
        integrations: [Integration] = []
    ) {
        guard awaitsAgentReply else { return }
        continueTurn(
            agent: agent,
            provider: provider,
            space: space,
            spaces: spaces,
            mcpServers: mcpServers,
            integrations: integrations
        )
    }

    /// An explicit recovery action stays available even when history ends in partial output.
    var canResumeInitiative: Bool {
        guard let modelContext, window.isPreloaded, !isTurnInProgress,
              !window.allPersisted.contains(where: { $0.role == "user" }) else { return false }
        return InitiativeConversationService.needsResume(chatID: chatID, context: modelContext)
            || (chatError != nil && InitiativeConversationService.hasPendingStart(
                chatID: chatID,
                context: modelContext
            ))
    }

    /// Continues the persisted initiative history without rewinding messages or tool results.
    func resumeInitiative(
        agent: Agent, provider: Provider, space: Space?, spaces: [Space],
        mcpServers: [MCPServer], integrations: [Integration] = []
    ) {
        guard canResumeInitiative else { return }
        continueTurn(
            agent: agent,
            provider: provider,
            space: space,
            spaces: spaces,
            mcpServers: mcpServers,
            integrations: integrations
        )
    }

    /// Surfaces failed initiative startup through the ordinary retry/error UI.
    func showInitiativeError(_ error: Error) {
        chatError = ConnectionError(from: error)
    }

    // MARK: - Staged attachments

    /// Stages `attachment` for the next sent message if under
    /// ``maxStagedAttachments``. Returns whether it was staged.
    @discardableResult
    func stageAttachment(_ attachment: MessageAttachment) -> Bool {
        guard stagedAttachments.count < Self.maxStagedAttachments else { return false }
        stagedAttachments.append(attachment)
        return true
    }

    // MARK: - Init

    init(chatID: UUID) {
        self.chatID = chatID
    }

    // MARK: - Setup

    func setUp(modelContext: ModelContext) {
        guard self.modelContext == nil else { return }
        self.modelContext = modelContext
    }

    // MARK: - Loading

    func loadChat(agents: [Agent]) {
        guard !didLoad else { return }
        didLoad = true

        let id = chatID
        let chatDescriptor = FetchDescriptor<Chat>(
            predicate: #Predicate<Chat> { $0.id == id }
        )
        guard let fetched = try? modelContext.fetch(chatDescriptor).first else {
            return
        }
        chat = fetched

        if let agent = agents.primary {
            hintComposer = SystemHintComposerAdapter(
                proactivity: agent.proactivity,
                knowledgeService: Container.shared.knowledgeService()
            )
        }

        preloadAllMessages()
    }

    /// Loads history and chat origin before publishing feed readiness.
    @discardableResult
    func preloadAllMessages() -> Task<Void, Never> {
        let id = chatID
        return Task {
            let descriptor = FetchDescriptor<Message>(
                predicate: #Predicate<Message> { $0.chat?.id == id },
                sortBy: [SortDescriptor(\.timestamp)]
            )
            window.allPersisted = (try? modelContext.fetch(descriptor)) ?? []
            isInitiativeChat = (try? modelContext.fetchCount(
                FetchDescriptor<InitiativeOccurrence>(predicate: #Predicate { $0.chatID == id })
            )).map { $0 > 0 } ?? true
            window.messages = window.loadInitialWindow()
            window.isPreloaded = true
        }
    }

    func refreshAllPersisted() {
        let id = chatID
        let descriptor = FetchDescriptor<Message>(
            predicate: #Predicate<Message> { $0.chat?.id == id },
            sortBy: [SortDescriptor(\.timestamp)]
        )
        window.allPersisted = (try? modelContext.fetch(descriptor)) ?? []
        // Keep windowStartIndex consistent
        window.windowStartIndex = max(
            0, min(window.windowStartIndex, window.allPersisted.count - window.messages.count)
        )
        window.isPreloaded = true
    }

    // MARK: - Streaming

    func send(
        context: InteractionMode = .text,
        agent: Agent,
        provider: Provider,
        space: Space?,
        spaces: [Space],
        mcpServers: [MCPServer],
        integrations: [Integration] = []
    ) {
        guard !isTurnInProgress || turnPresentation.isAwaitingUserInteraction else { return }
        let sentAt = ContinuousClock.now
        let text = messageText.trimmingCharacters(in: .whitespaces)
        let pendingAttachments = stagedAttachments
        guard !text.isEmpty || !pendingAttachments.isEmpty else { return }

        // If an interactive tool is waiting (e.g. options are showing), stop the current
        // turn cleanly before starting the new user-message turn. handleStop() cancels
        // the pending options continuation via stop(), so no double-resume.
        if turnPresentation.isAwaitingUserInteraction {
            handleStop()
        }

        // Snap window to bottom if scrolled away
        if window.hasNewerMessages { window.snapToBottom() }

        let userMessage = ChatMessage(
            role: "user",
            content: text.isEmpty ? nil : text,
            attachments: pendingAttachments.isEmpty ? nil : pendingAttachments
        )
        skillConnectionGate.beginUserTurn(chatID: chatID, messageID: userMessage.localID)
        window.messages.append(userMessage)
        if !text.isEmpty { seedTitle(from: text) }
        messageText = ""
        stagedAttachments = []

        runTurn(
            userMessage: userMessage,
            context: context,
            sentAt: sentAt,
            agent: agent,
            provider: provider,
            space: space,
            spaces: spaces,
            mcpServers: mcpServers,
            integrations: integrations
        )
    }

    /// Lets the agent speak first: runs a turn on the history as it stands, with
    /// no new user message. Halt the turn after a commit, then resume when the
    /// time is right — such as right after the reveal.
    func continueTurn(
        agent: Agent,
        provider: Provider,
        space: Space?,
        spaces: [Space],
        mcpServers: [MCPServer],
        integrations: [Integration] = [],
        continuationInstruction: String? = nil
    ) {
        guard !isTurnInProgress else { return }
        runTurn(
            userMessage: nil,
            context: .text,
            sentAt: ContinuousClock.now,
            agent: agent,
            provider: provider,
            space: space,
            spaces: spaces,
            mcpServers: mcpServers,
            integrations: integrations,
            continuationInstruction: continuationInstruction
        )
    }

    /// One agent turn, after `userMessage` when there is one.
    private func runTurn(
        userMessage: ChatMessage?,
        context: InteractionMode,
        sentAt: ContinuousClock.Instant,
        agent: Agent,
        provider: Provider,
        space: Space?,
        spaces: [Space],
        mcpServers: [MCPServer],
        integrations: [Integration],
        continuationInstruction: String? = nil
    ) {
        guard let chat = existingChat() else { return }
        let chatID = chatID
        let spaceID = chat.spaceID
        let activeFlow = chat.activeFlow
        let initiatingUserMessageID = skillConnectionGate.messageID(chatID: chatID)
        chatError = nil

        let hasSpaces = spaces.contains(where: { $0.agentID == agent.id })

        let policy = loadPermissionPolicy(for: agent)

        wirePermissionCallbacks(policy: policy, chatID: chatID)

        guard let hintComposer else {
            AppLogger.warning(
                "ChatViewModel turn started before hintComposer was constructed", category: .chat
            )
            return
        }

        let turnID = beginStreaming()
        streamTask = Task {
            defer { finishStreaming(turnID) }
            guard existingChat() != nil else { return }
            guard let msgs = try? await turnMessages(chatID: chatID, userMessage: userMessage)
            else { return }
            guard canContinueTurn(turnID) else { return }
            guard let initiativeExecution = beginInitiative(chatID: chatID, messages: msgs)
            else { return }
            var initiativeCompleted = false
            defer {
                if initiativeExecution { finishInitiative(
                    chatID: chatID,
                    completed: initiativeCompleted
                ) }
            }
            // Route before the turn is built: the prompt budget and tool registry are
            // sized from the model that ends up running.
            let route = await self.applyRoute(
                agent: agent, provider: provider, messages: msgs, conversationID: chatID
            )

            guard canContinueTurn(turnID) else { return }
            let interactions = self.turnInteractions
            let turn: MessagePipeline.TurnInputs
            do { turn = try await MessagePipeline.prepareTurn(
                messages: msgs,
                agent: agent, model: route.model, space: space,
                permissionPolicy: policy,
                spaceID: spaceID, chatID: chatID,
                integrations: integrations,
                activeSkills: resolvedActiveSkills(
                    integrations: integrations,
                    mcpServers: mcpServers
                ),
                activeFlow: activeFlow,
                hintComposer: hintComposer,
                mode: context,
                hasSpaces: hasSpaces,
                onBrowse: interactions.browse, onPresentOptions: interactions.options,
                onConnectCapability: interactions.connect,
                skillConnectionGate: self.skillConnectionGate,
                userMessageID: initiatingUserMessageID
            ) } catch {
                guard activeTurnID == turnID, !Task.isCancelled else { return }
                chatError = ConnectionError(from: error)
                return
            }
            // Persist the current request before selecting durable context boundaries.
            guard canContinueTurn(turnID) else { return }
            if let userMessage { persistMessage(userMessage) }

            guard canContinueTurn(turnID) else { return }
            do {
                initiativeCompleted = try await runPreparedTurn(
                    turn, turnID: turnID, agent: agent, route: route, policy: policy,
                    scope: TurnToolScope(
                        chatID: chatID,
                        spaceID: spaceID,
                        userMessageID: initiatingUserMessageID
                    ),
                    interactions: interactions, sentAt: sentAt,
                    continuationInstruction: continuationInstruction
                )
            } catch { failTurn(turnID, with: error) }
        }
    }

    private func canContinueTurn(_ turnID: UUID) -> Bool {
        activeTurnID == turnID && !Task.isCancelled && existingChat() != nil
    }

    private func runPreparedTurn(
        _ turn: MessagePipeline.TurnInputs, turnID: UUID, agent: Agent, route: TurnRoute,
        policy: AgentPermissionPolicy, scope: TurnToolScope, interactions: TurnInteractions,
        sentAt: ContinuousClock.Instant, continuationInstruction: String?
    ) async throws -> Bool {
        let produced = try await ChatTurnHost.run(
            presenting: turnPresentation,
            refreshTools: toolRefresh(
                turn: turn,
                agent: agent,
                policy: policy,
                scope: scope,
                interactions: interactions
            ),
            messages: turn.apiMessages, tools: turn.registry.definitions,
            agent: agent, provider: route.provider, chatService: Container.shared.chatService(),
            toolExecutor: turn.registry, cacheKey: scope.chatID.uuidString, model: route.model,
            sentAt: sentAt, routing: route.routing, conversationID: scope.chatID,
            continuationInstruction: continuationInstruction
        )
        guard let completed = try await commitTurnOutput(produced, turnID: turnID)
        else { return false }
        generateTitleIfNeeded(
            agent: agent,
            provider: route.provider,
            model: route.model,
            preference: route.routing?.requirements.modelProfile
        )
        return completed.contains { $0.role == "assistant" && !($0.content ?? "").isEmpty }
    }

    private func beginStreaming() -> UUID {
        let turnID = UUID()
        activeTurnID = turnID
        isTurnInProgress = true
        return turnID
    }

    private func finishStreaming(_ turnID: UUID) {
        guard activeTurnID == turnID else { return }
        activeTurnID = nil
        endBackgroundGrace()
        isTurnInProgress = false
    }

    private func beginInitiative(chatID: UUID, messages: [ChatMessage]) -> Bool? {
        do {
            return try InitiativeConversationService.beginExecution(
                chatID: chatID,
                messages: messages,
                context: modelContext
            )
        } catch {
            chatError = ConnectionError(from: error)
            return nil
        }
    }

    private func finishInitiative(chatID: UUID, completed: Bool) {
        do {
            try InitiativeConversationService.finishExecution(
                chatID: chatID,
                completed: completed,
                context: modelContext
            )
        } catch { chatError = ConnectionError(from: error) }
    }

    private func generateTitleIfNeeded(
        agent: Agent,
        provider: Provider,
        model: String,
        preference: ModelProfile?
    ) {
        let count = window.messages.count(where: { $0.role == "assistant" })
        guard count >= ChatTitleGenerator.titleGenerationThreshold else { return }
        ModelProfile.$turn.withValue(preference) {
            _ = generateTitle(agent: agent, provider: provider, model: model)
        }
    }

    private func turnMessages(
        chatID: UUID,
        userMessage: ChatMessage?
    ) async throws -> [ChatMessage] {
        if window.isPreloaded {
            return try await ChatHistorySnapshot.messages(from: window.allPersisted) + [userMessage]
                .compactMap(\.self)
        }
        let descriptor = FetchDescriptor<Message>(
            predicate: #Predicate<Message> { $0.chat?.id == chatID },
            sortBy: [SortDescriptor(\.timestamp)]
        )
        let persisted = try modelContext.fetch(descriptor)
        return persisted.isEmpty ? window.messages : try await ChatHistorySnapshot
            .messages(from: persisted) + [userMessage].compactMap(\.self)
    }

    private struct TurnToolScope {
        let chatID: UUID
        let spaceID: UUID?
        let userMessageID: String?
    }

    private func toolRefresh(
        turn: MessagePipeline.TurnInputs,
        agent: Agent,
        policy: AgentPermissionPolicy,
        scope: TurnToolScope,
        interactions: TurnInteractions
    ) -> ChatTurnHost.ToolRefresh {
        let registry = turn.registry
        return { [weak self] in
            guard let self else { return (tools: registry.definitions, executor: registry) }
            await turn.skillSession.prepareActiveSkills(agent: agent)
            let updatedSkills = turn.skillSession.activeSkills

            let updatedRegistry = ToolRegistry.chat(
                compact: turn.compactToolRefresh,
                spaceID: scope.spaceID, chatID: scope.chatID,
                agentID: agent.id,
                permissionPolicy: policy,
                activeSkills: BundledSkill.alwaysActive
                    + updatedSkills.filter { !$0.alwaysActive },
                skillSession: turn.skillSession,
                mcpSkills: turn.skillSession.mcpSkills(context: agent.modelContext),
                onBrowse: turn.compactToolRefresh ? nil : interactions.browse,
                onPresentOptions: interactions.options,
                onConnectCapability: interactions.connect,
                skillConnectionGate: skillConnectionGate,
                userMessageID: scope.userMessageID
            )
            return (tools: updatedRegistry.definitions, executor: updatedRegistry)
        }
    }

    private func commitTurnOutput(
        _ produced: [ChatMessage],
        turnID: UUID
    ) async throws -> [ChatMessage]? {
        guard activeTurnID == turnID else { return nil }
        try Task.checkCancellation()
        guard existingChat() != nil else {
            turnPresentation.abort()
            return nil
        }
        // Keep streaming state checkpointable while metadata is encoded off main.
        let prepared = await prepareMessages(produced)
        guard activeTurnID == turnID else { return nil }
        try Task.checkCancellation()
        guard existingChat() != nil else {
            turnPresentation.abort()
            return nil
        }
        turnPresentation.settle()
        window.messages.append(contentsOf: produced)
        window.trimIfNeeded()
        persistPreparedMessages(prepared)
        return produced
    }

    private func failTurn(_ turnID: UUID, with error: Error) {
        // A stopped predecessor must leave the replacement turn untouched.
        guard activeTurnID == turnID else { return }
        if !(Task.isCancelled || error is CancellationError) {
            let checkpoint = turnPresentation.buildCheckpoint()
            if existingChat() != nil {
                window.messages.append(contentsOf: checkpoint)
                window.trimIfNeeded()
                persistMessages(checkpoint)
            }
            chatError = ConnectionError(from: error)
        }
        turnPresentation.settle()
        turnPresentation.abort()
    }

    private typealias TurnRoute = (provider: Provider, model: String, routing: RouteRequest?)

    /// Asks the router where this turn should run and applies the answer.
    ///
    /// A route that stays on the user's provider is written back to the agent, so the
    /// choice survives relaunch and keeps the provider's prompt cache warm. An offline
    /// detour is not: `providerID` and `model` keep pointing at what the user picked, and
    /// the next online turn returns there on its own.
    private func applyRoute(
        agent: Agent, provider: Provider, messages: [ChatMessage], conversationID: UUID
    ) async -> TurnRoute {
        guard let request = RouteRequest(
            agent: agent,
            provider: provider,
            messages: messages,
            conversationID: conversationID,
            lastUserMessage: messages.last(where: { $0.role == "user" })?.content
        )
        else {
            return (provider, agent.model, nil)
        }
        await Container.shared.relayModelStatusCache().prepare(for: request)
        let route = await Container.shared.modelRouter().resolve(request)

        guard !route.staysOn(providerID: provider.id) else {
            if agent.autoModel || !ProviderPreset
                .isRelay(provider.baseURL) { agent.model = route.model }
            return (provider, route.model, request)
        }
        let routedID = route.providerID
        guard let context = agent.modelContext,
              let routed = try? context.fetch(
                  FetchDescriptor<Provider>(predicate: #Predicate { $0.id == routedID })
              ).first
        else {
            return (provider, agent.model, nil)
        }
        return (routed, route.model, nil)
    }

    func handleStop() {
        activeTurnID = nil
        isTurnInProgress = false
        endBackgroundGrace()
        let checkpoint = turnPresentation.stop()
        window.messages.append(contentsOf: checkpoint)
        turnPresentation.settle()
        window.trimIfNeeded()
        chatError = nil
        streamTask?.cancel()
        persistMessages(checkpoint)
    }

    /// Replays the trailing user message while preserving its connection-confirmation boundary.
    func retryLastTurn(
        agent: Agent,
        provider: Provider,
        space: Space?,
        spaces: [Space],
        mcpServers: [MCPServer],
        integrations: [Integration] = []
    ) {
        guard !isTurnInProgress,
              let chat = existingChat(),
              let last = window.messages.last,
              last.role == "user",
              let content = last.content?.trimmingCharacters(in: .whitespaces),
              !content.isEmpty
        else { return }

        if turnPresentation.isAwaitingUserInteraction { handleStop() }

        let storedMessage: Message?
        do { storedMessage = try persistedRetryMessage(last) }
        catch {
            chatError = ConnectionError(from: error)
            return
        }
        guard let rewound = window.rewindTrailingUserMessage() else { return }
        if let persisted = rewound.persisted ?? storedMessage {
            modelContext.delete(persisted)
        }
        chat.updatedAt = .now

        if window.hasNewerMessages { window.snapToBottom() }
        chatError = nil

        window.messages.append(last)
        messageText = ""
        runTurn(
            userMessage: last,
            context: .text,
            sentAt: .now,
            agent: agent,
            provider: provider,
            space: space,
            spaces: spaces,
            mcpServers: mcpServers,
            integrations: integrations
        )
    }

    /// Finds the original retry row when history has not been loaded into the window.
    private func persistedRetryMessage(_ message: ChatMessage) throws -> Message? {
        guard !window.isPreloaded else { return nil }
        let identity = message.localID.hasPrefix("msg-")
            ? String(message.localID.dropFirst(4)) : message.localID
        guard let messageID = UUID(uuidString: identity) else { return nil }
        let id = chatID
        var query = FetchDescriptor<Message>(predicate: #Predicate {
            $0.chat?.id == id && $0.id == messageID
        })
        query.fetchLimit = 1
        return try modelContext.fetch(query).first
    }

    // MARK: - Background Grace

    func beginBackgroundGrace() {
        guard isStreaming, backgroundGuard == nil else { return }
        backgroundGuard = BackgroundTaskGuard { [weak self] in
            self?.handleStop()
        }
        backgroundGuard?.begin()
    }

    func endBackgroundGrace() {
        backgroundGuard?.end()
        backgroundGuard = nil
    }

    private func existingChat() -> Chat? {
        guard let modelContext else { return nil }
        return ChatLookup.find(chatID, in: modelContext)
    }

    // MARK: - Persistence

    func persistMessage(_ chatMessage: ChatMessage) {
        guard let chat = existingChat() else { return }
        let message = Message.from(chatMessage)
        message.chat = chat
        modelContext.insert(message)
        InitiativeConversationService.recordOutput(message, chatID: chat.id, context: modelContext)
        chat.updatedAt = .now
        if window.isPreloaded { window.allPersisted.append(message) }
    }

    func persistMessages(_ chatMessages: [ChatMessage]) {
        guard existingChat() != nil else { return }
        persistPreparedMessages(chatMessages.map(PreparedMessage.init))
    }

    private func persistPreparedMessages(_ messages: [PreparedMessage]) {
        guard let chat = existingChat(), !messages.isEmpty else { return }
        for prepared in messages {
            let message = prepared.makeMessage()
            message.chat = chat
            modelContext.insert(message)
            InitiativeConversationService.recordOutput(
                message,
                chatID: chat.id,
                context: modelContext
            )
            if window.isPreloaded { window.allPersisted.append(message) }
        }
        chat.updatedAt = .now
    }

    /// Returns committed conversation history when a live call can take over the chat.
    func historyForLiveCall() -> [ChatMessage]? {
        guard !isTurnInProgress, existingChat() != nil else { return nil }
        return window.isPreloaded
            ? window.allPersisted.map { $0.toChatMessage() }
            : window.messages
    }

    func syncLiveCallMessages() {
        refreshAllPersisted()
        window.messages = window.loadInitialWindow()
    }

    /// Surfaces an error from an abnormally-ended live call as a chat error card,
    /// matching how a failed send is displayed.
    func setLiveCallError(_ error: Error) {
        chatError = ConnectionError(from: error)
    }

    // MARK: - Title Generation

    @discardableResult
    func generateTitle(
        agent: Agent,
        provider: Provider,
        model: String? = nil,
        using overrideMessages: [ChatMessage]? = nil
    ) -> Task<Void, Never>? {
        guard let modelContext else { return nil }
        return ChatTitleGenerator.generate(
            chatID: chatID, context: modelContext, messages: window.messages,
            agent: agent, provider: provider, model: model,
            chatService: Container.shared.chatService(),
            using: overrideMessages
        )
    }

    func seedTitle(from content: String) {
        guard let chat = existingChat() else { return }
        ChatTitleGenerator.seed(chat: chat, from: content)
    }

    // MARK: - Permissions

    /// The chat's persisted active skills, with any whose required capability
    /// is no longer connected dropped, so the prompt never claims a skill whose
    /// tools ``IntegrationManager`` can't supply.
    private func resolvedActiveSkills(
        integrations: [Integration],
        mcpServers: [MCPServer]
    ) -> [Skill] {
        guard let chat = existingChat() else { return [] }
        let connected = Container.shared.integrationManager()
            .connectedCapabilities(integrations: integrations)
        let resolved = SkillCatalog.activeSkills(
            for: chat,
            mcpServers: mcpServers,
            connectedCapabilities: connected
        )
        // Surface the drop when it happens, so a chat's activation state and
        // tool availability don't drift apart silently.
        for skill in chat.activeSkillEntries
            where !resolved.contains(where: { $0.id == skill.skillID })
        {
            let missing = SkillCatalog.skill(forID: skill.skillID, mcpServers: mcpServers)?
                .requiredCapabilities.subtracting(connected).map(\.rawValue)
            AppLogger.info(
                "Dropping active skill \(public: skill.skillID) — capabilities not connected: \(public: missing?.joined(separator: ", ") ?? "?")",
                category: .chat
            )
        }
        return resolved
    }

    func loadPermissionPolicy(for agent: Agent) -> AgentPermissionPolicy {
        PermissionPolicyLoader.load(
            for: agent,
            chatID: chatID,
            modelContext: modelContext
        )
    }

    private func wirePermissionCallbacks(policy: AgentPermissionPolicy, chatID: UUID) {
        turnPresentation.permissionPolicy = policy
        let context = modelContext!
        turnPresentation.onChatGrant = { capabilities in
            for capability in capabilities {
                let grant = ChatToolGrant(chatID: chatID, capability: capability)
                context.insert(grant)
            }
        }
    }

    // MARK: - Helpers

    var moveFailed = false

    func moveToSpace(_ spaceID: UUID?) {
        if let chat {
            do {
                try ChatMigration.moveChat(
                    chat,
                    toSpaceID: spaceID,
                    context: modelContext,
                    userInitiated: true
                )
            } catch {
                moveFailed = true
                Haptics.error()
                return
            }
        }
        Haptics.medium()
    }
}
