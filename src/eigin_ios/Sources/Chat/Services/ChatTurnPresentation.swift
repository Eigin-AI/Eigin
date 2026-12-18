import EiginSDK
import Foundation
import SwiftUI

/// A completed request that left the user without a final reply.
enum TurnCompletionError: Error {
    case missingReply
}

/// Phase of the chat execution loop.
enum ChatPhase: Equatable {
    case idle
    case streamingProse
    case streamingTools
    case readyToExecute
    case executingTools
    case done
}

/// Presents SDK turn events and holds pending native interactions for one chat.
@Observable
@MainActor
final class ChatTurnPresentation {
    // MARK: - Published State

    /// Computed properties that read directly from the throttler so that
    /// the 60fps timer updates propagate to the view automatically.
    var phase: StreamThrottler.Phase {
        throttler.phase
    }

    var displayedText: String {
        throttler.displayedText
    }

    var fullText: String {
        throttler.fullText
    }

    var scrollTrigger: Int {
        throttler.scrollTrigger
    }

    var toolEvents: [ToolEvent] {
        toolExecution.toolEvents
    }

    var pendingPermission: PermissionRequest? {
        toolExecution.pendingPermission
    }

    private(set) var pendingBrowsing: BrowsingRequest?
    private(set) var pendingConnection: CapabilityRequest?

    /// True while an interactive tool is executing (e.g. presenting options to the user).
    /// When true the view layer re-enables the input bar and hides the stop button.
    var isAwaitingUserInteraction: Bool {
        toolExecution.isAwaitingUserInteraction
    }

    /// Optional callback fired on each content delta (used by live call for streaming TTS).
    var onContentDelta: ((String) -> Void)?
    /// Fired when a round ends with a tool call and prose was buffered for it
    /// (used by live call to flush TTS so pre-tool prose speaks while the tool
    /// executes). Not fired when the round had no prose.
    var onSegmentEnd: (() -> Void)?
    /// Awaited before executing each model-requested tool call — lets the
    /// caller sequence action after speech (e.g. live call letting the agent
    /// finish saying what it's about to do before the tool runs). Receives the
    /// tool name. Not awaited for host-supplied initial calls or
    /// local-model inline tools.
    var beforeToolCall: ((String) async -> Void)?
    /// Fired after each model-requested tool call completes — lets the caller
    /// restore its waiting feedback once tool work is over.
    var afterToolCall: (() -> Void)?
    /// Callback fired when the user grants "allow for chat" — caller persists the grants.
    var onChatGrant: (([ToolCapability]) -> Void)? {
        didSet { toolExecution.onChatGrant = onChatGrant }
    }

    private(set) var throttler: any StreamThrottling
    var canPresentPermission: () -> Bool = { true }
    private(set) var toolExecution: NativeToolExecution
    var permissionPolicy: ToolPermissionPolicy {
        get { toolExecution.permissionPolicy }
        set { toolExecution.permissionPolicy = newValue }
    }

    private var browsingContinuation: CheckedContinuation<BrowsingResult, Never>?
    private var optionsContinuation: CheckedContinuation<OptionSelection, Never>?
    private var connectionContinuation: CheckedContinuation<CapabilityConnectResult, Never>?

    /// Active option set presented to the user while a tool is suspended.
    private(set) var pendingOptions: OptionSet?

    private var activeOperation: EiginSDK.Experimental.Agent.ChatTurn?
    private var operationID = UUID()
    private var messageMapping = TurnMessageMapping()
    private(set) var roundsExecuted = 0
    private(set) var contentBuffer = ""
    private(set) var committedMessages: [ChatMessage] = []
    var chatPhase: ChatPhase = .idle

    private var hasToolCalls = false
    private var startingTurn = false
    private var shouldStop = false
    let paging = ConversationPaging()

    /// The model this turn is running on. Usually the agent's, but an offline turn runs
    /// on-device without disturbing the provider and model the user chose.
    var activeModel = ""

    /// Message ID for the current streaming turn (used for block ID stability).
    var currentMessageID: String = ""

