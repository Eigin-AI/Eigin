import EiginSDK
import Foundation

/// Routes presentation only to the UI that owns this turn.
@MainActor
struct ChatTurnPresentationScope {
    weak var view: ChatTurnPresentation?
    let token: UUID

    var active: ChatTurnPresentation? {
        guard let current, current.acceptsTurnWork else { return nil }
        return current
    }

    var current: ChatTurnPresentation? {
        guard let view, view.isCurrentOperation(token) else { return nil }
        return view
    }
}

extension ChatTurnHost: EiginSDK.Experimental.Agent.TurnPresentation {
    private var canPersistRetryModel: Bool {
        guard request.agent.providerID == request.provider.id else { return false }
        if ProviderPreset.isRelay(request.provider.baseURL) { return request.agent.autoModel }
        return true
    }

    func observe(_ event: SDK.ChatEvent) async {
        if case .modelSelected(let model, let retry) = event, retry,
           presentation == nil || presentation?.active != nil,
           canPersistRetryModel
        {
            request.agent.model = model
        }
        await presentation?.active?.receive(event)
    }

    func finishToolProse(hasProse: Bool) async {
        await presentation?.active?.finishToolProse(hasProse: hasProse)
    }

    func beforeTool(_ call: EiginSDK.Experimental.Inference.ToolCall) async {
        await presentation?.active?.beforeTool(call)
    }

    func afterTool() {
        presentation?.active?.afterToolCall?()
    }

    func drain() async {
        await presentation?.active?.drain()
    }
}
