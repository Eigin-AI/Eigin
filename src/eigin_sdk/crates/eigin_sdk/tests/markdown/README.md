`examples.json` captures the iOS converter's focused test inputs and outputs. `pages.json` supplies the original page URLs for the layout pages and reference corpus. The `.out.md` files belong to the upstream corpus; `.markdown` files record the SDK expectations.

Two intentional differences from SwiftSoup: an `<hr>` inside a paragraph closes the paragraph under HTML5 parsing, and a heading containing only `<br>` contributes no empty heading marker.
