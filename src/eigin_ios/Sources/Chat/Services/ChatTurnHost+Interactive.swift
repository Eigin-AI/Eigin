import Factory
import Foundation

extension ChatTurnHost {
    /// Runs a single SDK operation with the caller’s presentation and paging state.
    static func run(
        presenting presentation: ChatTurnPresentation,
        shouldTerminate: (() -> Bool)? = nil,
        refreshTools: ToolRefresh? = nil,
        messages: [ChatMessage],
        agent: Agent,
        provider: Provider,
        chatService: ChatService,
        registry: ToolRegistry,
        cacheKey: String? = nil,
        model: String? = nil,
        sentAt: ContinuousClock.Instant? = nil,
        routing: RouteRequest? = nil,
        conversationID: UUID? = nil,
        continuationInstruction: String? = nil
    ) async throws -> [ChatMessage] {
        let scope = presentation.begin(model: model ?? agent.model)
        let (initialModel, route) = try await startingRoute(
            agent: agent,
            provider: provider,
            messages: messages,
            model: model,
            routing: routing
        )
        let paging = try presentation.paging.session(
            for: messages,
            agent: agent,
            conversationID: conversationID
        )
        let context = await Container.shared.modelRouter().inferenceContext()
        guard scope.active != nil else { return [] }
        let host = ChatTurnHost(
            request: .init(
                messages: messages,
                registry: registry,
                agent: agent,
                provider: provider,
                model: initialModel,
                cacheKey: cacheKey,
                sentAt: sentAt,
                routing: route,
                conversationID: conversationID,
                initialInstruction: continuationInstruction,
                propagatesStreamCancellation: false
            ),
            environment: .init(
                paging: paging,
                routing: context,
                chatService: chatService,
                refreshCatalog: ChatTurnHost.catalogRefresh(provider: provider)
            ), toolExecution: presentation.toolExecution
        )
        host.shouldTerminate = shouldTerminate
        host.onToolsChanged = refreshTools
        return try await host.runOperation(presenting: presentation, scope: scope)
    }

    private func runOperation(
        presenting presentation: ChatTurnPresentation, scope: ChatTurnPresentationScope
    ) async throws -> [ChatMessage] {
        let operation = try makeTurn(presentation: scope)
        presentation.attach(operation, mapping: mapping)
        do {
            let entries = try await ModelProfile.$turn
                .withValue(preference) { try await operation.run() }
            guard scope.active != nil else { return [] }
            presentation.preparingRequest()
            return messages(entries)
        } catch {
            guard scope.active != nil else { return [] }
            presentation.preparingRequest()
            throw ChatTurnErrorConversion.restore(error, errors: errors)
        }
    }
}
