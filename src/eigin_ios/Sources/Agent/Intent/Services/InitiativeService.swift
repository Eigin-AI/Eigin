import Foundation
import Observation
import SwiftData

/// A requested agreement; a supplied schedule updates the existing intent schedule in the same
/// save.
struct InitiativeChange {
    let intentID: UUID
    let scheduleID: UUID
    let instructions: String
    let body: String
    var schedule: IntentSchedule?
}

/// Saved agreements and advisory warnings from one scheduling operation.
struct InitiativeApplyResult {
    let initiatives: [[String: String]]
    let warnings: [NotificationSpacingWarning]
}

/// Actionable failures returned by initiative tools and tap handling.
enum InitiativeError: LocalizedError {
    case permissionRequired, inaccessibleIntent, missingSchedule, invalidContent, busy
    case registrationFailed, staleNotification, missingChat, providerUnavailable, interrupted
    case invalidIntentID, invalidScheduleID, invalidInitiativeID, invalidChanges

    var errorDescription: String? {
        switch self {
        case .permissionRequired: Localized.Intent.Errors.permissionRequired
        case .inaccessibleIntent: Localized.Intent.Errors.inaccessibleIntent
        case .missingSchedule: Localized.Intent.Errors.missingSchedule
        case .invalidContent: Localized.Intent.Errors.invalidContent
        case .invalidIntentID: Localized.Intent.Errors.invalidIntentID
        case .invalidScheduleID: Localized.Intent.Errors.invalidScheduleID
        case .invalidInitiativeID: Localized.Intent.Errors.invalidInitiativeID
        case .invalidChanges: Localized.Intent.Errors.invalidChanges
        case .busy: Localized.Intent.Errors.busy
        case .registrationFailed: Localized.Intent.Errors.registrationFailed
        case .staleNotification: Localized.Intent.Errors.staleNotification
        case .interrupted: Localized.Intent.Errors.interrupted
        case .providerUnavailable: Localized.Intent.Errors.providerUnavailable
        case .missingChat: Localized.Intent.Errors.missingChat
        }
    }
}

extension InitiativeScheduleError: LocalizedError {
    var errorDescription: String? {
        switch self {
        case .unsupportedMonthlySchedule: Localized.Intent.Errors.unsupportedMonthlySchedule
        case .explicitTimeRequired: Localized.Intent.Errors.explicitTimeRequired
        case .invalidTime: Localized.Intent.Errors.invalidTime
        case .invalidWeekdays: Localized.Intent.Errors.invalidWeekdays
        case .duplicateInitiative: Localized.Intent.Errors.duplicateInitiative
        case .invalidRequestBudget, .capacityExceeded: Localized.Intent.Errors.capacityExceeded
        }
    }
}

/// Owns permission checks, agreement persistence, and serialized notification reconciliation.
@MainActor @Observable final class InitiativeService {
    var waiting: [WaitingMessage] = []
    var isActive = false
    var dueRefresh: Task<Void, Never>?
    let modelContainer: ModelContainer
    let scheduler: InitiativeNotificationScheduler
    var working = false
    private var reconcileAgain = false

    init(
        modelContainer: ModelContainer,
        scheduler: InitiativeNotificationScheduler = InitiativeNotificationScheduler()
    ) {
        self.modelContainer = modelContainer
        self.scheduler = scheduler
    }

    func apply(
        _ changes: [InitiativeChange],
        agentID: UUID,
        spaceID: UUID?,
        canPromptUser: Bool
    ) async throws -> InitiativeApplyResult {
        guard !working else { throw InitiativeError.busy }
        working = true
        defer { finish() }
        let context = ModelContext(modelContainer)
        context.autosaveEnabled = false
        defer { context.rollback() }
        let intents = try context.fetch(FetchDescriptor<Intent>())
        let scope = ApplyScope(agentID: agentID, spaceID: spaceID, context: context)
        let staged = try stageChanges(changes, intents: intents, scope: scope)
        let spacingWarnings = try NotificationSpacingValidator(container: modelContainer).validate(
            proposed: staged, context: context
        )
        do { try WaitingInitiativeStore.reconcile(context: context) }
        catch { throw InitiativeOperationFailure(underlying: error, changesState: .unknown) }
        do {
            try refreshWaiting()
            await cleanDeliveredNotifications()
            _ = await NotificationPermission.requestIfNeeded(
                canPromptUser: canPromptUser, authorization: scheduler.authorization
            )
            try await scheduler.reconcile(context: context)
            return try InitiativeApplyResult(
                initiatives: list(agentID: agentID, spaceID: spaceID),
                warnings: spacingWarnings
            )
        } catch { throw InitiativeOperationFailure(underlying: error, changesState: .saved) }
    }

