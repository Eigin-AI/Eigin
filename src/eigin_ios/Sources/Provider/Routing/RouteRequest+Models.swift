import Factory
import Foundation
import SwiftData

extension RouteRequest {
    /// Describes a turn to the router, flattening the live SwiftData models.
    ///
    /// Returns nil when the agent has no context to read providers from, which leaves the
    /// caller on whatever it already had.
    ///
    /// The requirements-only flow (out-of-band routing, retry/hedge request rebuilds):
    /// no conversation and no message by default, so the router scores the turn as
    /// simple and anchors stickiness on the agent.
    @MainActor
    init?(
        agent: Agent,
        provider: Provider,
        model: String? = nil,
        requirements: RouteRequirements,
        turnContext: RoutingTurnContext? = nil,
        conversationID: UUID? = nil,
        lastUserMessage: String? = nil,
        interaction: RoutingInteraction = .chat,
        interactionID: UUID? = nil
    ) {
        guard let context = agent.modelContext,
              let providers = try? context.fetch(FetchDescriptor<Provider>())
        else {
            return nil
        }
        var requirements = requirements
        let profile = requirements.modelProfile ?? ModelProfile.configured(for: provider.baseURL)
        requirements.modelProfile = profile
        let inventory = providers.map(RoutingProvider.init)
        let pin: String?
        if let profile {
            let eligible = profile.eligibleModels(
                in: RoutingProvider(provider),
                requirements: requirements
            )
            pin = profile.servedPin(agent.model, in: eligible)
        } else { pin = agent.model }
        self.init(
            currentProviderID: provider.id,
            currentModel: model ?? pin ?? agent.model,
            isAuto: agent.autoModel || pin == nil,
            requirements: requirements,
            providers: inventory,
            conversationID: conversationID,
            lastUserMessage: lastUserMessage,
            turnContext: turnContext, interaction: interaction,
            responseLanguage: Container.shared.languageManager().currentLanguage,
            interactionID: interactionID
        )
    }

    /// Derives requirements from the turn's messages and hands the router the
    /// conversation ID and latest user message for complexity routing.
    ///
    /// Out-of-band routing (`AgentAutoRouting`) uses the requirements init instead.
    @MainActor
    init?(
        agent: Agent,
        provider: Provider,
        model: String? = nil,
        messages: [ChatMessage],
        conversationID: UUID?,
        lastUserMessage: String?,
        interaction: RoutingInteraction = .chat,
        interactionID: UUID? = nil
    ) {
        self.init(
            agent: agent,
            provider: provider,
            model: model,
            requirements: RouteRequirements(needsVision: messages
                .contains { $0.attachments?.isEmpty == false }),
            turnContext: RoutingTurnContext(messages: messages),
            conversationID: conversationID,
            lastUserMessage: lastUserMessage,
            interaction: interaction,
            interactionID: interactionID
        )
    }
}

extension RoutingProvider {
    @MainActor
    init(_ provider: Provider) {
        self.init(
            id: provider.id,
            name: provider.name,
            baseURL: provider.baseURL,
            availableModels: provider.availableModels,
            enabledModels: provider.enabledModels
        )
    }
}
