import Factory
import SwiftUI

struct SpaceBootstrapView: View {
    @Environment(\.colors) private var colors
    @Injected(\.chatService) private var chatService
    @Injected(\.voiceService) private var voiceService
    @Environment(\.scenePhase) private var scenePhase
    @Environment(\.dismiss) private var dismiss
    @Injected(\.languageManager) private var languageManager

    let agent: Agent
    let provider: Provider

    @State private var messageText = ""
    @State private var displayMessages: [ChatMessage] = []
    @State private var turnPresentation =
        ChatTurnPresentation(permissionPolicy: AlwaysAllowPolicy(scope: .spaceSetup))
    @State private var streamTask: Task<Void, Never>?
    @State private var chatError: ConnectionError?
    @State private var didAppear = false
    @State private var showFinishButton = false
    @State private var backgroundGuard: BackgroundTaskGuard?

    private var isStreaming: Bool {
        turnPresentation.phase == .waiting || turnPresentation.phase == .streaming
    }

    @State private var doneCalled = false

    private var exchangeCount: Int {
        displayMessages.count(where: { $0.role == "user" })
    }

    private var canFinish: Bool {
        !isStreaming && (doneCalled || exchangeCount >= 8)
    }

    private var chatItems: [ChatItem] {
        ChatItem.buildItems(
            from: displayMessages + turnPresentation.committedMessages,
            turnPresentation: turnPresentation,
            chatError: chatError
        )
    }

    private var stopHandler: (() -> Void)? {
        isStreaming ? { handleStop() } : nil
    }

    var body: some View {
        VStack(spacing: 0) {
            ChatFeed(
                items: chatItems,
                throttler: turnPresentation.throttler,
                streamingItemID: turnPresentation.streamingItemID,
                chatPhase: turnPresentation.chatPhase,
                messageText: $messageText,
                isInputDisabled: isStreaming,
                onSend: { _ in send() },
                onStop: stopHandler,
                allowsIcebreakers: false,
                header: {
                    AppNavigationHeader(
                        title: Localized.Space.Bootstrap.title,
                        leading: {
                            AppActionButton(
                                icon: Iconography.Functional.Arrow.left,
                                variant: .open,
                                size: .medium,
                                action: { dismiss() }
                            )
                        }
                    )
                }
            )
            .safeAreaInset(edge: .bottom, spacing: Spacing.n8) {
                if showFinishButton {
                    Button {
                        finishSetup()
                    } label: {
                        Text(Localized.Space.Bootstrap.finishSetup)
                            .typography(Typography.titleXS)
                            .frame(maxWidth: .infinity)
                            .padding(.vertical, 12)
                    }
                    .buttonStyle(.borderedProminent)
                    .tint(colors.accent)
                    .padding(.horizontal)
                    .padding(.bottom, Spacing.n8)
                    .transition(.move(edge: .bottom).combined(with: .opacity))
                }
            }
            .animation(.spring(duration: 0.35, bounce: 0), value: showFinishButton)
        }
        .background(colors.surface.standard.base.ignoresSafeArea())
        .toolbar(.hidden, for: .navigationBar)
        .onAppear {
            guard !didAppear else { return }
            didAppear = true
            sendInitialGreeting()
        }
        .onChange(of: scenePhase) { _, newPhase in
            if newPhase == .background, isStreaming {
                beginBackgroundGrace()
            }
            if newPhase == .active {
                endBackgroundGrace()
            }
        }
        .onChange(of: canFinish) { _, newValue in
            if newValue, !showFinishButton {
                showFinishButton = true
            }
        }
    }

    private func handleStop() {
        endBackgroundGrace()
        let checkpoint = turnPresentation.stop()
        displayMessages.append(contentsOf: checkpoint)
        turnPresentation.settle()
        chatError = nil
        streamTask?.cancel()
    }

    private func beginBackgroundGrace() {
        guard isStreaming, backgroundGuard == nil else { return }
        backgroundGuard = BackgroundTaskGuard { [self] in
            handleStop()
        }
        backgroundGuard?.begin()
    }

    private func endBackgroundGrace() {
        backgroundGuard?.end()
        backgroundGuard = nil
    }

    private func sendInitialGreeting() {
        chatError = nil
        let messages = [
            ChatMessage(
                role: "system",
                content: Prompt.Space.interview(
                    name: agent.name,
                    emoji: agent.emoji,
                    identity: agent.identityCore,
                    soul: agent.soulCore,
                    user: agent.userCore,
                    language: languageManager.currentLanguage.displayName
                )
            ),
            ChatMessage(role: "user", content: "I'd like to create a new space."),
        ]

        startTurn(messages)
    }

    private func send() {
        let text = messageText.trimmingCharacters(in: .whitespaces)
        guard !text.isEmpty else { return }

        let userMessage = ChatMessage(role: "user", content: text)
        displayMessages.append(userMessage)
        messageText = ""
        chatError = nil

        startTurn(buildAPIMessages())
    }

    private func startTurn(_ messages: [ChatMessage]) {
        let voiceNames = voiceService.recommendedVoices.map(\.name)
        streamTask = Task {
            defer { self.endBackgroundGrace() }
            do {
                let completed = try await SpaceBootstrapTurn.run(
                    presenting: turnPresentation,
                    messages: messages,
                    agent: agent,
                    provider: provider,
                    chatService: chatService,
                    voiceNames: voiceNames,
                    onDone: { doneCalled = true }
                )
                guard !Task.isCancelled else { return }
                turnPresentation.settle()
                displayMessages.append(contentsOf: completed)
            } catch {
                chatError = ConnectionError(from: error)
                turnPresentation.abort()
            }
        }
    }

    private func buildAPIMessages() -> [ChatMessage] {
        var messages: [ChatMessage] = [
            ChatMessage(
                role: "system",
                content: Prompt.Space.interview(
                    name: agent.name,
                    emoji: agent.emoji,
                    identity: agent.identityCore,
                    soul: agent.soulCore,
                    user: agent.userCore,
                    language: languageManager.currentLanguage.displayName
                )
            ),
            ChatMessage(role: "user", content: "I'd like to create a new space."),
        ]
        messages.append(contentsOf: displayMessages)
        return messages
    }

    private func finishSetup() {
        Haptics.light()
        dismiss()
    }
}

/// Runs one bootstrap prompt. The finish button outlives the turn’s completion signal.
@MainActor
enum SpaceBootstrapTurn {
    static func run(
        presenting: ChatTurnPresentation,
        messages: [ChatMessage],
        agent: Agent,
        provider: Provider,
        chatService: ChatService,
        voiceNames: [String],
        onDone: @escaping @MainActor @Sendable () -> Void
    ) async throws -> [ChatMessage] {
        var completed = false
        let registry = ToolRegistry
            .spaceBootstrap(voiceNames: voiceNames) { completed = true; onDone() }
        return try await ChatTurnHost.run(
            presenting: presenting,
            shouldTerminate: { completed },
            messages: messages,
            agent: agent,
            provider: provider,
            chatService: chatService,
            registry: registry
        )
    }
}
