import CoreFoundation
import Foundation
import SwiftMail

/// An ``EmailProvider`` backend for Gmail, using its REST API.
///
/// Handles plain-text bodies only; HTML-only messages fall back to the snippet.
struct GmailEmailProvider: EmailProvider {
    let integrationID: UUID
    let oauthService: any IntegrationOAuthService
    let oauthConfig: ProviderOAuthConfig
    let urlSession: URLSession
    /// Told when authentication is definitively dead (no stored token), so the
    /// Connections UI can flag the reconnect nudge.
    let healthMonitor: (any IntegrationHealthReporter)?

    private static let baseURL = URL(string: "https://gmail.googleapis.com/gmail/v1/users/me")!

    init(
        integrationID: UUID,
        oauthService: any IntegrationOAuthService,
        oauthConfig: ProviderOAuthConfig,
        urlSession: URLSession = .shared,
        healthMonitor: (any IntegrationHealthReporter)? = nil
    ) {
        self.integrationID = integrationID
        self.oauthService = oauthService
        self.oauthConfig = oauthConfig
        self.urlSession = urlSession
        self.healthMonitor = healthMonitor
    }

    // MARK: - EmailProvider

    func listFolders() async throws -> [EmailFolder] {
        let token = try await accessToken()
        let data = try await get(Self.baseURL.appendingPathComponent("labels"), token: token)
        let response = try JSONDecoder().decode(GmailLabelList.self, from: data)
        return (response.labels ?? []).map { EmailFolder(id: $0.id, name: $0.name, parentID: nil) }
    }

    var searchQueryDescription: String {
        "Search this Gmail account using Gmail search syntax, e.g. from:alice@example.com subject:invoice."
    }

    func listEmails(
        folderID: String? = nil,
        maxResults: Int,
        pageToken: String?
    ) async throws -> EmailPage {
        try await search(
            query: nil,
            maxResults: maxResults,
            pageToken: pageToken,
            folderID: folderID
        )
    }

    func searchEmails(
        query: String,
        folderID: String? = nil,
        maxResults: Int,
        pageToken: String?
    ) async throws -> EmailPage {
        try await search(
            query: query,
            maxResults: maxResults,
            pageToken: pageToken,
            folderID: folderID
        )
    }

    func readEmail(id: String) async throws -> EmailMessage {
        let token = try await accessToken()
        var components = URLComponents(
            url: Self.baseURL.appendingPathComponent("messages/\(id)"),
            resolvingAgainstBaseURL: false
        )!
        components.queryItems = [URLQueryItem(name: "format", value: "full")]
        let data = try await get(components.url!, token: token)
        let raw = try JSONDecoder().decode(GmailMessage.self, from: data)
        return raw.toEmailMessage()
    }

    func fetchAttachment(
        messageID: String,
        attachmentID: String
    ) async throws -> EmailAttachmentContent {
        let deadline = Date().addingTimeInterval(EmailAttachmentLimits.downloadSeconds)
        let token = try await accessToken()
        var components = URLComponents(
            url: AttachmentDownload.url(Self.baseURL, segments: ["messages", messageID]),
            resolvingAgainstBaseURL: false
        )!
        components.queryItems = [URLQueryItem(name: "format", value: "full")]
        let messageData = try await AttachmentDownload.get(
            components.url!,
            token: token,
            session: urlSession,
            deadline: deadline
        )
        let message = try JSONDecoder().decode(GmailMessage.self, from: messageData)
        guard let part = message.payload?.attachmentParts
            .first(where: { $0.attachment?.id == attachmentID }),
            let metadata = part.attachment else { throw EmailProviderError.notFound }
        guard metadata.readable else { return EmailAttachmentContent(
            metadata: metadata,
            data: Data()
        ) }
        if let size = metadata.sizeBytes, size > EmailAttachmentLimits.decodedBytes {
            throw EmailProviderError.requestFailed("Attachment exceeds the 10 MiB reading limit.")
        }
        let encoded: String?
        if let remoteID = part.body?.attachmentId {
            let url = AttachmentDownload.url(
                Self.baseURL,
                segments: ["messages", messageID, "attachments", remoteID]
            )
            let data = try await AttachmentDownload.get(
                url,
                token: token,
                session: urlSession,
                deadline: deadline
            )
            encoded = try JSONDecoder().decode(GmailMessage.GmailBody.self, from: data).data
        } else {
            encoded = part.body?.data
        }
        guard let encoded, let data = GmailMessage.decodeBytes(encoded) else {
            throw EmailProviderError.requestFailed("Attachment contains invalid base64url data.")
        }
        try EmailAttachmentLimits.validate(data)
        return EmailAttachmentContent(metadata: metadata, data: data)
    }

