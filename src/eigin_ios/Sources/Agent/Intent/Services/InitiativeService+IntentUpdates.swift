import Foundation
import SwiftData

extension InitiativeService {
    /// Saves intent edits and their notification changes through one validated transaction.
    @discardableResult func updateIntent(
        id: UUID, agentID: UUID, spaceID: UUID?, content: String?, tasks: [IntentTask]?,
        events: [IntentEvent]?,
        schedules: [IntentSchedule]
    ) async throws -> [NotificationSpacingWarning] {
        guard !working else { throw InitiativeError.busy }
        working = true
        defer { finish() }
        let context = ModelContext(modelContainer)
        context.autosaveEnabled = false
        defer { context.rollback() }
        guard let intent = try DefaultIntentService.fetch(
            id: id,
            agentID: agentID,
            spaceID: spaceID,
            in: context
        )
        else {
            throw IntentServiceError.notFound(id: id)
        }
        let agreements = try context.fetch(FetchDescriptor<IntentInitiative>()).filter {
            $0.intentID == id && $0.enabled && intent.intentStatus == .active
        }
        let rescheduled = agreements.filter { agreement in
            guard let next = schedules.first(where: { $0.id == agreement.scheduleID })
            else { return false }
            guard let previous = intent.schedules.first(where: { $0.id == agreement.scheduleID })
            else { return true }
            return !NotificationSpacingSchedule.sameTiming(previous, next)
        }
        for agreement in rescheduled {
            guard let schedule = schedules.first(where: { $0.id == agreement.scheduleID })
            else { continue }
            _ = try InitiativeRecurrenceCompiler.compile([
                InitiativeSchedule(
                    initiativeID: agreement.id,
                    intentID: id,
                    agentID: intent.agentID,
                    spaceID: intent.spaceID,
                    schedule: schedule
                ),
            ], availableRequestCount: 7)
        }
        if let content { intent.content = content }
        if let tasks { intent.tasks = tasks }
        if let events { intent.events = events }
        intent.schedules = schedules
        intent.updatedAt = .now
        for agreement in rescheduled {
            agreement.updatedAt = .now
            agreement.registrationStatus = "pending"
        }
        let proposed = rescheduled.compactMap { agreement -> NotificationSpacingSchedule? in
            guard let schedule = schedules.first(where: { $0.id == agreement.scheduleID })
            else { return nil }
            return NotificationSpacingSchedule(id: agreement.id, timing: .recurring(schedule))
        }
        let warnings = try NotificationSpacingValidator(container: modelContainer).validate(
            proposed: proposed,
            context: context
        )
        try WaitingInitiativeStore.reconcile(context: context)
        try refreshWaiting()
        await cleanDeliveredNotifications()
        do { try await scheduler.reconcile(context: context) }
        catch InitiativeError.permissionRequired where rescheduled.isEmpty {
            // Cancellation and metadata-only edits remain available without permission.
        }
        return warnings
    }
}
