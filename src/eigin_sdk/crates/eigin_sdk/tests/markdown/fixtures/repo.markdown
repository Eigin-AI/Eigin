Site navigation: 5.1k stars: https://code.example.com/scinfu/stars · 55 watching: https://code.example.com/scinfu/watchers · Enterprise: https://code.example.com/enterprise · Features: https://code.example.com/features · Privacy: https://code.example.com/site/privacy · Terms: https://code.example.com/site/terms

# [example-project / soupkit](https://code.example.com/scinfu/swiftsoup)

Public

## README

**SoupKit** is a pure library for parsing messy markup. It conforms to the **WHATWG parsing specification** and runs on macOS, iOS, tvOS, watchOS, and Linux.

### Installation

```swift
dependencies: [
    .package(url: "https://code.example.com/scinfu/soupkit.git", from: "2.13.0"),
]
```

### Clean HTML for security

Remove unsafe markup with a whitelist:

```swift
let clean = try SoupKit.clean(
    "<button onclick=bad()>Click</button><b>Important text</b>",
    whitelist: Whitelist.basic()
)
```

### Platform support

| Platform | Status |
| --- | --- |
| macOS | ready |
| iOS | ready |
| Linux | ready |
| watchOS | ready |