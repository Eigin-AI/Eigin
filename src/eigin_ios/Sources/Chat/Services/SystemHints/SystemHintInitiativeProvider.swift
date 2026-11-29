import EiginSDK
import Foundation
import SwiftData

/// Reads scoped initiative records; the SDK selects and renders their context.
@MainActor
enum SystemHintInitiativeProvider {
    typealias SDK = EiginSDK.Experimental.SystemHints

    static func read(
        input: SystemHintInput,
        knowledgeService: any KnowledgeService,
        modelContainer: ModelContainer
    ) async throws -> SDK.Initiative? {
        guard let chatID = input.chatID else { return nil }
        let context = ModelContext(modelContainer)
        guard let occurrence = try context.fetch(FetchDescriptor<InitiativeOccurrence>(
            predicate: #Predicate { $0.chatID == chatID }
        )).first else { return nil }
        let registrationID = occurrence.registrationID
        guard let registration = try context.fetch(FetchDescriptor<InitiativeRegistration>(
            predicate: #Predicate { $0.id == registrationID }
        )).first,
            let delivery = try? JSONDecoder().decode(
                InitiativeDelivery.self,
                from: registration.payload
            ),
            delivery.agentID == input.agentID,
            delivery.spaceID == input.spaceID else { return nil }

        let agentID = input.agentID
        let spaceID = input.spaceID
        let chats = (try? context.fetch(FetchDescriptor<Chat>(
            predicate: #Predicate { $0.agentID == agentID && $0.spaceID == spaceID }
        ))) ?? []
        let chatsByID = Dictionary(
            chats.map { ($0.id, $0) },
            uniquingKeysWith: { first, _ in first }
        )
        let chatIDs = chats.map(\.id)
        let occurrences = try context.fetch(FetchDescriptor<InitiativeOccurrence>(
            predicate: #Predicate { chatIDs.contains($0.chatID) }
        ))
        let history = occurrences.compactMap { record -> SDK.Occurrence? in
            guard let chat = chatsByID[record.chatID] else { return nil }
            return SystemHintInitiativeSDKConversion.occurrence(
                record,
                input: input,
                messages: chat.messages
            )
        }
        let preparations = try? await knowledgeService.authorizedSnapshot(
            spaceID: input.spaceID, agentID: input.agentID, refreshAuthorization: true
        )
        try Task.checkCancellation()
        return .init(
            occurrence: SystemHintInitiativeSDKConversion.occurrence(
                occurrence,
                input: input,
                messages: []
            ),
            deliveryAgentId: delivery.agentID.uuidString,
            deliverySpaceId: delivery.spaceID?.uuidString,
            deliveryValid: (try? InitiativeConversationService.validatedDelivery(
                registrationID: registrationID, context: context
            )) != nil,
            tasks: delivery.members.map { .init(
                intentId: $0.intentID.uuidString,
                instructions: $0.instructions
            ) },
            history: history,
            preparations: preparations
        )
    }
}
