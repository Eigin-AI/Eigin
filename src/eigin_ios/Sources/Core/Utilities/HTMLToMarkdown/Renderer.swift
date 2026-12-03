import Foundation
import SwiftSoup

/// Walks the DOM and produces Markdown blocks (paragraphs, headings, lists…).
struct Renderer {
    let baseURL: URL?

    /// Raw text content of a node, or "" for non-text nodes.
    func textContent(of node: Node) -> String {
        (node as? TextNode)?.getWholeText() ?? ""
    }

    /// Render a run of sibling nodes as a list of block strings.
    func renderBlocks(_ nodes: [Node]) -> [String] {
        var blocks: [String] = []
        var pendingText: [String] = []

        func flushPendingText() {
            guard !pendingText.isEmpty else { return }
            blocks.append(Whitespace.collapse(pendingText.joined(separator: " ")))
            pendingText.removeAll(keepingCapacity: true)
        }

        for node in nodes {
            if let element = node as? Element, rendersAsBlock(element) {
                flushPendingText()
                if let block = renderBlock(element) { blocks.append(block) }
            } else if let inline = renderLooseInline(node) {
                pendingText.append(inline)
            }
        }
        flushPendingText()
        return blocks
    }

    private func renderLooseInline(_ node: Node) -> String? {
        if let element = node as? Element { return renderInlineNode(element) }
        return nonblankText(of: node)
    }

    private func nonblankText(of node: Node) -> String? {
        guard isTextNode(node) else { return nil }
        let text = textContent(of: node)
        return text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? nil : text
    }

    private func rendersAsBlock(_ element: Element) -> Bool {
        // Inline containers with block descendants must keep their block layout.
        isBlockElement(element) || Renderer.containsBlockElement(element)
    }

    /// Render one block-level element, or nil if it produces no output.
    func renderBlock(_ element: Element) -> String? {
        switch element.tagName().lowercased() {
        case "h1", "h2", "h3", "h4", "h5", "h6":
            return renderHeading(element)

        case "p":
            let text = renderInlineParagraph(element)
            return text.isEmpty ? nil : text

        case "ul", "ol":
            return renderList(element, ordered: element.tagName() == "ol", indent: "")

        case "blockquote":
            return renderQuote(element)

        case "pre":
            return renderPreformatted(element)

        case "table":
            return TableRenderer(baseURL: baseURL).render(element)

        default:
            return renderContainerOrSeparator(element)
        }
    }

    private func renderContainerOrSeparator(_ element: Element) -> String? {
        switch element.tagName().lowercased() {
        case "hr": return "---"
        case "br": return nil
        case "dl": return renderDefinitionList(element)
        default:
            let inner = renderBlocks(element.getChildNodes())
            return inner.isEmpty ? nil : inner.joined(separator: "\n\n")
        }
    }

    private func renderHeading(_ element: Element) -> String? {
        let level = Int(element.tagName().suffix(1)) ?? 1
        // Tag soup can leave a heading holding paragraphs — render the
        // heading marker on the first block and keep the rest separate.
        var childBlocks = renderBlocks(element.getChildNodes())
        guard !childBlocks.isEmpty else { return nil }
        childBlocks[0] = String(repeating: "#", count: min(level, 6)) + " " + childBlocks[0]
        return childBlocks.joined(separator: "\n\n")
    }

    private func renderQuote(_ element: Element) -> String? {
        let inner = renderBlocks(element.getChildNodes())
        guard !inner.isEmpty else { return nil }
        return inner
            .joined(separator: "\n\n")
            .split(separator: "\n", omittingEmptySubsequences: false)
            .map { $0.isEmpty ? ">" : "> " + $0 }
            .joined(separator: "\n")
    }

    // MARK: - Lists

    func renderList(_ list: Element, ordered: Bool, indent: String) -> String {
        var lines: [String] = []
        // <ol start="10"> keeps source numbering.
        var index = ordered ? (Int((try? list.attr("start")) ?? "") ?? 1) : 1

        for child in list.getChildNodes() {
            guard let li = child as? Element, li.tagName().lowercased() == "li" else { continue }

            let marker = listMarker(li, ordered: ordered, index: index)
            index += 1
            let (content, nested) = renderListItem(li, indent: indent + "  ")
            if !content.isEmpty {
                lines.append(indentListItem(marker + content, indent: indent))
            }
            if !nested.isEmpty { lines.append(nested) }
        }
        return lines.joined(separator: "\n")
    }

