import EiginSDKBindings
import Foundation

public extension EiginSDK.Experimental.Agent {
    /// Executable snapshot for one advertised tool inventory.
    typealias Registry = TurnToolRegistry
    /// A binding and its authorization requirements.
    typealias Registration = ToolRegistration
    /// A host handle, SDK search tool or discovered MCP tool.
    typealias Binding = ToolBinding
    /// Stored permissions and prompt availability for a snapshot.
    typealias Grants = GrantContext
    /// Authorization context for the explicitly registered inventory.
    typealias GrantScope = ToolGrantScope
    /// Permission key and defaults for a tool capability.
    typealias Capability = GrantCapability
    /// Progress of a tool call across all binding kinds.
    typealias Status = ToolStatus
    /// A tool discovered on a specific MCP session.
    typealias RemoteTool = McpTool
    /// A reusable connection to one MCP server.
    typealias RemoteSession = McpSession

    /// Uses the same key for cached catalog entries and live registrations.
    static func remoteToolName(namespace: String, tool: String) -> String {
        mcpToolName(namespace: namespace, remote: tool)
    }

    /// The stable server segment of a skill or permission key.
    static func remoteNamespace(_ name: String) -> String {
        mcpNamespace(name: name)
    }

    /// Resolves candidate permissions using the same rules as dispatch.
    static func permission(grants: Grants, capabilities: [Capability]) -> Permission {
        toolPermission(grants: grants, capabilities: capabilities)
    }

    /// Binds Relay web search with the selected region and output budget.
    static func searchTool(baseURL: URL, apiKey: String, region: String?, compact: Bool, session: URLSession = .shared) throws -> Binding {
        let client = try RelayApiClient(baseUrl: baseURL.absoluteString, apiKey: apiKey)
        let transport = URLSessionHTTPTransport(session: session, timeout: 30)
        let search = SearchTool(client: client, transport: transport, region: region, compact: compact)
        return .sdk(tool: .webSearch(tool: search))
    }

    /// Uses the host's authenticated session for this MCP endpoint.
    static func mcpSession(endpoint: URL, namespace: String, session: URLSession, canRetry: Bool,
                           bearerToken: (@Sendable () async throws -> String)? = nil) -> RemoteSession
    {
        RemoteSession(endpoint: endpoint.absoluteString, namespace: namespace,
                      transport: MCPHTTPTransport(session: session, endpoint: endpoint, bearerToken: bearerToken), canRetry: canRetry)
    }
}
