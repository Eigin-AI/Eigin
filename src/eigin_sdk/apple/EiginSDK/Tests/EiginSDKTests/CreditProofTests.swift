import EiginSDK
import Foundation
import Testing

private typealias ProofType = EiginSDK.Experimental.Relay.CreditProofType

@Test(arguments: [(ProofType, String)]([
    (.appleIap, "apple_iap"),
    (.appleAppTransaction, "apple_app_transaction"),
    (.grant, "grant"),
]))
private func typedCreditProofsPreserveCheckAndRedeemWireValues(type: ProofType, wire: String) async throws {
    let configuration = URLSessionConfiguration.ephemeral
    configuration.protocolClasses = [CreditProofProtocol.self]
    let session = URLSession(configuration: configuration)
    defer { session.invalidateAndCancel() }
    let relay = try EiginSDK.Experimental.Relay.Client(
        baseURL: #require(URL(string: "https://relay.test")), apiKey: "key", session: session
    )
    let check = try await relay.checkCredits(type: type, proof: wire)
    guard case let .available(offer, _) = check else {
        Issue.record("Expected an available offer")
        return
    }
    #expect(offer.credits == 100)
    let wallet = try await relay.redeem(type: type, proof: wire)
    #expect(wallet.credits == 100)
}

private final class CreditProofProtocol: URLProtocol, @unchecked Sendable {
    override class func canInit(with _: URLRequest) -> Bool {
        true
    }

    override class func canonicalRequest(for request: URLRequest) -> URLRequest {
        request
    }

    override func startLoading() {
        do {
            let data = try Self.body(request)
            let payload = try #require(JSONSerialization.jsonObject(with: data) as? [String: String])
            #expect(Set(payload.keys) == Set(["type", "proof"]))
            #expect(payload["type"] == payload["proof"])
            #expect(request.httpMethod == "POST")
            let url = try #require(request.url)
            let endpoint = url.path
            #expect(["/v1/credits/check", "/v1/credits/redeem"].contains(endpoint))
            let body = endpoint.hasSuffix("/check")
                ? #"{"state":"available","available":{"credits":100,"validity_seconds":null},"server_time":"2027-01-01T10:00:00Z"}"#
                : #"{"token":"wallet","credits":100,"status":"active"}"#
            let response = try #require(HTTPURLResponse(url: url, statusCode: 200, httpVersion: nil, headerFields: nil))
            client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
            client?.urlProtocol(self, didLoad: Data(body.utf8))
            client?.urlProtocolDidFinishLoading(self)
        } catch {
            client?.urlProtocol(self, didFailWithError: error)
        }
    }

    private static func body(_ request: URLRequest) throws -> Data {
        if let body = request.httpBody { return body }
        let stream = try #require(request.httpBodyStream)
        stream.open()
        defer { stream.close() }
        var data = Data()
        var buffer = [UInt8](repeating: 0, count: 1024)
        while true {
            let count = stream.read(&buffer, maxLength: buffer.count)
            if count == 0 { return data }
            guard count > 0 else { throw URLError(.cannotDecodeRawData) }
            data.append(contentsOf: buffer.prefix(count))
        }
    }

    override func stopLoading() {}
}
