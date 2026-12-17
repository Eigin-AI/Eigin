import EiginSDK
import Foundation

/// Replaces native attribution fences without changing surrounding watch reply content.
enum WatchReplyFormatter {
    static func format(
        _ text: String,
        attributionService: any WeatherAttributionServing
    ) async throws -> String {
        let markers = EiginSDK.Experimental.Conversation.attributionMarkers(in: text)
        guard !markers.isEmpty else { return text }
        let attribution = try await attributionService.load()
        let lines = text.split(omittingEmptySubsequences: false) {
            $0 == "\n" || $0 == "\r\n" || $0 == "\r"
        }
        var result = ""
        var cursor = text.startIndex
        for (index, marker) in markers.enumerated() {
            let start = Int(marker.startLine)
            // Remove the preceding line break with each duplicate, keeping other separators intact.
            let boundary = index == 0 ? lines[start].startIndex : lines[start - 1].endIndex
            result += text[cursor ..< boundary]
            if index == 0 {
                result += "\(Localized.Weather.Attribution.provider)\n\(attribution.legalText)"
            }
            cursor = lines[Int(marker.endLine) - 1].endIndex
        }
        return result + text[cursor...]
    }
}
