import EiginSDKBindings

public extension EiginSDK.Experimental.Agent {
    typealias FieldFormat = ToolFieldFormat
    typealias ScreeningField = ToolScreeningField
    typealias ResultPolicy = ToolResultPolicy
    typealias PartOrigin = ToolPartOrigin

    /// The policy belongs to this execution and stays outside its transcript result.
    struct RegisteredResult: Sendable {
        public let result: EiginSDK.Experimental.Inference.LocalToolResult
        public let screeningPolicy: ResultPolicy?

        public init(result: EiginSDK.Experimental.Inference.LocalToolResult, screeningPolicy: ResultPolicy? = nil) {
            self.result = result
            self.screeningPolicy = screeningPolicy
        }
    }
}

public extension EiginSDK.Experimental.Agent {
    typealias ScreeningPart = ToolScreeningPart

    /// Identifies a relay operation as the source of a screening part.
    static func relaySource(operation: String) -> String {
        relayScreeningSource(operation: operation)
    }

    /// Prepare a completed result using the SDK’s Rust screening contract.
    static func prepareScreening(_ completed: RegisteredResult, revision: String) -> [ScreeningPart] {
        prepareToolScreening(revision: revision, result: completed.result, policy: completed.screeningPolicy)
    }
}
