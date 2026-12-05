import EiginSDKBindings
import Foundation

public extension EiginSDK {
    /// Portable Markdown preparation for host-provided content.
    enum Markdown {
        /// Rendered text and warnings about content removed by a limit.
        public typealias Output = MarkdownOutput

        /// Convert HTML and resolve relative links against the page URL.
        public static func convert(_ html: String, baseURL: URL? = nil, limit: Int? = nil) -> Output {
            htmlToMarkdown(html: html, baseUrl: baseURL?.absoluteString, limit: limit.map { UInt32(clamping: $0) })
        }

        /// Limit existing Markdown at a structural boundary.
        public static func truncate(_ markdown: String, limit: Int) -> Output {
            truncateMarkdown(markdown: markdown, limit: UInt32(clamping: limit))
        }
    }
}
