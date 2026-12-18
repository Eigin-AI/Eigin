import EiginSDK
import Foundation
import Testing

@Test(arguments: [false, true])
func registeredSearchReturnsRelayBytesWithoutNativeDispatch(compact: Bool) async throws {
    let configuration = URLSessionConfiguration.ephemeral
    configuration.protocolClasses = [SearchRelayProtocol.self]
    let session = URLSession(configuration: configuration)
    defer { session.invalidateAndCancel() }
    let search = try FixtureAgent.searchTool(
        baseURL: #require(URL(string: "https://relay.test")), apiKey: "fixture", region: "DK", compact: compact, session: session
    )
    let registration = FixtureAgent.Registration(
        binding: search,
        capabilities: [.init(key: "web_search", defaultPermission: .always, userConfigurable: true, discovered: false)],
        interactive: false
    )
    let registry = try FixtureAgent.Registry(
        tools: [registration], grants: .init(builtIn: [:], discovered: [:], chat: [], canPrompt: false, scope: .chat)
    )
    let input = FixtureAgent.ChatInput(messages: [], tools: registry, model: "model", initialInstruction: nil,
                                       allowInterruptionRecovery: true, propagateStreamCancellation: true)
    let call = FixtureInference.ToolCall(id: "search", kind: "function", name: "web_search",
                                         arguments: #"{"query":" café & tea ","focus":"recipes"}"#)
    let expected = compact
        ? #"{"result":{"content":"Læs mere: https:\/\/example.org","query":" café & tea "},"warnings":["Content truncated to 1500 characters."]}"#
        : #"{"result":{"content":"Læs mere: https:\/\/example.org\n\n\#(SearchRelayProtocol.details)","query":" café & tea "}}"#
    let host = TurnHostFixture(prepare: { context, _ in
        if context.output.isEmpty {
            #expect(context.tools?.map(\.name) == ["web_search"])
            return turnRequest([.toolCall(call: call), .finished(reason: .toolCalls)])
        }
        let result = try #require(context.output.last?.message)
        #expect(result.role == "tool")
        #expect(result.content?.utf8.elementsEqual(expected.utf8) == true)
        return turnRequest([.contentDelta(text: "answer"), .finished(reason: .stop)])
    }, execute: { call in
        Issue.record("SDK search reached the native executor")
        return .init(toolCallId: call.id, content: "", isError: true)
    }, refreshTools: { nil }, classifyFailure: { _ in .terminal })
    let output = try await makeTurn(input: input, router: .init(), services: host).run()
    #expect(output.map(\.message.role) == ["assistant", "tool", "assistant"])
    #expect(output.last?.message.content == "answer")
}

private final class SearchRelayProtocol: URLProtocol, @unchecked Sendable {
    static let details = String(repeating: "ø", count: 1600)

    override class func canInit(with _: URLRequest) -> Bool {
        true
    }

    override class func canonicalRequest(for request: URLRequest) -> URLRequest {
        request
    }

    override func startLoading() {
        #expect(request.httpMethod == "GET")
        #expect(request.url?.absoluteString == "https://relay.test/v1/search?q=+caf%C3%A9+%26+tea+&region=DK&focus=recipes")
        #expect(request.value(forHTTPHeaderField: "X-Eigin-Key") == "fixture")
        let response = HTTPURLResponse(url: request.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
        client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: Data("Læs mere: https://example.org\n\n\(Self.details)".utf8))
        client?.urlProtocolDidFinishLoading(self)
    }

    override func stopLoading() {}
}