    /// Feed item ID of the streaming message, matching the ID it carries once committed,
    /// so the feed can render the live turn as the row it becomes.
    var streamingItemID: String? {
        currentMessageID.isEmpty ? nil : "msg-\(currentMessageID)"
    }

    init(
        throttler: any StreamThrottling = StreamThrottler(),
        permissionPolicy: ToolPermissionPolicy = AgentPermissionPolicy.defaults
    ) {
        self.throttler = throttler
        toolExecution = NativeToolExecution(permissionPolicy: permissionPolicy)
    }

    // MARK: - API

    func begin(model: String) -> ChatTurnPresentationScope {
        reset()
        startingTurn = true
        activeModel = model
        throttler.start()
        return .init(view: self, token: operationID)
    }

    func attach(_ operation: EiginSDK.Experimental.Agent.ChatTurn, mapping: TurnMessageMapping) {
        startingTurn = false
        activeOperation = operation
        messageMapping = mapping
    }

    func isCurrentOperation(_ token: UUID) -> Bool {
        operationID == token
    }

    var acceptsTurnWork: Bool {
        !shouldStop
    }

    func preparingRequest() {
        roundsExecuted = Int(activeOperation?.roundsExecuted ?? 0)
    }

    func receive(_ event: EiginSDK.Experimental.Agent.ChatEvent) async {
        roundsExecuted = Int(activeOperation?.roundsExecuted ?? 0)
        switch event {
        case .draft(let id):
            beginDraft(id)
        case .requestOpened:
            chatPhase = .streamingProse
        case .modelSelected(let model, _):
            activeModel = model
        case .inference(let event):
            receiveInference(event)
        case .requestReported: break
        case .output:
            presentOutput()
        case .finished:
            chatPhase = .done
        }
    }

    private func beginDraft(_ id: UInt64) {
        throttler.resetKeepingPhase(.waiting)
        contentBuffer = ""
        hasToolCalls = false
        currentMessageID = "msg-\(UUID().uuidString)"
        messageMapping.draft(id, localID: currentMessageID)
        if roundsExecuted > 0 { chatPhase = .streamingProse }
    }

    private func presentOutput() {
        committedMessages = messageMapping.messages(activeOperation?.retainedOutput() ?? [])
        if chatPhase == .executingTools,
           !contentBuffer.isEmpty { throttler.resetKeepingPhase(.waiting) }
    }

    private func receiveInference(_ event: EiginSDK.Experimental.Inference.Event) {
        contentBuffer = activeOperation?.partialContent ?? ""
        switch event {
        case .contentDelta(let delta):
            chatPhase = .streamingProse
            throttler.feed(delta)
            onContentDelta?(delta)
        case .toolCall:
            hasToolCalls = true
            chatPhase = .streamingTools
        case .finished(let reason):
            chatPhase = reason == .toolCalls && hasToolCalls ? .readyToExecute : .streamingProse
        default: break
        }
    }

    func finishToolProse(hasProse: Bool) async {
        chatPhase = .executingTools
        if hasProse {
            onSegmentEnd?()
            throttler.finish()
            await waitForThrottlerDrain()
        } else { throttler.resetKeepingPhase(.waiting) }
    }

    func beforeTool(_ call: EiginSDK.Experimental.Inference.ToolCall) async {
        toolExecution.update(call, status: .executing)
        await beforeToolCall?(call.name)
    }

    func drain() async {
        throttler.finish()
        await waitForThrottlerDrain()
    }

    /// Clears streaming state after the caller has committed produced messages.
    /// Call this synchronously after appending to `displayMessages` so SwiftUI
    /// batches both changes (committed messages appear + streaming item disappears).
    func settle() {
        throttler.reset()
        activeOperation?.cancel()
        activeOperation = nil
        contentBuffer = ""
        releaseInteractions()
        renewToolExecution()
        startingTurn = false
        operationID = UUID()
        messageMapping = TurnMessageMapping()
        committedMessages = []
    }

    /// Aborts a running stream.
    func abort() {
        throttler.abort()
    }

