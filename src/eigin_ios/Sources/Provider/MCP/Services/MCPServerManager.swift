import Foundation
import Observation

/// Keeps live SDK sessions separate from the offline skill catalog.
@MainActor
@Observable
final class MCPServerManager {
    private let httpConfiguration: URLSessionConfiguration
    private let oauthService: any MCPOAuthService
    private var connections: [UUID: MCPServerConnection] = [:]
    @ObservationIgnored private var connecting: [UUID: MCPDiscovery] = [:]
    private(set) var connectionErrors: [UUID: String] = [:]

    nonisolated init(
        keychainService _: any KeychainService,
        oauthService: any MCPOAuthService,
        httpConfiguration: URLSessionConfiguration = .default
    ) {
        self.httpConfiguration = httpConfiguration
        self.oauthService = oauthService
    }

    /// Only keep sessions for enabled servers backing active skills.
    func ensureConnected(servers: [MCPServer]) async {
        let targetIDs = Set(servers.filter(\.isEnabled).map(\.id))
        for id in connections.keys where !targetIDs.contains(id) {
            disconnect(serverID: id)
        }
        for server in servers where server.isEnabled {
            _ = await connect(server: server)
        }
    }

    /// Returns an actionable error on failure. Only successful discovery updates the catalog.
    func connect(server: MCPServer) async -> String? {
        let id = server.id
        guard server.isEnabled else {
            disconnect(serverID: id)
            return "Server disabled"
        }
        guard let connection = connection(for: server) else {
            connectionErrors[id] = "Invalid URL"
            return connectionErrors[id]
        }
        let discovery = connecting[id] ?? MCPDiscovery()
        connecting[id] = discovery
        let error = await discovery.wait(for: connection) {
            if self.connecting[id] === discovery { self.disconnect(serverID: id) }
        }
        guard !Task.isCancelled, connections[id] === connection else { return "Disconnected" }
        if connecting[id] === discovery { connecting[id] = nil }
        guard server.isEnabled, connection.matches(server) else {
            disconnect(serverID: id)
            return "Disconnected"
        }
        if let error {
            disconnect(serverID: id)
            connectionErrors[id] = error
            return error
        }
        let names = connection.tools().map(\.name)
        let instructions = connection.instructions()
        if names != server.cachedToolNames || instructions != server.serverInstructions {
            server.cachedToolNames = names
            server.serverInstructions = instructions
            server.updatedAt = .now
        }
        return nil
    }

    private func connection(for server: MCPServer) -> MCPServerConnection? {
        let id = server.id
        if let existing = connections[id], existing.matches(server),
           connecting[id] != nil || existing.isCurrent
        {
            return existing
        }
        disconnect(serverID: id)
        guard let endpoint = URL(string: server.url), endpoint.host != nil else { return nil }
        let provider: any MCPAuthProvider = switch server.authType {
        case .oauth: OAuthAuthProvider(oauthService: oauthService, serverID: id)
        case .none: NoAuthProvider()
        }
        let connection = MCPServerConnection(
            serverName: server.name, endpoint: endpoint, authProvider: provider,
            httpConfiguration: httpConfiguration, toolNamespace: server.toolNamespace
        )
        // Track pending discovery so removal can also cancel its HTTP requests.
        connections[id] = connection
        return connection
    }

    /// Connects to servers and registers their display names for chat and live calls.
    func prepareTools(servers: [MCPServer]) async -> [any Tool] {
        await ensureConnected(servers: servers)
        return toolProxies()
    }

    func toolProxies() -> [MCPToolProxy] {
        connections.keys.flatMap { toolProxies(serverID: $0) }
    }

    /// Proxies for one activated server, without changing other connections.
    func toolProxies(serverID: UUID) -> [MCPToolProxy] {
        guard let connection = connections[serverID] else { return [] }
        return connection.tools().map {
            let proxy = MCPToolProxy(remoteTool: $0.remoteTool, serverName: connection.serverName)
            ToolRegistry.dynamicDisplayNames[proxy.name] = proxy.displayName
            return proxy
        }
    }

    func disconnect(serverID: UUID) {
        connecting.removeValue(forKey: serverID)?.cancel()
        connections.removeValue(forKey: serverID)?.disconnect()
        connectionErrors.removeValue(forKey: serverID)
    }

    func disconnectAll() {
        for id in connections.keys {
            disconnect(serverID: id)
        }
        connectionErrors.removeAll()
    }

    func isConnected(serverID: UUID) -> Bool {
        connections[serverID]?.isCurrent == true
    }
}

private extension MCPServerConnection {
    func matches(_ server: MCPServer) -> Bool {
        endpoint.absoluteString == server.url && serverName == server.name &&
            toolNamespace == server.toolNamespace && requiresAuth == (server.authType == .oauth)
    }
}
