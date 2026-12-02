import EiginSDKBindings

public extension EiginSDK.Experimental.Agent {
    typealias Identity = TurnIdentity
    typealias ModelProfile = TurnModelProfile

    typealias ToolCatalog = TurnToolCatalog
    typealias Prepared = PreparedAgentTurn
    typealias ToolCandidate = TurnToolCandidate

    /// Selects permitted implementations by active skills, integrations and context tier.
    static func availableTools(small: Bool, catalog: ToolCatalog) -> [Int] {
        availableTurnTools(small: small, catalog: catalog).map(Int.init)
    }

    /// Resolves the model's context tier, vision support, and paging budget.
    static func profile(model: String) -> ModelProfile {
        turnModelProfile(model: model)
    }

    /// Selects history, gathers scoped hints, and assembles the initial request.
    static func prepare(model: String, identity: Identity, history: [EiginSDK.Experimental.Conversation.Message],
                        facts: EiginSDK.Experimental.SystemHints.Turn, catalog: ToolCatalog, composer: EiginSDK.Experimental.SystemHints.Composer,
                        host: any EiginSDK.Experimental.SystemHints.Host) async throws -> Prepared
    {
        try Task.checkCancellation()
        let operation = try TurnPreparation(request: .init(model: model, identity: identity, history: history, facts: facts, tools: catalog),
                                            composer: composer.core, host: SystemHintHostAdapter(host))
        return try await withTaskCancellationHandler {
            try await operation.run()
        } onCancel: { operation.cancel() }
    }

    /// Combines initial messages and output, applying instructions for this round only.
    static func requestMessages(_ context: ChatContext) -> [EiginSDK.Experimental.Conversation.PreparedMessage] {
        turnRequestMessages(context: context)
    }
}
