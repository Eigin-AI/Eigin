@testable import Eigin
import Foundation
import Testing

@Suite("MCP SDK bindings")
@MainActor
struct MCPToolProxyTests {
    private let server = MCPServer(
        name: "Accounts", url: "https://catalog.test/reports.balance", authType: .oauth
    )
    private let keychain = FakeKeychainService()
    private let manager: MCPServerManager

    init() {
        let configuration = URLSessionConfiguration.ephemeral
        configuration.protocolClasses = [InitiativeMCPProtocol.self]
        manager = MCPServerManager(
            keychainService: keychain,
            oauthService: DefaultMCPOAuthService(
                keychainService: keychain, urlSession: URLSession(configuration: configuration)
            ),
            httpConfiguration: configuration
        )
        keychain.save(
            key: keychain.mcpKey(for: server.id, suffix: "access_token"),
            value: "stored-token"
        )
    }

    @Test func lastCancelledActivationClosesPendingDiscovery() async throws {
        let gate = TokenGate()
        await gate.suspend()
        let manager = gatedManager(gate)
        let activation = Task { await manager.connect(server: server) }
        defer { activation.cancel() }
        try await gate.waitForRequest()
        activation.cancel()
        _ = await activation.value
        await gate.release()
        #expect(!manager.isConnected(serverID: server.id))
        #expect(server.cachedToolNames.isEmpty)
    }

    @Test func revocationCancelsSuspendedBearerLookup() async throws {
        let gate = TokenGate()
        let manager = gatedManager(gate)
        #expect(await manager.connect(server: server) == nil)
        let tool = try #require(manager.toolProxies(serverID: server.id).first)
        let (agent, provider, container) = try ChatTurnPresentationTests().makeTestContext()
        let store = ToolGrantStore(context: container.mainContext, agentID: agent.id)
        let policy = AgentPermissionPolicy(
            builtInGrants: ["mcp_server": .always],
            discoveredGrants: [:],
            chatGrants: [],
            canPromptUser: false
        )
        let service = FakeChatService()
        let call = ToolCall(
            id: "pending",
            type: "function",
            function: .init(name: tool.name, arguments: "{}")
        )
        service.enqueueEventStream([.toolCall(call), .finished(.toolCalls)])
        service.enqueueEventStream([.contentDelta("Done"), .finished(.stop)])
        await gate.suspend()
        let turn = Task {
            try await ChatTurnHost.run(
                presenting: ChatTurnPresentation(permissionPolicy: policy),
                messages: [ChatMessage(role: "user", content: "Check")],
                agent: agent,
                provider: provider,
                chatService: service,
                registry: ToolRegistry(tools: [tool])
            )
        }
        defer { turn.cancel() }
        try await gate.waitForRequest()
        try store.setDiscovered(toolName: tool.name, level: .never)
        await gate.release()
        _ = try await turn.value
        let cancelled = await gate.wasCancelled
        #expect(cancelled)
        #expect(!InitiativeMCPProtocol.calledTools.contains("reports.balance"))
    }

    private func gatedManager(_ gate: TokenGate) -> MCPServerManager {
        let configuration = URLSessionConfiguration.ephemeral
        configuration.protocolClasses = [InitiativeMCPProtocol.self]
        return MCPServerManager(
            keychainService: keychain,
            oauthService: StoredBackgroundMCPAuth(beforeToken: {
                await gate.request()
            }),
            httpConfiguration: configuration
        )
    }

    @Test func simultaneousActivationsShareTheServer() async {
        let first = Task { await manager.connect(server: server) }
        let second = Task { await manager.connect(server: server) }
        #expect(await first.value == nil)
        #expect(await second.value == nil)
        #expect(manager.isConnected(serverID: server.id))
    }

    @Test func reusesDiscoveryAndRevokesOutstandingHandlesOnDisconnect() async throws {
        #expect(await manager.connect(server: server) == nil)
        let proxy = try #require(manager.toolProxies(serverID: server.id).first)
        #expect(proxy.displayName == "Accounts: Read report")
        #expect(proxy.name == MCPNaming.toolName(
            serverName: "Accounts",
            toolName: "reports.balance"
        ))
        #expect(proxy.capabilities.first?.key == proxy.name)
        #expect(server.cachedToolNames == ["reports.balance"])
        #expect(server.serverInstructions == "Use current GitLab data.")

        #expect(await manager.connect(server: server) == nil)
        #expect(proxy.remoteTool.isCurrent())
        manager.disconnect(serverID: server.id)
        #expect(!proxy.remoteTool.isCurrent())
        #expect(manager.toolProxies(serverID: server.id).isEmpty)
        #expect(server.cachedToolNames == ["reports.balance"])
    }

    @Test func failedAuthorizationWithdrawsLiveBindingsAndPreservesCatalog() async throws {
        #expect(await manager.connect(server: server) == nil)
        let proxy = try #require(manager.toolProxies(serverID: server.id).first)
        keychain.delete(key: keychain.mcpKey(for: server.id, suffix: "access_token"))
        #expect(await manager.connect(server: server) != nil)
        #expect(!proxy.remoteTool.isCurrent())
        #expect(!manager.isConnected(serverID: server.id))
        #expect(manager.toolProxies(serverID: server.id).isEmpty)
        #expect(server.cachedToolNames == ["reports.balance"])
    }

    @Test func credentialsAreNotSharedWithAnotherServerAtTheSameURL() async {
        let other = MCPServer(name: "Other", url: server.url, authType: .oauth)
        #expect(await manager.connect(server: server) == nil)
        #expect(await manager.connect(server: other) != nil)
        #expect(manager.isConnected(serverID: server.id))
        #expect(other.cachedToolNames.isEmpty)
    }
}

private actor TokenGate {
    private var suspended = false
    private var waiting: CheckedContinuation<Void, Never>?
    private(set) var wasCancelled = false

    func suspend() {
        suspended = true
    }

    func request() async {
        guard suspended else { return }
        await withCheckedContinuation { waiting = $0 }
        wasCancelled = Task.isCancelled
        waiting = nil
    }

    func waitForRequest() async throws {
        let deadline = ContinuousClock.now.advanced(by: .seconds(5))
        while waiting == nil, ContinuousClock.now < deadline {
            try await Task.sleep(for: .milliseconds(10))
        }
        try #require(waiting != nil)
    }

    func release() async {
        suspended = false
        waiting?.resume()
        while waiting != nil {
            await Task.yield()
        }
    }
}
