@testable import Eigin
import Foundation
import SwiftData
import Testing
import UserNotifications

@Suite("Intent initiative agreements")
struct InitiativeServiceTests {
    @MainActor private func fixture(status: UNAuthorizationStatus = .authorized) throws -> Fixture {
        let container = try ModelContainer(
            for: Schema(SchemaV15.models, version: SchemaV15.versionIdentifier),
            configurations: ModelConfiguration(isStoredInMemoryOnly: true)
        )
        let center = FakeInitiativeNotifications()
        let scheduler = InitiativeNotificationScheduler(
            notifications: center,
            authorization: FakeNotificationAuthorization(status: status),
            contentPreparer: FakeCommunicationNotificationPreparer()
        )
        let agent = Agent(name: "Agent", providerID: UUID(), model: "test")
        container.mainContext.insert(agent)
        let intent = Intent(
            agentID: agent.id,
            content: "News",
            schedules: [IntentSchedule(content: "Morning", frequency: .daily, hour: 7, minute: 0)]
        )
        container.mainContext.insert(intent)
        try container.mainContext.save()
        return Fixture(
            container: container,
            center: center,
            service: InitiativeService(modelContainer: container, scheduler: scheduler),
            agent: agent,
            intent: intent
        )
    }

    @Test(arguments: ["set", "update"])
    @MainActor func initiativeToolsUseSharedWarningEnvelope(operation: String) async throws {
        let f = try fixture()
        _ = try await f.apply()
        let other = Intent(
            agentID: f.agent.id,
            content: "Email",
            schedules: [IntentSchedule(
                content: "Email",
                frequency: .daily,
                hour: operation == "set" ? 7 : 8,
                minute: 10
            )]
        )
        f.container.mainContext.insert(other)
        try f.container.mainContext.save()
        let result: ToolResult
        if operation == "set" {
            let tool = SetInitiativesTool(service: f.service, spaceID: nil, canPromptUser: true)
            let call = ToolCall(
                id: "set",
                type: "function",
                function: .init(name: tool.name, arguments: """
                {"changes":[{"intent_id":"\(other.id)","schedule_id":"\(other.schedules[0]
                    .id)","instructions":"Read email","notification":"Email"}]}
                """)
            )
            result = await tool.execute(call, agent: f.agent)
        } else {
            _ = try await f.service.apply(
                [InitiativeChange(
                    intentID: other.id,
                    scheduleID: other.schedules[0].id,
                    instructions: "Read email",
                    body: "Email"
                )],
                agentID: f.agent.id,
                spaceID: nil,
                canPromptUser: true
            )
            let tool = UpdateIntentTool(intentService: DefaultIntentService(
                modelContainer: f.container,
                initiatives: { f.service }
            ))
            let call = ToolCall(
                id: "update",
                type: "function",
                function: .init(name: tool.name, arguments: """
                {"id":"\(other.id)","schedules":[{"id":"\(other.schedules[0]
                    .id)","content":"Email","frequency":"daily","hour":7,"minute":10}]}
                """)
            )
            result = await tool.execute(call, agent: f.agent)
        }
        #expect(!result.isError)
        let envelope = try #require(JSONSerialization
            .jsonObject(with: Data(result.content.utf8)) as? [String: Any])
        let warnings = try #require(envelope["warnings"] as? [String])
        #expect(warnings.count == 1)
        let payload = try #require(envelope["result"] as? [String: Any])
        #expect(payload["spacing_warnings"] == nil)
        let times = try f.service.list(agentID: f.agent.id, spaceID: nil).compactMap { $0["time"] }
        #expect(Set(times) == ["07:00", "07:10"])
    }

    @Test @MainActor func legacyCollisionsSurviveReconciliationAndMetadataEdits() async throws {
        let f = try fixture()
        _ = try await f.apply()
        let other = Intent(
            agentID: f.agent.id,
            content: "Legacy",
            schedules: [IntentSchedule(content: "Legacy", frequency: .daily, hour: 7, minute: 0)]
        )
        let agreement = IntentInitiative(
            intentID: other.id,
            scheduleID: other.schedules[0].id,
            instructions: "Legacy work",
            notificationBody: "Legacy invitation"
        )
        f.container.mainContext.insert(other)
        f.container.mainContext.insert(agreement)
        try f.container.mainContext.save()
        await f.service.reconcile()
        #expect(f.center.requests.count == 2)
        let result = try await f.service.apply(
            [f.change()],
            agentID: f.agent.id,
            spaceID: nil,
            canPromptUser: true
        )
        #expect(result.warnings.isEmpty)
        #expect(f.center.requests.count == 2)
        #expect(try f.service.list(agentID: f.agent.id, spaceID: nil)
            .allSatisfy { $0["time"] == "07:00" })
    }

    @Test @MainActor func conflictingBatchIsNotSaved() async throws {
        let f = try fixture()
        let other = Intent(
            agentID: f.agent.id,
            content: "Other",
            schedules: [IntentSchedule(content: "Other", frequency: .daily, hour: 7, minute: 0)]
        )
        f.container.mainContext.insert(other)
        try f.container.mainContext.save()
        await #expect(throws: NotificationSpacingConflict.self) {
            _ = try await f.service.apply(
                [f.change(), InitiativeChange(
                    intentID: other.id,
                    scheduleID: other.schedules[0].id,
                    instructions: "Other",
                    body: "Other"
                )],
                agentID: f.agent.id,
                spaceID: nil,
                canPromptUser: true
            )
        }
        #expect(try ModelContext(f.container).fetchCount(FetchDescriptor<IntentInitiative>()) == 0)
        #expect(f.center.requests.isEmpty)
    }

    @Test @MainActor func intentScheduleEditCannotBypassCollisionCheck() async throws {
        let f = try fixture()
        _ = try await f.apply()
        let request = AgentInitiativeRequest(agentID: f.agent.id, message: "Existing")
        var calendar = Calendar.current
        calendar.timeZone = .current
        request.dueAt = try #require(calendar.nextDate(
            after: .now,
            matching: DateComponents(hour: 9, minute: 0),
            matchingPolicy: .nextTime
        ))
        f.container.mainContext.insert(request)
        try f.container.mainContext.save()
        var schedule = f.intent.schedules[0]
        schedule.hour = 9
        await #expect(throws: NotificationSpacingConflict.self) {
            try await f.service.updateIntent(
                id: f.intent.id, agentID: f.agent.id, spaceID: nil,
                content: nil,
                tasks: nil,
                events: nil,
                schedules: [schedule]
            )
        }
        let saved = try #require(ModelContext(f.container).fetch(FetchDescriptor<Intent>()).first)
        #expect(saved.schedules[0].hour == 7)
    }

    @Test @MainActor func permissionDenialPersistsInAppAgreementAndTimeChange() async throws {
        let f = try fixture(status: .denied)
        var schedule = try #require(f.intent.schedules.first)
        schedule.hour = 9
        do {
            _ = try await f.service.apply(
                [f.change(schedule: schedule)],
                agentID: f.agent.id,
                spaceID: nil,
                canPromptUser: true
            )
            Issue.record("Expected denied permission")
        } catch {}
        let context = ModelContext(f.container)
        try seedTrackingBeforeLatestDue(context)
        #expect(try context.fetchCount(FetchDescriptor<IntentInitiative>()) == 1)
        #expect(try context.fetch(FetchDescriptor<Intent>()).first?.schedules.first?.hour == 9)
        #expect(f.center.requests.isEmpty)
        try WaitingInitiativeStore.reconcile(
            context: context,
            now: Date.now.addingTimeInterval(86400)
        )
        #expect(try context.fetchCount(FetchDescriptor<WaitingInitiative>()) == 1)
    }

    @Test @MainActor func agreementSurvivesRelaunchAndReschedulesWithoutBackground() async throws {
        let f = try fixture()
        _ = try await f.apply()
        #expect(f.center.requests.count == 1)
        let id = try #require(f.center.requests.first?.identifier)
        f.center.requests = []
        let freshService = InitiativeService(
            modelContainer: f.container,
            scheduler: f.service.scheduler
        )
        await freshService.reconcile()
        #expect(f.center.requests.map(\.identifier) == [id])
        #expect(try f.service.list(agentID: f.agent.id, spaceID: nil)
            .first?["status"] == "scheduled")
    }

    @Test(arguments: [true, false])
    @MainActor func scheduledIntentBlocksMoveWithoutChangingDelivery(opened: Bool) async throws {
        let f = try fixture()
        let context = f.container.mainContext
        let chat = Chat(agentID: f.agent.id)
        let space = Space(agentID: f.agent.id)
        space.isPrivate = true
        context.insert(chat)
        context.insert(space)
        f.intent.chatID = chat.id
        try context.save()
        _ = try await f.apply()
        let registrations = f.center.requests.map(\.identifier)
        try WaitingInitiativeStore.reconcile(
            context: context,
            now: Date.now.addingTimeInterval(90000)
        )
        let invitation = try #require(context.fetch(FetchDescriptor<WaitingInitiative>()).first)
        let id = invitation.id
        let target: Chat
        if opened {
            let openedID = try WaitingInitiativeStore.open(id: id, context: context)
            target = try #require(ChatLookup.find(openedID, in: context))
        } else {
            target = chat
        }
        #expect(throws: ChatMigration.MoveError.self) {
            try ChatMigration.moveChat(
                target,
                toSpaceID: space.id,
                context: context,
                userInitiated: true
            )
        }
        #expect(target.spaceID == nil)
        #expect(f.center.requests.map(\.identifier) == registrations)
        let fresh = ModelContext(f.container)
        let start = try WaitingInitiativeStore.open(id: id, context: fresh)
        #expect(try InitiativeConversationService.claimStart(chatID: start, context: fresh))
    }

    @Test @MainActor func unauthorizedChangesLeaveScheduledIntentUntouched() async throws {
        let f = try fixture()
        let results = try await f.apply()
        let text = try #require(results.first?["id"])
        let agreement = try #require(UUID(uuidString: text))
        let requests = f.center.requests
        #expect(!requests.isEmpty)
        func checkRegistrations() {
            #expect(f.center.requests.map(\.identifier) == requests.map(\.identifier))
            #expect(f.center.requests.map(\.trigger) == requests.map(\.trigger))
            #expect(f.center.requests.map(ObjectIdentifier.init) == requests
                .map(ObjectIdentifier.init))
        }
        let intents = DefaultIntentService(
            modelContainer: f.container,
            onChange: { await f.service.reconcile() }
        )
        let original = f.intent.content
        for (agent, space) in [(UUID(), nil as UUID?), (f.agent.id, UUID())] {
            await #expect(throws: IntentServiceError.self) {
                try await intents.update(
                    id: f.intent.id,
                    agentID: agent,
                    spaceID: space,
                    content: "changed",
                    tasks: nil,
                    events: nil,
                    schedules: nil
                )
            }
            checkRegistrations()
            await #expect(throws: IntentServiceError.self) {
                try await f.service.updateIntent(
                    id: f.intent.id,
                    agentID: agent,
                    spaceID: space,
                    content: "changed",
                    tasks: nil,
                    events: nil,
                    schedules: []
                )
            }
            checkRegistrations()
            await #expect(throws: IntentServiceError.self) {
                try await intents.resolve(id: f.intent.id, agentID: agent, spaceID: space)
            }
            checkRegistrations()
            await #expect(throws: IntentServiceError.self) {
                try await intents.dismiss(id: f.intent.id, agentID: agent, spaceID: space)
            }
            checkRegistrations()
            await #expect(throws: (any Error).self) {
                try await f.service.cancel(id: agreement, agentID: agent, spaceID: space)
            }
            checkRegistrations()
        }
        let stored = try #require(ModelContext(f.container).fetch(FetchDescriptor<Intent>()).first)
        #expect(stored.content == original)
        #expect(stored.intentStatus == .active)
        #expect(!stored.schedules.isEmpty)
    }

    @Test @MainActor func resolveAndCancelRemoveNotifications() async throws {
        let f = try fixture()
        let results = try await f.apply()
        let idText = try #require(results.first?["id"])
        let id = try #require(UUID(uuidString: idText))
        try await f.service.cancel(id: id, agentID: f.agent.id, spaceID: nil)
        #expect(f.center.requests.isEmpty)
        _ = try await f.apply()
        let intents = DefaultIntentService(
            modelContainer: f.container,
            onChange: { await f.service.reconcile() }
        )
        try await intents.resolve(id: f.intent.id, agentID: f.agent.id, spaceID: nil)
        #expect(f.center.requests.isEmpty)
    }

    @Test @MainActor func registrationFailureIsVisibleAndRetryable() async throws {
        let f = try fixture()
        f.center.dropAdds = true
        do { _ = try await f.apply(); Issue.record("Expected failed verification") } catch {}
        #expect(try f.service.list(agentID: f.agent.id, spaceID: nil)
            .first?["status"] != "scheduled")
        #expect(try ModelContext(f.container).fetchCount(FetchDescriptor<IntentInitiative>()) == 1)
        f.center.dropAdds = false
        await f.service.reconcile()
        #expect(f.center.requests.count == 1)
    }

    @Test @MainActor func invalidChangedScheduleDoesNotCancelUnrelatedInitiatives() async throws {
        let f = try fixture()
        _ = try await f.apply()
        let context = ModelContext(f.container)
        try seedTrackingBeforeLatestDue(context)
        let other = Intent(
            agentID: f.agent.id,
            content: "Email",
            schedules: [IntentSchedule(content: "Email", frequency: .daily, hour: 12, minute: 0)]
        )
        context.insert(other)
        try context.save()
        _ = try await f.service.apply(
            [InitiativeChange(
                intentID: other.id,
                scheduleID: other.schedules[0].id,
                instructions: "Read current mail",
                body: "Time for email"
            )],
            agentID: f.agent.id,
            spaceID: nil,
            canPromptUser: true
        )
        let news = try #require(context.fetch(FetchDescriptor<Intent>())
            .first { $0.id == f.intent.id })
        news.schedules[0].frequency = .monthly
        news.schedules[0].monthDays = [31]
        try context.save()
        await f.service.reconcile()
        #expect(f.center.requests.count == 1)
        #expect(f.center.requests.first?.content.body == "Time for email")
    }

    @Test @MainActor func deletingAnOwningSpaceCancelsItsNotifications() async throws {
        let f = try fixture()
        let context = ModelContext(f.container)
        try seedTrackingBeforeLatestDue(context)
        let space = Space(agentID: f.agent.id)
        context.insert(space)
        let intent = try #require(context.fetch(FetchDescriptor<Intent>()).first)
        intent.spaceID = space.id
        try context.save()
        _ = try await f.service.apply(
            [f.change()],
            agentID: f.agent.id,
            spaceID: space.id,
            canPromptUser: true
        )
        #expect(f.center.requests.count == 1)
        context.delete(space)
        try context.save()
        await f.service.reconcile()
        #expect(f.center.requests.isEmpty)
    }

    @Test @MainActor func failedAdditionPreservesExistingAgreement() async throws {
        let f = try fixture()
        _ = try await f.apply()
        let original = try #require(f.center.requests.first?.identifier)
        let context = ModelContext(f.container)
        try seedTrackingBeforeLatestDue(context)
        let other = Intent(
            agentID: f.agent.id,
            content: "Email",
            schedules: [IntentSchedule(content: "Email", frequency: .daily, hour: 12, minute: 0)]
        )
        context.insert(other)
        try context.save()
        f.center.failAdds = true
        do {
            _ = try await f.service.apply(
                [InitiativeChange(
                    intentID: other.id,
                    scheduleID: other.schedules[0].id,
                    instructions: "Read current mail",
                    body: "Time for email"
                )],
                agentID: f.agent.id,
                spaceID: nil,
                canPromptUser: true
            )
            Issue.record("Expected failed addition")
        } catch {}
        #expect(f.center.requests.map(\.identifier) == [original])
    }

    @Test @MainActor func repeatedAndLateTapsCreateOneChatAndOneClaim() async throws {
        let f = try fixture()
        _ = try await f.apply()
        let id = try #require(f.center.requests.first?.identifier)
        let date = Date.now
        let context = ModelContext(f.container)
        try seedTrackingBeforeLatestDue(context)
        let first = try InitiativeConversationService.open(
            registrationID: id,
            deliveredAt: date,
            context: context
        )
        let repeated = try InitiativeConversationService.open(
            registrationID: id,
            deliveredAt: date,
            context: ModelContext(f.container)
        )
        #expect(first == repeated)
        #expect(try context.fetchCount(FetchDescriptor<Chat>()) == 1)
        #expect(try context.fetchCount(FetchDescriptor<Message>()) == 0)
        #expect(try InitiativeConversationService.claimStart(chatID: first, context: context))
        #expect(try !InitiativeConversationService.claimStart(
            chatID: first,
            context: ModelContext(f.container)
        ))
        let next = try InitiativeConversationService.open(
            registrationID: id,
            deliveredAt: date.addingTimeInterval(86400),
            context: context,
            now: date.addingTimeInterval(86400)
        )
        #expect(next != first)
    }

    @Test @MainActor func cancellationBlocksStartupAndRetryOfOpenedOccurrence() async throws {
        let f = try fixture()
        let agreements = try await f.apply()
        let registration = try #require(f.center.requests.first?.identifier)
        let context = ModelContext(f.container)
        try seedTrackingBeforeLatestDue(context)
        let chatID = try InitiativeConversationService.open(
            registrationID: registration,
            deliveredAt: .now,
            context: context
        )
        let idText = try #require(agreements.first?["id"])
        let id = try #require(UUID(uuidString: idText))
        try await f.service.cancel(id: id, agentID: f.agent.id, spaceID: nil)
        let fresh = ModelContext(f.container)
        #expect(throws: (any Error).self) { try InitiativeConversationService.claimStart(
            chatID: chatID,
            context: fresh
        ) }
        #expect(throws: (any Error).self) { try InitiativeConversationService.validateTurn(
            chatID: chatID,
            messages: [],
            context: fresh
        ) }
    }

    @Test @MainActor func rejectedMonthlySetLeavesExistingAgreementIntact() async throws {
        let f = try fixture()
        _ = try await f.apply()
        let original = f.center.requests.map(\.identifier)
        var monthly = f.intent.schedules[0]
        monthly.frequency = .monthly
        do { _ = try await f.service.apply(
            [f.change(schedule: monthly)],
            agentID: f.agent.id,
            spaceID: nil,
            canPromptUser: true
        ); Issue.record("Expected monthly rejection") } catch {}
        #expect(f.center.requests.map(\.identifier) == original)
        #expect(try ModelContext(f.container).fetch(FetchDescriptor<Intent>()).first?.schedules
            .first?.frequency == .daily)
    }

    @Test @MainActor func explicitRetryClaimsStartupAndCompletionPreventsAutomaticReplay(
    ) async throws {
        let f = try fixture()
        _ = try await f.apply()
        let registration = try #require(f.center.requests.first?.identifier)
        let context = ModelContext(f.container)
        try seedTrackingBeforeLatestDue(context)
        let chatID = try InitiativeConversationService.open(
            registrationID: registration,
            deliveredAt: .now,
            context: context
        )
        let messages: [ChatMessage] = []
        // A retry after provider setup reaches execution without the view's initial claim.
        #expect(try InitiativeConversationService.beginExecution(
            chatID: chatID,
            messages: messages,
            context: context
        ))
        #expect(!InitiativeConversationService.needsResume(chatID: chatID, context: context))
        #expect(throws: (any Error).self) { try InitiativeConversationService.beginExecution(
            chatID: chatID,
            messages: messages,
            context: context
        ) }
        try InitiativeConversationService.finishExecution(
            chatID: chatID,
            completed: true,
            context: context
        )
        let reopened = ModelContext(f.container)
        #expect(!InitiativeConversationService.hasPendingStart(chatID: chatID, context: reopened))
        #expect(!InitiativeConversationService.needsResume(chatID: chatID, context: reopened))
        #expect(try !InitiativeConversationService.claimStart(chatID: chatID, context: reopened))
    }

    @Test @MainActor func unfinishedClaimRequiresExplicitResume() async throws {
        let f = try fixture()
        _ = try await f.apply()
        let registration = try #require(f.center.requests.first?.identifier)
        let context = ModelContext(f.container)
        try seedTrackingBeforeLatestDue(context)
        let chatID = try InitiativeConversationService.open(
            registrationID: registration,
            deliveredAt: .now,
            context: context
        )
        #expect(try InitiativeConversationService.claimStart(chatID: chatID, context: context))
        let reopened = ModelContext(f.container)
        #expect(!InitiativeConversationService.hasPendingStart(chatID: chatID, context: reopened))
        #expect(InitiativeConversationService.needsResume(chatID: chatID, context: reopened))
        #expect(try InitiativeConversationService.beginExecution(
            chatID: chatID,
            messages: [],
            context: reopened
        ))
        try InitiativeConversationService.finishExecution(
            chatID: chatID,
            completed: false,
            context: reopened
        )
        #expect(InitiativeConversationService.needsResume(chatID: chatID, context: reopened))
    }

    @Test(arguments: ["intent", "agreement"])
    @MainActor func deletedInitiativeBlocksItsDeliveryAndPreservesOtherWork(
        deleted: String
    ) async throws {
        let f = try fixture()
        _ = try await f.apply()
        let context = ModelContext(f.container)
        try seedTrackingBeforeLatestDue(context)
        let other = Intent(
            agentID: f.agent.id,
            content: "Email",
            schedules: [IntentSchedule(content: "Email", frequency: .daily, hour: 8, minute: 0)]
        )
        context.insert(other)
        try context.save()
        _ = try await f.service.apply(
            [InitiativeChange(
                intentID: other.id,
                scheduleID: other.schedules[0].id,
                instructions: "Read email",
                body: "Email update"
            )],
            agentID: f.agent.id,
            spaceID: nil,
            canPromptUser: true
        )
        let registrationID = try #require(f.center.requests
            .first { $0.content.body == "Time for news" }?.identifier)
        #expect(try InitiativeConversationService.validatedDelivery(
            registrationID: registrationID,
            context: context
        ).members.count == 1)
        let chatID = try InitiativeConversationService.open(
            registrationID: registrationID,
            deliveredAt: .now,
            context: context
        )
        if deleted == "intent" {
            let intent = try #require(context.fetch(FetchDescriptor<Intent>())
                .first { $0.id == f.intent.id })
            context.delete(intent)
        } else {
            let agreement = try #require(context.fetch(FetchDescriptor<IntentInitiative>())
                .first { $0.intentID == f.intent.id })
            context.delete(agreement)
        }
        try context.save()
        #expect(throws: (any Error).self) { try InitiativeConversationService.claimStart(
            chatID: chatID,
            context: context
        ) }
        #expect(throws: (any Error).self) { try InitiativeConversationService.beginExecution(
            chatID: chatID,
            messages: [],
            context: context
        ) }
        await f.service.reconcile()
        #expect(f.center.requests.count == 1)
        let replacementID = try #require(f.center.requests.first?.identifier)
        #expect(replacementID != registrationID)
        let delivery = try InitiativeConversationService.validatedDelivery(
            registrationID: replacementID,
            context: ModelContext(f.container)
        )
        #expect(delivery.members.map(\.intentID) == [other.id])
    }

    @Test @MainActor func realUserMessageEndsAutomaticInitiativeStartup() async throws {
        let f = try fixture()
        let agreements = try await f.apply()
        let context = ModelContext(f.container)
        try seedTrackingBeforeLatestDue(context)
        let registration = try #require(f.center.requests.first?.identifier)
        let chatID = try InitiativeConversationService.open(
            registrationID: registration,
            deliveredAt: .now,
            context: context
        )
        let chat = try #require(context.fetch(FetchDescriptor<Chat>()).first { $0.id == chatID })
        let message = Message(role: "user", content: "Let's discuss something else")
        message.chat = chat
        context.insert(message)
        try context.save()
        let idText = try #require(agreements.first?["id"])
        let agreementID = try #require(UUID(uuidString: idText))
        try await f.service.cancel(id: agreementID, agentID: f.agent.id, spaceID: nil)
        #expect(!InitiativeConversationService.hasPendingStart(chatID: chatID, context: context))
        #expect(try !InitiativeConversationService.claimStart(chatID: chatID, context: context))
        #expect(try !InitiativeConversationService.beginExecution(
            chatID: chatID,
            messages: [message.toChatMessage()],
            context: context
        ))
        #expect(try context.fetch(FetchDescriptor<InitiativeOccurrence>()).first?.startedAt == nil)
    }

    @Test @MainActor func invalidExistingAgreementDoesNotBlockAValidSetter() async throws {
        let f = try fixture()
        _ = try await f.apply()
        let context = ModelContext(f.container)
        try seedTrackingBeforeLatestDue(context)
        let invalid = try #require(context.fetch(FetchDescriptor<Intent>()).first)
        invalid.schedules[0].frequency = .monthly
        invalid.schedules[0].monthDays = [31]
        let other = Intent(
            agentID: f.agent.id,
            content: "Email",
            schedules: [IntentSchedule(content: "Email", frequency: .daily, hour: 12, minute: 0)]
        )
        context.insert(other)
        try context.save()
        _ = try await f.service.apply(
            [InitiativeChange(
                intentID: other.id,
                scheduleID: other.schedules[0].id,
                instructions: "Read mail",
                body: "Time for email"
            )],
            agentID: f.agent.id,
            spaceID: nil,
            canPromptUser: true
        )
        #expect(f.center.requests.count == 1)
        #expect(f.center.requests.first?.content.body == "Time for email")
    }

    @Test @MainActor func spacingWarningsNeverShiftAgreedTimes() async throws {
        let f = try fixture()
        _ = try await f.apply()
        let context = ModelContext(f.container)
        try seedTrackingBeforeLatestDue(context)
        let other = Intent(
            agentID: f.agent.id,
            content: "Email",
            schedules: [IntentSchedule(content: "Email", frequency: .daily, hour: 7, minute: 10)]
        )
        context.insert(other)
        try context.save()
        let result = try await f.service.apply(
            [InitiativeChange(
                intentID: other.id,
                scheduleID: other.schedules[0].id,
                instructions: "Read mail",
                body: "Time for email"
            )],
            agentID: f.agent.id,
            spaceID: nil,
            canPromptUser: true
        )
        #expect(result.warnings.count == 1)
        #expect(f.center.requests.count == 2)
        let times = try f.service.list(agentID: f.agent.id, spaceID: nil).compactMap { $0["time"] }
        #expect(Set(times) == ["07:00", "07:10"])
    }

    @Test @MainActor func suppliedDaySelectionsAreAppliedWithoutRepeatingFrequency() async throws {
        let f = try fixture()
        let tool = SetInitiativesTool(service: f.service, spaceID: nil, canPromptUser: true)
        func call(_ selection: String) -> ToolCall {
            ToolCall(id: "set", type: "function", function: .init(name: tool.name, arguments: """
            {"changes":[{"intent_id":"\(f.intent.id)","schedule_id":"\(f.intent
                .schedules[0]
                .id)","instructions":"Get current news","notification":"Time for news",\(
                selection
            )}]}
            """))
        }
        let weekdays = await tool.execute(call("\"daily_pattern\":\"weekdays\""), agent: f.agent)
        #expect(!weekdays.isError)
        #expect(f.center.requests.count == 5)
        let selected = await tool.execute(
            call(#""weekdays":["Sunday","SATURDAY"]"#),
            agent: f.agent
        )
        #expect(!selected.isError)
        #expect(f.center.requests.count == 2)
        let response = try #require(JSONSerialization
            .jsonObject(with: Data(selected.content.utf8)) as? [String: Any])
        let result = try #require(response["result"] as? [String: Any])
        let initiatives = try #require(result["initiatives"] as? [[String: Any]])
        #expect(initiatives.first?["weekdays"] as? [String] == ["sunday", "saturday"])
        for days in ["[1,7]", #"["sunday",7]"#, #"["funday"]"#, "[]"] {
            let rejected = await tool.execute(call("\"weekdays\":\(days)"), agent: f.agent)
            #expect(rejected.isError)
            #expect(rejected.content.contains("full English weekday names"))
            #expect(f.center.requests.count == 2)
        }
        let invalid = await tool.execute(
            call(#""frequency":"daily","weekdays":["monday"]"#),
            agent: f.agent
        )
        #expect(invalid.isError)
        #expect(invalid.content.contains("'weekdays' requires frequency 'weekly' or omitted"))
        #expect(f.center.requests.count == 2)
        for selection in [
            #""daily_pattern":"every_day","frequency":"weekly","weekdays":["monday"]"#,
            #""daily_pattern":"every_day","frequency":"weekly","weekdays":"monday""#,
            #""daily_pattern":"every_day","weekdays":["monday"]"#,
            #""daily_pattern":"every_day","frequency":"weekly""#,
        ] {
            let conflict = await tool.execute(call(selection), agent: f.agent)
            #expect(conflict.isError)
            #expect(conflict.content.contains("'daily_pattern' cannot be combined"))
            #expect(f.center.requests.count == 2)
        }
        let invalidPattern = await tool.execute(
            call(#""daily_pattern":"every:day""#),
            agent: f.agent
        )
        #expect(invalidPattern.isError)
        #expect(invalidPattern.content
            .contains("'daily_pattern' must be 'every_day', 'weekdays', or 'weekends'"))
        #expect(f.center.requests.count == 2)
        let monday = await tool.execute(
            call(#""frequency":"weekly","weekdays":["monday"],"hour":9,"minute":0"#),
            agent: f.agent
        )
        #expect(!monday.isError)
        #expect(f.center.requests.count == 1)
        let trigger = try #require(f.center.requests.first?
            .trigger as? UNCalendarNotificationTrigger)
        #expect(trigger.dateComponents.weekday == 2)
        #expect(trigger.dateComponents.hour == 9)
        #expect(trigger.dateComponents.minute == 0)
    }

    @Test @MainActor func capacityAllocatesWholeInitiativesAndKeepsInAppDiscovery() async throws {
        let f = try fixture()
        f.center.requests = (0 ..< 59).map {
            UNNotificationRequest(
                identifier: "other-\($0)",
                content: UNMutableNotificationContent(),
                trigger: nil
            )
        }
        var schedule = f.intent.schedules[0]
        schedule.frequency = .weekly
        schedule.weekdays = [2, 3, 4, 5, 6]
        do {
            _ = try await f.service.apply(
                [f.change(schedule: schedule)],
                agentID: f.agent.id,
                spaceID: nil,
                canPromptUser: true
            )
            Issue.record("Expected a saved agreement with unavailable system delivery")
        } catch let failure as InitiativeOperationFailure {
            #expect(failure.changesState == .saved)
        }
        #expect(f.center.requests.count == 59)
        let report = try await f.service.report(agentID: f.agent.id, spaceID: nil)
        #expect(report.first?["in_app"] as? String == "enabled")
        #expect(report.first?["registered_request_count"] as? Int == 0)
        let context = ModelContext(f.container)
        try WaitingInitiativeStore.reconcile(
            context: context,
            now: Date.now.addingTimeInterval(7 * 86400)
        )
        #expect(try context.fetchCount(FetchDescriptor<WaitingInitiative>()) == 1)
    }

    @MainActor private func seedTrackingBeforeLatestDue(_ context: ModelContext) throws {
        for cursor in try context.fetch(FetchDescriptor<InitiativeCursor>()) {
            cursor.evaluatedThrough = Date.now.addingTimeInterval(-86400)
        }
        try context.save()
    }

    @MainActor private struct Fixture {
        let container: ModelContainer
        let center: FakeInitiativeNotifications
        let service: InitiativeService
        let agent: Agent
        let intent: Intent
        func change(schedule: IntentSchedule? = nil) -> InitiativeChange {
            InitiativeChange(
                intentID: intent.id,
                scheduleID: intent.schedules[0].id,
                instructions: "Fetch current news",
                body: "Time for news",
                schedule: schedule
            )
        }

        func apply() async throws -> [[String: String]] {
            try await service.apply(
                [change()],
                agentID: agent.id,
                spaceID: nil,
                canPromptUser: true
            ).initiatives
        }
    }
}