    private func listMarker(_ item: Element, ordered: Bool, index: Int) -> String {
        let marker = ordered ? "\(index). " : "- "
        // An existing checkbox glyph means the input is decorative.
        guard let checkbox = firstCheckbox(item), !hasBoxGlyph(item) else { return marker }
        return marker + (isChecked(checkbox) ? "[x] " : "[ ] ")
    }

    private func indentListItem(_ content: String, indent: String) -> String {
        content.split(separator: "\n", omittingEmptySubsequences: false)
            .enumerated().map { position, line in
                position == 0 ? indent + line : indent + "  " + line
            }.joined(separator: "\n")
    }

    /// Render one `<li>`: inline content plus nested blocks that keep list indentation.
    func renderListItem(_ li: Element, indent: String) -> (content: String, nested: String) {
        var inlineParts: [String] = []
        var nestedBlocks: [String] = []

        for child in li.getChildNodes() {
            switch listItemPart(child, indent: indent) {
            case .inline(let text): inlineParts.append(text)
            case .nested(let block): nestedBlocks.append(block)
            case nil: break
            }
        }

        let content = Whitespace.collapse(inlineParts.joined(separator: " "))
        return (content, nestedBlocks.joined(separator: "\n"))
    }

    private enum ListItemPart {
        case inline(String)
        case nested(String)
    }

    private func listItemPart(_ child: Node, indent: String) -> ListItemPart? {
        guard let element = child as? Element else {
            return nonblankText(of: child).map(ListItemPart.inline)
        }
        let tag = element.tagName().lowercased()
        if tag == "ul" || tag == "ol" {
            let nested = renderList(
                element,
                ordered: element.tagName() == "ol",
                indent: indent + "  "
            )
            return nested.isEmpty ? nil : .nested(nested)
        }
        if isBlockElement(element) {
            if tag == "p" { return .inline(renderInlineParagraph(element)) }
            return renderBlock(element).map(ListItemPart.nested)
        }
        return renderInlineNode(element).map(ListItemPart.inline)
    }

    func isTaskItem(_ li: Element) -> Bool {
        firstCheckbox(li) != nil
    }

    func isChecked(_ li: Element) -> Bool {
        guard let checkbox = firstCheckbox(li) else { return false }
        // Boolean attribute serializes with an empty value when present.
        guard checkbox.hasAttr("checked") else { return false }
        let value = (try? checkbox.attr("checked")) ?? ""
        return value.lowercased() != "false"
    }

    func hasBoxGlyph(_ li: Element) -> Bool {
        let text = (try? li.text()) ?? ""
        let glyphs: Set<Character> = ["▢", "☐", "☑", "✓", "✔"]
        return text.contains(where: glyphs.contains)
    }

    private func firstCheckbox(_ li: Element) -> Element? {
        (try? li.getElementsByTag("input"))?.array().first { element in
            (try? element.attr("type"))?.lowercased() == "checkbox"
        }
    }

    // MARK: - Preformatted & definition lists

    func renderPreformatted(_ pre: Element) -> String? {
        let raw = (try? pre.text()) ?? ""
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return nil }

        let language = preCodeLanguage(pre)
        let fence = String(repeating: "`", count: max(3, longestBacktickRun(in: trimmed) + 1))
        return fence + (language.map { $0 } ?? "") + "\n" + trimmed + "\n" + fence
    }

    func preCodeLanguage(_ pre: Element) -> String? {
        guard let code = (try? pre.getElementsByTag("code"))?.array().first else { return nil }
        let classes = (try? code.attr("class")) ?? ""
        for token in classes.split(separator: " ") {
            if token.hasPrefix("language-") || token.hasPrefix("lang-") {
                return String(token.drop { $0 != "-" }.dropFirst())
            }
        }
        return nil
    }

    func longestBacktickRun(in text: String) -> Int {
        var longest = 0
        var current = 0
        for character in text {
            if character == "`" {
                current += 1
                longest = max(longest, current)
            } else {
                current = 0
            }
        }
        return longest
    }

    func renderDefinitionList(_ dl: Element) -> String? {
        let blocks = dl.getChildNodes().compactMap { node in
            (node as? Element).flatMap(renderDefinitionPart)
        }
        return blocks.isEmpty ? nil : blocks.joined(separator: "\n")
    }

    private func renderDefinitionPart(_ element: Element) -> String? {
        switch element.tagName().lowercased() {
        case "dt":
            let text = Whitespace.collapse(renderInlineChildren(element))
            return text.isEmpty ? nil : "**" + text + "**"
        case "dd":
            let text = renderInlineParagraph(element)
            return text.isEmpty ? nil : ": " + text
        default:
            return nil
        }
    }
}
