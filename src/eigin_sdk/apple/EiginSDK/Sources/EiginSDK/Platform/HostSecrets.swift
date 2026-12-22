import EiginSDKBindings
import Foundation

public extension EiginSDK.Host {
    typealias Secrets = SecretStore
    typealias StorageFailure = SecretError
    typealias Namespace = SecretNamespace
    typealias Field = ProviderField

    /// Existing protected storage account for a provider, server or integration.
    static func account(_ service: String, _ namespace: Namespace, _ id: UUID, _ suffix: String?) -> String {
        secretAccount(service: service, namespace: namespace, id: id.uuidString, suffix: suffix)
    }

    /// The SDK's canonical suffix for a provider login field.
    static func suffix(_ field: Field) -> String {
        providerFieldSuffix(field: field)
    }

    /// Account containing the host's wallet collection.
    static func wallets(_ service: String) -> String {
        walletAccount(service: service)
    }

    /// Account containing the ChatGPT installation identifier.
    static func chatGPTInstallation(_ service: String) -> String {
        chatGptHostAccount(service: service)
    }
}
