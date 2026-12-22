import EiginSDK
import Foundation
import Synchronization
import Testing

private typealias SDK = EiginSDK.Experimental.Inference

@Suite("Managed provider sessions")
struct ProviderSessionTests {
    @Test func localRequestUsesPreparedExecutorAndReportsOutput() async throws {
        let events = Mutex<[SDK.Event]>([.contentDelta(text: "reply"), .finished(reason: .stop)])
        let closed = Mutex(false)
        let native = SDK.Local { input, _ in
            #expect(input.model == "selected")
            return .init(next: {
                events.withLock { $0.isEmpty ? nil : $0.removeFirst() }
            }, cancel: { closed.withLock { $0 = true } })
        }
        let input = SDK.Input(model: "", messages: [], tools: nil, reasoningEffort: nil, promptCacheKey: nil, modelFamily: nil, isRelay: false, reasoningOrigin: nil, textOnly: false)
        let provider = native.prepared(input: input)
        let request = try await SDK.Request.start(
            router: EiginSDK.Experimental.Routing.Router.withCatalog(), providerID: "device", model: "selected", local: true, routing: nil,
            services: .init(prepare: { provider }, validate: { _ in })
        )
        let first = try #require(try await request.next())
        #expect(first == .contentDelta(text: "reply"))
        try request.observeOutput(first)
        #expect(try await request.next() == .finished(reason: .stop))
        #expect(try await request.next() == nil)
        #expect(try request.report(.succeeded)?.model == "selected")
        #expect(closed.withLock { $0 })
    }

    @Test func readsExistingAccountsAndKeepsAdaptersIsolated() async throws {
        let id = "550e8400-e29b-41d4-a716-446655440000"
        let adapter = SessionHost()
        let account = "app.provider.550E8400-E29B-41D4-A716-446655440000"
        adapter.write(key: account, value: "existing")
        let first = try await EiginSDK.initialize(host: .init(service: "app", secrets: adapter, clock: adapter))
        let second = try await EiginSDK.initialize(host: .init(service: "app", secrets: SessionHost(), clock: adapter))
        #expect(try await first.token(id: id, kind: .apiKey) == "existing")
        await #expect(throws: EiginSDK.Host.StorageFailure.self) { _ = try await second.token(id: id, kind: .apiKey) }
        try first.disconnect(id: id)
        #expect(adapter.read(key: account) == nil)
    }
}

private final class SessionHost: EiginSDK.Host.Clock, EiginSDK.Host.Secrets {
    private let entries = Mutex<[String: String]>([:])

    func wallTime() -> Double {
        1000
    }

    func read(key: String) -> String? {
        entries.withLock { $0[key] }
    }

    func write(key: String, value: String) {
        entries.withLock { $0[key] = value }
    }

    func remove(key: String) {
        entries.withLock { $0[key] = nil }
    }
}