    private struct ApplyScope {
        let agentID: UUID
        let spaceID: UUID?
        let context: ModelContext
    }

    private func stageChanges(
        _ changes: [InitiativeChange],
        intents: [Intent],
        scope: ApplyScope
    ) throws -> [NotificationSpacingSchedule] {
        var agreements = try scope.context.fetch(FetchDescriptor<IntentInitiative>())
        var changedIDs = Set<UUID>()
        var rescheduledIDs = Set<UUID>()
        for change in changes {
            let intent = try editableIntent(for: change, intents: intents, scope: scope)
            let (agreement, reservesNewTime) = try stageChange(
                change,
                on: intent,
                agreements: &agreements,
                context: scope.context
            )
            guard changedIDs.insert(agreement.id).inserted
            else { throw InitiativeScheduleError.duplicateInitiative }
            if reservesNewTime { rescheduledIDs.insert(agreement.id) }
            updateAgreement(agreement, from: change)
        }
        try validateChangedSchedules(
            agreements.filter { changedIDs.contains($0.id) },
            intents: intents
        )
        return agreements.filter { rescheduledIDs.contains($0.id) }
            .compactMap { agreement -> NotificationSpacingSchedule? in
                guard let intent = intents.first(where: { $0.id == agreement.intentID }),
                      let schedule = intent.schedules
                      .first(where: { $0.id == agreement.scheduleID })
                else { return nil }
                return NotificationSpacingSchedule(id: agreement.id, timing: .recurring(schedule))
            }
    }

    private func editableIntent(
        for change: InitiativeChange,
        intents: [Intent],
        scope: ApplyScope
    ) throws -> Intent {
        guard let intent = intents.first(where: { $0.id == change.intentID }),
              intent.agentID == scope.agentID, intent.spaceID == scope.spaceID,
              intent.intentStatus == .active
        else {
            throw InitiativeError.inaccessibleIntent
        }
        return intent
    }

    private func stageChange(
        _ change: InitiativeChange,
        on intent: Intent,
        agreements: inout [IntentInitiative],
        context: ModelContext
    ) throws -> (IntentInitiative, Bool) {
        guard let index = intent.schedules.firstIndex(where: { $0.id == change.scheduleID })
        else {
            throw InitiativeError.missingSchedule
        }
        guard !change.instructions.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
              !change.body.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
              change.body.count <= 200,
              change.instructions.count <= 4000 else { throw InitiativeError.invalidContent }
        let prior = agreements
            .first { $0.intentID == intent.id && $0.scheduleID == change.scheduleID }
        let reservesNewTime = prior?.enabled != true || !NotificationSpacingSchedule.sameTiming(
            intent.schedules[index], change.schedule ?? intent.schedules[index]
        )
        if let schedule = change.schedule {
            guard schedule.id == change.scheduleID
            else { throw InitiativeError.missingSchedule }
            intent.schedules[index] = schedule
            intent.updatedAt = .now
        }
        if let prior { return (prior, reservesNewTime) }
        let agreement = IntentInitiative(
            intentID: intent.id,
            scheduleID: change.scheduleID,
            instructions: change.instructions,
            notificationBody: change.body
        )
        context.insert(agreement)
        agreements.append(agreement)
        return (agreement, reservesNewTime)
    }

    private func updateAgreement(_ agreement: IntentInitiative, from change: InitiativeChange) {
        agreement.instructions = change.instructions
        agreement.notificationBody = change.body
        agreement.enabled = true
        agreement.registrationStatus = "pending"
        agreement.updatedAt = .now
    }