    /// Resets all state for a new turn.
    func reset() {
        settle()
        chatPhase = .idle
        shouldStop = false
        roundsExecuted = 0
        currentMessageID = ""
    }

    func resolvePermission(_ response: PermissionResponse, requestID: String) {
        toolExecution.resolvePermission(response, requestID: requestID)
    }

    func requestPermission(_ request: PermissionRequest) async -> PermissionResponse {
        guard canPresentPermission() else { return .unavailable }
        return await toolExecution.requestPermission(request)
    }

    /// Presents a browsing request and suspends until the UI resolves it.
    func requestBrowsing(_ request: BrowsingRequest) async -> BrowsingResult {
        await withCheckedContinuation {
            (continuation: CheckedContinuation<BrowsingResult, Never>) in
            self.browsingContinuation = continuation
            self.pendingBrowsing = request
        }
    }

    /// Resolves a pending browsing request from the UI.
    func resolveBrowsing(_ result: BrowsingResult, requestID: UUID) {
        guard pendingBrowsing?.id == requestID else { return }
        browsingContinuation?.resume(returning: result)
        browsingContinuation = nil
        pendingBrowsing = nil
    }

    /// Asks the user to connect what a skill needs and suspends until the UI
    /// resolves it.
    func requestConnection(_ request: CapabilityRequest) async -> CapabilityConnectResult {
        await withCheckedContinuation {
            (continuation: CheckedContinuation<CapabilityConnectResult, Never>) in
            self.connectionContinuation = continuation
            self.pendingConnection = request
        }
    }

    /// Resolves a pending connection request from the UI.
    func resolveConnection(_ result: CapabilityConnectResult, requestID: UUID) {
        guard pendingConnection?.id == requestID else { return }
        connectionContinuation?.resume(returning: result)
        connectionContinuation = nil
        pendingConnection = nil
    }

    /// Presents options to the user and suspends until the UI resolves it.
    func presentOptions(_ set: OptionSet) async -> OptionSelection {
        await withCheckedContinuation {
            (continuation: CheckedContinuation<OptionSelection, Never>) in
            self.optionsContinuation = continuation
            self.pendingOptions = set
        }
    }

    /// Resolves a pending options request from the UI.
    func resolveOptions(_ selection: OptionSelection, requestID: UUID) {
        guard pendingOptions?.responseID == requestID else { return }
        optionsContinuation?.resume(returning: selection)
        optionsContinuation = nil
        pendingOptions = nil
    }

    /// Force-dismiss any pending options (e.g. when user sends a text message).
    func dismissPendingOptions() {
        if let request = pendingOptions {
            resolveOptions(.dismissed, requestID: request.responseID)
        }
    }

    /// Stops the stream and returns a checkpoint of safe messages.
    /// Returns only messages that were safely committed before the stop point.
    func stop() -> [ChatMessage] {
        guard startingTurn || activeOperation != nil || chatPhase != .idle || pendingPermission !=
            nil
        else { return [] }
        shouldStop = true
        let checkpoint = activeOperation?.stop() ?? []
        throttler.abort()
        toolExecution.stop()
        releaseInteractions()
        return messageMapping.messages(checkpoint)
    }

    private func releaseInteractions() {
        if let request = pendingBrowsing { resolveBrowsing(.cancelled, requestID: request.id) }
        if let request = pendingConnection { resolveConnection(.cancelled, requestID: request.id) }
        dismissPendingOptions()
    }

    // MARK: - Private

    private func renewToolExecution() {
        toolExecution.stop()
        toolExecution = NativeToolExecution(permissionPolicy: permissionPolicy)
        toolExecution.onChatGrant = onChatGrant
    }

    private func waitForThrottlerDrain() async {
        while throttler.phase == .streaming {
            // CADisplayLink stops in background — force-complete if stalled.
            if UIApplication.shared.applicationState != .active {
                throttler.flushIfStalled()
            }
            try? await Task.sleep(for: .milliseconds(50))
        }
    }

    /// Captures completed work and partial prose for persistence after a failure.
    func buildCheckpoint() -> [ChatMessage] {
        messageMapping.messages(activeOperation?.checkpoint() ?? [])
    }
}
