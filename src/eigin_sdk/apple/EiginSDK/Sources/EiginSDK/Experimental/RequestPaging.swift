import EiginSDKBindings

public extension EiginSDK.Experimental.Context {
    typealias RequestState = RequestPageState
    typealias PagedRequest = RequestPage

    /// Looks up the budget for the effective model of this inference request.
    static func pagingPolicy(model: String) -> PagingPolicy {
        let budget = turnModelProfile(model: model).paging
        return .init(triggerTokens: Int(budget.triggerTokens), targetTokens: Int(budget.targetTokens), maximumTokens: Int(budget.maximumTokens), minimumRecentTurns: Int(budget.minimumRecentTurns))
    }

    /// Pages a complete request while retaining stable transcript identities across rounds.
    static func pageRequest(messages: [Message], identities: [String], state: RequestState,
                            policy: PagingPolicy, toolTokens: Int) throws -> PagedRequest
    {
        guard policy.minimumRecentTurns >= 0 else { throw PagingError.invalidInput }
        do {
            return try EiginSDKBindings.pageRequest(input: .init(messages: messages.map(\.binding), identities: identities, state: state,
                                                                 policy: .init(triggerTokens: Int64(policy.triggerTokens), targetTokens: Int64(policy.targetTokens), maximumTokens: Int64(policy.maximumTokens), minimumRecentTurns: UInt64(policy.minimumRecentTurns)), toolTokens: Int64(toolTokens)))
        } catch ContextPagingError.InvalidInput { throw PagingError.invalidInput }
        catch ContextPagingError.ProtectedContentTooLarge { throw PagingError.protectedContentTooLarge }
    }
}
