import EiginSDK
import Factory
import Foundation
import SwiftData

/// Supplies native domain data to the SDK's configured system-hint composer.
@MainActor
final class SystemHintComposerAdapter {
    typealias SDK = EiginSDK.Experimental.SystemHints
    private let composer: SDK.Composer
    private let proactivity: ProactivityLevel
    private let knowledgeService: any KnowledgeService
    private let skillIndex: any SkillIndexing
    private let modelContainer: ModelContainer

    init(
        proactivity: ProactivityLevel,
        knowledgeService: any KnowledgeService,
        skillIndex: any SkillIndexing = Container.shared.skillIndex(),
        modelContainer: ModelContainer = Container.shared.modelContainer(),
        composer: SDK.Composer? = nil
    ) {
        // The SDK's built-in preset has no duplicate sections.
        self.composer = composer ?? (try! SDK.Composer())
        self.proactivity = proactivity
        self.knowledgeService = knowledgeService
        self.skillIndex = skillIndex
        self.modelContainer = modelContainer
    }

    func compose(_ input: SystemHintInput) async throws -> EiginSDK.Experimental.Conversation
        .Hint?
    {
        let turn = SystemHintSDKConversion.turn(input, proactivity: proactivity, now: .now)
        return try await composer.compose(turn, host: host(input))
    }

    /// Converts persisted agent and message values for the SDK turn-preparation contract.
    func prepareTurn(
        _ input: SystemHintInput,
        agent: Agent,
        history: [ChatMessage],
        catalog: EiginSDK.Experimental.Agent.ToolCatalog
    ) async throws -> EiginSDK.Experimental.Agent.Prepared {
        try await EiginSDK.Experimental.Agent.prepare(
            model: input.modelID, identity: .init(
                name: agent.name,
                emoji: agent.emoji,
                identity: agent.identityCore,
                soul: agent.soulCore,
                user: agent.userCore
            ),
            history: history.map(MessagePreparationSDKConversion.message),
            facts: SystemHintSDKConversion.turn(input, proactivity: proactivity, now: .now),
            catalog: catalog, composer: composer, host: host(input)
        )
    }

    private func host(_ input: SystemHintInput) -> SystemHintHostAdapter {
        SystemHintHostAdapter(
            input: input, knowledgeService: knowledgeService, skillIndex: skillIndex,
            modelContainer: modelContainer
        )
    }
}
