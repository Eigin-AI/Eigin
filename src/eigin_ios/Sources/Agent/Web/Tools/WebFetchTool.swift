import EiginSDK
import Foundation

struct WebFetchTool: Tool {
    static let capability = ToolCapability(
        kind: .builtIn, key: "web_fetch",
        displayName: Localized.Tools.Web.fetch,
        description: Localized.Tools.Description.webFetch,
        defaultPermissionLevel: .ask, category: .web
    )

    let name = "web_fetch"
    var isSmallContext: Bool = false

    /// Maximum content length in small-context mode (~500 tokens).
    /// Enough for a key paragraph or article intro without filling Gemma's 8k window.
    static let smallContextOutputLength = 2000
    var displayName: String {
        Self.capability.displayName
    }

    var capabilities: [ToolCapability] {
        [Self.capability]
    }

    var category: ToolCapability.Category {
        .web
    }

    var defaultPermissionLevel: ToolPermissionLevel {
        .ask
    }

    let onBrowse: BrowseHandler?

    /// File extensions identifying binary or media content, which web_fetch cannot
    /// return as text. MIME checks in the headless path cover extension-less URLs.
    private static let binaryExtensions: Set<String> = [
        // Images
        "png", "jpg", "jpeg", "gif", "webp", "avif", "heic", "svg", "bmp", "tiff", "ico",
        // Video
        "mp4", "webm", "mov", "avi", "mkv",
        // Audio
        "mp3", "wav", "ogg", "m4a", "flac", "aac",
        // Documents
        "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx",
        // Archives
        "zip", "gz", "tar", "rar", "7z",
        // Fonts
        "woff", "woff2", "ttf", "otf",
    ]

    private let allowsHeadless: @Sendable (URL) async -> Bool

    init(
        allowsHeadless: @escaping @Sendable (URL) async -> Bool = RobotsTxtChecker.isAllowed,
        onBrowse: BrowseHandler? = nil
    ) {
        self.allowsHeadless = allowsHeadless
        self.onBrowse = onBrowse
    }

    func screeningPolicy(for call: ToolCall) -> EiginSDK.Experimental.Agent.ResultPolicy? {
        .init(fields: [
            .init(name: "url", origin: .unknown, sources: []),
            .init(
                name: "content",
                origin: .external,
                sources: WebScreeningSources.validatedRequestedURL(call)
            ),
        ], errorOrigin: nil)
    }

    func definition() -> ToolDefinition {
        ToolDefinition(
            name: name,
            description: "Fetch a web page to get its content.",
            parameters: JSONSchema(
                type: "object",
                properties: [
                    "url": .init(
                        type: "string",
                        description: "The URL to fetch (http or https)."
                    ),
                ],
                required: ["url"]
            )
        )
    }

    func disclosure(for toolCall: ToolCall) -> ToolDisclosure? {
        guard let url = ToolHelpers.stringArgument(toolCall, "url") else { return nil }
        return ToolDisclosure(
            actionPhrase: Localized.Permission.Disclosure.fetchPageFrom,
            detail: .inline(url)
        )
    }

    @MainActor func execute(_ toolCall: ToolCall, agent: Agent) async -> ToolResult {
        let id = toolCall.id

        guard let args = ToolHelpers.parseArguments(toolCall.function.arguments) else {
            return ToolResult(
                toolCallID: id,
                content: ToolHelpers.output(errors: ["Invalid JSON arguments"]),
                isError: true, errorOrigin: .system
            )
        }
        guard let urlString = args["url"] as? String, !urlString.isEmpty else {
            return ToolResult(
                toolCallID: id,
                content: ToolHelpers.output(errors: ["Missing or empty 'url' parameter"]),
                isError: true, errorOrigin: .system
            )
        }
        guard let url = URL(string: urlString) else {
            return ToolResult(
                toolCallID: id,
                content: ToolHelpers.output(errors: ["Invalid URL: \(urlString)"]),
                isError: true
            )
        }
        guard let scheme = url.scheme?.lowercased(), scheme == "http" || scheme == "https" else {
            return ToolResult(
                toolCallID: id,
                content: ToolHelpers.output(errors: ["Only http and https URLs are supported"]),
                isError: true, errorOrigin: .system
            )
        }

        // Binary or media URLs can't be extracted as text and never open the browsing sheet.
        if Self.binaryExtensions.contains(url.pathExtension.lowercased()) {
            return ToolResult(
                toolCallID: id,
                content: ToolHelpers.output(errors: [
                    "This URL points to binary or media content (.\(url.pathExtension)) and "
                        + "cannot be fetched as text.",
                ]),
                isError: true
            )
        }

        if await allowsHeadless(url) {
            return await fetchPage(url: url, urlString: urlString, id: id)
        }
        return await browsePage(url: url, urlString: urlString, id: id)
    }

    @MainActor private func fetchPage(url: URL, urlString: String, id: String) async -> ToolResult {
        do {
            let limit = isSmallContext ? Self.smallContextOutputLength : HTMLSanitizer
                .maxOutputLength
            let (text, warnings) = try await HTMLSanitizer.fetchAndSanitize(url: url, limit: limit)
            let result: [String: Any] = ["url": urlString, "content": text]
            return ToolResult(
                toolCallID: id,
                content: ToolHelpers.output(
                    result: result,
                    warnings: warnings.isEmpty ? nil : warnings
                ),
                isError: false
            )
        } catch {
            return ToolResult(
                toolCallID: id,
                content: ToolHelpers.output(errors: [error.localizedDescription]),
                isError: true
            )
        }
    }

    @MainActor private func browsePage(
        url: URL,
        urlString: String,
        id: String
    ) async -> ToolResult {
        // Site blocks bots — need visible browsing
        guard let onBrowse else {
            return ToolResult(
                toolCallID: id,
                content: ToolHelpers
                    .output(errors: ["Cannot access this page — open the app to browse."]),
                isError: true
            )
        }

        let request = BrowsingRequest(
            url: url,
            toolDisplayName: Self.capability.displayName
        )
        let browsingResult = await onBrowse(request)

        switch browsingResult {
        case .success(var text):
            var warnings: [String] = []
            if isSmallContext {
                let outcome = EiginSDK.Markdown.truncate(
                    text,
                    limit: Self.smallContextOutputLength
                )
                text = outcome.markdown
                warnings = outcome.warnings
            }
            let result: [String: Any] = ["url": urlString, "content": text]
            return ToolResult(
                toolCallID: id,
                content: ToolHelpers.output(
                    result: result,
                    warnings: warnings.isEmpty ? nil : warnings
                ),
                isError: false
            )
        case .error(let message):
            return ToolResult(
                toolCallID: id,
                content: ToolHelpers.output(errors: [message]),
                isError: true
            )
        case .cancelled:
            return ToolResult(
                toolCallID: id,
                content: ToolHelpers.output(errors: ["Browsing was cancelled."]),
                isError: true
            )
        }
    }
}