    private func validateChangedSchedules(
        _ agreements: [IntentInitiative],
        intents: [Intent]
    ) throws {
        for agreement in agreements {
            guard let intent = intents.first(where: { $0.id == agreement.intentID }),
                  let schedule = intent.schedules.first(where: { $0.id == agreement.scheduleID })
            else { throw InitiativeError.missingSchedule }
            _ = try InitiativeRecurrenceCompiler.compile(
                [InitiativeSchedule(
                    initiativeID: agreement.id,
                    intentID: intent.id,
                    agentID: intent.agentID,
                    spaceID: intent.spaceID,
                    schedule: schedule
                )],
                availableRequestCount: 7
            )
        }
    }

    func cancel(id: UUID, agentID: UUID, spaceID: UUID?) async throws {
        guard !working else { throw InitiativeError.busy }
        working = true
        defer { finish() }
        let context = ModelContext(modelContainer)
        guard let agreement = try context.fetch(FetchDescriptor<IntentInitiative>())
            .first(where: { $0.id == id }),
            let intent = try context.fetch(FetchDescriptor<Intent>())
            .first(where: { $0.id == agreement.intentID }),
            intent.agentID == agentID,
            intent.spaceID == spaceID else { throw InitiativeError.inaccessibleIntent }
        agreement.enabled = false
        do { try WaitingInitiativeStore.reconcile(context: context) }
        catch { throw InitiativeOperationFailure(underlying: error, changesState: .unknown) }
        do {
            try refreshWaiting()
            await cleanDeliveredNotifications()
            try await scheduler.reconcile(context: context)
        } catch InitiativeError.permissionRequired {
            // Remaining agreements retain their permission error; cancellation is complete.
        } catch { throw InitiativeOperationFailure(underlying: error, changesState: .saved) }
    }

    func schedule(
        intentID: UUID,
        scheduleID: UUID,
        agentID: UUID,
        spaceID: UUID?
    ) throws -> IntentSchedule {
        let context = ModelContext(modelContainer)
        guard let intent = try context.fetch(FetchDescriptor<Intent>())
            .first(where: { $0.id == intentID }),
            intent.agentID == agentID, intent.spaceID == spaceID,
            intent.intentStatus == .active
        else {
            throw InitiativeError.inaccessibleIntent
        }
        guard let schedule = intent.schedules.first(where: { $0.id == scheduleID })
        else { throw InitiativeError.missingSchedule }
        return schedule
    }

    func list(agentID: UUID, spaceID: UUID?) throws -> [[String: String]] {
        let context = ModelContext(modelContainer)
        let intents = try context.fetch(FetchDescriptor<Intent>())
            .filter { $0.agentID == agentID && $0.spaceID == spaceID }
        return try context.fetch(FetchDescriptor<IntentInitiative>()).compactMap { agreement in
            guard let intent = intents.first(where: { $0.id == agreement.intentID }),
                  let schedule = intent.schedules.first(where: { $0.id == agreement.scheduleID })
            else { return nil }
            let active = agreement.enabled && intent.intentStatus == .active
            return [
                "id": agreement.id.uuidString, "intent_id": intent.id.uuidString,
                "schedule_id": schedule.id.uuidString, "instructions": agreement.instructions,
                "notification": agreement.notificationBody,
                "time": String(format: "%02d:%02d", schedule.hour ?? 9, schedule.minute ?? 0),
                "frequency": schedule.frequency.rawValue,
                "weekdays": (schedule.weekdays ?? []).map(String.init).joined(separator: ","),
                "status": active ?
                    (agreement.schedulingError == nil ? agreement
                        .registrationStatus : "registration_failed") : "disabled",
                "in_app": active ? "enabled" : "disabled",
                "error": agreement.schedulingError ?? "",
            ]
        }
    }

    /// Lifecycle writes may arrive during system I/O; repeat reconciliation after the current
    /// operation.
    func reconcile() async {
        guard !working else { reconcileAgain = true; return }
        working = true
        defer { finish() }
        do {
            try refreshWaiting()
            await cleanDeliveredNotifications()
            try await scheduler.reconcile(context: ModelContext(modelContainer))
        } catch { AppLogger.warning(
            "Initiative reconciliation failed: \(public: error.localizedDescription)",
            category: .backgroundPrompt
        ) }
    }

    func finish() {
        working = false
        if reconcileAgain {
            reconcileAgain = false
            Task { await self.reconcile() }
        }
    }
}
