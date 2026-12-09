import EiginSDK
import Foundation
import Observation
import os

/// Status of a tool event shown in the chat feed.
enum ToolEventStatus: Equatable {
    case executing
    case awaitingPermission
    case completed
    case denied
    case error(String)
}

/// A permission request presented to the user in the chat feed.
struct PermissionRequest: Identifiable, Equatable {
    let id: String // approval token
    let toolName: String
    let toolDisplayName: String
    let disclosure: ToolDisclosure?
}

/// The user's response to a permission request.
enum PermissionResponse {
    case allowOnce
    case allowForChat
    case deny
}

/// A tool event tracked during an agentic chat turn.
struct ToolEvent: Identifiable, Equatable {
    let id: String
    let toolName: String
    var status: ToolEventStatus
    let arguments: String?
}

/// Authorizes native tool calls and publishes their progress for the current turn.
@MainActor @Observable
final class NativeToolExecution {
    var permissionPolicy: ToolPermissionPolicy
    var onChatGrant: (([ToolCapability]) -> Void)?
    typealias Approval = @MainActor (PermissionRequest) async -> PermissionResponse
    private(set) var activeCalls = 0
    private var shouldStop = false
    private(set) var toolEvents: [ToolEvent] = []
    private(set) var pendingPermission: PermissionRequest?
    private(set) var isAwaitingUserInteraction = false
    private var permissionWaits: [(
        request: PermissionRequest,
        continuation: CheckedContinuation<PermissionResponse, Never>
    )] = []

    init(permissionPolicy: ToolPermissionPolicy) {
        self.permissionPolicy = permissionPolicy
    }

    /// Releases pending approvals and prevents stale calls from invoking the executor.
    func stop() {
        shouldStop = true
        let waits = permissionWaits
        permissionWaits.removeAll()
        pendingPermission = nil
        isAwaitingUserInteraction = false
        for wait in waits {
            wait.continuation.resume(returning: .deny)
        }
    }

    /// Resolves only the displayed request; late and duplicate responses are ignored.
    func resolvePermission(_ response: PermissionResponse, requestID: String) {
        guard let first = permissionWaits.first, first.request.id == requestID else { return }
        permissionWaits.removeFirst()
        pendingPermission = permissionWaits.first?.request
        first.continuation.resume(returning: response)
    }

    /// Queues a permission request until its own response arrives.
    func requestPermission(_ request: PermissionRequest) async -> PermissionResponse {
        guard !shouldStop, !Task.isCancelled else { return .deny }
        let response = await withTaskCancellationHandler {
            await withCheckedContinuation { continuation in
                permissionWaits.append((request, continuation))
                pendingPermission = permissionWaits.first?.request
            }
        } onCancel: {
            Task { @MainActor in self.cancelPermission(request.id) }
        }
        return shouldStop || Task.isCancelled ? .deny : response
    }

    private func cancelPermission(_ id: String) {
        guard let index = permissionWaits.firstIndex(where: { $0.request.id == id }) else { return }
        let wait = permissionWaits.remove(at: index)
        pendingPermission = permissionWaits.first?.request
        wait.continuation.resume(returning: .deny)
    }

    private func updateToolEvent(id: String, status: ToolEventStatus) {
        if let index = toolEvents.firstIndex(where: { $0.id == id }) {
            toolEvents[index].status = status
        }
    }

    /// Appends an `.executing` event, or resets an existing one (both callers
    /// may seed before `executeToolCall`).
    func seedToolEvent(id: String, toolName: String, arguments: String?) {
        if let index = toolEvents.firstIndex(where: { $0.id == id }) {
            toolEvents[index].status = .executing
        } else {
            toolEvents.append(
                ToolEvent(id: id, toolName: toolName, status: .executing, arguments: arguments)
            )
        }
    }

    /// Returns the native result or a policy, cancellation, or timeout error for this call.
    func execute(
        _ call: ToolCall, agent: Agent, executor: ToolExecutor,
        approval: Approval? = nil
    ) async -> ToolResult {
        await executeRegistered(call, agent: agent, executor: executor, approval: approval).result
    }