    func sendEmail(
        to: [String],
        cc: [String],
        subject: String,
        body: String
    ) async throws -> EmailMessage {
        let token = try await accessToken()
        let rfc822 = Self.buildRFC822(to: to, cc: cc, subject: subject, body: body)
        let sentID = try await send(raw: rfc822, token: token)
        return try await readEmail(id: sentID)
    }

    func replyEmail(messageID: String, body: String) async throws -> EmailMessage {
        let original = try await readEmail(id: messageID)
        let token = try await accessToken()
        let subject = original.subject.hasPrefix("Re:") ? original.subject : "Re: \(original.subject)"
        let rfc822 = Self.buildRFC822(
            to: [original.from],
            cc: [],
            subject: subject,
            body: body,
            inReplyTo: messageID,
            threadID: original.threadID
        )
        let sentID = try await send(raw: rfc822, token: token, threadID: original.threadID)
        return try await readEmail(id: sentID)
    }

    // MARK: - Private

    private func accessToken() async throws -> String {
        guard let token = try await oauthService.validToken(
            config: oauthConfig,
            integrationID: integrationID
        ) else {
            healthMonitor?.markNeedsReconnect(integrationID)
            throw EmailProviderError.notAuthenticated
        }
        return token
    }

    private func search(
        query: String?,
        maxResults: Int,
        pageToken: String?,
        folderID: String? = nil
    ) async throws -> EmailPage {
        let token = try await accessToken()
        var components = URLComponents(
            url: Self.baseURL.appendingPathComponent("messages"),
            resolvingAgainstBaseURL: false
        )!
        var items = [URLQueryItem(name: "maxResults", value: "\(maxResults)")]
        if let folderID {
            items.append(URLQueryItem(name: "labelIds", value: folderID))
            if folderID == "SPAM" || folderID == "TRASH" {
                items.append(URLQueryItem(name: "includeSpamTrash", value: "true"))
            }
        }
        if let query {
            items.append(URLQueryItem(name: "q", value: query))
        }
        if let pageToken {
            items.append(URLQueryItem(name: "pageToken", value: pageToken))
        }
        components.queryItems = items

        let data = try await get(components.url!, token: token)
        let list = try JSONDecoder().decode(GmailMessageList.self, from: data)

        // Fetch each message's metadata concurrently rather than one at a time —
        // sequential requests here would mean up to `maxResults` serial round
        // trips before returning a single list/search call.
        let refs = list.messages ?? []
        let summaries = try await withThrowingTaskGroup(of: (Int, EmailSummary).self) { group in
            for (index, ref) in refs.enumerated() {
                group.addTask {
                    let summary = try await fetchSummary(id: ref.id, token: token)
                    return (index, summary)
                }
            }
            var indexed: [(Int, EmailSummary)] = []
            for try await result in group {
                indexed.append(result)
            }
            return indexed.sorted { $0.0 < $1.0 }.map(\.1)
        }

        return EmailPage(messages: summaries, nextPageToken: list.nextPageToken)
    }

    private func fetchSummary(id: String, token: String) async throws -> EmailSummary {
        var metaComponents = URLComponents(
            url: Self.baseURL.appendingPathComponent("messages/\(id)"),
            resolvingAgainstBaseURL: false
        )!
        metaComponents.queryItems = [
            URLQueryItem(name: "format", value: "metadata"),
            URLQueryItem(name: "metadataHeaders", value: "Subject"),
            URLQueryItem(name: "metadataHeaders", value: "From"),
            URLQueryItem(name: "metadataHeaders", value: "Date"),
        ]
        let metaData = try await get(metaComponents.url!, token: token)
        let meta = try JSONDecoder().decode(GmailMessage.self, from: metaData)
        return EmailSummary(
            id: meta.id,
            threadID: meta.threadId,
            from: meta.header("From") ?? "",
            subject: meta.header("Subject")?.decodeMIMEHeader() ?? "",
            snippet: meta.snippet ?? "",
            date: meta.header("Date") ?? ""
        )
    }

