import EiginSDK
import Foundation

/// Client for the Eigin Relay HTTP API.
protocol RelayClient: Sendable {
    /// Shared model observations; requires only the relay key.
    func modelStatus() async throws -> RelayModelStatusResponse
    /// Proxied web search.
    /// - Parameters:
    ///   - region: ISO 3166-1 alpha-2 region code used to boost regionally relevant results.
    ///   - focus: A named site focus (e.g. "recipes"), mapped server-side to a curated domain list.
    func search(query: String, region: String?, focus: String?) async throws -> String
    /// Available credit products and the credits each grants. Fetched before any wallet exists.
    func products() async throws -> [CreditProduct]
    /// Redeem an entitlement proof, minting or restoring a credit token.
    func redeem(type: SDKRelay.CreditProofType, proof: String) async throws -> RedeemResponse
    /// Read-only starter entitlement check and recovery.
    func checkStarter(proof: String) async throws -> SDKRelay.CreditCheck
    /// Current balance for a credit token.
    func balance(token: String) async throws -> BalanceResponse
    /// Manifest for a mirrored model asset: pinned version, file list with
    /// checksums, and short-lived presigned download URLs.
    func asset(id: String) async throws -> AssetManifest
}

/// Relay configuration read from the bundle's Info.plist (populated per build target).
enum RelayConfiguration {
    static var baseURL: URL? {
        (Bundle.main.infoDictionary?["EiginRelayURL"] as? String).flatMap(URL.init(string:))
    }

    static var apiKey: String? {
        Bundle.main.infoDictionary?["EiginRelayKey"] as? String
    }
}

typealias SDKRelay = EiginSDK.Experimental.Relay
typealias RelayModelStatusResponse = SDKRelay.ModelStatusResponse
typealias RelayObservationSummary = SDKRelay.ObservationSummary
typealias RelayClientError = SDKRelay.ClientError
typealias AssetManifest = SDKRelay.AssetManifest
typealias CreditProduct = SDKRelay.CreditProduct
typealias BalanceResponse = SDKRelay.BalanceResponse
typealias RedeemResponse = SDKRelay.RedeemResponse

/// Supplies app configuration and the shorter model-health deadline to the SDK.
struct DefaultRelayClient: RelayClient {
    var baseURL: URL? = RelayConfiguration.baseURL
    var apiKey: String? = RelayConfiguration.apiKey
    var session: URLSession = .shared

    private func client(timeout: TimeInterval = 30) throws -> SDKRelay.Client {
        guard let baseURL, let apiKey else { throw RelayClientError.notConfigured }
        return try SDKRelay.Client(
            baseURL: baseURL,
            apiKey: apiKey,
            session: session,
            timeout: timeout
        )
    }

    func modelStatus() async throws -> RelayModelStatusResponse {
        try await client(timeout: 5).modelStatus()
    }

    func search(query: String, region: String?, focus: String?) async throws -> String {
        try await client().search(query: query, region: region, focus: focus)
    }

    func products() async throws -> [CreditProduct] {
        try await client().products()
    }

    func redeem(type: SDKRelay.CreditProofType, proof: String) async throws -> RedeemResponse {
        try await client().redeem(type: type, proof: proof)
    }

    func checkStarter(proof: String) async throws -> SDKRelay.CreditCheck {
        try await client(timeout: 10).checkCredits(type: .appleAppTransaction, proof: proof)
    }

    func balance(token: String) async throws -> BalanceResponse {
        try await client(timeout: 10).balance(token: token)
    }

    func asset(id: String) async throws -> AssetManifest {
        try await client().asset(id: id)
    }
}