    /// Preserves the dispatch boundary so synthetic returns bypass result assessment.
    func executeRegistered(
        _ call: ToolCall, agent: Agent, executor: ToolExecutor,
        approval: Approval? = nil
    ) async -> ToolDispatchResult {
        activeCalls += 1
        defer { activeCalls -= 1 }
        let permission = permissionPolicy.permissionLevel(for: call.function.name)
        let eventID = call.id
        let toolName = call.function.name
        seedToolEvent(
            id: eventID,
            toolName: toolName,
            arguments: call.function.arguments
        )

        var requestedCapabilities: [ToolCapability] = []
        // Timed work runs in a separate SDK task; keep the caller’s cancellation visible there.
        let cancelled = OSAllocatedUnfairLock(initialState: false)
        let outcome = await withTaskCancellationHandler {
            await EiginSDK.Experimental.Agent.runTool(
                permission: ToolRunnerSDKConversion.permission(permission),
                canPrompt: approval != nil &&
                    ((permissionPolicy as? AgentPermissionPolicy)?.canPromptUser ?? true),
                interactive: executor.executionMode(for: toolName) == .interactive,
                prompt: {
                    requestedCapabilities = ToolRegistry.capabilities(for: toolName)
                    let request = PermissionRequest(
                        id: UUID().uuidString, toolName: toolName,
                        toolDisplayName: ToolRegistry.displayName(for: toolName),
                        disclosure: executor.disclosure(for: call)
                    )
                    updateToolEvent(id: eventID, status: .awaitingPermission)
                    return await ToolRunnerSDKConversion.grant(approval?(request) ?? .deny)
                },
                granted: { forChat in
                    guard !shouldStop, !Task.isCancelled else { return }
                    if forChat {
                        onChatGrant?(requestedCapabilities)
                        if var policy = permissionPolicy as? AgentPermissionPolicy {
                            policy.grantForChat(requestedCapabilities)
                            permissionPolicy = policy
                        }
                    }
                    seedToolEvent(
                        id: eventID,
                        toolName: toolName,
                        arguments: call.function.arguments
                    )
                },
                interactionChanged: { awaiting in
                    guard awaiting || (!Task.isCancelled && !shouldStop) else { return }
                    isAwaitingUserInteraction = awaiting
                },
                execute: { [self] in
                    guard !shouldStop, !Task.isCancelled, !cancelled.withLock({ $0 }) else {
                        return ToolDispatchResult.rejected(.init(
                            toolCallID: call.id,
                            content: ToolResult.interruptedContent,
                            isError: true
                        ))
                    }
                    return await executor.dispatch(call, agent: agent)
                }
            )
        } onCancel: {
            cancelled.withLock { $0 = true }
        }
        let execution = Self.result(from: outcome, callID: eventID)
        let result = execution.result

        guard !Task.isCancelled, !shouldStop else { return execution }
        AppLogger.debug(
            "Tool \(public: toolName) result: isError=\(public: result.isError), content=\(private: result.content.prefix(100))",
            category: .chat
        )

        if case .denied(.user) = outcome {
            updateToolEvent(id: eventID, status: .denied)
        } else if result.isError {
            updateToolEvent(id: eventID, status: .error(result.content))
        } else {
            updateToolEvent(id: eventID, status: .completed)
        }

        return execution
    }

    private static func result(
        from outcome: EiginSDK.Experimental.Agent.CallOutcome<ToolDispatchResult>,
        callID: String
    ) -> ToolDispatchResult {
        switch outcome {
        case .executed(let value): value
        case .denied(let reason):
            .rejected(.init(
                toolCallID: callID,
                content: ToolHelpers.output(errors: [ToolRunnerSDKConversion.error(reason)]),
                isError: true
            ))
        case .timedOut(let seconds):
            .rejected(.init(
                toolCallID: callID,
                content: ToolHelpers.output(errors: ["Tool timed out after \(seconds)s"]),
                isError: true
            ))
        }
    }
}
