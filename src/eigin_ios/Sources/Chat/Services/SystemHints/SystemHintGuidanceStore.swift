import EiginSDK
import Foundation

/// Preserves the per-agent UserDefaults format; selection and cooldown rules live in the SDK.
@MainActor
enum SystemHintGuidanceStore {
    typealias Entry = EiginSDK.Experimental.SystemHints.GuidanceEntry

    static func read(agentID: UUID, defaults: UserDefaults = .standard) -> [Entry] {
        let key = "hint_history_\(agentID.uuidString)"
        let dates = defaults.dictionary(forKey: key) as? [String: Double] ?? [:]
        let shows = defaults.dictionary(forKey: "hint_shows_" + key) as? [String: Int] ?? [:]
        return dates.map { id, interval in
            .init(
                id: id,
                lastDelivery: Date(timeIntervalSinceReferenceDate: interval).timeIntervalSince1970,
                showCount: UInt64(max(0, shows[id] ?? 0))
            )
        }
    }

    static func compareAndSet(
        agentID: UUID,
        expected: Entry?,
        delivery: Entry,
        defaults: UserDefaults = .standard
    ) -> Bool {
        let current = read(agentID: agentID, defaults: defaults).first { $0.id == delivery.id }
        guard current?.lastDelivery == expected?.lastDelivery,
              current?.showCount == expected?.showCount else { return false }
        let key = "hint_history_\(agentID.uuidString)"
        var dates = defaults.dictionary(forKey: key) as? [String: Double] ?? [:]
        var shows = defaults.dictionary(forKey: "hint_shows_" + key) as? [String: Int] ?? [:]
        dates[delivery.id] = Date(timeIntervalSince1970: delivery.lastDelivery)
            .timeIntervalSinceReferenceDate
        shows[delivery.id] = Int(clamping: delivery.showCount)
        defaults.set(dates, forKey: key)
        defaults.set(shows, forKey: "hint_shows_" + key)
        return true
    }
}
