@testable import Eigin
import EiginSDK
import Foundation
import Testing

/// Exercises the credential-free SAML tail ``AulaFormWalker`` drives after the
/// interactive web view hands off a pending form — the replacement for the
/// old fresh-authorize `AulaSilentAuthorizer`, which couldn't traverse these
/// 200-HTML form hops at all.
@Suite("AulaFormWalker")
struct AulaFormWalkerTests {
    private let redirectHost = "app-private.aula.dk"
    private let tokenEndpoint =
        URL(string: "https://login.aula.dk/simplesaml/module.php/oidc/token.php")!

    private func config() -> ProviderOAuthConfig {
        ProviderOAuthConfig(
            authorizationEndpoint: URL(
                string: "https://login.aula.dk/simplesaml/module.php/oidc/authorize.php"
            )!,
            tokenEndpoint: tokenEndpoint,
            clientID: "client",
            scopes: ["aula-sensitive"],
            redirectURI: "https://\(redirectHost)"
        )
    }

    private func stubTokenExchange() {
        FakeURLProtocol.stubResponse(
            for: tokenEndpoint.absoluteString,
            data: Data(
                #"{"access_token":"tok","token_type":"Bearer","expires_in":3600,"refresh_token":"ref"}"#
                    .utf8
            ),
            statusCode: 200
        )
    }

