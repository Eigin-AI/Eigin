import EiginSDK
import Foundation

typealias ScriptedSDK = EiginSDK.Experimental.Inference
typealias ScriptedRouting = EiginSDK.Experimental.Routing

extension EiginSDK.Experimental.Inference.RequestServices {
    static func scripted(
        validate: @escaping @Sendable (String) async throws -> Void,
        open: @escaping @Sendable (String, String?) async throws -> ScriptedSDK.LocalSession,
        refreshCatalog: @escaping @Sendable (String) async -> ScriptedRouting.Inventory? = { _ in nil },
        refreshHealth: @escaping @Sendable (String) async -> [ScriptedRouting.RemoteHealth] = { _ in [] },
        reported: @escaping @Sendable (ScriptedSDK.RequestReport?, ScriptedRouting.Result) -> Void = { _, _ in },
        now: @escaping @Sendable () -> Date = { Date() }
    ) -> Self {
        let native = ScriptedSDK.Local { input, _ in
            try await open(input.model, input.reasoningEffort)
        }
        let input = ScriptedSDK.Input(model: "", messages: [], tools: nil, reasoningEffort: nil, promptCacheKey: nil, modelFamily: nil, isRelay: false, reasoningOrigin: nil, textOnly: false)
        let provider = native.prepared(input: input)
        return .init(prepare: { provider }, validate: validate, refreshCatalog: refreshCatalog, refreshHealth: refreshHealth, reported: reported, now: now)
    }
}
