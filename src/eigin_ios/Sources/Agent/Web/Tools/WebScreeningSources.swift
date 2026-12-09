import EiginSDK
import Foundation

/// Trusted source references derived from host configuration and validated call arguments.
enum WebScreeningSources {
    enum RelayOperation: String { case search }

    static func relay(_ operation: RelayOperation) -> [String] {
        [EiginSDK.Experimental.Agent.relaySource(operation: operation.rawValue)]
    }

    static func validatedRequestedURL(_ call: ToolCall) -> [String] {
        guard let value = ToolHelpers.parseArguments(call.function.arguments)?["url"] as? String,
              let url = URL(string: value),
              let scheme = url.scheme?.lowercased(),
              ["https", "http"].contains(scheme),
              let host = url.host, !host.isEmpty
        else { return [] }
        return [value]
    }
}
