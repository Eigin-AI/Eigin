import EiginSDKBindings

public extension EiginSDK.Experimental {
    /// Configured SDK hint policy; hosts provide scoped domain data and durable effects.
    enum SystemHints {
        public typealias Scope = HintScope
        public typealias Message = HintMessage
        public typealias MessageRole = HintMessageRole
        public typealias Turn = SystemHintTurn
        public typealias Conversation = HintConversation
        public typealias Interaction = HintInteraction
        public typealias Runtime = HintRuntime
        public typealias AgentContext = HintAgentContext
        public typealias Sources = HintSources
        public typealias Section = SystemHintSection
        public typealias Profile = SystemHintProfile
        public typealias Environment = SystemHintEnvironment
        public typealias Model = SystemHintModel
        public typealias Space = SystemHintSpace
        public typealias Mode = SystemHintInteractionMode
        public typealias VocabularyEntry = HintVocabularyEntry
        public typealias Skill = HintSkill
        public typealias Skills = HintSkills
        public typealias CapabilityProviders = HintCapabilityProviders
        public typealias UnavailableSkill = HintUnavailableSkill
        public typealias Flow = HintFlow
        public typealias FlowStage = HintFlowStage
        public typealias SkillQuery = HintSkillQuery
        public typealias SkillSearchResult = HintSkillSearchResult
        public typealias Intent = HintIntent
        public typealias IntentTask = HintIntentTask
        public typealias IntentEvent = HintIntentEvent
        public typealias IntentSchedule = HintIntentSchedule
        public typealias Guidance = GuidanceContext
        public typealias GuidanceFeature = GuidanceCapability
        public typealias GuidanceEntry = GuidanceHistoryEntry
        public typealias Initiative = HintInitiative
        public typealias InitiativeTask = HintInitiativeTask
        public typealias Occurrence = HintInitiativeOccurrence
        public typealias Output = HintInitiativeOutput
        public typealias DataRequest = SystemHintDataRequest
        public typealias DataResult = SystemHintDataResult
        public typealias Effect = SystemHintEffect
        public typealias EffectResult = SystemHintEffectResult
        public typealias Failure = SystemHintError

        /// Maps standard role names and preserves custom provider values.
        public static func messageRole(_ value: String) -> MessageRole {
            systemHintMessageRole(value: value)
        }

        /// Reads and effects may suspend; cancellation is forwarded to their tasks.
        public protocol Host: Sendable {
            func read(scope: Scope, request: DataRequest) async throws -> DataResult
            func perform(scope: Scope, effect: Effect) async throws -> EffectResult
        }

        /// Preserves state across turns, with an independent instance per conversation.
        public final class Composer: Sendable {
            private let core: SystemHintComposer

            public init(full: [Section] = systemHintDefaultSections(profile: .full),
                        small: [Section] = systemHintDefaultSections(profile: .small)) throws
            {
                core = try SystemHintComposer(full: full, small: small)
            }

            public func compose(_ turn: Turn, host: any Host) async throws -> EiginSDK.Experimental.Conversation.Hint? {
                let operation = SystemHintOperation(composer: core, turn: turn, host: SystemHintHostAdapter(host))
                return try await withTaskCancellationHandler {
                    try Task.checkCancellation()
                    return try await operation.run()
                } onCancel: { operation.cancel() }
            }
        }
    }
}

public extension EiginSDK.Experimental.SystemHints.Host {
    /// Hosts without durable-effect capabilities can leave this unavailable.
    func perform(scope _: EiginSDK.Experimental.SystemHints.Scope, effect _: EiginSDK.Experimental.SystemHints.Effect) async throws -> EiginSDK.Experimental.SystemHints.EffectResult {
        throw EiginSDK.Experimental.SystemHints.Failure.Host(message: "Effect capability unavailable")
    }
}
