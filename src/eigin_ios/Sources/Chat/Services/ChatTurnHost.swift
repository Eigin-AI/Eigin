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
    private var tools: [ToolDefinition]?
    private let toolExecution: NativeToolExecution
    private var executor: ToolExecutor
    var shouldTerminate: (() -> Bool)?
    typealias ToolRefresh = () async -> (tools: [ToolDefinition], executor: ToolExecutor)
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
        tools = request.tools
        executor = environment.executor
        factory = InferenceRequestFactory(context: environment.routing, errors: errors)
    }

    func makeTurn(presentation: ChatTurnPresentationScope? = nil) -> SDK.ChatTurn {
        self.presentation = presentation
        let initial = request.messages.enumerated().map { index, message in
            var value = MessagePreparationSDKConversion.message(message)
            value.sourceIndex = UInt64(index)
            return value
        }
        return SDK.ChatTurn(
            input: .init(
                messages: initial, tools: definitions(), model: request.model,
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

    func executeTool(_ call: EiginSDK.Experimental.Inference.ToolCall) async -> SDK
        .ToolExecution
    {
        let execution = await toolExecution.executeRegistered(
            InferenceSDKConversion.call(call),
            agent: request.agent,
            executor: executor,
            approval: presentation?.active?.requestPermission
        )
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

    func refreshTools() async -> [EiginSDK.Experimental.Inference.ToolDefinition]? {
        guard presentation == nil || presentation?.active != nil else { return nil }
        if let refresh = onToolsChanged {
            let updated = await refresh()
            return update(tools: updated.tools, executor: updated.executor)
        }
        return definitions()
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

    private func update(
        tools: [ToolDefinition],
        executor: ToolExecutor
    ) -> [EiginSDK.Experimental.Inference.ToolDefinition]? {
        self.tools = tools
        self.executor = executor
        return definitions()
    }

    private func definitions() -> [EiginSDK.Experimental.Inference.ToolDefinition]? {
        do { return try tools?.map(InferenceSDKConversion.tool) }
        catch { toolError = error; return nil }
    }
}
