import Foundation

/// Chooses which model runs a turn, and what to do when one misbehaves.
///
/// The provider is the user's choice. The one exception is being offline, where the
/// router drops to an on-device model if the user has one ready. Within a provider,
/// model choice belongs to the router whenever the agent is in auto mode.
protocol ModelRouter: Sendable {
    /// Shares SDK policy state and host observation capabilities with request execution.
    func inferenceContext() async -> InferenceRoutingContext

    /// The route for a coming turn. Decided before the turn is built, because the prompt
    /// and tool registry are sized from whatever comes back.
    func resolve(_ request: RouteRequest) async -> ResolvedRoute

    /// Records how one stream attempt went.
    func record(_ attempt: AttemptOutcome) async

    /// A route worth retrying on, always on the request's own provider. Nil surfaces the
    /// error to the user.
    func retry(after error: Error, request: RouteRequest) async -> ResolvedRoute?

    /// Whether any healthy candidate could meet the request's requirements. For UI that
    /// decides before a turn exists, like whether to offer the attachment button.
    func canSatisfy(_ request: RouteRequest) async -> Bool

    /// Effort for an individual dispatched candidate in the current Auto session.
    func reasoningEffort(for model: String, request: RouteRequest) async -> ReasoningEffort?

    // MARK: Hedging

    /// How long a model may stay silent before the turn opens a runner-up alongside it.
    /// Implementations without hedging concepts can take the default.
    func hedgeDelay(for model: String) async -> Duration

    /// The runner-up worth racing against `model`, always on the request's own provider.
    /// Nil means the turn cannot hedge and waits the model out as before.
    func hedgeCandidate(after model: String, request: RouteRequest) async -> ResolvedRoute?

    /// Records that `model` lost a hedge: its runner-up spoke first after it had been
    /// silent for `silentFor`. A slow first token by definition; the standing
    /// slow-sample pattern still decides any demotion, so one loss is noise.
    func recordHedgeLoss(_ model: String, silentFor: Duration) async
}

extension ModelRouter {
    func reasoningEffort(for _: String, request _: RouteRequest) async -> ReasoningEffort? {
        nil
    }

    /// Default: long enough that healthy models rarely see a hedge; mirrors
    /// ``DefaultModelRouter.hedgeDelay`` so fakes drift with the knob.
    func hedgeDelay(for _: String) async -> Duration {
        DefaultModelRouter.hedgeDelay
    }

    func hedgeCandidate(after _: String, request _: RouteRequest) async -> ResolvedRoute? {
        nil
    }

    func recordHedgeLoss(_: String, silentFor _: Duration) async {}
}

// MARK: - Inputs

/// A provider flattened out of SwiftData so routing stays free of persistence.
struct RoutingProvider: Sendable, Equatable {
    let id: UUID
    let name: String
    let baseURL: String
    /// Every model the provider currently serves — the fetched catalogue, kept fresh by
    /// ``ProviderModelRefresher``.
    let availableModels: [String]
    /// The models the user left switched on, their preferred subset of
    /// ``availableModels``. Auto routing treats this as the offer, so it never picks a
    /// model the user turned off. Empty for legacy providers seeded before the field
    /// existed; both cases fall back to the full catalogue.
    let enabledModels: [String]

    init(
        id: UUID,
        name: String,
        baseURL: String,
        availableModels: [String],
        enabledModels: [String] = []
    ) {
        self.id = id
        self.name = name
        self.baseURL = baseURL
        self.availableModels = availableModels
        self.enabledModels = enabledModels
    }

    var isLocal: Bool {
        ProviderPreset.isLocal(baseURL)
    }
}

/// Interaction-specific ranking and first-useful-output budgets.
enum RoutingInteraction: Sendable { case chat, call, watch }

/// Where the agent is now, what the turn needs, and what it has to choose from.
struct RouteRequest: Sendable {
    /// The provider the user chose.
    let currentProviderID: UUID
    /// The agent's model, and the starting point for stickiness.
    let currentModel: String
    /// False when the user pinned a model, making routing a no-op.
    let isAuto: Bool
    private(set) var requirements: RouteRequirements
    let providers: [RoutingProvider]
    let conversationID: UUID?
    let lastUserMessage: String?
    let turnContext: RoutingTurnContext?
    let interaction: RoutingInteraction
    let responseLanguage: AppLanguage?
    /// Stable across preparation, retries, and tool continuations.
    let turnID: UUID
    /// Session identity, such as the current CallKit call.
    let interactionID: UUID?

    init(
        currentProviderID: UUID,
        currentModel: String,
        isAuto: Bool,
        requirements: RouteRequirements,
        providers: [RoutingProvider],
        conversationID: UUID? = nil,
        lastUserMessage: String? = nil,
        turnContext: RoutingTurnContext? = nil,
        interaction: RoutingInteraction = .chat,
        responseLanguage: AppLanguage? = nil,
        turnID: UUID = UUID(),
        interactionID: UUID? = nil
    ) {
        self.currentProviderID = currentProviderID
        self.currentModel = currentModel
        self.isAuto = isAuto
        self.requirements = requirements
        self.providers = providers
        self.conversationID = conversationID
        self.lastUserMessage = lastUserMessage
        self.turnContext = turnContext
        self.interaction = interaction
        self.responseLanguage = responseLanguage
        self.turnID = turnID
        self.interactionID = interactionID
    }

