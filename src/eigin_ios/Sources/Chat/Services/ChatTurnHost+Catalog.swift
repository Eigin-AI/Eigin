import Factory
import Foundation

extension ChatTurnHost {
    /// Resolves an unavailable Relay pin inside the turn's profile without changing the saved pin.
    static func startingRoute(
        agent: Agent,
        provider: Provider,
        messages: [ChatMessage],
        model: String?,
        routing: RouteRequest?
    ) async throws -> (String, RouteRequest?) {
        let preferred = model ?? agent.model
        let profile = routing?.requirements.modelProfile ?? ModelProfile
            .configured(for: provider.baseURL)
        guard let profile else { return (preferred, routing) }
        let requirements = RouteRequirements(
            needsVision: messages.contains { $0.attachments?.isEmpty == false },
            modelProfile: profile
        )
        let inventory = routing ?? RouteRequest(
            agent: agent,
            provider: provider,
            requirements: requirements
        )
        let request = RouteRequest.forDispatch(
            inventory,
            hostID: provider.id,
            baseURL: provider.baseURL,
            requirements: requirements
        )
        let context = await Container.shared.modelRouter().inferenceContext()
        guard let selected = context.policy.startingModel(
            request: request.map(RoutingSDKConversion.request),
            preferred: preferred,
            now: context.now().timeIntervalSince1970
        ) else { throw NoEligibleRelayModel() }
        return (selected, request)
    }

    /// Refreshes host inventory while the SDK retains dispatch and replacement ownership.
    static func catalogRefresh(provider: Provider)
        -> @MainActor @Sendable (UUID) async -> RoutingProvider?
    {
        { [modelRefresher = Container.shared.providerModelRefresher()] hostID in
            guard provider.id == hostID, let models = try? await modelRefresher.refresh(
                provider,
                apiKeyOverride: nil
            ) else { return nil }
            return RoutingProvider(
                id: hostID,
                name: provider.name,
                baseURL: provider.baseURL,
                availableModels: models,
                enabledModels: provider.enabledModels
            )
        }
    }
}
