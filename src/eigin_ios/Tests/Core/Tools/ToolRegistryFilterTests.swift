@testable import Eigin
import Factory
import Foundation
import Testing

@Suite("ToolRegistry Filtering")
struct ToolRegistryFilterTests {
    init() {
        Container.shared.reset()
        Container.shared.knowledgeService.register { PreviewKnowledgeService() }
        Container.shared.intentService.register { PreviewIntentService() }
    }

    // MARK: - Never tools are excluded

    @Test @MainActor func neverToolsAreExcludedFromRegistry() {
        let policy = AgentPermissionPolicy(
            builtInGrants: [EditCoreTool.capability.key: .never],
            discoveredGrants: [:],
            chatGrants: [],
            canPromptUser: true
        )
        let registry = ToolRegistry.chat(permissionPolicy: policy)
        let toolNames = registry.definitions.map(\.function.name)
        #expect(!toolNames.contains("edit_core"))
    }

    @Test @MainActor func allowedToolsRemainInRegistry() {
        let policy = AgentPermissionPolicy(
            builtInGrants: [EditCoreTool.capability.key: .never],
            discoveredGrants: [:],
            chatGrants: [],
            canPromptUser: true
        )
        let registry = ToolRegistry.chat(permissionPolicy: policy)
        let toolNames = registry.definitions.map(\.function.name)
        #expect(toolNames.contains("read_core"))
    }

    @Test @MainActor func askToolsAreNotExcluded() {
        let policy = AgentPermissionPolicy(
            builtInGrants: [:],
            discoveredGrants: [:],
            chatGrants: [],
            canPromptUser: true
        )
        let registry = ToolRegistry.chat(permissionPolicy: policy)
        let toolNames = registry.definitions.map(\.function.name)
        #expect(toolNames.contains("edit_core"))
    }

    @Test @MainActor func allNeverExcludesAllTools() {
        var grants = [String: ToolPermissionLevel]()
        for capability in ToolRegistry.allBuiltInCapabilities {
            grants[capability.key] = .never
        }
        let policy = AgentPermissionPolicy(
            builtInGrants: grants,
            discoveredGrants: [:],
            chatGrants: [],
            canPromptUser: true
        )
        let registry = ToolRegistry.chat(permissionPolicy: policy)
        let toolNames = Set(registry.definitions.map(\.function.name))
        // Non-configurable machinery ignores grants by design (see the policy
        // tests) — but only skill-flow tools are actually instantiated in chat;
        // done/background_notify resolve .always yet aren't in this registry.
        for capability in ToolRegistry.allBuiltInCapabilities {
            if !capability.isUserConfigurable {
                continue
            }
            #expect(!toolNames.contains(capability.key))
        }
    }

    @Test @MainActor func restrictedInventoriesBindOnlyTheirSelectedTools() throws {
        let policy = AgentPermissionPolicy(
            builtInGrants: ["web_search": .never], discoveredGrants: [:], chatGrants: [],
            canPromptUser: true
        )
        let selections: [ToolRegistry] = [
            .chat(permissionPolicy: policy), .smallChat(permissionPolicy: policy),
            .background(permissionPolicy: policy, onSignal: { _ in }),
            .onboarding(agentID: UUID(), userName: "Sam", canCommit: false), .spaceBootstrap(),
        ]
        for selection in selections {
            let snapshot = try TurnTools(selection, policy: policy, hasUI: false)
            let inventory = try snapshot.registry.inventory().map(InferenceSDKConversion.definition)
            #expect(inventory.map(\.function.name) == selection.definitions.map(\.function.name))
            #expect(!inventory.contains { $0.function.name == "web_search" })
        }
    }

    @Test @MainActor func followUpAvailabilityIsSeparateFromBackgroundNotify() {
        Container.shared.followUpScheduler.register { @MainActor in FakeFollowUpScheduler() }
        let policy = AlwaysAllowPolicy()
        let chat = ToolRegistry.chat(permissionPolicy: policy).definitions.map(\.function.name)
        let small = ToolRegistry.smallChat(permissionPolicy: policy).definitions
            .map(\.function.name)
        let background = ToolRegistry.background(permissionPolicy: policy, onSignal: { _ in })
            .definitions.map(\.function.name)
        #expect(chat.contains("follow_up"))
        #expect(small.contains("follow_up"))
        #expect(small.contains("search_chat_transcript"))
        #expect(small.contains("get_chat_transcript"))
        #expect(!chat.contains("background_notify"))
        #expect(!small.contains("background_notify"))
        #expect(!background.contains("follow_up"))
        #expect(background.contains("background_notify"))
    }

    @Test @MainActor func reflectionUsesOnlyGrantedBackgroundTools() {
        let policy = AgentPermissionPolicy(
            builtInGrants: ["web_search": .ask, "web_fetch": .never, "get_knowledge": .always],
            discoveredGrants: [:], chatGrants: [], canPromptUser: false
        )
        let names = Set(ToolRegistry.background(
            permissionPolicy: policy,
            agentID: UUID(),
            onSignal: { _ in }
        )
        .definitions.map(\.function.name))
        #expect(names.contains("get_knowledge"))
        #expect(names.contains("background_notify"))
        for excluded in [
            "web_search",
            "web_fetch",
            "follow_up",
            "add_intent",
            "update_intent",
            "resolve_intent",
            "set_initiatives",
            "cancel_initiative",
        ] {
            #expect(!names.contains(excluded))
        }
    }
}
