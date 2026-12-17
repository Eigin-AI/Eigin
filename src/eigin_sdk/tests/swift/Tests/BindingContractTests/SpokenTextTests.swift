import FixtureBindings
import XCTest

final class SpokenTextTests: ContractTestCase {
    func testPreparesMarkdownForSelectedLanguage() async {
        await check {
            XCTAssertEqual(prepareForSpeech(markdown: "**5**", locale: .usEnglish), "five")
            XCTAssertEqual(prepareForSpeech(markdown: "**5**", locale: .danish), "fem")
        }
    }
}