    @Test func reachesCallbackAfterFormPostAndRedirect() async throws {
        let authorization = try EiginSDK.Experimental.OAuth.Authorization(config: config())
        stubTokenExchange()
        let action =
            try #require(
                URL(
                    string: "https://broker.unilogin.dk/auth/realms/broker/broker/nemlogin3/endpoint"
                )
            )
        let callback =
            try #require(
                URL(string: "https://\(redirectHost)?code=abc123&state=\(authorization.state)")
            )
        let http = FakeAulaFormWalkerHTTP()
        http.stub(action, statusCode: 302, location: callback)

        let result = try await AulaFormWalker.walk(
            firstForm: AulaHTMLForm(
                action: action.absoluteString,
                fields: ["SAMLResponse": "resp"]
            ),
            formPageURL: #require(URL(string: "https://nemlog-in.mitid.dk/login/mitid")),
            cookies: [],
            authorization: authorization,
            redirectHost: redirectHost,
            http: http,
            urlSession: FakeURLProtocol.fakeSession()
        )

        #expect(result.tokens?.accessToken == "tok")
        #expect(http.requests.first?.form["SAMLResponse"] == "resp")
        // The broker's SAML endpoint rejects the POST without these — mirror
        // what a real browser sends when the page auto-submits the form.
        #expect(http.requests.first?
            .referer == URL(string: "https://nemlog-in.mitid.dk/login/mitid")!)
    }

    @Test func walksBrokerConfirmationFormBeforeReachingCallback() async throws {
        let authorization = try EiginSDK.Experimental.OAuth.Authorization(config: config())
        stubTokenExchange()
        let samlAction =
            try #require(
                URL(
                    string: "https://login.aula.dk/simplesaml/module.php/saml/sp/saml2-acs.php/app-level3-sp"
                )
            )
        let confirmAction =
            try #require(
                URL(
                    string: "https://broker.unilogin.dk/auth/realms/broker/login-actions/post-broker-login"
                )
            )
        let callback =
            try #require(
                URL(string: "https://\(redirectHost)?code=xyz&state=\(authorization.state)")
            )
        let portal = try #require(URL(string: "https://www.aula.dk/portal/"))

        let http = FakeAulaFormWalkerHTTP()
        // First hop lands on a 200 confirmation page (community-reference #306/#287).
        http.stub(
            samlAction,
            statusCode: 200,
            body: """
            <form action="\(confirmAction.absoluteString)">
            <input type="hidden" name="selected-aktoer" value="KONTAKT" />
            <button id="confirmation-button">Continue</button>
            </form>
            """
        )
        http.stub(confirmAction, statusCode: 302, location: callback)
        // After the code is minted the walk warms the web session by loading
        // the portal, so the sensitive-endpoint cookies (Csrfp-Token) are set.
        http.stub(portal, statusCode: 200, body: "<html><body>Aula</body></html>")

        let result = try await AulaFormWalker.walk(
            firstForm: AulaHTMLForm(
                action: samlAction.absoluteString,
                fields: ["SAMLResponse": "resp"]
            ),
            formPageURL: #require(URL(string: "https://login.aula.dk/some-page")),
            cookies: [],
            authorization: authorization,
            redirectHost: redirectHost,
            http: http,
            urlSession: FakeURLProtocol.fakeSession()
        )

        #expect(result.tokens?.accessToken == "tok")
        #expect(http.requests.map(\.url) == [samlAction, confirmAction, portal])
        #expect(http.requests.dropLast().last?.form["selected-aktoer"] == "KONTAKT")
    }

    @Test func succeedsCookieOnlyOnReachingPortal() async throws {
        let authorization = try EiginSDK.Experimental.OAuth.Authorization(config: config())
        let acs =
            try #require(
                URL(
                    string: "https://login.aula.dk/simplesaml/module.php/saml/sp/saml2-acs.php/app-level3-sp"
                )
            )
        let portal = try #require(URL(string: "https://www.aula.dk/portal/"))
        // The real browser login ends here: no OAuth code, just the aula.dk
        // web-session cookies. Reaching the portal *is* success — the walk
        // returns the jar and lets the verifier judge it, rather than chasing
        // a callback the web flow never produces.
        let http = FakeAulaFormWalkerHTTP()
        http.stub(acs, statusCode: 303, location: portal)
        http.stub(portal, statusCode: 200, body: "<html><body>Aula</body></html>")
        let sessionCookie = try #require(HTTPCookie(properties: [
            .name: "PHPSESSID",
            .value: "sess1",
            .domain: ".aula.dk",
            .path: "/",
        ]))

        let result = try await AulaFormWalker.walk(
            firstForm: AulaHTMLForm(action: acs.absoluteString, fields: ["SAMLResponse": "resp"]),
            formPageURL: #require(URL(string: "https://broker.unilogin.dk/page")),
            cookies: [sessionCookie],
            authorization: authorization,
            redirectHost: redirectHost,
            http: http
        )

        #expect(result.tokens == nil)
        #expect(result.cookies.contains { $0.name == "PHPSESSID" && $0.value == "sess1" })
        // Stopped at the portal — never issued a further request.
        #expect(http.requests.map(\.url) == [acs, portal])
    }

    @Test func throwsOnStateMismatch() async throws {
        let authorization = try EiginSDK.Experimental.OAuth.Authorization(config: config())
        let action = try #require(URL(string: "https://broker.unilogin.dk/endpoint"))
        let callback = try #require(URL(string: "https://\(redirectHost)?code=abc&state=wrong"))
        let http = FakeAulaFormWalkerHTTP()
        http.stub(action, statusCode: 302, location: callback)

        await #expect(throws: (any Error).self) {
            _ = try await AulaFormWalker.walk(
                firstForm: AulaHTMLForm(action: action.absoluteString, fields: [:]),
                formPageURL: #require(URL(string: "https://nemlog-in.mitid.dk/")),
                cookies: [],
                authorization: authorization,
                redirectHost: redirectHost,
                http: http
            )
        }
    }

    @Test func throwsWhenPageHasNeitherFormNorCallback() async throws {
        let authorization = try EiginSDK.Experimental.OAuth.Authorization(config: config())
        let action = try #require(URL(string: "https://broker.unilogin.dk/endpoint"))
        let http = FakeAulaFormWalkerHTTP()
        http.stub(action, statusCode: 200, body: "<html><body>Dead end</body></html>")

        await #expect(throws: AulaConnectionError.sessionRejected) {
            _ = try await AulaFormWalker.walk(
                firstForm: AulaHTMLForm(action: action.absoluteString, fields: [:]),
                formPageURL: #require(URL(string: "https://nemlog-in.mitid.dk/")),
                cookies: [],
                authorization: authorization,
                redirectHost: redirectHost,
                http: http
            )
        }
    }

    @Test func givesUpAfterExceedingHopLimit() async throws {
        let authorization = try EiginSDK.Experimental.OAuth.Authorization(config: config())
        // A form that just posts to itself forever — never resolves, so the
        // walk must bail rather than loop indefinitely.
        let action = try #require(URL(string: "https://broker.unilogin.dk/loop"))
        let http = FakeAulaFormWalkerHTTP()
        http.stub(
            action,
            statusCode: 200,
            body: """
            <form action="\(action.absoluteString)">
            <input type="hidden" name="loop" value="1" />
            </form>
            """
        )

        await #expect(throws: (any Error).self) {
            _ = try await AulaFormWalker.walk(
                firstForm: AulaHTMLForm(action: action.absoluteString, fields: ["loop": "1"]),
                formPageURL: #require(URL(string: "https://nemlog-in.mitid.dk/")),
                cookies: [],
                authorization: authorization,
                redirectHost: redirectHost,
                http: http
            )
        }
    }
}
