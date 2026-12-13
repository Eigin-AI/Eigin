import EiginSDKBindings
import Foundation

public extension EiginSDK.Experimental {
    /// Relay services independent of the inference provider.
    enum Relay {}
}

public extension EiginSDK.Experimental.Relay {
    typealias ModelStatusResponse = RelayModelStatusResponse
    typealias ModelStatus = RelayModelStatus
    typealias ObservationSummary = RelayObservationSummary
    typealias AssetFile = RelayAssetFile
    typealias AssetManifest = RelayAssetManifest
    typealias WalletStatus = RelayWalletStatus
    typealias CreditProduct = RelayCreditProduct
    typealias BalanceResponse = RelayBalanceResponse
    typealias RedeemResponse = RelayRedeemResponse
    typealias CreditCheck = RelayCreditCheck
    typealias CreditProofType = RelayCreditProofType

    /// Client for Relay search, health, wallet, and asset operations.
    final class Client: Sendable {
        private let client: RelayApiClient
        private let transport: URLSessionHTTPTransport

        public init(baseURL: URL, apiKey: String, session: URLSession = .shared, timeout: TimeInterval = 30) throws {
            do { client = try RelayApiClient(baseUrl: baseURL.absoluteString, apiKey: apiKey) }
            catch let failure as RelayApiError { throw ClientError(failure) }
            transport = URLSessionHTTPTransport(session: session, timeout: timeout)
        }

        private func perform<T: Sendable>(_ work: (HttpOperation) async throws -> T) async throws -> T {
            let operation = HttpOperation(transport: transport)
            return try await withCancellation(cancel: { operation.cancel() }, mapError: { error in
                if let failure = error as? RelayApiError { return ClientError(failure) }
                return error
            }) { try await work(operation) }
        }

        /// Read shared model health observations.
        public func modelStatus() async throws -> ModelStatusResponse {
            try await perform { try await client.modelStatus(operation: $0) }
        }

        /// Get raw search results with optional regional and site filters.
        public func search(query: String, region: String? = nil, focus: String? = nil) async throws -> String {
            let request = RelaySearchQuery(query: query, region: region, focus: focus)
            return try await perform { try await client.search(operation: $0, query: request) }
        }

        /// List credit products before a wallet exists.
        public func products() async throws -> [CreditProduct] {
            try await perform { try await client.products(operation: $0) }
        }

        /// Exchange an entitlement proof for a wallet.
        public func redeem(type: CreditProofType, proof: String) async throws -> RedeemResponse {
            try await perform { try await client.redeem(operation: $0, kind: type, proof: proof) }
        }

        /// Check an entitlement or recover its existing wallet without issuing credits.
        public func checkCredits(type: CreditProofType, proof: String) async throws -> CreditCheck {
            try await perform { try await client.checkCredits(operation: $0, kind: type, proof: proof) }
        }

        /// Read the balance of a single wallet.
        public func balance(token: String) async throws -> BalanceResponse {
            try await perform { try await client.balance(operation: $0, token: token) }
        }

        /// Fetch the versioned download manifest for a model asset.
        public func asset(id: String) async throws -> AssetManifest {
            try await perform { try await client.asset(operation: $0, id: id) }
        }
    }
}
