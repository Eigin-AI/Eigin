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
        let host = SystemHintHostAdapter(
            input: input, knowledgeService: knowledgeService, skillIndex: skillIndex,
            modelContainer: modelContainer
        )
        return try await composer.compose(turn, host: host)
    }
}
