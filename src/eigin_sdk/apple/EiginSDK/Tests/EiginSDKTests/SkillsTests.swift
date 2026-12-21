import EiginSDK
import Testing

private typealias Skills = EiginSDK.Experimental.Skills

@Suite("Experimental skill ranking")
struct SkillsTests {
    @Test func ranksTaggedVectorsAndDistinguishesUnavailable() {
        let embeddingSpace = Skills.EmbeddingSpace(model: "test", revision: "1", encoding: "mean")
        let query = Skills.Part(text: "git", embedding: .init(embeddingSpace: embeddingSpace, values: [1, 0]))
        let candidate = Skills.Candidate(
            id: "server", name: "GitLab", descriptor: "", toolKeys: [],
            embedding: .init(embeddingSpace: embeddingSpace, values: [0, 1])
        )
        let defaults = Skills.defaults
        let ranking = Skills.rank(
            parts: [query], candidates: [candidate], threshold: defaults.hintThreshold, limit: defaults.hintLimit
        )
        guard case let .matches(hits) = ranking else {
            Issue.record("Expected matches")
            return
        }
        #expect(hits.first?.id == "server")
        #expect(hits.first?.score == 0.6)
        let missing = Skills.Part(text: "git", embedding: nil)
        let search = Skills.rank(
            parts: [missing], candidates: [candidate], threshold: defaults.searchThreshold, limit: defaults.searchLimit
        )
        guard case .unavailable = search else {
            Issue.record("Expected unavailable")
            return
        }
    }
}
