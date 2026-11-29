import EiginSDK
import Foundation
import SwiftData

/// Acquires scoped domain data and performs explicit durable effects.
@MainActor
final class SystemHintHostAdapter: EiginSDK.Experimental.SystemHints.Host {
    typealias SDK = EiginSDK.Experimental.SystemHints
    let input: SystemHintInput
    let knowledgeService: any KnowledgeService
    let skillIndex: any SkillIndexing
    let modelContainer: ModelContainer

    init(
        input: SystemHintInput,
        knowledgeService: any KnowledgeService,
        skillIndex: any SkillIndexing,
        modelContainer: ModelContainer
    ) {
        self.input = input
        self.knowledgeService = knowledgeService
        self.skillIndex = skillIndex
        self.modelContainer = modelContainer
    }

    func read(scope: SDK.Scope, request: SDK.DataRequest) async throws -> SDK.DataResult {
        try validate(scope)
        switch request {
        case .knowledge:
            return try await .knowledge(snapshot: knowledgeService.authorizedSnapshot(
                spaceID: input.spaceID, agentID: input.agentID, refreshAuthorization: false
            ))
        case .embedding(let query):
            return .embedding(vector: EmbeddingHelpers.embed(query) ?? [])
        case .skillSearch(let query):
            let candidates = input.availableSkills.filter { query.eligibleIds.contains($0.id) }
            let result = await skillIndex.search(
                queryParts: query.parts,
                among: candidates,
                threshold: query.threshold,
                limit: Int(query.limit)
            )
            return .skills(result: result
                .map { .matches(skillIds: $0.map { $0.skill.id }) } ?? .unavailable)
        case .guidanceHistory:
            return .guidanceHistory(entries: SystemHintGuidanceStore.read(agentID: input.agentID))
        case .validateKnowledge(let revision):
            let current = try await knowledgeService.authorizedSnapshot(
                spaceID: input.spaceID, agentID: input.agentID, refreshAuthorization: true
            )
            return .knowledgeValidated(valid: current?.accessRevision == revision)
        case .initiative:
            return try await .initiative(snapshot: SystemHintInitiativeProvider.read(
                input: input, knowledgeService: knowledgeService, modelContainer: modelContainer
            ))
        }
    }

    func perform(scope: SDK.Scope, effect: SDK.Effect) async throws -> SDK.EffectResult {
        try validate(scope)
        switch effect {
        case .recordGuidance(let expected, let delivery):
            return .guidanceRecorded(accepted: SystemHintGuidanceStore.compareAndSet(
                agentID: input.agentID, expected: expected, delivery: delivery
            ))
        }
    }

    private func validate(_ scope: SDK.Scope) throws {
        guard scope.agentId == input.agentID.uuidString,
              scope.spaceId == input.spaceID?.uuidString
        else {
            throw SDK.Failure.AccessChanged
        }
        try Task.checkCancellation()
    }
}
