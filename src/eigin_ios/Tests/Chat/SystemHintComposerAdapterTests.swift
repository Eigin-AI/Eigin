@testable import Eigin
import Foundation
import Testing

@Suite("SystemHintComposerAdapter")
@MainActor
struct SystemHintComposerAdapterTests {
    private func input(
        mode: InteractionMode = .text,
        activeIntents: [IntentSnapshot] = [],
        availableSkills: [Skill] = [],
        activeSkills: [Skill] = [],
        isSmallContext: Bool = false,
        messages: [ChatMessage] = []
    ) -> SystemHintInput {
        SystemHintInput(
            agentID: UUID(uuidString: "11111111-1111-1111-1111-111111111111")!,
            bootstrapComplete: true,
            hasSpaces: false,
            messages: messages,
            space: nil,
            spaceID: nil,
            language: nil,
            mode: mode,
            activeIntents: activeIntents,
            activeSkills: activeSkills,
            availableSkills: availableSkills,
            activeFlow: nil,
            provider: ProviderSnapshot(name: "Test", baseURL: "https://test.com"),
            modelID: "test-model",
            isSmallContext: isSmallContext
        )
    }

    private func intent(_ content: String) -> IntentSnapshot {
        IntentSnapshot(
            id: UUID(), content: content, status: .active, tasks: [],
            events: [], schedules: [], createdAt: .now, updatedAt: .now
        )
    }

    private func skill(id: String, displayName: String) -> Skill {
        Skill(
            id: id, displayName: displayName, description: "desc",
            instruction: "do \(id)", requiredTools: [], alwaysActive: false
        )
    }

    private func makeSystemHintComposerAdapter(proactivity: ProactivityLevel)
        -> SystemHintComposerAdapter
    {
        SystemHintComposerAdapter(
            proactivity: proactivity,
            knowledgeService: FakeKnowledgeService()
        )
    }

    // MARK: - Full source list behaviour

    @Test func firstTurnEmitsFullInteractionMode() async throws {
        let hintComposer = makeSystemHintComposerAdapter(proactivity: .reactive)
        let block = try await hintComposer.compose(input(mode: .liveCall))?.render() ?? ""
        #expect(block.contains("## Interaction mode"))
        #expect(block.contains(InteractionMode.liveCall.fullDescription))
    }

    @Test func secondTurnSameModeEmitsShortReminder() async throws {
        let hintComposer = makeSystemHintComposerAdapter(proactivity: .reactive)
        _ = try await hintComposer.compose(input(mode: .text))?.render()
        let second = try await hintComposer.compose(input(mode: .text))?.render() ?? ""
        #expect(second.contains(InteractionMode.text.shortReminder))
        #expect(!second.contains(InteractionMode.text.fullDescription))
    }

    @Test func modeSwitchReEmitsFullDescription() async throws {
        let hintComposer = makeSystemHintComposerAdapter(proactivity: .reactive)
        _ = try await hintComposer.compose(input(mode: .text))?.render()
        _ = try await hintComposer.compose(input(mode: .text))?.render()
        let afterSwitch = try await hintComposer.compose(input(mode: .liveCall))?.render() ?? ""
        #expect(afterSwitch.contains(InteractionMode.liveCall.fullDescription))
    }

    @Test func minimalBlockWhenMostSourcesSilent() async throws {
        // Reactive → no hint; no intents, skills, space, language. Only
        // general info (ambient time) and interaction mode render on the
        // first turn. The knowledge source is silent because there's no
        // user message in the input.
        let hintComposer = makeSystemHintComposerAdapter(proactivity: .reactive)
        let block = try await hintComposer.compose(input())?.render() ?? ""
        #expect(block.contains("## General info"))
        #expect(block.contains("## Interaction mode"))
        #expect(!block.contains("## Active intents"))
        #expect(!block.contains("## Available skills"))
        #expect(!block.contains("## Space"))
        #expect(!block.contains("## Language"))
        #expect(!block.contains("## Related knowledge"))
    }

    // MARK: - Compact source list

    @Test func compactBlockOnlyHasGeneralInfo() async throws {
        let hintComposer = makeSystemHintComposerAdapter(proactivity: .reactive)
        let block = try await hintComposer.compose(input(
            mode: .liveCall,
            activeIntents: [intent("Learn Swift")],
            availableSkills: [skill(id: "web", displayName: "Web")],
            isSmallContext: true
        ))?.render() ?? ""

        // Small-context uses smallSources: GeneralInfo, Language, Space,
        // InteractionMode, ActiveIntents (truncated), RelevantKnowledge.
        #expect(block.contains("## General info"))
        #expect(block.contains("## Interaction mode"))
        // Active intents render in compact mode (truncated, no IDs/tasks).
        #expect(block.contains("## Active intents"))
        // These sources are not in smallSources.
        #expect(!block.contains("## Available skills"))
        #expect(!block.contains("## Active skills"))
        #expect(!block.contains("## Other guidance"))
    }

