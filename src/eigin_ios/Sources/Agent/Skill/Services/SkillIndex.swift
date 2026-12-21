import EiginSDK
import Foundation

/// A skill scored against a retrieval query.
struct ScoredSkill: Sendable {
    let skill: Skill
    let score: Double
}

/// A nil result means unavailable; an empty result means no matches.
protocol SkillIndexing: Actor {
    func search(
        query: String,
        among candidates: [Skill],
        threshold: Double,
        limit: Int
    ) async -> [ScoredSkill]?

    func search(
        queryParts: [String],
        among candidates: [Skill],
        threshold: Double,
        limit: Int
    ) async -> [ScoredSkill]?
}

private typealias SDKSkills = EiginSDK.Experimental.Skills

/// Embeds eligible skills and sends one batch to the SDK for ranking.
actor SkillIndex: SkillIndexing {
    private let embed: @Sendable (String) -> SDKSkills.Embedding?
    private var cache: [String: SDKSkills.Embedding] = [:]

    init() {
        let embedder = ContextualEmbedder()
        embed = { embedder.embed($0) }
    }

    init(embedding: @escaping @Sendable (String) -> EiginSDK.Experimental.Skills.Embedding?) {
        embed = embedding
    }

    nonisolated func search(
        query: String,
        among candidates: [Skill],
        threshold: Double = SkillIndex.matchThreshold,
        limit: Int = SkillIndex.resultLimit
    ) async -> [ScoredSkill]? {
        await search(queryParts: [query], among: candidates, threshold: threshold, limit: limit)
    }

    func search(
        queryParts: [String],
        among candidates: [Skill],
        threshold: Double = SkillIndex.matchThreshold,
        limit: Int = SkillIndex.resultLimit
    ) async -> [ScoredSkill]? {
        let texts = queryParts.filter { !$0.isEmpty }
        guard !texts.isEmpty else { return nil }
        let parts = texts.map { SDKSkills.Part(text: $0, embedding: embed($0)) }
        let batch = candidates.map { skill in
            SkillSDKConversion.candidate(skill, embedding: descriptorEmbedding(skill.descriptor))
        }
        if cache.count > Self.cacheLimit { cache.removeAll() }
        let ranking = SDKSkills.rank(
            parts: parts,
            candidates: batch,
            threshold: threshold,
            limit: UInt64(clamping: limit)
        )
        return SkillSDKConversion.matches(ranking, among: candidates)
    }

    /// MCP metadata can change while the skill ID stays the same.
    private func descriptorEmbedding(_ text: String) -> SDKSkills.Embedding? {
        if let cached = cache[text] { return cached }
        let vector = embed(text)
        cache[text] = vector
        return vector
    }

    /// Cache bound, so churned MCP descriptors don't accumulate forever.
    nonisolated static let cacheLimit = 512

    nonisolated static let matchThreshold = SDKSkills.defaults.hintThreshold
    nonisolated static let resultLimit = Int(SDKSkills.defaults.hintLimit)
    nonisolated static let searchThreshold = SDKSkills.defaults.searchThreshold
    nonisolated static let searchLimit = Int(SDKSkills.defaults.searchLimit)
}
