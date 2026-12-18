import Combine
import EiginSDK
import Foundation

/// Supplies app capabilities and converts turn input/output at the SDK boundary.
@MainActor
final class ChatTurnHost: EiginSDK.Experimental.Agent.TurnHost {
    typealias SDK = EiginSDK.Experimental.Agent
    let request: ChatTurnRequest
    let environment: ChatTurnEnvironment
    let mapping = TurnMessageMapping()
    nonisolated let errors = RequestHostErrors()
    let preference: ModelProfile
    let factory: InferenceRequestFactory
    var presentation: ChatTurnPresentationScope?
    private var tools: TurnTools?
    private var grantObservation: AnyCancellable?
    private var grantsChanged = false
    private let toolExecution: NativeToolExecution
    var shouldTerminate: (() -> Bool)?
    typealias ToolRefresh = @MainActor () async -> ToolRegistry
    var onToolsChanged: ToolRefresh?
    private var toolError: (any Error)?

    init(
        request: ChatTurnRequest,
        environment: ChatTurnEnvironment,
        toolExecution: NativeToolExecution
    ) {
        preference = request.routing?.requirements.modelProfile ?? ModelProfile.active
        self.toolExecution = toolExecution
        self.request = request
        self.environment = environment
        factory = InferenceRequestFactory(context: environment.routing, errors: errors)
    }

    func makeTurn(presentation: ChatTurnPresentationScope? = nil) throws -> SDK.ChatTurn {
        self.presentation = presentation
        let agentID = request.agent.id
        if let policy = toolExecution.permissionPolicy as? AgentPermissionPolicy,
           policy.fromStore
        {
            toolExecution.permissionPolicy = try PermissionPolicyLoader.revalidated(
                policy,
                for: request.agent
            )
        }
        tools = try bind(request.registry)
        grantObservation = NotificationCenter.default.publisher(for: ToolGrantStore.didChange)
            .sink { [weak self] notification in
                guard let self, notification.object as? UUID == agentID else { return }
                grantsChanged = true
                tools?.registry.invalidate()
            }
        let initial = request.messages.enumerated().map { index, message in
            var value = MessagePreparationSDKConversion.message(message)
            value.sourceIndex = UInt64(index)
            return value
        }
        return SDK.ChatTurn(
            input: .init(
                messages: initial, tools: tools?.registry, model: request.model,
                initialInstruction: request.initialInstruction,
                allowInterruptionRecovery: !ProviderPreset.isLocal(request.provider.baseURL),
                propagateStreamCancellation: request.propagatesStreamCancellation
            ),
            router: environment.routing.policy,
            host: self,
            presentation: presentation == nil ? nil : self,
            observe: observe
        )
    }

    func messages(_ output: [SDK.OutputEntry]) -> [ChatMessage] {
        mapping.messages(output)
    }

    nonisolated func classifyFailure(_ error: EiginSDK.Experimental.Inference.RequestFailure) -> SDK
        .TurnFailure
    {
        ChatTurnErrorConversion.failure(errors.restore(error))
    }

    private var active: Bool {
        !grantsChanged && !Task.isCancelled && !toolExecution
            .shouldStop && (presentation == nil || presentation?.active != nil)
    }

    func invokeHostTool(handle: String, call: EiginSDK.Experimental.Inference.ToolCall) async -> SDK
        .ToolExecution
    {
        guard active, let tools, let tool = tools.nativeTool(handle: handle) else {
            return .rejected(.init(
                toolCallId: call.id,
                content: ToolResult.interruptedContent,
                isError: true
            ))
        }
        let invoke: @MainActor @Sendable () async -> ToolDispatchResult = {
            await tools.selection.invoke(
                tool,
                call: InferenceSDKConversion.call(call),
                agent: self.request.agent
            )
        }
        let execution = tool.executionMode == .interactive
            ? await toolExecution.interacting(invoke) : await invoke()
        let result = execution.result
        let native = EiginSDK.Experimental.Inference.LocalToolResult(
            toolCallId: result.toolCallID,
            content: result.content,
            isError: result.isError
        )
        switch execution {
        case .completed: return .completed(.init(
                result: native,
                screeningPolicy: result.screeningPolicy
            ))
        case .rejected: return .rejected(native)
        }
    }

