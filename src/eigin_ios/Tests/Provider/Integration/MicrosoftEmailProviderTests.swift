@testable import Eigin
import Foundation
import Testing

/// Verifies ``MicrosoftEmailProvider`` request shape and response mapping
/// against Microsoft Graph, using a fake `URLSession` — no live network calls.
@Suite("MicrosoftEmailProvider")
struct MicrosoftEmailProviderTests {
    private static let base = "https://graph.microsoft.com/v1.0/me"
    private static let summarySelect =
        "id,conversationId,subject,bodyPreview,from,receivedDateTime"
    private static let messageSelect =
        "id,conversationId,subject,from,toRecipients,receivedDateTime,body"

    private let integrationID = UUID()

    private func makeProvider(
        session: URLSession,
        accountAddress: String = "me@outlook.com"
    ) -> MicrosoftEmailProvider {
        MicrosoftEmailProvider(
            integrationID: integrationID,
            oauthService: FakeIntegrationOAuthService(),
            oauthConfig: ProviderOAuthConfig(
                authorizationEndpoint: URL(
                    string: "https://login.microsoftonline.com/consumers/oauth2/v2.0/authorize"
                )!,
                tokenEndpoint: URL(
                    string: "https://login.microsoftonline.com/consumers/oauth2/v2.0/token"
                )!,
                clientID: "client-123"
            ),
            accountAddress: accountAddress,
            urlSession: session
        )
    }

