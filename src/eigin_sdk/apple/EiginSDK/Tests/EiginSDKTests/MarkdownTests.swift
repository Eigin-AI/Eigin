import EiginSDK
import Foundation
import Testing

struct MarkdownTests {
    @Test func convertsAndLimitsPageContent() throws {
        let base = try #require(URL(string: "https://example.org/page"))
        let html = "<p><a href='/guide'>Guide</a></p><p>More words here</p>"
        let first = "[Guide](https://example.org/guide)"
        let limit = first.count + 3
        let page = EiginSDK.Markdown.convert(html, baseURL: base, limit: limit)
        #expect(page.markdown == first)
        #expect(page.wasTruncated)
        #expect(!EiginSDK.Markdown.convert(html, baseURL: base, limit: nil).wasTruncated)
        #expect(!EiginSDK.Markdown.truncate("a👩🏽‍💻b", limit: 3).wasTruncated)
        #expect(EiginSDK.Markdown.truncate("a👩🏽‍💻b", limit: 2).wasTruncated)
        #expect(page.warnings == ["Content truncated to \(limit) characters."])
        #expect(EiginSDK.Markdown.truncate("a👩🏽‍💻b", limit: 2).markdown == "a👩🏽‍💻")
    }
}