    func prompt(_ call: EiginSDK.Experimental.Inference.ToolCall) async -> SDK.Grant? {
        guard active, let tools, let ui = presentation?.active else { return nil }
        toolExecution.update(call, status: .awaitingPermission)
        let response = await ui
            .requestPermission(tools.permissionRequest(for: InferenceSDKConversion.call(call)))
        guard active, self.tools?.registry === tools.registry else { return nil }
        return ToolRunnerSDKConversion.grant(response)
    }

    func saveGrant(_ keys: [String]) async {
        guard active, let tools else { return }
        guard let capabilities = tools.currentCapabilities(for: keys) else { return }
        toolExecution.saveGrant(capabilities)
    }

    func toolStatus(_ call: EiginSDK.Experimental.Inference.ToolCall, status: SDK.Status) async {
        guard active, presentation != nil else { return }
        let event: ToolEventStatus = switch status {
        case .started: .executing
        case .succeeded: .completed
        case .denied: .denied
        case .failed: .error(Localized.ToolDetail.failed)
        }
        toolExecution.update(call, status: event)
    }

    func refreshTools() async -> SDK.Registry? {
        guard active else { return nil }
        guard let refresh = onToolsChanged else { return tools?.registry }
        let updated = await refresh()
        guard active else { return nil }
        tools?.registry.invalidate()
        do {
            tools = try bind(updated)
            return tools?.registry
        } catch {
            toolError = error
            return nil
        }
    }

    func completionRequested() -> Bool {
        (presentation == nil || presentation?.active != nil) && shouldTerminate?() == true
    }

    func prepare(_ context: SDK.ChatContext, inline: SDK.InlineTools) throws -> SDK
        .PreparedRequest
    {
        do {
            guard presentation == nil || presentation?.active != nil
            else { throw CancellationError() }
            presentation?.active?.preparingRequest()
            if let toolError { throw toolError }
            let tools = try context.tools?.map(InferenceSDKConversion.definition)
            let originals = request.messages + mapping.messages(context.output)
            let assembled = SDK.requestMessages(context).map {
                MessagePreparationSDKConversion.restore($0, history: originals)
            }
            let request = try environment.paging.prepare(
                assembled,
                tools: tools,
                model: context.model,
                origin: ReasoningOrigin.destination(
                    providerID: request.provider.id,
                    baseURL: request.provider.baseURL,
                    model: context.model
                )
            )
            let dispatchedAt = ContinuousClock.now
            let prep = self.request.sentAt.map { $0.duration(to: dispatchedAt) }
            let runner = InlineToolRunner { call in
                let result = await inline.execute(InferenceSDKConversion.call(call))
                return ToolResult(
                    toolCallID: result.toolCallId,
                    content: result.content,
                    isError: result.isError
                )
            }
            return factory.prepare(
                chatService: environment.chatService, host: self.request.provider.baseURL,
                hostID: self.request.provider.id,
                messages: request, tools: tools, cacheKey: self.request.cacheKey,
                inlineToolRunner: runner,
                reported: { report, result in
                    RequestTiming.log(
                        prep: prep,
                        modelTTFT: report?.firstTokenSeconds.map { .seconds($0) },
                        result: result
                    )
                },
                routing: { requirements in
                    self.request.routing?
                        .forPreparedTurn(
                            model: context.model,
                            requirements: requirements,
                            refreshed: self.request.routing?.requirements
                                .modelProfile != nil ? RoutingProvider(self.request.provider) : nil
                        ) ??
                        RouteRequest(
                            agent: self.request.agent,
                            provider: self.request.provider,
                            model: context.model,
                            requirements: requirements,
                            conversationID: self.request.conversationID,
                            lastUserMessage: request.last(where: { $0.role == "user" })?.content
                        )
                }, refreshCatalog: environment.refreshCatalog
            )
        } catch { throw errors.encode(error) }
    }

    private func bind(_ selection: ToolRegistry) throws -> TurnTools {
        try TurnTools(selection, policy: toolExecution.permissionPolicy, hasUI: presentation != nil)
    }
}
