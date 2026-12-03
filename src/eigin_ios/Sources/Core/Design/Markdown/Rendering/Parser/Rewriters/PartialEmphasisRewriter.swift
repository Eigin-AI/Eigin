import Markdown

final class PartialEmphasisRewriter: MarkupRewriter {
    /// The text node we are trying to rewrite
    private let targetNode: Text

    nonisolated(unsafe) static let partialStrong: Regex? = try? Regex("(?:\\*\\*|__).*$")

    nonisolated(unsafe) static let partialItalic: Regex? = try? Regex("(?:\\*|_).*$")

    init(targetNode: Text) {
        self.targetNode = targetNode
    }

    func visitTableCell(_ tableCell: Table.Cell) -> Markup? {
        rewriteIfNeeded(inlineContainer: tableCell) ?? tableCell
    }

    func visitParagraph(_ paragraph: Paragraph) -> Markup? {
        rewriteIfNeeded(inlineContainer: paragraph) ?? paragraph
    }

    func visitHeading(_ heading: Heading) -> Markup? {
        rewriteIfNeeded(inlineContainer: heading) ?? heading
    }

    private func rewriteIfNeeded(inlineContainer: InlineContainer) -> Markup? {
        guard inlineContainer.hasChildren else { return nil }
        guard let text = inlineContainer.lastChild as? Text, text.isIdentical(to: targetNode) else {
            return rewriteEmphasisToStrongIfNeeded(inlineContainer: inlineContainer)
        }
        let replacement: [InlineMarkup]
        if let range = text.matchesPartialStrong() {
            replacement = replacingSuffix(of: text.string, at: range, delimiterLength: 2) {
                Strong([Text($0)])
            }
        } else if let range = text.matchesPartialItalic() {
            replacement = replacingSuffix(of: text.string, at: range, delimiterLength: 1) {
                Emphasis([Text($0)])
            }
        } else {
            return nil
        }
        var container = inlineContainer
        container.replaceChildrenInRange(inlineContainer.lastChildRange, with: replacement)
        return container
    }

    private func replacingSuffix(
        of text: String,
        at range: Range<String.Index>,
        delimiterLength: Int,
        with makeMarkup: (String) -> InlineMarkup
    ) -> [InlineMarkup] {
        let prefix = String(text[..<range.lowerBound])
        let suffix = makeMarkup(String(text[range].dropFirst(delimiterLength)))
        return prefix.isEmpty ? [suffix] : [Text(prefix), suffix]
    }

    /// Handles the corner case as below to speculatively rewrite emphasis to strong
    ///
    /// └─ Paragraph
    ///    ├─ Text "Yeah, this is *"
    ///    └─ Emphasis
    ///       └─ Text "cool"
    private func rewriteEmphasisToStrongIfNeeded(inlineContainer: InlineContainer)
        -> InlineContainer?
    {
        guard inlineContainer.childCount >= 2 else {
            return nil
        }
        guard let emphasis = inlineContainer.lastChild as? Emphasis else {
            return nil
        }
        guard let emphasizedText = emphasis.firstChild as? Text else {
            return nil
        }

        guard emphasizedText.isIdentical(to: targetNode) else {
            return nil
        }

        guard let precedingText = inlineContainer
            .child(at: inlineContainer.childCount - 2) as? Text
        else {
            return nil
        }

        let text = precedingText.plainText
        guard ["*", "_"].contains(where: { text.hasSuffix($0) && !text.hasSuffix($0 + $0) }) else {
            return nil
        }
        var mutableContainer = inlineContainer
        let prefix = Markdown.Text(String(text.dropLast()))
        let trailing = Markdown.Strong([emphasizedText])
        let range = (inlineContainer.childCount - 2) ..< inlineContainer.childCount
        let replacement: [InlineMarkup] = prefix.string.isEmpty ? [trailing] : [prefix, trailing]
        mutableContainer.replaceChildrenInRange(range, with: replacement)
        return mutableContainer
    }
}

extension Text {
    func matchesPartialStrong() -> Range<String.Index>? {
        suffixMatch(for: PartialEmphasisRewriter.partialStrong)
    }

    func matchesPartialItalic() -> Range<String.Index>? {
        suffixMatch(for: PartialEmphasisRewriter.partialItalic)
    }

    private func suffixMatch(for regex: Regex<AnyRegexOutput>?) -> Range<String.Index>? {
        guard let regex else { return nil }
        let ranges = string.ranges(of: regex)
        guard ranges.count == 1, let range = ranges.first,
              range.upperBound == string.endIndex
        else {
            return nil
        }
        return range
    }
}

extension InlineContainer {
    var hasChildren: Bool {
        childCount > 0
    }

    var firstChild: Markup? {
        child(at: 0)
    }

    var lastChild: Markup? {
        child(at: childCount - 1)
    }

    var lastChildRange: Range<Int> {
        (childCount - 1) ..< childCount
    }
}
