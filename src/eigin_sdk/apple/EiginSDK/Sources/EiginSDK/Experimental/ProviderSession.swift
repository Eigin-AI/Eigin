import EiginSDKBindings

public extension EiginSDK.Host {
    typealias Login = ProviderLogin
    typealias Credential = CredentialKind
}

public extension EiginSDK.Experimental.Inference {
    typealias Prepared = PreparedProvider
    typealias Endpoint = CloudEndpoint

    /// Opens a direct request with cancellation during both connection and reads.
    static func direct(_ provider: Prepared, model: String, effort: RequestEffort?, mapError: @escaping @Sendable (any Error) -> any Error) async throws -> RequestSession {
        let operation = ProviderSessionOperation()
        let stream = try await withCancellation(cancel: { operation.cancel() }, mapError: mapError) {
            try await operation.open(provider: provider, model: model, effort: effort)
        }
        return RequestSession(next: {
            try await withCancellation(cancel: { stream.cancel() }, mapError: mapError) {
                try await stream.next()
            }
        }, cancel: { stream.cancel() })
    }
}
