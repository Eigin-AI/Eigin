import EiginSDKBindings

public extension EiginSDK {
    /// Speech preparation for full messages and streaming utterances.
    enum SpokenText {
        /// Supported pronunciation rules.
        public typealias Locale = SpokenTextLocale

        /// Convert Markdown to speech-ready text, preserving paragraph breaks.
        public static func prepare(_ markdown: String, locale: Locale) -> String {
            prepareForSpeech(markdown: markdown, locale: locale)
        }
    }
}
