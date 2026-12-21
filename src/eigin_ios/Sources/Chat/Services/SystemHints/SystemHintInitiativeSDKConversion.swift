import EiginSDK
import Foundation

/// Converts native occurrence records and their linked output messages.
@MainActor
enum SystemHintInitiativeSDKConversion {
    typealias SDK = EiginSDK.Experimental.SystemHints

    static func occurrence(
        _ occurrence: InitiativeOccurrence,
        input: SystemHintInput,
        messages: [Message]
    ) -> SDK.Occurrence {
        let outputIDs = Set(occurrence.outputMessageIDs)
        return .init(
            id: occurrence.id,
            chatId: occurrence.chatID.uuidString,
            agentId: input.agentID.uuidString,
            spaceId: input.spaceID?.uuidString,
            startedAt: occurrence.startedAt?.timeIntervalSince1970,
            completed: occurrence.completedAt != nil,
            intentIds: occurrence.intentIDs.map(\.uuidString),
            outputMessageIds: occurrence.outputMessageIDs.map(\.uuidString),
            messages: messages.filter { !$0.isCompactionSummary && outputIDs.contains($0.id) }
                .map { .init(
                    id: $0.id.uuidString,
                    role: SDK.messageRole($0.role),
                    content: $0.content,
                    at: $0.timestamp.timeIntervalSince1970
                ) }
        )
    }
}
