import EiginSDKBindings

public extension EiginSDK.Experimental {
    /// Retrieval over a host-authorized skill catalog.
    enum Skills {
        public typealias EmbeddingSpace = EiginSDKBindings.EmbeddingSpace
        public typealias Embedding = RetrievalEmbedding
        public typealias Part = SkillQueryPart
        public typealias Candidate = SkillCandidate
        public typealias Ranking = SkillRanking

        /// Default thresholds and limits for both retrieval paths.
        public static let defaults = skillRankingDefaults()

        /// Ranks a single batch, preserving unavailable and empty outcomes.
        public static func rank(parts: [Part], candidates: [Candidate], threshold: Double, limit: UInt64) -> Ranking {
            rankSkills(parts: parts, candidates: candidates, threshold: threshold, limit: limit)
        }
    }
}
