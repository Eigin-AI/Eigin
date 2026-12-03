import EventKit
import Foundation

final class DefaultReminderService: ReminderService, @unchecked Sendable {
    private let store = EKEventStore()

    // MARK: - Authorization

    func authorize(canPromptUser: Bool) async -> EventKitAuthResult {
        let status = EKEventStore.authorizationStatus(for: .reminder)

        switch status {
        case .fullAccess:
            return .authorized
        case .notDetermined:
            if canPromptUser {
                let granted = await (try? store.requestFullAccessToReminders()) ?? false
                return granted ? .authorized : .denied("Reminders access was denied by the user.")
            } else {
                return .denied("Reminders access cannot be requested while in the background.")
            }
        case .denied, .restricted, .writeOnly:
            return .denied("Reminders access was denied by the user. Enable it in Settings.")
        @unknown default:
            return .denied("Reminders access is unavailable.")
        }
    }

    func access() -> EventKitAccess {
        EventKitAccess(EKEventStore.authorizationStatus(for: .reminder))
    }

    // MARK: - Read

    func fetchReminders(
        listID: String?,
        from startDate: Date?,
        to endDate: Date?,
        includeCompleted: Bool
    ) async throws -> [ReminderItem] {
        var calendars: [EKCalendar]?
        if let listID, let calendar = store.calendar(withIdentifier: listID) {
            calendars = [calendar]
        }

        let datesProvided = startDate != nil || endDate != nil

        // When dates are provided we fetch all reminders so we can filter by
        // creationDate OR dueDate in memory.
        let predicate: NSPredicate = if datesProvided || includeCompleted {
            store.predicateForReminders(in: calendars)
        } else {
            store.predicateForIncompleteReminders(
                withDueDateStarting: nil,
                ending: nil,
                calendars: calendars
            )
        }

        let filter = ReminderDateFilter(start: startDate, end: endDate)

        nonisolated(unsafe) let unsafeStore = store
        nonisolated(unsafe) let unsafePredicate = predicate

        let result: [ReminderItem]? = await withTimeout {
            let ekReminders = await withCheckedContinuation { (continuation: CheckedContinuation<
                [EKReminder],
                Never
            >) in
                unsafeStore.fetchReminders(matching: unsafePredicate) { reminders in
                    nonisolated(unsafe) let r = reminders ?? []
                    continuation.resume(returning: r)
                }
            }
            return ekReminders
                .filter { includeCompleted || !$0.isCompleted }
                .filter {
                    filter.includes(due: $0.dueDateComponents?.date, created: $0.creationDate)
                }
                .map(Self.reminderItem)
        }

        guard let reminders = result else {
            throw ReminderServiceError.timeout
        }

        return reminders
    }

    private nonisolated static func reminderItem(_ reminder: EKReminder) -> ReminderItem {
        ReminderItem(
            id: reminder.calendarItemIdentifier,
            title: reminder.title ?? "",
            isCompleted: reminder.isCompleted,
            dueDate: reminder.dueDateComponents?.date,
            creationDate: reminder.creationDate,
            listName: reminder.calendar.title,
            listID: reminder.calendar.calendarIdentifier,
            notes: reminder.notes,
            priority: reminder.priority
        )
    }

    private enum ReminderDateFilter: Sendable {
        case requested(start: Date?, end: Date?)
        case fallback(start: Date, end: Date)
        case unrestricted

        init(start: Date?, end: Date?) {
            if start != nil || end != nil {
                self = .requested(start: start, end: end)
                return
            }
            let calendar = Calendar.current
            let now = Date()
            if let lower = calendar.date(byAdding: .day, value: -28, to: now),
               let upper = calendar.date(byAdding: .day, value: 28, to: now)
            {
                self = .fallback(start: lower, end: upper)
            } else {
                self = .unrestricted
            }
        }

        func includes(due: Date?, created: Date?) -> Bool {
            switch self {
            case .requested(let start, let end):
                if let due, start.map({ due >= $0 }) ?? true, end.map({ due <= $0 }) ?? true {
                    return true
                }
                guard let created, let start, let end else { return false }
                return created >= start && created <= end
            case .fallback(let start, let end):
                return [due, created].compactMap(\.self).contains { $0 >= start && $0 <= end }
            case .unrestricted:
                return true
            }
        }
    }

    func availableReminderLists() -> [ReminderListInfo] {
        let defaultID = store.defaultCalendarForNewReminders()?.calendarIdentifier
        return store.calendars(for: .reminder).map { cal in
            ReminderListInfo(
                id: cal.calendarIdentifier,
                name: cal.title,
                isDefault: cal.calendarIdentifier == defaultID
            )
        }
    }

    // MARK: - Write

    func createReminder(_ reminder: NewReminder) async throws -> String {
        let ekReminder = EKReminder(eventStore: store)
        ekReminder.title = reminder.title

        if let listID = reminder.listID,
           let calendar = store.calendar(withIdentifier: listID)
        {
            ekReminder.calendar = calendar
        } else {
            ekReminder.calendar = store.defaultCalendarForNewReminders()
        }

        if let dueDate = reminder.dueDate {
            ekReminder.dueDateComponents = Calendar.current.dateComponents(
                [.year, .month, .day, .hour, .minute],
                from: dueDate
            )
        }
        ekReminder.notes = reminder.notes
        if let priority = reminder.priority {
            ekReminder.priority = priority
        }

        try store.save(ekReminder, commit: true)
        return ekReminder.calendarItemIdentifier
    }

    func updateReminder(id: String, changes: ReminderChanges) async throws {
        guard let ekReminder = fetchReminderByID(id) else {
            throw ReminderServiceError.reminderNotFound
        }

        if let title = changes.title { ekReminder.title = title }
        if let dueDate = changes.dueDate {
            ekReminder.dueDateComponents = Calendar.current.dateComponents(
                [.year, .month, .day, .hour, .minute],
                from: dueDate
            )
        }
        if let notes = changes.notes { ekReminder.notes = notes }
        if let priority = changes.priority { ekReminder.priority = priority }

        try store.save(ekReminder, commit: true)
    }

    func completeReminder(id: String) async throws {
        guard let ekReminder = fetchReminderByID(id) else {
            throw ReminderServiceError.reminderNotFound
        }
        ekReminder.isCompleted = true
        try store.save(ekReminder, commit: true)
    }

    func deleteReminder(id: String) async throws {
        guard let ekReminder = fetchReminderByID(id) else {
            throw ReminderServiceError.reminderNotFound
        }
        try store.remove(ekReminder, commit: true)
    }

    // MARK: - Private

    private func fetchReminderByID(_ id: String) -> EKReminder? {
        store.calendarItem(withIdentifier: id) as? EKReminder
    }
}

// MARK: - Errors

enum ReminderServiceError: LocalizedError {
    case reminderNotFound
    case timeout

    var errorDescription: String? {
        switch self {
        case .reminderNotFound: "Reminder not found."
        case .timeout: "Reminder operation timed out."
        }
    }
}
