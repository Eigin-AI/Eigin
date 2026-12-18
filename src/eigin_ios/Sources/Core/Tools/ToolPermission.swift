import EiginSDK
import Foundation

/// How a tool call should be authorized.
enum ToolPermissionLevel: String, Codable, CaseIterable {
    case never
    case ask
    case always

    var displayName: String {
        switch self {
        case .never: Localized.Permission.never
        case .ask: Localized.Permission.ask
        case .always: Localized.Permission.always
        }
    }
}

/// Distinguishes built-in capabilities from MCP-discovered ones.
enum GrantKind: String, Codable {
    case builtIn
    case discovered
}

/// Supplies the same permission facts for selection and execution.
protocol ToolPermissionPolicy: Sendable {
    var grants: EiginSDK.Experimental.Agent.Grants { get }
}

extension ToolPermissionPolicy {
    func permissionLevel(for toolName: String) -> ToolPermissionLevel {
        permissionLevel(capabilities: ToolRegistry.capabilities(for: toolName))
    }

    func permissionLevel(capabilities: [ToolCapability]) -> ToolPermissionLevel {
        switch EiginSDK.Experimental.Agent.permission(
            grants: grants, capabilities: capabilities.map(\.sdkCapability)
        ) {
        case .always: .always
        case .ask: .ask
        case .never: .never
        }
    }
}

extension ToolCapability {
    var sdkCapability: EiginSDK.Experimental.Agent.Capability {
        .init(
            key: key,
            defaultPermission: ToolRunnerSDKConversion.permission(defaultPermissionLevel),
            userConfigurable: isUserConfigurable,
            discovered: kind == .discovered
        )
    }
}

/// Explicit authorization for restricted bootstrap inventories.
struct AlwaysAllowPolicy: ToolPermissionPolicy {
    var scope: EiginSDK.Experimental.Agent.GrantScope = .preauthorized

    var grants: EiginSDK.Experimental.Agent.Grants {
        .init(builtIn: [:], discovered: [:], chat: [], canPrompt: false, scope: scope)
    }
}

/// Stored agent and chat grants, plus prompt availability for the current turn.
struct AgentPermissionPolicy: ToolPermissionPolicy {
    static let defaults = AgentPermissionPolicy(
        builtInGrants: [:], discoveredGrants: [:], chatGrants: [], canPromptUser: false
    )

    let builtInGrants: [String: ToolPermissionLevel]
    let discoveredGrants: [String: ToolPermissionLevel]
    private(set) var chatGrants: Set<String>
    var canPromptUser: Bool
    var fromStore = false

    func prompting(_ enabled: Bool) -> Self {
        var copy = self
        copy.canPromptUser = enabled
        return copy
    }

    mutating func grantForChat(_ capabilities: [ToolCapability]) {
        chatGrants.formUnion(capabilities.map(\.key))
    }

    var grants: EiginSDK.Experimental.Agent.Grants {
        .init(
            builtIn: builtInGrants.mapValues(ToolRunnerSDKConversion.permission),
            discovered: discoveredGrants.mapValues(ToolRunnerSDKConversion.permission),
            chat: Array(chatGrants), canPrompt: canPromptUser, scope: .chat
        )
    }
}
