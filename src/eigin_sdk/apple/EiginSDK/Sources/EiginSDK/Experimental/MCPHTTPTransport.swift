import EiginSDKBindings
import Foundation

/// Authorizes each MCP request only for the configured endpoint, without following redirects.
final class MCPHTTPTransport: HttpTransport {
    private let http: URLSessionHTTPTransport
    private let endpoint: URL
    private let bearerToken: (@Sendable () async throws -> String)?

    init(session: URLSession, endpoint: URL, bearerToken: (@Sendable () async throws -> String)?) {
        http = URLSessionHTTPTransport(session: session)
        self.endpoint = endpoint
        self.bearerToken = bearerToken
    }

    func startRequest(id: UInt64, request: HttpRequest, completion: HttpResponseHeadCallback) {
        guard URL(string: request.url) == endpoint else {
            completion.fail(reason: "Invalid HTTP URL")
            return
        }
        http.startRequest(id: id, request: request, completion: completion, pinned: true, additionalHeaders: authorization)
    }

    private var authorization: URLSessionHTTPTransport.AdditionalHeaders? {
        guard let bearerToken else { return nil }
        return { () async throws(HttpTransportError) -> [String: String] in
            do {
                let token = try await bearerToken()
                return ["Authorization": "Bearer " + token]
            } catch {
                throw .CredentialsUnavailable
            }
        }
    }

    func read(id: UInt64, completion: HttpBodyChunkCallback) {
        http.read(id: id, completion: completion)
    }

    func close(id: UInt64) {
        http.close(id: id)
    }
}
