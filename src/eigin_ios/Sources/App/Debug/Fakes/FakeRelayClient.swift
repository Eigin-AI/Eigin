#if DEBUG || EIGIN_DEV
import Foundation

/// Programmable `RelayClient` for tests. Each handler defaults to throwing `.notConfigured`.
final class FakeRelayClient: RelayClient, @unchecked Sendable {
    var modelStatusHandler: @Sendable () async throws -> RelayModelStatusResponse = {
        throw RelayClientError.notConfigured
    }

    func modelStatus() async throws -> RelayModelStatusResponse {
        try await modelStatusHandler()
    }

    var searchHandler: @Sendable (String, String?, String?) async throws -> String = { _, _, _ in
        throw RelayClientError.notConfigured
    }

    var productsHandler: @Sendable () async throws -> [CreditProduct] = {
        throw RelayClientError.notConfigured
    }

    var redeemHandler: @Sendable (SDKRelay.CreditProofType, String) async throws
        -> RedeemResponse = { _, _ in
            throw RelayClientError.notConfigured
        }

    var checkStarterHandler: @Sendable (String) async throws -> SDKRelay.CreditCheck = { _ in
        throw RelayClientError.notConfigured
    }

    func checkStarter(proof: String) async throws -> SDKRelay.CreditCheck {
        try await checkStarterHandler(proof)
    }

    var balanceHandler: @Sendable (String) async throws -> BalanceResponse = { _ in
        throw RelayClientError.notConfigured
    }

    var assetHandler: @Sendable (String) async throws -> AssetManifest = { _ in
        throw RelayClientError.notConfigured
    }

    func search(query: String, region: String?, focus: String?) async throws -> String {
        try await searchHandler(query, region, focus)
    }

    func products() async throws -> [CreditProduct] {
        try await productsHandler()
    }

    func redeem(type: SDKRelay.CreditProofType, proof: String) async throws -> RedeemResponse {
        try await redeemHandler(type, proof)
    }

    func balance(token: String) async throws -> BalanceResponse {
        try await balanceHandler(token)
    }

    func asset(id: String) async throws -> AssetManifest {
        try await assetHandler(id)
    }
}
#endif