    @Test func compactWithLanguageEmitsLanguageSection() async throws {
        let hintComposer = makeSystemHintComposerAdapter(proactivity: .proactive)
        let inputWithLanguage = try SystemHintInput(
            agentID: #require(UUID(uuidString: "11111111-1111-1111-1111-111111111111")),
            bootstrapComplete: true,
            hasSpaces: false,
            messages: [],
            space: nil,
            spaceID: nil,
            language: .english,
            mode: .text,
            activeIntents: [],
            activeSkills: [],
            availableSkills: [],
            activeFlow: nil,
            provider: ProviderSnapshot(name: "Test", baseURL: "https://test.com"),
            modelID: "test-model",
            isSmallContext: true
        )
        let block = try await hintComposer.compose(inputWithLanguage)?.render() ?? ""
        #expect(block.contains("## Language"))
    }

    // MARK: - Skill hints (retrieval, not activation)

    private func userMessage(_ text: String) -> ChatMessage {
        ChatMessage(role: "user", content: text)
    }

    /// Every query and descriptor embeds to the same vector → everything matches.
    private func matchingSkillIndex() -> SkillIndex {
        SkillIndex(embed: { _ in [1.0, 0.0] })
    }

    /// Query embeds to [1, 0], descriptors to [0, 1] → cosine 0, below threshold.
    private func noMatchSkillIndex(query: String) -> SkillIndex {
        SkillIndex(embed: { text in text == query ? [1.0, 0.0] : [0.0, 1.0] })
    }

    private func makeSystemHintComposerAdapter(skillIndex: SkillIndex)
        -> SystemHintComposerAdapter
    {
        SystemHintComposerAdapter(
            proactivity: .reactive,
            knowledgeService: FakeKnowledgeService(),
            skillIndex: skillIndex
        )
    }

    @Test func hintsMatchedSkillsInsteadOfActivating() async throws {
        let hintComposer = makeSystemHintComposerAdapter(skillIndex: matchingSkillIndex())
        let result = try await hintComposer.compose(input(
            availableSkills: [skill(id: "gitlab", displayName: "GitLab")],
            messages: [userMessage("find this issue on GitLab")]
        ))?.render()

        // Skills are hinted, never auto-activated: beforeTurn returns a hint.
        let hint = result ?? ""
        #expect(hint.contains("## Available skills"))
        #expect(hint.contains("gitlab"))
    }

    @Test func noSkillSectionWhenNothingMatchesThreshold() async throws {
        // The message neither embeds close enough nor names the skill —
        // nothing above threshold means no skill section. (A message naming a
        // skill now hints it by name — see the #317 test below.)
        let hintComposer = makeSystemHintComposerAdapter(
            skillIndex: noMatchSkillIndex(query: "remind me about the weather report")
        )
        let result = try await hintComposer.compose(input(
            availableSkills: [skill(id: "gitlab", displayName: "GitLab")],
            messages: [userMessage("remind me about the weather report")]
        ))?.render()
        #expect(!(result ?? "").contains("## Available skills"))
    }

    @Test func hintsSkillNamedInTheConversationEvenWithWeakSemantics() async throws {
        // #317: naming the skill in the conversation qualifies it on lexical
        // identity alone — an orthogonal embedding must not hide it.
        let hintComposer = makeSystemHintComposerAdapter(
            skillIndex: noMatchSkillIndex(query: "find this issue on GitLab")
        )
        let result = try await hintComposer.compose(input(
            availableSkills: [skill(id: "gitlab", displayName: "GitLab")],
            messages: [userMessage("find this issue on GitLab")]
        ))?.render()
        let hint = result ?? ""
        #expect(hint.contains("## Available skills"))
        #expect(hint.contains("gitlab"))
    }

    @Test func noSkillSectionInSmallContext() async throws {
        // Small-context models get no skill tools at all — no hints either.
        let hintComposer = makeSystemHintComposerAdapter(skillIndex: matchingSkillIndex())
        let result = try await hintComposer.compose(input(
            availableSkills: [skill(id: "gitlab", displayName: "GitLab")],
            isSmallContext: true,
            messages: [userMessage("find this issue on GitLab")]
        ))?.render()
        #expect(!(result ?? "").contains("## Available skills"))
    }

    @Test func fallsBackToCappedFullListWhenEmbedderUnavailable() async throws {
        // Unavailable embedder and no exact name match in the message: nil
        // matches leave the capped fallback list as the only source of the
        // section, so the section + GitLab assertions pin this branch.
        let hintComposer = makeSystemHintComposerAdapter(skillIndex: SkillIndex(embed: { _ in
            nil
        }))
        let result = try await hintComposer.compose(input(
            availableSkills: [skill(id: "gitlab", displayName: "GitLab")],
            messages: [userMessage("remind me about the weather report")]
        ))?.render()
        let hint = result ?? ""
        #expect(hint.contains("## Available skills"))
        #expect(hint.contains("GitLab (`gitlab`)"))
    }

    @Test func unavailableEmbedderStillSurfacesNamedSkill() async throws {
        // #317: without the embedding model, an exact name match in the
        // conversation is still trustworthy enough to hint.
        let hintComposer = makeSystemHintComposerAdapter(skillIndex: SkillIndex(embed: { _ in
            nil
        }))
        let result = try await hintComposer.compose(input(
            availableSkills: [skill(id: "gitlab", displayName: "GitLab")],
            messages: [userMessage("find this issue on GitLab")]
        ))?.render()
        let hint = result ?? ""
        #expect(hint.contains("## Available skills"))
        #expect(hint.contains("GitLab (`gitlab`)"))
    }
}
