import EiginSDK
import Foundation
import Testing

private typealias SDK = EiginSDK.Experimental.SystemHints
private typealias Agent = EiginSDK.Experimental.Agent

private actor ScopedHost: SDK.Host {
    var reads = 0
    var reject = false
    func rejectNextScope() {
        reject = true
    }

    func read(scope: SDK.Scope, request: SDK.DataRequest) async throws -> SDK.DataResult {
        typealias Knowledge = EiginSDK.Experimental.Knowledge
        #expect(scope.agentId == "agent" && scope.spaceId == "space")
        switch request {
        case .knowledge:
            reads += 1
            let workspace = try Knowledge.Workspace(sources: [
                .init(id: "schema", path: "schema.firm", content: #"schema actor { field { name = "name" type = "string" required = true } }"#, readOnly: true),
                .init(id: "alice", path: "alice.firm", content: #"actor alice { name = "Alice" }"#, readOnly: false),
            ])
            let key = reject ? "wrong-scope" : Knowledge.snapshotScopeKey(agentID: scope.agentId, spaceID: scope.spaceId)
            reject = false
            return .knowledge(snapshot: .init(workspace: workspace, metadata: [], scope: key, accessRevision: "1"))
        case .embedding: return .embedding(vector: [])
        case .validateKnowledge: return .knowledgeValidated(valid: true)
        default: throw SDK.Failure.Host(message: "Unexpected read")
        }
    }
}

@Suite("Standard turn preparation")
struct TurnPreparationTests {
    @Test func preparedHistoryRunsThroughToolContinuation() async throws {
        let composer = try SDK.Composer(full: [.language, .activeSkills, .relatedKnowledge], small: [.relatedKnowledge])
        let identity = Agent.Identity(name: "Ada", emoji: "", identity: "", soul: "", user: "")
        let user = EiginSDK.Experimental.Conversation.Message(sourceIndex: nil, role: "user", content: "tell me about alice", name: nil, toolCallId: nil, toolCalls: nil, attachments: nil, providerMetadata: nil, reasoningHistory: nil, isCompactionSummary: false, compactionRetainedMessageCount: nil)
        for model in ["gemma-4-e2b", "gpt-4.1"] {
            let small = model == "gemma-4-e2b"
            let offered = ["lookup", "web_search", "denied", "send_mail"]
            let catalog = Agent.ToolCatalog(candidates: offered.map { .init(name: $0, keys: [], permitted: $0 != "denied", integration: $0 == "send_mail" ? "mail" : nil) }, activeKeys: [], claimedKeys: [], activeIntegrations: ["mail"])
            let host = ScopedHost()
            var facts = hintTurn(knowledge: true)
            facts.conversation.scope.spaceId = "space"
            facts.agent.skills = .init(flow: nil, catalog: [], activeIds: [], connectedCapabilities: [], declinedCapabilities: [], capabilityProviders: [], unavailableActive: [.init(name: "Mail", reason: "disconnected")])
            await host.rejectNextScope()
            do {
                let stale = Agent.ToolCatalog(candidates: [.init(name: "stale", keys: [], permitted: true, integration: nil)], activeKeys: [], claimedKeys: [], activeIntegrations: [])
                _ = try await Agent.prepare(model: model, identity: identity, history: [user], facts: facts, catalog: stale, composer: composer, host: host)
                Issue.record("Unauthorized scope returned dispatchable inputs")
            } catch SDK.Failure.AccessChanged {}
            let result = try await Agent.prepare(model: model, identity: identity, history: [user], facts: facts, catalog: catalog, composer: composer, host: host)
            let prepared = result.messages
            let names = result.tools.map { offered[Int($0)] }
            #expect(names == (small ? ["web_search"] : ["lookup", "web_search"]))
            #expect(prepared.count == 2)
            #expect(prepared[0].message.content?.contains("Ada") == true)
            #expect(prepared[1].message.content?.contains("Danish") == !small)
            #expect(prepared[1].message.content?.contains("Alice") == true)
            #expect(prepared[1].message.content?.contains("Mail is currently unavailable") == !small)
            var input = turnInput()
            input.model = model
            input.messages = prepared.map(\.message)
            input.tools = names.map { .init(name: $0, description: "", parametersJson: "{}") }
            let turn = makeTurn(input: input, router: .withCatalog(), services: .init(prepare: { context, _ in
                let messages = Agent.requestMessages(context)
                typealias Context = EiginSDK.Experimental.Context
                let policy = Context.pagingPolicy(model: context.model)
                #expect((policy.maximumTokens < 16000) == small)
                let page = try Context.pageRequest(messages: messages.map { .init(role: $0.message.role, content: $0.message.content) }, identities: messages.indices.map(String.init), state: .init(excluded: [], masked: [], hinted: [], hasPaged: false), policy: policy, toolTokens: 100)
                #expect(page.messages.count == messages.count && !page.changed)
                let first = context.output.isEmpty
                #expect(messages.map(\.message.role) == (first ? ["system", "user"] : ["system", "user", "assistant", "tool"]))
                #expect(messages[1].message.content == prepared[1].message.content)
                #expect(context.model == (small || first ? model : "gpt-5.4-mini"))
                if !first {
                    #expect(context.tools?.map(\.name) == ["refreshed"])
                    if !small { #expect(policy.maximumTokens < Context.pagingPolicy(model: model).maximumTokens) }
                }
                if first, !small { return replacingRequest(model: model, tool: names[0]) }
                return turnRequest(first ? [.toolCall(call: .init(id: "a", kind: "function", name: names[0], arguments: "{}")), .finished(reason: .toolCalls)] : [.contentDelta(text: "done"), .finished(reason: .stop)])
            }, notify: { _ in }, execute: { call in .init(toolCallId: call.id, content: "ok", isError: false) }, refreshTools: { [.init(name: "refreshed", description: "", parametersJson: "{}")] }, classifyFailure: { _ in .terminal }))
            #expect(try await turn.run().last?.message.content == "done")
            #expect(await host.reads == 2)
        }
    }

    @Test func refreshTierAndDiscoveryInstructionsFollowPreparedInputs() async throws {
        let composer = try SDK.Composer(full: [.availableSkills], small: [])
        let identity = Agent.Identity(name: "Ada", emoji: "", identity: "", soul: "", user: "")
        for mode: SDK.Mode in [.liveCall, .text] {
            for model in ["gemma-4-e2b", "gpt-4.1"] {
                for permitted in [true, false] {
                    var facts = hintTurn()
                    facts.conversation.interaction.mode = mode
                    facts.agent.skills = .init(flow: nil, catalog: [.init(id: "notes", name: "Notes", instruction: "", summary: "Keep notes", alwaysActive: false, requiredCapabilities: [], connectionPresetName: nil)], activeIds: [], connectedCapabilities: [], declinedCapabilities: [], capabilityProviders: [], unavailableActive: [])
                    let catalog = Agent.ToolCatalog(candidates: ["search_skills", "activate_skill"].map { .init(name: $0, keys: [], permitted: $0 == "activate_skill" || permitted, integration: nil) }, activeKeys: [], claimedKeys: [], activeIntegrations: [])
                    let result = try await Agent.prepare(model: model, identity: identity, history: [], facts: facts, catalog: catalog, composer: composer, host: DiscoveryHost())
                    #expect(result.compactToolRefresh == (model == "gemma-4-e2b" && mode == .text))
                    let hint = result.messages.first { $0.message.role == "user" }?.message.content ?? ""
                    #expect(hint.contains("`search_skills`") == (permitted && model == "gpt-4.1"))
                }
            }
        }
    }

    @Test func cancelledAcquisitionDoesNotConsumeFirstTurnHint() async throws {
        let composer = try SDK.Composer(full: [.interactionMode, .relatedKnowledge], small: [])
        let identity = Agent.Identity(name: "Ada", emoji: "", identity: "", soul: "", user: "")
        let user = EiginSDK.Experimental.Conversation.Message(sourceIndex: nil, role: "user", content: "tell me about alice", name: nil, toolCallId: nil, toolCalls: nil, attachments: nil, providerMetadata: nil, reasoningHistory: nil, isCompactionSummary: false, compactionRetainedMessageCount: nil)
        let catalog = Agent.ToolCatalog(candidates: [], activeKeys: [], claimedKeys: [], activeIntegrations: [])
        let host = SuspendedHintProvider()
        let attempt = Task { try await Agent.prepare(model: "model", identity: identity, history: [user], facts: hintTurn(knowledge: true), catalog: catalog, composer: composer, host: host) }
        for _ in 0 ..< 1000 {
            if await host.started { break }
            try await Task.sleep(for: .milliseconds(1))
        }
        #expect(await host.started)
        attempt.cancel()
        do { _ = try await attempt.value; Issue.record("Cancelled preparation succeeded") }
        catch SDK.Failure.Cancelled {} catch is CancellationError {}
        let retry = try await Agent.prepare(model: "model", identity: identity, history: [], facts: hintTurn(), catalog: catalog, composer: composer, host: host)
        #expect(retry.messages.last?.message.content?.contains("You may use formatting") == true)
    }
}

private func replacingRequest(model: String, tool: String) -> Agent.PreparedRequest {
    typealias Inference = EiginSDK.Experimental.Inference
    let route = EiginSDK.Experimental.Routing.Request(providerId: "provider", currentModel: model, automatic: true, conversationId: nil, messageNeedsReasoning: false, context: .chat, language: .unknown, turnId: "turn", interactionId: nil, requirements: .init(needsTools: true, needsVision: false, promptTokens: 100), inventory: .init(providerId: "provider", baseUrl: "https://provider.test/v1", available: [model, "gpt-5.4-mini"], enabled: [], models: []))
    return .init(providerID: "provider", local: false, routing: route, services: .init(validate: { _ in }, open: { candidate, _ in
        if candidate == model { throw Inference.RequestFailure.Classified(error: .Http(status: 404, body: "model_not_found"), failure: .modelNotFound) }
        let events = TurnEvents([.toolCall(call: .init(id: "a", kind: "function", name: tool, arguments: "{}")), .finished(reason: .toolCalls)])
        return .init(next: { await events.next() }, cancel: {})
    }, refreshCatalog: { _ in route.inventory }, refreshHealth: { _ in [] }))
}

private struct DiscoveryHost: SDK.Host {
    func read(scope _: SDK.Scope, request _: SDK.DataRequest) async throws -> SDK.DataResult {
        .skills(result: .unavailable)
    }
}
