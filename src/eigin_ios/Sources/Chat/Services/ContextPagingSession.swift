import EiginSDK
import Foundation
import SwiftData

/// Applies SDK selections to request copies and retains stable identities across turns.
@MainActor
final class ContextPagingSession {
    typealias Context = EiginSDK.Experimental.Context

    enum Failure: Error, LocalizedError {
        case requestTooLarge, chatUnavailable
        var errorDescription: String? {
            switch self {
            case .requestTooLarge: Localized.Chat.contextTooLarge
            case .chatUnavailable: Localized.Chat.unavailable
            }
        }
    }

    typealias State = ContextPageState

    static let notice = Prompt.Hints.Chat.contextPaged
    private(set) var state: State
    private let chatID: UUID?
    private let agentID: UUID?
    private let context: ModelContext?
    private var record: ContextPage?
    private var durableState = State()

    init(state: State = State()) {
        self.state = state
        chatID = nil
        agentID = nil
        context = nil
    }

    init(agent: Agent, chatID: UUID?) throws {
        state = State()
        context = agent.modelContext
        self.chatID = chatID
        agentID = agent.id
        try refreshStoredState()
    }

    private func refreshStoredState() throws {
        guard let chat = try currentChat(), let context else { return }
        let id = chat.id
        var query = FetchDescriptor<ContextPage>(predicate: #Predicate { $0.chatID == id })
        query.fetchLimit = 1
        record = try context.fetch(query).first
        if let record {
            guard record.agentID == agentID else { throw Failure.chatUnavailable }
            let stored = try JSONDecoder().decode(State.self, from: record.stateData)
            guard stored.version == 1 else { throw Context.PagingError.invalidInput }
            durableState = stored
            // Another surface may have paged this chat since this session was created.
            state.excludedIDs.formUnion(stored.excludedIDs)
            state.maskedIDs.formUnion(stored.maskedIDs)
            state.maskedIDs.subtract(state.excludedIDs)
            state.hasPaged = state.hasPaged || stored.hasPaged
            state.hintedUserIDs.formUnion(stored.hintedUserIDs)
        }
    }

    private func currentChat() throws -> Chat? {
        guard let chatID else { return nil }
        guard let context, let chat = ChatLookup.find(chatID, in: context),
              chat.agentID == agentID
        else {
            throw Failure.chatUnavailable
        }
        return chat
    }

    /// Deletes selection bookkeeping alongside a deleted or replaced chat.
    static func remove(chatID: UUID, context: ModelContext) throws {
        try context.delete(model: ContextPage.self, where: #Predicate { $0.chatID == chatID })
    }

    /// Rejects a smaller hedge/retry candidate before sending an oversized request.
    static func validate(
        _ messages: [ChatMessage],
        tools: [ToolDefinition]?,
        model: String,
        origin: ReasoningOrigin?
    ) throws {
        let tokens = TokenEstimator.estimateRequest(
            messages: messages.map { $0.reasoningScoped(to: origin) },
            toolDefinitions: tools, model: model
        )
        guard tokens <= policy(model: model).maximumTokens else { throw Failure.requestTooLarge }
    }

    /// Size-aware input budgets, after reserving generation and estimator headroom.
    static func policy(contextWindow: Int, maxOutput: Int) -> Context.PagingPolicy {
        Context.defaultPagingPolicy(contextWindow: contextWindow, maxOutput: maxOutput)
    }

    static func policy(model: String) -> Context.PagingPolicy {
        Context.pagingPolicy(model: model)
    }

    /// Shapes the complete outgoing request. Originals remain available for checkpoints.
    func prepare(
        _ messages: [ChatMessage], tools: [ToolDefinition]?, model: String,
        origin: ReasoningOrigin?, policy override: Context.PagingPolicy? = nil
    ) throws -> [ChatMessage] {
        try refreshStoredState()
        let started = ContinuousClock.now
        let policy = override ?? Self.policy(model: model)
        let page: Context.PagedRequest
        do {
            page = try Context.pageRequest(
                messages: ContextSDK.messages(
                    messages.map { $0.reasoningScoped(to: origin) },
                    model: model
                ),
                identities: messages.map(Self.identity),
                state: .init(
                    excluded: Array(state.excludedIDs),
                    masked: Array(state.maskedIDs),
                    hinted: Array(state.hintedUserIDs),
                    hasPaged: state.hasPaged
                ),
                policy: policy,
                toolTokens: TokenEstimator.estimate(toolDefinitions: tools ?? [])
            )
        } catch Context.PagingError.protectedContentTooLarge { throw Failure.requestTooLarge }
        var next = state
        next.excludedIDs = Set(page.state.excluded)
        next.maskedIDs = Set(page.state.masked)
        next.hintedUserIDs = Set(page.state.hinted)
        next.hasPaged = page.state.hasPaged
        let output = page.messages.map { entry in
            var copy = messages[Int(entry.index)]
            copy.content = entry.content
            if entry.masked { copy.attachments = nil }
            return copy
        }
        // Save only identities already in the transcript; current-turn selections stay in memory.
        if next != state { try persist(next) }
        if page.changed {
            AppLogger.info(
                "Context paged: retained \(public: output.count)/\(public: messages.count) messages, \(public: next.maskedIDs.count) masked results, ~\(public: page.estimatedTokens) input tokens, \(public: String(describing: started.duration(to: .now)))",
                category: .chat
            )
        }
        state = next
        return output
    }

    private func persist(_ next: State) throws {
        guard let chat = try currentChat(), let context else { return }
        let id = chat.id
        var durable = durableState.excludedIDs.union(durableState.maskedIDs)
        durable.formUnion(durableState.hintedUserIDs)
        durable.formUnion(["context-summary", "context-summary-ack"])
        var candidates = next.excludedIDs.union(next.maskedIDs)
        candidates.formUnion(next.hintedUserIDs)
        let unresolved = candidates.subtracting(durable).compactMap(UUID.init(uuidString:))
        for start in stride(from: 0, to: unresolved.count, by: 200) {
            let ids = Array(unresolved[start ..< min(start + 200, unresolved.count)])
            var descriptor =
                FetchDescriptor<Message>(predicate: #Predicate {
                    $0.chat?.id == id && ids.contains($0.id)
                })
            descriptor.propertiesToFetch = [\.id]
            try durable.formUnion(context.fetch(descriptor).map { $0.id.uuidString })
        }
        var saved = next
        saved.excludedIDs.formIntersection(durable)
        saved.maskedIDs.formIntersection(durable)
        saved.hintedUserIDs.formIntersection(durable)
        let data = try JSONEncoder().encode(saved)
        if let record {
            record.stateData = data
        } else {
            let created = ContextPage(chatID: chat.id, agentID: chat.agentID, stateData: data)
            context.insert(created)
            record = created
        }
        try context.save()
        durableState = saved
    }

    private static func identity(_ message: ChatMessage) -> String {
        message.localID.hasPrefix("msg-") ? String(message.localID.dropFirst(4)) : message.localID
    }
}