    private func send(raw: String, token: String, threadID: String? = nil) async throws -> String {
        var request = URLRequest(url: Self.baseURL.appendingPathComponent("messages/send"))
        request.httpMethod = "POST"
        request.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        var body: [String: Any] = ["raw": Data(raw.utf8).base64URLEncodedString()]
        if let threadID {
            body["threadId"] = threadID
        }
        request.httpBody = try JSONSerialization.data(withJSONObject: body)

        let (data, response) = try await urlSession.data(for: request)
        guard let http = response as? HTTPURLResponse,
              (200 ... 299).contains(http.statusCode)
        else {
            let status = (response as? HTTPURLResponse)?.statusCode
            throw EmailProviderError.requestFailed(Self.errorMessage(
                status: status,
                context: "send"
            ))
        }
        let sent = try JSONDecoder().decode(GmailSendResponse.self, from: data)
        return sent.id
    }

    private func get(_ url: URL, token: String) async throws -> Data {
        var request = URLRequest(url: url)
        request.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
        let (data, response) = try await urlSession.data(for: request)
        guard let http = response as? HTTPURLResponse else {
            throw EmailProviderError.requestFailed("No response")
        }
        guard (200 ... 299).contains(http.statusCode) else {
            if http.statusCode == 404 { throw EmailProviderError.notFound }
            throw EmailProviderError.requestFailed(Self.errorMessage(
                status: http.statusCode,
                context: "read"
            ))
        }
        return data
    }

    /// Maps common Gmail error statuses to a message that tells the agent (and
    /// through it, the user) *why* the call failed — most commonly that the
    /// connected account didn't grant the scope this action needs.
    private static func errorMessage(status: Int?, context: String) -> String {
        switch status {
        case 401:
            "Gmail rejected the request as unauthorized — ask the user to reconnect Google in the Eigin app, then try again."
        case 403:
            "Gmail denied this \(context) action — the connected account likely didn't grant the scope required for it. Reconnect the integration in the Eigin app and approve the requested permissions to fix this."
        case .some(let code):
            "Gmail returned \(code) for this \(context) action."
        case nil:
            "Gmail request failed with no response."
        }
    }

    /// Builds a UTF-8 plain-text MIME message for Gmail’s raw transport.
    private static func buildRFC822(
        to: [String],
        cc: [String],
        subject: String,
        body: String,
        inReplyTo: String? = nil,
        threadID: String? = nil
    ) -> String {
        var lines = [
            "To: \(to.joined(separator: ", "))",
        ]
        if !cc.isEmpty {
            lines.append("Cc: \(cc.joined(separator: ", "))")
        }
        lines.append("Subject: \(encodedSubject(subject))")
        lines.append("MIME-Version: 1.0")
        lines.append("Content-Type: text/plain; charset=UTF-8")
        lines.append("Content-Transfer-Encoding: base64")
        if let inReplyTo {
            lines.append("In-Reply-To: <\(inReplyTo)>")
            lines.append("References: <\(inReplyTo)>")
        }
        lines.append("")
        lines.append(Data(body.utf8).base64EncodedString(options: [
            .lineLength76Characters,
            .endLineWithCarriageReturn,
            .endLineWithLineFeed,
        ]))
        return lines.joined(separator: "\r\n")
    }

    private static func encodedSubject(_ subject: String) -> String {
        let subject = subject.replacingOccurrences(of: "\r", with: " ")
            .replacingOccurrences(of: "\n", with: " ")
        if subject.utf8.allSatisfy({ $0 < 128 }), subject.utf8.count <= 69 {
            return subject
        }
        // Each encoded-word fits a 78-column header and contains complete UTF-8 scalars.
        var words: [String] = []
        var chunk = Data()
        for scalar in subject.unicodeScalars {
            let bytes = Data(String(scalar).utf8)
            if chunk.count + bytes.count > 42 {
                words.append("=?UTF-8?B?\(chunk.base64EncodedString())?=")
                chunk.removeAll(keepingCapacity: true)
            }
            chunk.append(bytes)
        }
        if !chunk.isEmpty {
            words.append("=?UTF-8?B?\(chunk.base64EncodedString())?=")
        }
        return words.joined(separator: "\r\n ")
    }
}

// MARK: - Wire Models

private struct GmailMessageList: Decodable {
    let messages: [GmailMessageRef]?
    let nextPageToken: String?

    struct GmailMessageRef: Decodable {
        let id: String
        let threadId: String
    }
}

