import EiginSDK

/// Maps stored permissions and prompt responses to SDK values.
enum ToolRunnerSDKConversion {
    typealias SDK = EiginSDK.Experimental.Agent

    static func permission(_ level: ToolPermissionLevel) -> SDK.Permission {
        switch level {
        case .always: .always
        case .ask: .ask
        case .never: .never
        }
    }

    static func grant(_ response: PermissionResponse) -> SDK.Grant? {
        switch response {
        case .allowOnce: .once
        case .allowForChat: .forChat
        case .deny: .deny
        case .unavailable: nil
        }
    }
}
