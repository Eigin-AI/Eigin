import EiginSDKBindings
import Foundation

public extension EiginSDK {
    /// Stable platform adapters shared by provider requests and login changes.
    struct Host: Sendable {
        public typealias Services = ProviderSessionServices
        public typealias Clock = HostClock

        let services: Services

        public init(service: String, secrets: any Secrets, clock: any Clock, session: URLSession = .shared) {
            services = Services(service: service, transport: URLSessionHTTPTransport(session: session), secrets: secrets, clock: clock)
        }
    }

    /// Initializes a host-scoped SDK handle without installing process globals.
    static func initialize(host: Host) async throws -> Host.Services {
        try await initialize()
        return host.services
    }
}
