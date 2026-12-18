import EiginSDK
import Foundation

/// Owns one endpoint's HTTP lifetime. The SDK owns discovery, reconnects and execution.
@MainActor
final class MCPServerConnection {
    struct DiscoveredTool {
        let remoteTool: EiginSDK.Experimental.Agent.RemoteTool

        /// The unmodified server name used by the offline catalog.
        var name: String {
            remoteTool.remoteName()
        }
    }

    enum ConnectionError: LocalizedError {
        case authExpired

        var errorDescription: String? {
            "Session expired. Re-authorize in Settings → MCP Servers."
        }
    }

    let serverName: String
    let toolNamespace: String
    let endpoint: URL
    private let bearerToken: (@Sendable () async throws -> String)?

    var requiresAuth: Bool {
        bearerToken != nil
    }

    private let http: URLSession
    private let session: EiginSDK.Experimental.Agent.RemoteSession
    private var discovered: [DiscoveredTool]?
    private var disconnected = false

    init(
        serverName: String, endpoint: URL, authProvider: any MCPAuthProvider,
        httpConfiguration: URLSessionConfiguration = .default,
        toolNamespace: String? = nil
    ) {
        self.serverName = serverName
        self.toolNamespace = toolNamespace ?? serverName
        self.endpoint = endpoint
        let token = authProvider.bearerToken
        bearerToken = token
        http = URLSession(configuration: httpConfiguration)
        session = EiginSDK.Experimental.Agent.mcpSession(
            endpoint: endpoint, namespace: self.toolNamespace, session: http,
            canRetry: token != nil, bearerToken: token
        )
    }

    /// A failed refresh or changed declaration requires a new discovery.
    var isCurrent: Bool {
        discovered?.allSatisfy { $0.remoteTool.isCurrent() } == true
    }

    func connect() async throws {
        guard !disconnected else { throw CancellationError() }
        if isCurrent {
            _ = try await bearerToken?()
            guard isCurrent else { throw CancellationError() }
            return
        }
        let handles = try await session.discover()
        try Task.checkCancellation()
        guard !disconnected else { throw CancellationError() }
        discovered = handles.map(DiscoveredTool.init)
    }

    func disconnect() {
        disconnected = true
        discovered = nil
        session.disconnect()
        http.invalidateAndCancel()
    }

    func tools() -> [DiscoveredTool] {
        discovered?.filter { $0.remoteTool.isCurrent() } ?? []
    }

    func instructions() -> String? {
        session.instructions()
    }
}
