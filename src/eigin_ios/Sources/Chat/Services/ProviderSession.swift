import EiginSDK
import Factory
import Foundation

/// Host inputs shared by a primary candidate, hedge and any replacement.
struct ProviderSessionInput: Sendable {
    let baseURL: String
    let providerID: UUID
    let messages: [ChatMessage]
    let tools: [ToolDefinition]?
    let cacheKey: String?
    let inlineToolRunner: InlineToolRunner?
    let textOnly: Bool
}

extension DefaultChatService {
    typealias SDK = EiginSDK.Experimental.Inference

    func authorize(baseURL: String, providerID: UUID, model: String) async throws {
        guard !consentStore.needsConsent(baseURL: baseURL) else { throw AIConsentError.notAllowed }
        if ProviderPreset.isRelay(baseURL) {
            try await ModelProfile.validate(providerID: providerID, model: model)
        }
    }

    func providerPreparation(
        _ request: ProviderSessionInput,
        profile _: ModelProfile?,
        errors: RequestHostErrors
    ) -> SDK.PrepareProvider {
        let baseURL = request.baseURL
        errors.mapProviderErrors { ProviderSessionSDKConversion.error($0, baseURL: baseURL) }
        let prepared = RequestProviderInput()
        return {
            do { return try await prepared.value { try await prepareProvider(request) }}
            catch { throw errors.encode(error) }
        }
    }

    private func prepareProvider(_ request: ProviderSessionInput) async throws -> SDK.Prepared {
        let baseURL = request.baseURL
        if ProviderPreset.isLocal(baseURL) {
            let input = try LocalInferenceSDKConversion.input(
                messages: request.messages,
                model: "",
                tools: request.tools
            )
            return LocalClient().inference.prepared(
                input: input,
                executeTool: LocalClient.toolExecutor(request.inlineToolRunner)
            )
        }
        let services = try await sessions.value
        let relay = ProviderPreset.isRelay(baseURL)
        let input = try InferenceSDKConversion.input(
            messages: request.messages,
            model: "",
            tools: request.tools,
            cacheKey: request.cacheKey,
            reasoningEffort: nil,
            textOnly: request.textOnly,
            baseURL: baseURL,
            providerID: request.providerID,
            isRelay: relay
        )
        if relay {
            guard let url = RelayConfiguration.baseURL, let key = RelayConfiguration.apiKey,
                  !key.isEmpty else { throw RelayClientError.notConfigured }
            let wallets = EiginRelayWalletAdapter(manager: Container.shared.creditWalletManager())
            return try .relay(
                services: services,
                config: .init(baseUrl: url.absoluteString, relayKey: key),
                wallets: wallets,
                input: input
            )
        }
        return .cloud(
            services: services,
            providerId: request.providerID.uuidString,
            endpoint: Self.endpoint(baseURL),
            input: input
        )
    }

    private static func endpoint(_ url: String) -> SDK.Endpoint {
        if ProviderPreset.isAnthropic(url) { return .anthropic(baseUrl: url) }
        if ProviderPreset.isChatGPTSubscription(url) { return .chatGpt }
        if ProviderPreset.isInfercomSignIn(url) { return .infercom }
        return .openAiCompatible(baseUrl: url)
    }

    func open(
        _ request: ProviderSessionInput,
        model: String,
        reasoningEffort: ReasoningEffort?
    ) async throws -> SDK.RequestSession {
        try await authorize(baseURL: request.baseURL, providerID: request.providerID, model: model)
        let provider = try await prepareProvider(request)
        return try await SDK.direct(provider, model: model, effort: reasoningEffort?.sdk) { error in
            ProviderSessionSDKConversion.error(error, baseURL: request.baseURL)
        }
    }
}

/// Attachment decoding and request conversion are shared by all candidates.
private actor RequestProviderInput {
    typealias Prepared = EiginSDK.Experimental.Inference.Prepared
    private var task: Task<Prepared, Error>?

    func value(_ make: @escaping @Sendable () async throws -> Prepared) async throws -> Prepared {
        if let task { return try await task.value }
        let pending = Task { try await make() }
        task = pending
        return try await pending.value
    }
}
