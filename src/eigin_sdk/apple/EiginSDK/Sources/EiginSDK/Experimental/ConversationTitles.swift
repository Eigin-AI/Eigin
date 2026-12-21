import EiginSDKBindings

public extension EiginSDK.Experimental.Conversation {
    /// Origin of the currently displayed title.
    typealias TitleOrigin = ConversationTitleOrigin
    /// Latest title and origin from host storage.
    typealias TitleState = ConversationTitleState
    /// Event that prompted a generation check.
    typealias TitleTrigger = ConversationTitleTrigger
    /// Message text in loaded history order.
    typealias TitleMessage = ConversationTitleMessage
    /// Independent system and user messages to send to the model.
    typealias TitleRequest = ConversationTitleRequest

    /// Clean and shorten a proposed conversation title.
    static func sanitizeTitle(_ raw: String) -> String? {
        conversationSanitizeTitle(raw: raw)
    }

    /// Suggest an initial title from user text.
    static func seedTitle(_ state: TitleState, text: String) -> String? {
        conversationSeedTitle(state: state, text: text)
    }

    /// Generate from original history. Read current state before each decision and save on the same actor.
    /// Returning nil from state, cancellation or a stream failure ends the operation without saving.
    @MainActor
    static func generateTitle(
        trigger: TitleTrigger,
        messages: [TitleMessage],
        state: () -> TitleState?,
        stream: @MainActor (TitleRequest) async throws -> AsyncThrowingStream<String, Error>,
        save: (String) -> Void
    ) async {
        guard !Task.isCancelled, let initial = state(),
              var request = conversationStartTitle(state: initial, trigger: trigger, messages: messages)
        else { return }

        while !Task.isCancelled {
            var output = ""
            do {
                for try await token in try await stream(request) {
                    try Task.checkCancellation()
                    output += token
                }
            } catch { return }
            guard !Task.isCancelled, let current = state() else { return }
            switch conversationFinishTitle(state: current, previous: request, output: output) {
            case .stop: return
            case let .retry(next): request = next
            case let .apply(title):
                save(title)
                return
            }
        }
    }
}
