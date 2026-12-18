import EiginSDKBindings
import Foundation

/// Schedules turn capabilities and cancels their Swift tasks by binding operation ID.
final class TurnHostAdapter: TurnHost, @unchecked Sendable {
    typealias OperationID = UInt64
    typealias ToolSchedule = @Sendable (@escaping @Sendable () -> Void) -> Void
    private let beforeToolExecution: @Sendable () async -> Void
    private let scheduleTool: ToolSchedule
    typealias Agent = EiginSDK.Experimental.Agent
    private let host: any Agent.TurnHost
    private let presentation: (any Agent.TurnPresentation)?
    private let observe: @Sendable (Agent.ChatEvent) async -> Void
    private let lifecycle: TurnLifecycle
    private let lock = NSLock()
    private var operations: [OperationID: RequestWork] = [:]

    init(host: any Agent.TurnHost, presentation: (any Agent.TurnPresentation)?,
         observe: @escaping @Sendable (Agent.ChatEvent) async -> Void, lifecycle: TurnLifecycle,
         scheduleTool: @escaping ToolSchedule, beforeToolExecution: @escaping @Sendable () async -> Void)
    {
        self.beforeToolExecution = beforeToolExecution
        self.scheduleTool = scheduleTool
        self.host = host
        self.presentation = presentation
        self.observe = observe
        self.lifecycle = lifecycle
    }

    private func run(
        _ id: OperationID, cancelled: @escaping @Sendable () -> Void = {},
        schedule: ToolSchedule = { $0() },
        body: @escaping @Sendable () async -> Void
    ) {
        let work = RequestWork()
        lock.withLock { operations[id] = work }
        schedule { [weak self] in
            work.launch(onCancelled: cancelled) { [weak self] in
                await body()
                _ = self?.lock.withLock { self?.operations.removeValue(forKey: id) }
            }
        }
    }

    func prepare(operationId: OperationID, context: TurnContext, inline: InlineTurnOperation, completion: TurnPrepareCallback) {
        run(operationId) { [host, lifecycle] in
            do {
                try lifecycle.checkPreparation()
                let prepared = try await host.prepare(context, inline: .init(inline))
                try Task.checkCancellation()
                _ = completion.succeed(providerId: prepared.providerID, local: prepared.local,
                                       routing: prepared.routing, host: RequestHostAdapter(services: prepared.services))
            } catch { completion.fail(error: requestHostError(error)) }
        }
    }

    func notify(operationId: OperationID, event: ChatTurnEvent, completion: TurnNotifyCallback) {
        run(operationId) { [observe, lifecycle] in
            lifecycle.willObserve(event)
            await observe(event)
            lifecycle.didObserve(event)
            _ = completion.succeed()
        }
    }

    func present(operationId: OperationID, work: TurnPresentation, completion: TurnNotifyCallback) {
        run(operationId) { [presentation, lifecycle] in
            switch work {
            case let .finishToolProse(hasProse): await presentation?.finishToolProse(hasProse: hasProse)
            case let .beforeTool(call): await presentation?.beforeTool(call)
            case .afterTool: await presentation?.afterTool()
            case .drain: await presentation?.drain()
            }
            lifecycle.didPresent(work)
            _ = completion.succeed()
        }
    }

    func prompt(operationId: OperationID, call: InferenceToolCall, completion: TurnGrantCallback) {
        run(operationId) { [host] in
            let grant = Task.isCancelled ? nil : await host.prompt(call)
            _ = completion.succeed(grant: Task.isCancelled ? nil : grant)
        }
    }

    func saveGrant(operationId: OperationID, keys: [String], completion: TurnNotifyCallback) {
        run(operationId) { [host] in
            if !Task.isCancelled { await host.saveGrant(keys) }
            _ = completion.succeed()
        }
    }

    func toolStatus(operationId: OperationID, call: InferenceToolCall, status: ToolStatus, completion: TurnNotifyCallback) {
        run(operationId) { [host] in
            if !Task.isCancelled { await host.toolStatus(call, status: status) }
            _ = completion.succeed()
        }
    }

    func invokeHostTool(operationId: OperationID, handle: String, call: InferenceToolCall, completion: TurnToolCallback) {
        run(operationId, cancelled: {
            _ = completion.reject()
        }, schedule: scheduleTool) { [host, lifecycle, beforeToolExecution] in
            await beforeToolExecution()
            guard !Task.isCancelled else {
                _ = completion.reject()
                return
            }
            let execution = await host.invokeHostTool(handle: handle, call: call)
            lifecycle.cancelIfCurrentTaskCancelled()
            switch execution {
            case let .completed(completed):
                _ = completion.succeedWithPolicy(result: completed.result, policy: completed.screeningPolicy)
            case let .rejected(result):
                _ = completion.rejectWithResult(result: result)
            }
        }
    }

    func refreshTools(operationId: OperationID, completion: TurnToolsCallback) {
        run(operationId) { [host, lifecycle] in
            let tools = await host.refreshTools()
            lifecycle.latchCancellation()
            _ = completion.succeed(tools: tools)
        }
    }

    func signals(operationId: OperationID, boundary: TurnSignalBoundary, completion: TurnSignalsCallback) {
        run(operationId) { [host, lifecycle] in
            let signals = await lifecycle.signals(at: boundary) { await host.completionRequested() }
            _ = completion.succeed(signals: signals)
        }
    }

    func classifyFailure(error: RequestError) -> EiginSDKBindings.TurnFailure {
        host.classifyFailure(error)
    }

    func cancelOperation(operationId: OperationID) {
        lock.withLock { operations.removeValue(forKey: operationId) }?.cancel()
    }
}
