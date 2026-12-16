import Foundation

/// Translate a finding's UTF-8 bytes to whole display characters in its original part.
enum ScreeningExcerpt {
    static func highlight(in original: String, bytes: Range<Int>) -> NSRange? {
        let utf8 = original.utf8
        guard !bytes.isEmpty, bytes.lowerBound >= 0,
              bytes.upperBound <= utf8.count else { return nil }
        let start = utf8.index(utf8.startIndex, offsetBy: bytes.lowerBound)
        let end = utf8.index(start, offsetBy: bytes.count)
        guard start.samePosition(in: original.unicodeScalars) != nil,
              end.samePosition(in: original.unicodeScalars) != nil else { return nil }
        let range = NSRange(start ..< end, in: original)
        return (original as NSString).rangeOfComposedCharacterSequences(for: range)
    }
}
