import EiginSDK

/// Maps eligible skills and ranked IDs across the SDK boundary.
enum SkillSDKConversion {
    typealias SDK = EiginSDK.Experimental.Skills

    static func candidate(_ skill: Skill, embedding: SDK.Embedding?) -> SDK.Candidate {
        .init(
            id: skill.id, name: skill.displayName, descriptor: skill.descriptor,
            toolKeys: skill.requiredTools.map(\.key), embedding: embedding
        )
    }

    static func matches(_ ranking: SDK.Ranking, among candidates: [Skill]) -> [ScoredSkill]? {
        guard case .matches(let hits) = ranking else { return nil }
        return hits.compactMap { hit in
            candidates.first { $0.id == hit.id }.map { ScoredSkill(skill: $0, score: hit.score) }
        }
    }
}