private struct GmailSendResponse: Decodable {
    let id: String
}

private struct GmailMessage: Decodable {
    let id: String
    let threadId: String
    let snippet: String?
    let payload: GmailPayload?

    struct GmailPayload: Decodable {
        let headers: [GmailHeader]?
        let body: GmailBody?
        let parts: [GmailPayload]?
        let mimeType: String?
        let partId: String?
        let filename: String?

        var isAttachment: Bool {
            !(filename ?? "").isEmpty || (mimeType.map {
                !$0.hasPrefix("multipart/") && !["text/plain", "text/html"].contains($0)
            } ?? false) || (headers ?? []).contains {
                $0.name.lowercased() == "content-disposition" && $0.value.lowercased()
                    .hasPrefix("attachment")
            }
        }

        var attachmentParts: [GmailPayload] {
            if isAttachment { return [self] }
            return (parts ?? []).flatMap(\.attachmentParts)
        }

        var attachment: EmailAttachment? {
            let contentType = headers?.first { $0.name.lowercased() == "content-type" }?.value
            return EmailAttachment(
                id: "part:\(partId ?? "")",
                filename: filename ?? "attachment",
                mimeType: contentType ?? mimeType ?? "application/octet-stream",
                sizeBytes: body?.size
            )
        }
    }

    struct GmailHeader: Decodable {
        let name: String
        let value: String
    }

    struct GmailBody: Decodable {
        let data: String?
        let attachmentId: String?
        let size: Int?
    }

    func header(_ name: String) -> String? {
        payload?.headers?.first { $0.name.caseInsensitiveCompare(name) == .orderedSame }?.value
    }

    /// Extracts the first `text/plain` part's decoded body, recursing into multipart payloads.
    private func plainTextBody() -> String? {
        guard let payload else { return nil }
        return Self.findPlainText(in: payload)
    }

    private static func findPlainText(in payload: GmailPayload) -> String? {
        guard !payload.isAttachment else { return nil }
        if payload.mimeType == "text/plain", let data = payload.body?.data {
            return decodeBase64URL(data, headers: payload.headers ?? [])
        }
        for part in payload.parts ?? [] {
            if let found = findPlainText(in: part) {
                return found
            }
        }
        return nil
    }

    /// Adapts Gmail's unpadded URL-safe alphabet for Foundation's Base64 decoder.
    static func decodeBytes(_ value: String) -> Data? {
        var base64 = value.replacingOccurrences(of: "-", with: "+").replacingOccurrences(
            of: "_",
            with: "/"
        )
        while base64.count % 4 != 0 {
            base64 += "="
        }
        return Data(base64Encoded: base64)
    }

    private static func decodeBase64URL(_ value: String, headers: [GmailHeader]) -> String? {
        guard let data = decodeBytes(value) else { return nil }
        let contentType = headers
            .first { $0.name.caseInsensitiveCompare("Content-Type") == .orderedSame }?.value ?? ""
        let charset = contentType.components(separatedBy: ";").dropFirst()
            .compactMap { parameter -> String? in
                let pair = parameter.split(separator: "=", maxSplits: 1).map {
                    $0.trimmingCharacters(in: .whitespacesAndNewlines)
                }
                guard pair.count == 2, pair[0].lowercased() == "charset" else { return nil }
                return pair[1].trimmingCharacters(in: CharacterSet(charactersIn: "\"'"))
            }.first
        guard let charset else { return String(data: data, encoding: .utf8) }
        let encoding = CFStringConvertIANACharSetNameToEncoding(charset as CFString)
        guard encoding != kCFStringEncodingInvalidId else { return nil }
        return String(
            data: data,
            encoding: String.Encoding(rawValue: CFStringConvertEncodingToNSStringEncoding(encoding))
        )
    }

    func toEmailMessage() -> EmailMessage {
        EmailMessage(
            id: id,
            threadID: threadId,
            from: header("From") ?? "",
            to: (header("To") ?? "").split(separator: ",")
                .map { $0.trimmingCharacters(in: .whitespaces) },
            subject: header("Subject")?.decodeMIMEHeader() ?? "",
            body: plainTextBody() ?? snippet ?? "",
            date: header("Date") ?? "",
            attachments: payload?.attachmentParts.compactMap(\.attachment) ?? []
        )
    }
}

private struct GmailLabelList: Decodable {
    let labels: [Label]?
    struct Label: Decodable {
        let id: String
        let name: String
    }
}
