import Foundation

/// Retains a sheet's request until dismissal completes before presenting the next one.
@Observable @MainActor
final class RequestSheetPresentation<Request: Identifiable> {
    private(set) var active: Request?
    private var pending: Request?
    var isPresented = false

    func update(_ request: Request?) {
        pending = request
        if let active {
            if active.id != request?.id { isPresented = false }
        } else {
            active = request
            isPresented = request != nil
        }
    }

    /// Returns the dismissed request so a swipe can resolve only that request.
    func didDismiss() -> Request? {
        let dismissed = active
        active = nil
        if pending?.id == dismissed?.id { pending = nil }
        active = pending
        isPresented = active != nil
        return dismissed
    }
}

typealias PermissionPresentation = RequestSheetPresentation<PermissionRequest>