    @Test func discoversAndFetchesOnlySelectedFileAttachment() async throws {
        let session = FakeURLProtocol.fakeSession()
        FakeURLProtocol.stubResponse(
            for: "\(Self.base)/messages/attachment-mail/attachments?$select=id,name,contentType,size,isInline",
            data: Data(
                ##"{"value":[{"@odata.type":"#microsoft.graph.fileAttachment","id":"file-1","name":"invoice.txt","contentType":"text/plain","size":12},{"@odata.type":"#microsoft.graph.referenceAttachment","id":"link-1","name":"cloud","contentType":"application/pdf"}]}"##
                    .utf8
            ),
            statusCode: 200
        )
        FakeURLProtocol.stubResponse(
            for: "\(Self.base)/messages/attachment-mail/attachments/file-1/$value",
            data: Data("Invoice 123".utf8),
            statusCode: 200
        )
        let provider = makeProvider(session: session)
        let result = try await provider.fetchAttachment(
            messageID: "attachment-mail",
            attachmentID: "file-1"
        )
        #expect(String(data: result.data, encoding: .utf8) == "Invoice 123")
        let unsupported = try await provider.fetchAttachment(
            messageID: "attachment-mail",
            attachmentID: "link-1"
        )
        #expect(!unsupported.metadata.readable)
        #expect(unsupported.data.isEmpty)
        await #expect(throws: EmailProviderError.self) {
            try await provider.fetchAttachment(
                messageID: "attachment-mail",
                attachmentID: "unknown"
            )
        }
    }

    @Test func rejectsCrossOriginAttachmentPagination() async throws {
        let session = FakeURLProtocol.fakeSession()
        FakeURLProtocol.stubResponse(
            for: "\(Self.base)/messages/hostile/attachments?$select=id,name,contentType,size,isInline",
            data: Data(#"{"value":[],"@odata.nextLink":"https://example.com/steal"}"#.utf8),
            statusCode: 200
        )
        await #expect(throws: EmailProviderError.self) {
            try await makeProvider(session: session).fetchAttachment(
                messageID: "hostile",
                attachmentID: "a"
            )
        }
    }

    @Test func discoversNestedFoldersAndPages() async throws {
        let session = FakeURLProtocol.fakeSession()
        let next = "\(Self.base)/mailFolders?$skip=1"
        let childNext = "\(Self.base)/mailFolders/parent/childFolders?$skip=1"
        FakeURLProtocol.stubResponse(
            for: "\(Self.base)/mailFolders",
            data: Data(
                "{\"value\":[{\"id\":\"parent\",\"displayName\":\"Work\",\"childFolderCount\":1}],\"@odata.nextLink\":\"\(next)\"}"
                    .utf8
            ),
            statusCode: 200
        )
        FakeURLProtocol.stubResponse(
            for: next,
            data: Data(#"{"value":[{"id":"sent","displayName":"Sent","childFolderCount":0}]}"#
                .utf8),
            statusCode: 200
        )
        FakeURLProtocol.stubResponse(
            for: "\(Self.base)/mailFolders/parent/childFolders",
            data: Data(
                "{\"value\":[{\"id\":\"child\",\"displayName\":\"Receipts\",\"parentFolderId\":\"parent\",\"childFolderCount\":0}],\"@odata.nextLink\":\"\(childNext)\"}"
                    .utf8
            ),
            statusCode: 200
        )
        FakeURLProtocol.stubResponse(
            for: childNext,
            data: Data(
                #"{"value":[{"id":"child-2","displayName":"Invoices","parentFolderId":"parent","childFolderCount":0}]}"#
                    .utf8
            ),
            statusCode: 200
        )
        let folders = try await makeProvider(session: session).listFolders()
        #expect(folders.map(\.id) == ["parent", "sent", "child", "child-2"])
        #expect(folders.last?.parentID == "parent")
    }

    @Test(arguments: ["folder-1", "folder/with?reserved#chars%+="])
    func scopesMessagesAndSearchToFolder(folderID: String) async throws {
        let session = FakeURLProtocol.fakeSession()
        let encodedID = folderID == "folder-1" ? "folder-1" : "folder%2Fwith%3Freserved%23chars%25%2B%3D"
        let endpoint = "\(Self.base)/mailFolders/\(encodedID)/messages"
        let searchNext = "\(endpoint)?$search=%22invoice%22&$skiptoken=opaque"
        let next = "\(endpoint)?$skip=5"
        FakeURLProtocol.stubResponse(
            for: "\(endpoint)?$top=5&$select=\(Self.summarySelect)",
            data: Data("{\"value\":[],\"@odata.nextLink\":\"\(next)\"}".utf8),
            statusCode: 200
        )
        FakeURLProtocol.stubResponse(for: next, data: Data(#"{"value":[]}"#.utf8), statusCode: 200)
        FakeURLProtocol.stubResponse(
            for: "\(endpoint)?$top=5&$select=\(Self.summarySelect)&$search=%22invoice%22",
            data: Data("{\"value\":[],\"@odata.nextLink\":\"\(searchNext)\"}".utf8),
            statusCode: 200
        )
        FakeURLProtocol.stubResponse(
            for: searchNext,
            data: Data(#"{"value":[{"id":"match"}]}"#.utf8),
            statusCode: 200
        )
        let provider = makeProvider(session: session)
        let first = try await provider.listEmails(
            folderID: folderID,
            maxResults: 5,
            pageToken: nil
        )
        #expect(first.nextPageToken == next)
        let second = try await provider.listEmails(
            folderID: folderID,
            maxResults: 5,
            pageToken: first.nextPageToken
        )
        #expect(second.nextPageToken == nil)
        let search = try await provider.searchEmails(
            query: "invoice",
            folderID: folderID,
            maxResults: 5,
            pageToken: nil
        )
        #expect(search.nextPageToken == searchNext)
        let nextSearch = try await provider.searchEmails(
            query: "invoice",
            folderID: folderID,
            maxResults: 5,
            pageToken: search.nextPageToken
        )
        #expect(nextSearch.messages.map(\.id) == ["match"])
        #expect(nextSearch.nextPageToken == nil)
    }

    @Test func listEmailsFetchesAllSummariesInOneCall() async throws {
        let session = FakeURLProtocol.fakeSession()
        FakeURLProtocol.stubResponse(
            for: "\(Self.base)/messages?$top=10&$select=\(Self.summarySelect)",
            data: Data("""
            {
              "value": [
                {
                  "id": "m1",
                  "conversationId": "t1",
                  "subject": "Hi — æøå “quotes”",
                  "bodyPreview": "hello there",
                  "from": {"emailAddress": {"address": "alice@outlook.com"}},
                  "receivedDateTime": "2026-01-01T00:00:00Z"
                }
              ]
            }
            """.utf8),
            statusCode: 200
        )

        let provider = makeProvider(session: session)
        let page = try await provider.listEmails(maxResults: 10, pageToken: nil)

        #expect(page.messages.count == 1)
        #expect(page.messages[0].id == "m1")
        #expect(page.messages[0].threadID == "t1")
        #expect(page.messages[0].from == "alice@outlook.com")
        #expect(page.messages[0].subject == "Hi — æøå “quotes”")
        #expect(page.messages[0].snippet == "hello there")
        #expect(page.nextPageToken == nil)
    }

    @Test func listEmailsCarriesNextLinkAndForwardsItVerbatimOnTheNextCall() async throws {
        let session = FakeURLProtocol.fakeSession()
        let nextLink = "\(Self.base)/messages?$top=10&$select=\(Self.summarySelect)&$skip=10"
        FakeURLProtocol.stubResponse(
            for: "\(Self.base)/messages?$top=10&$select=\(Self.summarySelect)",
            data: Data("{\"value\":[],\"@odata.nextLink\":\"\(nextLink)\"}".utf8),
            statusCode: 200
        )
        FakeURLProtocol.stubResponse(
            for: nextLink,
            data: Data(#"{"value":[]}"#.utf8),
            statusCode: 200
        )

        let provider = makeProvider(session: session)
        let firstPage = try await provider.listEmails(maxResults: 10, pageToken: nil)
        #expect(firstPage.nextPageToken == nextLink)

        let secondPage = try await provider.listEmails(
            maxResults: 10,
            pageToken: firstPage.nextPageToken
        )
        #expect(secondPage.nextPageToken == nil)
    }

    @Test func searchEmailsIncludesQuotedSearchParam() async throws {
        let session = FakeURLProtocol.fakeSession()
        FakeURLProtocol.stubResponse(
            for: "\(Self.base)/messages?$top=5&$select=\(Self.summarySelect)&$search=%22invoice%22",
            data: Data(#"{"value":[]}"#.utf8),
            statusCode: 200
        )

        let provider = makeProvider(session: session)
        let page = try await provider.searchEmails(query: "invoice", maxResults: 5, pageToken: nil)

        #expect(page.messages.isEmpty)
    }

    @Test func readEmailDecodesPlainTextBody() async throws {
        let session = FakeURLProtocol.fakeSession()
        FakeURLProtocol.stubResponse(
            for: "\(Self.base)/messages/m1/attachments?$select=id,name,contentType,size,isInline",
            data: Data(#"{"value":[]}"#.utf8),
            statusCode: 200
        )
        FakeURLProtocol.stubResponse(
            for: "\(Self.base)/messages/m1?$select=\(Self.messageSelect)",
            data: Data("""
            {
              "id": "m1",
              "conversationId": "t1",
              "subject": "Hi — æøå “quotes”",
              "from": {"emailAddress": {"address": "alice@outlook.com"}},
              "toRecipients": [{"emailAddress": {"address": "me@outlook.com"}}],
              "receivedDateTime": "2026-01-01T00:00:00Z",
              "body": {"contentType": "text", "content": "Hello from Graph — æøå ‘quotes’"}
            }
            """.utf8),
            statusCode: 200
        )

        let provider = makeProvider(session: session)
        let message = try await provider.readEmail(id: "m1")

        #expect(message.subject == "Hi — æøå “quotes”")
        #expect(message.from == "alice@outlook.com")
        #expect(message.to == ["me@outlook.com"])
        #expect(message.body == "Hello from Graph — æøå ‘quotes’")
        #expect(message.threadID == "t1")
    }

    @Test func sendEmailPostsToSendMailAndSynthesizesTheSentMessage() async throws {
        let session = FakeURLProtocol.fakeSession()
        FakeURLProtocol.stubResponse(
            for: "\(Self.base)/sendMail",
            data: Data(),
            statusCode: 202
        )

        let provider = makeProvider(session: session, accountAddress: "me@outlook.com")
        let sent = try await provider.sendEmail(
            to: ["bob@example.com"], cc: [], subject: "Hi — æøå “quotes”",
            body: "Body — æøå ‘quotes’"
        )

        // No real id: sendMail is fire-and-forget, so this is synthesized from
        // what was submitted rather than read back from the server.
        #expect(sent.id.isEmpty)
        #expect(sent.from == "me@outlook.com")
        #expect(sent.to == ["bob@example.com"])
        #expect(sent.subject == "Hi — æøå “quotes”")
        #expect(sent.body == "Body — æøå ‘quotes’")

        let requestBody = try #require(FakeURLProtocol
            .lastRequestBody(for: "\(Self.base)/sendMail"))
        let json = try JSONSerialization.jsonObject(with: requestBody) as? [String: Any]
        let message = try #require(json?["message"] as? [String: Any])
        #expect(message["subject"] as? String == "Hi — æøå “quotes”")
        let body = try #require(message["body"] as? [String: Any])
        #expect(body["content"] as? String == "Body — æøå ‘quotes’")
        let to = try #require(message["toRecipients"] as? [[String: Any]])
        let toAddress = (to.first?["emailAddress"] as? [String: Any])?["address"] as? String
        #expect(toAddress == "bob@example.com")
    }

    @Test func replyEmailReadsOriginalThenPostsCommentToTheReplyAction() async throws {
        let session = FakeURLProtocol.fakeSession()
        FakeURLProtocol.stubResponse(
            for: "\(Self.base)/messages/m1/attachments?$select=id,name,contentType,size,isInline",
            data: Data(#"{"value":[]}"#.utf8),
            statusCode: 200
        )
        FakeURLProtocol.stubResponse(
            for: "\(Self.base)/messages/m1?$select=\(Self.messageSelect)",
            data: Data("""
            {
              "id": "m1",
              "conversationId": "t1",
              "subject": "Original — æøå",
              "from": {"emailAddress": {"address": "alice@outlook.com"}},
              "receivedDateTime": "2026-01-01T00:00:00Z",
              "body": {"contentType": "text", "content": "hi"}
            }
            """.utf8),
            statusCode: 200
        )
        FakeURLProtocol.stubResponse(
            for: "\(Self.base)/messages/m1/reply",
            data: Data(),
            statusCode: 202
        )

        let provider = makeProvider(session: session, accountAddress: "me@outlook.com")
        let sent = try await provider.replyEmail(messageID: "m1", body: "Thanks — æøå!")

        // No real id, same reason as sendEmail — the reply action doesn't
        // return one either. threadID/from/to come from the original message
        // and the connected account, not the server response.
        #expect(sent.id.isEmpty)
        #expect(sent.threadID == "t1")
        #expect(sent.from == "me@outlook.com")
        #expect(sent.to == ["alice@outlook.com"])
        #expect(sent.subject == "Re: Original — æøå")
        #expect(sent.body == "Thanks — æøå!")

        let requestBody = try #require(
            FakeURLProtocol.lastRequestBody(for: "\(Self.base)/messages/m1/reply")
        )
        let json = try JSONSerialization.jsonObject(with: requestBody) as? [String: Any]
        #expect(json?["comment"] as? String == "Thanks — æøå!")
    }

    @Test func missingTokenFlagsTheIntegrationForReconnect() async throws {
        let session = FakeURLProtocol.fakeSession()
        let oauth = FakeIntegrationOAuthService()
        oauth.token = nil
        let health = RecordingHealthReporter()
        let provider = try MicrosoftEmailProvider(
            integrationID: integrationID,
            oauthService: oauth,
            oauthConfig: ProviderOAuthConfig(
                authorizationEndpoint: #require(URL(
                    string: "https://login.microsoftonline.com/consumers/oauth2/v2.0/authorize"
                )),
                tokenEndpoint: #require(URL(
                    string: "https://login.microsoftonline.com/consumers/oauth2/v2.0/token"
                )),
                clientID: "client-123"
            ),
            accountAddress: "me@outlook.com",
            urlSession: session,
            healthMonitor: health
        )

        do {
            _ = try await provider.listEmails(maxResults: 10, pageToken: nil)
            Issue.record("Expected .notAuthenticated")
        } catch let error as EmailProviderError {
            guard case .notAuthenticated = error else {
                Issue.record("Expected .notAuthenticated, got \(error)")
                return
            }
        } catch {
            Issue.record("Expected .notAuthenticated, got \(error)")
        }
        #expect(health.marked == [integrationID])
    }
}
