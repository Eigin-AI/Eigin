import EiginSDK

/// Converts managed session failures before applying the endpoint's protocol mapping.
enum ProviderSessionSDKConversion {
    private typealias Failure = EiginSDK.Experimental.Inference.Failure

    static func error(_ error: any Error, baseURL: String) -> any Error {
        if let failure = error as? Failure,
           let credential = credentialError(failure) { return credential }
        if ProviderPreset
            .isChatGPTSubscription(baseURL) { return ResponsesSDKConversion.error(error) }
        if ProviderPreset.isLocal(baseURL) { return LocalInferenceSDKConversion.failure(error) }
        if ProviderPreset.isRelay(baseURL) { return relayError(error) }
        return InferenceSDKConversion.error(error)
    }

    private static func credentialError(_ failure: Failure) -> (any Error)? {
        switch failure {
        case .SecureStorageUnavailable: EiginSDK.Host.StorageFailure.Unavailable
        case .CredentialRefreshUnavailable: EiginSDK.Host.StorageFailure.RefreshUnavailable
        case .CredentialsUnavailable: ChatServiceError.apiKeyNotFound
        default: nil
        }
    }

    private static func relayError(_ error: any Error) -> any Error {
        switch error {
        case Failure.NoCredits: CreditsError.noCreditsRemaining
        case Failure.EiginRelayNotConfigured: RelayClientError.notConfigured
        default: InferenceSDKConversion.error(error)
        }
    }
}
