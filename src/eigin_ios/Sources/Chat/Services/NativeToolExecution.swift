import EiginSDK
import Foundation
import Observation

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
    let id: String
    let toolName: String
    let toolDisplayName: String
    let disclosure: ToolDisclosure?
}

/// The user's response to a permission request.
enum PermissionResponse {
    case allowOnce
    case allowForChat
    case deny
    case unavailable
}

/// A tool event tracked during an agentic chat turn.
struct ToolEvent: Identifiable, Equatable {
    let id: String
    let toolName: String
    var status: ToolEventStatus
    let arguments: String?
}

/// Presents SDK tool activity and owns the current turn's permission sheets.
@MainActor @Observable
final class NativeToolExecution {
    var permissionPolicy: ToolPermissionPolicy
    var onChatGrant: (([ToolCapability]) -> Void)?
    private(set) var shouldStop = false
    private(set) var toolEvents: [ToolEvent] = []
    private(set) var pendingPermission: PermissionRequest?
    private var interactiveCalls = 0
    private var permissionWaits: [(
        request: PermissionRequest,
        continuation: CheckedContinuation<PermissionResponse, Never>
    )] = []

    init(permissionPolicy: ToolPermissionPolicy) {
        self.permissionPolicy = permissionPolicy
    }

    var isAwaitingUserInteraction: Bool {
        !shouldStop && interactiveCalls > 0
    }

    func interacting<T>(_ body: @MainActor () async -> T) async -> T {
        interactiveCalls += 1
        defer { interactiveCalls -= 1 }
        return await body()
    }

    func saveGrant(_ capabilities: [ToolCapability]) {
        if var policy = permissionPolicy as? AgentPermissionPolicy {
            policy.grantForChat(capabilities)
            permissionPolicy = policy
        }
        onChatGrant?(capabilities)
    }

    /// Releases pending approvals and prevents stale calls from invoking tools.
    func stop() {
        shouldStop = true
        let waits = permissionWaits
        permissionWaits.removeAll()
        pendingPermission = nil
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

    func update(_ call: EiginSDK.Experimental.Inference.ToolCall, status: ToolEventStatus) {
        let event = ToolEvent(
            id: call.id,
            toolName: call.name,
            status: status,
            arguments: call.arguments
        )
        if let index = toolEvents.firstIndex(where: { $0.id == call.id }) {
            toolEvents[index] = event
        } else {
            toolEvents.append(event)
        }
    }
}