    /// Carries the captured constraint to dispatch even when discovery supplied no inventory.
    @MainActor static func forDispatch(
        _ input: Self?,
        hostID: UUID,
        baseURL: String,
        requirements: RouteRequirements
    ) -> Self? {
        if var input {
            if input.requirements.modelProfile == nil {
                input.requirements.modelProfile = ModelProfile.configured(for: baseURL)
            }
            return input
        }
        guard let profile = ModelProfile.configured(for: baseURL) else { return nil }
        var requirements = requirements
        requirements.modelProfile = profile
        return Self(
            currentProviderID: hostID,
            currentModel: "",
            isAuto: false,
            requirements: requirements,
            providers: []
        )
    }

    /// Refreshes dispatch constraints while preserving the user's turn context.
    func forPreparedTurn(
        model: String,
        requirements: RouteRequirements,
        refreshed: RoutingProvider? = nil
    ) -> RouteRequest {
        let inventory = refreshed
            .map { latest in providers.map { $0.id == latest.id ? latest : $0 } } ?? providers
        var requirements = requirements
        requirements.modelProfile = self.requirements.modelProfile
        return RouteRequest(
            currentProviderID: currentProviderID, currentModel: model,
            isAuto: isAuto,
            requirements: requirements, providers: inventory,
            conversationID: conversationID,
            lastUserMessage: lastUserMessage, turnContext: turnContext,
            interaction: interaction, responseLanguage: responseLanguage, turnID: turnID,
            interactionID: interactionID
        )
    }

    var currentProvider: RoutingProvider? {
        providers.first { $0.id == currentProviderID }
    }
}

/// What a turn needs from a model. Also where a request-type hint would go if we later
/// route quick requests differently from thoughtful ones.
struct RouteRequirements: Sendable, Equatable {
    var modelProfile: ModelProfile?

    /// Hard: a model that cannot call tools is not an agent.
    var needsToolCalling: Bool = true
    /// Soft: preferred when the turn carries images. A text-only model still works, since
    /// ``MessagePipeline`` strips the images and tells the model why.
    var needsVision: Bool = false
    /// Size of the prepared prompt. Replacements must fit the same SDK input budget
    /// used by dispatch validation, including generation and estimator headroom.
    var promptTokens: Int?

    init(
        needsToolCalling: Bool = true,
        needsVision: Bool = false,
        promptTokens: Int? = nil,
        modelProfile: ModelProfile? = nil
    ) {
        self.modelProfile = modelProfile
        self.needsToolCalling = needsToolCalling
        self.needsVision = needsVision
        self.promptTokens = promptTokens
    }
}

// MARK: - Outputs

/// Where a turn should run, and why that differs from where the agent was.
struct ResolvedRoute: Sendable, Equatable {
    let providerID: UUID
    let baseURL: String
    let model: String
    /// Nil when nothing moved.
    let change: RouteChange?

    /// Whether this route stays on the user's provider. Only those are written back to
    /// the agent, so an offline detour never overwrites their choice.
    func staysOn(providerID id: UUID) -> Bool {
        providerID == id
    }
}

/// Why the router moved the agent. Whether any of it is worth telling the user, and in
/// what words, is the view layer's call.
enum RouteChange: Sendable, Equatable {
    case contextChanged(previous: String)
    /// Dropped to an on-device model because the network is unreachable.
    case offlineFallback(previousProvider: String)
    /// The model is gone from the provider's catalog.
    case modelRetired(previous: String)
    /// The model still exists but is erroring or too slow.
    case modelDegraded(previous: String, reason: DegradationReason)
    /// Idle reset, a brand-new conversation, or the first turn after a relaunch:
    /// any conversation whose cache (or absence of one) is worth restarting at the
    /// tier-appropriate top.
    case sessionReset(previous: String)
    /// The message scored complex, so the conversation moved up to a reasoning model.
    case steppedUp(previous: String)
}

enum DegradationReason: Sendable, Equatable {
    case errors
    case slowFirstToken
    case slowThroughput
}

/// How one stream attempt went, reported after the stream ends.
struct AttemptOutcome: Sendable {
    enum Result: Sendable {
        case succeeded
        case failed(RoutingFailure)
        /// The user stopped the turn, which says nothing about the model.
        case cancelled
    }

    let providerID: UUID
    let model: String
    /// Nil when the stream failed before producing anything.
    let timeToFirstToken: Duration?
    /// Nil when too little was produced to be meaningful.
    let tokensPerSecond: Double?
    let duration: Duration
    let result: Result
}

/// The model-relevant shape of a failure, classified once at the boundary.
enum RoutingFailure: Sendable, Equatable {
    /// Unknown to the provider: retired, renamed, or never existed.
    case modelNotFound
    /// The provider is struggling: 5xx, 429, overloaded, upstream error.
    case providerOverloaded
    /// No usable network path.
    case offline
    /// The user's to fix: auth, credits, malformed request.
    case notTheModelsFault
    /// No first token within the hard ceiling, indistinguishable from a hang.
    case timedOut
    /// Buffered pre-answer events exceeded the client memory limit.
    case preAnswerBufferLimit
}
