import Factory
import SwiftData
import SwiftUI
import UIKit

/// The active chat screen: message feed, input bar, streaming, and live call access.
struct ChatView: View {
    let chatID: UUID
    /// What the chat should arm on open, or `nil` for a plain open.
    var opening: ChatOpening?

    @Environment(\.modelContext) private var modelContext
    @Environment(\.colors) private var colors
    @Injected(\.voiceService) private var voiceService
    @Injected(\.speechService) private var speechService
    @Injected(\.dictationService) private var dictationService
    @Environment(\.scenePhase) private var scenePhase
    @Environment(\.markdownRenderConfig) private var markdownRenderConfig
    @Injected(\.markdownDocumentCache) private var markdownDocumentCache
    @Injected(\.languageManager) private var languageManager
    @Query(sort: \Provider.createdAt) private var providers: [Provider]
    @Query private var agents: [Agent]
    @Query private var spaces: [Space]
    @Query(filter: #Predicate<MCPServer> { $0.isEnabled }) private var mcpServers: [MCPServer]
    @Query(filter: #Predicate<Integration> { $0.isEnabled }) private var integrations: [Integration]

    @State private var viewModel: ChatViewModel
    @State private var showLiveCall = false
    @State private var liveCallHistory: [ChatMessage] = []
    @State private var voiceDownloadItem: AssetItem?
    @State private var didPresentStartLiveCall = false
    @State private var showNonVisionStagedWarning = false
    @State private var supportsVision = false
    /// False until the loaded history has been parsed into ``MarkdownDocumentCache``, so
    /// the feed's first frame draws at final heights instead of settling into them.
    @State private var isContentReady = false
    @State private var isCallCoverActive = false
    @State private var bottomScrollRequest: UUID?

    private struct ContentPreparationID: Equatable {
        var isLoaded: Bool
        var callReturn: UUID?
    }

    @Environment(\.dismiss) private var dismiss
    @Injected(\.chatAttachmentStore) private var attachmentStore
    @Injected(\.aiConsentStore) private var consentStore
    /// What to do once the user allows sharing with the active provider.
    @State private var pendingConsentAction: (() -> Void)?

    init(chatID: UUID, opening: ChatOpening? = nil) {
        self.chatID = chatID
        self.opening = opening
        _viewModel = State(initialValue: ChatViewModel(chatID: chatID))
    }

    private var agent: Agent? {
        guard let chat = viewModel.chat else { return nil }
        return agents.first { $0.id == chat.agentID }
    }

    private var activeProvider: Provider? {
        guard let agent else { return nil }
        return providers.first { $0.id == agent.providerID }
    }

    private var space: Space? {
        guard let spaceID = viewModel.chat?.spaceID else { return nil }
        return spaces.first { $0.id == spaceID }
    }

    private var agentSpaceSnapshots: [SpaceSnapshot] {
        guard let agent else { return [] }
        return spaces
            .filter { $0.agentID == agent.id && $0.bootstrapComplete }
            .map { SpaceSnapshot(
                id: $0.id,
                name: $0.name,
                emoji: $0.emoji,
                instructions: $0.instructions
            ) }
    }

    private var canSend: Bool {
        agent != nil && activeProvider != nil
    }

    /// Under automatic selection there is no model yet when composing, so the question is
    /// whether the router *could* find one that sees, not whether the current one does.
    private func refreshVisionSupport() async {
        guard let agent, let provider = activeProvider,
              let request = RouteRequest(
                  agent: agent,
                  provider: provider,
                  requirements: RouteRequirements(needsVision: true)
              )
        else {
            supportsVision = false
            return
        }
        supportsVision = await Container.shared.modelRouter().canSatisfy(request)
    }

    /// Lets the agent speak first when the history ends on something it should
    /// answer, like the onboarding commit once the user has seen the reveal.
    private func replyFirstIfAwaited() {
        guard viewModel.window.isPreloaded else { return }
        if viewModel.canResumeInitiative {
            viewModel.showInitiativeError(InitiativeError.interrupted)
            return
        }
        guard viewModel.window.isPreloaded,
              viewModel.awaitsAgentReply || InitiativeConversationService.hasPendingStart(
                  chatID: chatID,
                  context: modelContext
              ) else { return }
        guard let agent, let provider = activeProvider else {
            viewModel.showInitiativeError(InitiativeError.providerUnavailable)
            return
        }
        afterConsent {
            do {
                if try InitiativeConversationService.claimStart(
                    chatID: chatID,
                    context: modelContext
                ) {
                    viewModel.continueTurn(
                        agent: agent,
                        provider: provider,
                        space: space,
                        spaces: spaces,
                        mcpServers: mcpServers,
                        integrations: integrations
                    )
                    return
                }
            } catch {
                viewModel.showInitiativeError(error)
                return
            }
            viewModel.continueTurnIfAgentOwesReply(
                agent: agent,
                provider: provider,
                space: space,
                spaces: spaces,
                mcpServers: mcpServers,
                integrations: integrations
            )
        }
    }

    /// Prewarms the loaded history's markdown before the feed is revealed. Only assistant
    /// messages, and only the blocks the library draws: code, dividers and tables have
    /// their own views.
    private func prewarmMarkdown() async {
        guard viewModel.window.isPreloaded, !isContentReady, !isCallCoverActive else { return }
        let callReturn = bottomScrollRequest
        // Documents are cached by block text, so the message ID here is immaterial.
        let texts = viewModel.window.messages
            .filter { $0.role != "user" }
            .compactMap(\.content)
            .flatMap { ContentBlock.split($0, messageID: "", isStreaming: false) }
            .filter { $0.kind.usesMarkdownRenderer }
            .map(\.text)
        await markdownDocumentCache.prewarm(texts, config: markdownRenderConfig)
        guard !Task.isCancelled, !isCallCoverActive,
              bottomScrollRequest == callReturn else { return }
        isContentReady = true
    }

    /// Changes that could alter which models are on offer.
    private var visionGateKey: String {
        "\(agent?.model ?? "")|\(agent?.autoModel ?? false)|\(activeProvider?.id.uuidString ?? "")|\(activeProvider?.availableModels.count ?? 0)"
    }

    private var showVoiceDownload: Binding<Bool> {
        Binding(
            get: { voiceDownloadItem != nil },
            set: { if !$0 { voiceDownloadItem = nil } }
        )
    }

    private var header: some View {
        ChatHeaderView(
            chat: viewModel.chat,
            emoji: agent?.emoji,
            onBack: { dismiss() },
            onPhone: startLiveCall,
            isPhoneDisabled: !canSend || viewModel.isTurnInProgress
        )
    }

    var body: some View {
        @Bindable var viewModel = viewModel

        VStack(spacing: 0) {
            if !canSend, viewModel.window.messages.isEmpty {
                header

                AppEmptyState(
                    icon: Iconography.Functional.avatar,
                    title: Localized.Agent.EmptyState.title,
                    description: Localized.Agent.EmptyState.setupHint
                )
            } else {
                ChatFeed(
                    items: viewModel.chatItems,
                    throttler: viewModel.turnPresentation.throttler,
                    streamingItemID: viewModel.turnPresentation.streamingItemID,
                    chatPhase: viewModel.turnPresentation.chatPhase,
                    messageText: $viewModel.messageText,
                    isInputDisabled: !canSend ||
                        (viewModel.isTurnInProgress && !viewModel.turnPresentation
                            .isAwaitingUserInteraction),
                    autoStartDictation: opening == .dictation,
                    autoShowCamera: opening == .camera,
                    onSend: { context in
                        afterConsent {
                            guard let agent, let provider = activeProvider else { return }
                            viewModel.send(
                                context: context,
                                agent: agent,
                                provider: provider,
                                space: space,
                                spaces: spaces,
                                mcpServers: mcpServers,
                                integrations: integrations
                            )
                        }
                    },
                    onStop: (viewModel.isStreaming && !viewModel.turnPresentation
                        .isAwaitingUserInteraction) ? { viewModel.handleStop() } : nil,
                    pagination: FeedPagination(
                        hasOlderMessages: viewModel.window.hasOlderMessages,
                        onLoadMore: { viewModel.window.loadOlderMessages() },
                        hasNewerMessages: viewModel.window.hasNewerMessages,
                        onLoadNewer: { viewModel.window.loadNewerMessages() },
                        onSnapToBottom: { viewModel.window.snapToBottom() },
                        bottomScrollRequest: bottomScrollRequest,
                        onScrollPositionChanged: { isAtBottom in
                            viewModel.window.isUserAtBottom = isAtBottom
                        }
                    ),
                    interactions: FeedInteractions(
                        permissionRequest: viewModel.turnPresentation.pendingPermission,
                        onPermissionResponse: { response, requestID in
                            viewModel.turnPresentation.resolvePermission(
                                response,
                                requestID: requestID
                            )
                        },
                        browsingRequest: viewModel.turnPresentation.pendingBrowsing,
                        onBrowsingComplete: { result, id in
                            viewModel.turnPresentation.resolveBrowsing(result, requestID: id)
                        },
                        onOptionSelected: { label, id in
                            viewModel.turnPresentation.resolveOptions(
                                .selected(label: label),
                                requestID: id
                            )
                        },
                        connectionRequest: viewModel.turnPresentation.pendingConnection,
                        onConnectionResolved: { result, id in
                            viewModel.turnPresentation.resolveConnection(result, requestID: id)
                        }
                    ),
                    context: FeedContext(
                        agentName: agent?.name ?? "",
                        spaces: agentSpaceSnapshots,
                        currentSpaceID: viewModel.chat?.spaceID,
                        onMoveToSpace: { spaceID in viewModel.moveToSpace(spaceID) },
                        supportsVision: supportsVision,
                        stagedAttachments: viewModel.stagedAttachments,
                        onStageImage: stageImage,
                        onRemoveStagedAttachment: { attachment in
                            viewModel.stagedAttachments.removeAll { $0.id == attachment.id }
                            attachmentStore.delete(id: attachment.id)
                        }
                    ),
                    allowsIcebreakers: viewModel.allowsIcebreakers,
                    isLoaded: viewModel.window.isPreloaded,
                    isContentReady: isContentReady,
                    onUserMessageFooterAction: (!viewModel.isTurnInProgress && canSend)
                        ? {
                            afterConsent {
                                guard let agent, let provider = activeProvider else { return }
                                viewModel.retryLastTurn(
                                    agent: agent,
                                    provider: provider,
                                    space: space,
                                    spaces: spaces,
                                    mcpServers: mcpServers,
                                    integrations: integrations
                                )
                            }
                        }
                        : nil,
                    onContinue: {
                        afterConsent {
                            guard let agent, let provider = activeProvider,
                                  viewModel.chatError?.recovery != nil else { return }
                            viewModel.continueTurn(
                                agent: agent, provider: provider, space: space, spaces: spaces,
                                mcpServers: mcpServers, integrations: integrations,
                                continuationInstruction: viewModel.chatError?
                                    .recovery == .continueTurn
                                    ? Prompt.Hints.Continuation.missingReply : Prompt.Hints
                                    .Continuation.interrupted
                            )
                        }
                    },
                    header: { header }
                )
                if viewModel.canResumeInitiative {
                    AppButton(Localized.Intent.resumeInitiative, variant: .secondary) {
                        afterConsent {
                            guard let agent, let provider = activeProvider else { return }
                            viewModel.resumeInitiative(
                                agent: agent,
                                provider: provider,
                                space: space,
                                spaces: spaces,
                                mcpServers: mcpServers,
                                integrations: integrations
                            )
                        }
                    }
                    .disabled(!canSend)
                    .padding(.horizontal, Spacing.n16)
                    .padding(.vertical, Spacing.n8)
                }
            }
        }
        .background(colors.surface.standard.base.ignoresSafeArea())
        .toolbar(.hidden, for: .navigationBar)
        .fullScreenCover(isPresented: $showLiveCall, onDismiss: finishLiveCall) {
            if let agent, let provider = activeProvider {
                LiveCallView(
                    agent: agent,
                    provider: provider,
                    initialMessages: liveCallHistory,
                    messages: $viewModel.window.messages,
                    isPresented: $showLiveCall,
                    permissionPolicy: viewModel.loadPermissionPolicy(for: agent),
                    chatID: viewModel.chat?.id,
                    spaceID: viewModel.chat?.spaceID,
                    space: space,
                    mcpServers: mcpServers,
                    integrations: integrations,
                    onPersist: { [modelContext] newMessages in
                        guard let chat = viewModel.chat else { return }
                        for cm in newMessages {
                            let message = Message.from(cm)
                            message.chat = chat
                            modelContext.insert(message)
                        }
                        chat.updatedAt = .now
                    },
                    onChatGrant: { [modelContext] capabilities in
                        guard let chat = viewModel.chat else { return }
                        for capability in capabilities {
                            let grant = ChatToolGrant(chatID: chat.id, capability: capability)
                            modelContext.insert(grant)
                        }
                    },
                    onError: { error in
                        viewModel.setLiveCallError(error)
                    }
                )
            }
        }
        .appSheet(
            isPresented: showVoiceDownload,
            title: voiceDownloadItem?.asset.displayName ?? "",
            description: voiceDownloadItem?.asset.downloadDescription,
            detents: [.medium],
            fitsContent: true
        ) {
            AssetDownloadSheetContent(
                asset: voiceDownloadItem!.asset,
                onAccept: {
                    voiceDownloadItem = nil
                    openLiveCall()
                },
                onDecline: {
                    voiceDownloadItem = nil
                    openLiveCall()
                }
            )
        }
        .alert(Localized.Space.moveFailed, isPresented: $viewModel.moveFailed) {
            Button(Localized.Common.Actions.ok, role: .cancel) {}
        }
        .onAppear {
            viewModel.setUp(modelContext: modelContext)
            viewModel.loadChat(agents: agents)
            syncVoice()
            presentStartLiveCall()
        }
        .onChange(of: agent?.voiceIdentifier) { syncVoice() }
        .onChange(of: scenePhase) { _, newPhase in
            if newPhase == .background, viewModel.isStreaming {
                viewModel.beginBackgroundGrace()
            }
            if newPhase == .active {
                viewModel.endBackgroundGrace()
            }
            if newPhase == .active, !viewModel.window.messages.isEmpty {
                if let agent, let provider = activeProvider {
                    viewModel.generateTitle(agent: agent, provider: provider)
                }
            }
        }
        .task(id: visionGateKey) { await refreshVisionSupport() }
        .task(id: ContentPreparationID(
            isLoaded: viewModel.window.isPreloaded, callReturn: bottomScrollRequest
        )) { await prewarmMarkdown() }
        .task(id: viewModel.window.isPreloaded) { replyFirstIfAwaited() }
        // Attempts are what change model health, so re-ask once each turn settles:
        // the last vision-capable model may have been quarantined mid-conversation.
        .onChange(of: viewModel.isTurnInProgress) { _, inProgress in
            guard !inProgress else { return }
            Task { await refreshVisionSupport() }
        }
        .onChange(of: supportsVision) { _, nowSupports in
            // When the model switches away from vision, clear any staged images.
            if !nowSupports, !viewModel.stagedAttachments.isEmpty {
                attachmentStore.deleteAll(viewModel.stagedAttachments)
                viewModel.stagedAttachments = []
                showNonVisionStagedWarning = true
            }
        }
        .appSheet(
            isPresented: showConsent,
            title: consentRecipient?.title ?? "",
            description: consentRecipient?.description,
            fitsContent: true
        ) {
            if let recipient = consentRecipient {
                AIConsentContent(
                    recipient: recipient,
                    onAllow: allowActiveProvider,
                    onDecline: { pendingConsentAction = nil }
                )
                .padding(.horizontal, Spacing.n16)
            }
        }
        .appSheet(
            isPresented: $showNonVisionStagedWarning,
            title: Localized.Attachment.imageStagedOnNonVisionTitle,
            description: Localized.Attachment.imageStagedOnNonVisionMessage,
            detents: [.medium],
            fitsContent: true
        ) {
            EmptyView()
        }
    }

    private func syncVoice() {
        var service = speechService
        service.voiceIdentifier = agent?.voiceIdentifier
    }

    /// Presents the live call a widget or shortcut launch asked for, once the
    /// chat is on screen. Reuses the phone button's voice-download gate.
    private func presentStartLiveCall() {
        guard opening == .liveCall, !didPresentStartLiveCall else { return }
        didPresentStartLiveCall = true
        startLiveCall()
    }

    /// Reuses the phone button's voice-download gate before presenting the live call.
    private func startLiveCall() {
        guard canSend, !viewModel.isTurnInProgress else { return }
        afterConsent(presentLiveCall)
    }

    private func presentLiveCall() {
        guard canSend, !viewModel.isTurnInProgress else { return }
        if let asset = voiceService.upgradeAsset(for: languageManager.currentLanguage),
           !asset.state.isBusy
        {
            voiceDownloadItem = AssetItem(asset)
        } else {
            openLiveCall()
        }
    }

    private func finishLiveCall() {
        isCallCoverActive = false
        isContentReady = false
        viewModel.syncLiveCallMessages()
        bottomScrollRequest = UUID()
        if let agent, let provider = activeProvider {
            viewModel.generateTitle(agent: agent, provider: provider)
        }
    }

    private func openLiveCall() {
        guard canSend, let history = viewModel.historyForLiveCall() else { return }
        liveCallHistory = history
        isCallCoverActive = true
        isContentReady = false
        showLiveCall = true
    }

    // MARK: - Consent

    /// Runs `action` once sharing with the active provider is allowed, asking
    /// first when it is not. Declining sends nothing; the next try asks again.
    private func afterConsent(_ action: @escaping () -> Void) {
        guard let provider = activeProvider,
              consentStore.needsConsent(baseURL: provider.baseURL)
        else { return action() }
        pendingConsentAction = action
    }

    private func allowActiveProvider() {
        if let provider = activeProvider { consentStore.allow(baseURL: provider.baseURL) }
        let action = pendingConsentAction
        pendingConsentAction = nil
        action?()
    }

    private var showConsent: Binding<Bool> {
        Binding(
            get: { pendingConsentAction != nil },
            set: { if !$0 { pendingConsentAction = nil } }
        )
    }

    private var consentRecipient: AIConsentContent.Recipient? {
        activeProvider.map(AIConsentContent.Recipient.init(provider:))
    }

    /// Normalises and saves a newly picked image, then stages it for the next
    /// send. No-ops once ``ChatViewModel/maxStagedAttachments`` is reached.
    private func stageImage(_ image: UIImage) {
        guard viewModel.stagedAttachments.count < ChatViewModel.maxStagedAttachments else {
            return
        }
        Task {
            guard let data = image.jpegData(compressionQuality: 1.0) else { return }
            if let attachment = try? attachmentStore.save(imageData: data, id: UUID()) {
                viewModel.stageAttachment(attachment)
            }
        }
    }
}
