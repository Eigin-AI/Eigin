import Foundation

/// A response anchored to device time without extending server freshness.
struct RelayModelStatusSnapshot: Sendable {
    let response: RelayModelStatusResponse
    let receivedAt: Date

    func deviceDate(_ serverDate: Date) -> Date {
        receivedAt.addingTimeInterval(serverDate.timeIntervalSince(response.generatedAt))
    }
}
