@testable import Eigin
import EiginSDK
import Foundation
import Testing

@Suite("Routing context propagation")
struct RoutingContextTests {
    @Test("Prepared requests retain call context, entry budget, and Danish response language")
    func preparedCallRetainsContext() {
        let id = UUID()
        let request = RouteRequest(
            currentProviderID: id, currentModel: "initial", isAuto: true,
            requirements: RouteRequirements(), providers: [], conversationID: UUID(),
            interaction: .call, responseLanguage: .danish, interactionID: UUID()
        )
        let prepared = request.forPreparedTurn(
            model: "selected",
            requirements: RouteRequirements(promptTokens: 123)
        )
        let sdk = RoutingSDKConversion.request(prepared)
        #expect(sdk.context == .call)
        #expect(sdk.language == .danish)
        #expect(sdk.interactionId == request.interactionID?.uuidString)
        #expect(sdk.turnId == request.turnID.uuidString)
        #expect(sdk.currentModel == "selected")
        #expect(sdk.requirements.promptTokens == 123)
        #expect(sdk.conversationId == request.conversationID?.uuidString)
    }

    @Test("Watch requests preserve pinning through preparation")
    func pinnedWatchRemainsPinned() {
        let request = RouteRequest(
            currentProviderID: UUID(), currentModel: "pinned", isAuto: false,
            requirements: RouteRequirements(), providers: [],
            interaction: .watch, responseLanguage: .english
        )
        let sdk = RoutingSDKConversion.request(request.forPreparedTurn(
            model: "pinned",
            requirements: RouteRequirements()
        ))
        let router = EiginSDK.Experimental.Routing.Router.withCatalog()
        #expect(sdk.context == .watch)
        #expect(sdk.language == .english)
        #expect(router.resolve(request: sdk, now: 0, decisionTime: 0).model == "pinned")
        #expect(router.hedgeCandidate(request: sdk, model: "pinned", now: 0) == nil)
    }
}
