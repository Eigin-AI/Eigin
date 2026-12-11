# Vendored Asset Licenses

Third-party assets whose source we embed directly (not pulled from a package registry at build/runtime).

| Asset | Repository | Version | License | Used by |
|-------|-----------|---------|---------|---------|
| cc-stretch (parser/guide port) | https://github.com/pro-vi/cc-stretch | v0.5.0 (045dbb6) | MIT | `.pi/extensions/eigin/stretchtext/parse.ts`, `.pi/guidance/stretchtext.md`, adapted for pi |
| @scalar/api-reference (standalone browser bundle) | https://github.com/scalar/scalar | 1.65.1 | MIT | `src/eigin_relay/assets/scalar-api-reference.js`, served same-origin from `GET /docs` |
| MingCute Icon | https://github.com/MingcuteDesign/MingCute | 3.x | Apache-2.0 | `design/assets/icons/functional/*.svg`; `src/eigin_website/static/assets/icons/mingcute/*.svg` |
| SnapshotHelper.swift | https://github.com/fastlane/fastlane | 1.30 | MIT | `src/eigin_ios/EiginUITests/SnapshotHelper.swift`, drives fastlane snapshot from the screenshot UI tests |
| Simple Icons | https://github.com/simple-icons/simple-icons | 15.x; footer marks 11.15.0 | CC0-1.0 | `design/assets/icons/service/*.svg`, brand marks for connectable services |
| Basecamp brand mark | https://basecamp.com/assets/images/general/mask-icon.svg | — | Rights retained by Basecamp | `design/assets/icons/service/basecamp.svg`, generated connection icons |
| Dinero brand mark | https://mcp.dinero.dk/dinero-logo-primary-500.svg | — | Rights retained by Dinero | `design/assets/icons/service/dinero.svg`, generated connection icons |
| Pleo brand mark | [Official Pleo press kit](https://www.pleo.io/en/press) | — | Rights retained by Pleo; no explicit reuse licence supplied | `design/assets/icons/service/pleo.svg`, generated connection icons |
| Fira Code Regular | https://github.com/tonsky/FiraCode/tree/5.2 | 5.002 (font metadata) | [SIL OFL 1.1](FiraCode-LICENSE.txt) | Bundled docs code font; notice published at `fonts/FiraCode-LICENSE.txt` |
| Apple Weather marks | [Apple WeatherKit attribution](https://weatherkit.apple.com/attribution/en) | 090122 · 3× | Rights retained by Apple | `design/assets/icons/service/apple-weather-*.png`, gallery attribution |
| Provider brand marks | Sourced from each provider's own brand assets | — | Trademarks of their owners | `design/assets/icons/provider/*.svg`, marks for the AI providers Eigin can connect to |

## Brand marks

`design/assets/icons/provider/` and `design/assets/icons/service/` hold the marks
of companies Eigin can connect to. Most files under `service/` come from Simple
Icons and are CC0; the files under `provider/` were taken from each company's own
brand assets, since most AI providers are not in Simple Icons.

`service/microsoft.svg` is neither: Simple Icons removed the Microsoft marks
after a trademark request, so it is redrawn here as the four squares of the
company logo, monochrome like the rest of the set. The arrangement is a simple
geometric figure, below the threshold of copyright; the mark itself remains
Microsoft's trademark.

`service/dinero.svg` is the symbol extracted from [Dinero's official logo](https://mcp.dinero.dk/dinero-logo-primary-500.svg), adjusted for monochrome display. Dinero retains rights to the artwork and trademark; this asset is outside the Simple Icons CC0 set.

`service/basecamp.svg` is Basecamp's official website mask icon. Basecamp retains rights to the artwork and trademark; this asset is outside the Simple Icons CC0 set.

`service/pleo.svg` is the pure-black wordmark from [Pleo’s official press kit](https://drive.google.com/drive/folders/1tIp90ksxmC9P8GL3ddXdxsyflVx1XAmk), file `Pleo_Logo_Pure Black.svg` ([source](https://drive.google.com/file/d/1xneRNzYyMaLobJzefZzV0F2x47GYBJY6/view)). Pleo retains rights to the artwork and trademark. No explicit reuse licence was supplied; this asset is outside the Simple Icons CC0 set.

Either way the marks themselves stay the trademarks of their owners. Eigin
shows them to identify connected services and data providers, which is
nominative use and not a claim of endorsement or affiliation.

The footer marks `service/linkedin.svg`, `service/matrix.svg`, `service/gitlab.svg`
and `service/github.svg` come from [Simple Icons 11.15.0](https://github.com/simple-icons/simple-icons/tree/11.15.0/icons),
under [CC0-1.0](simple-icons-cc0.md). Their colour and view boxes are adjusted for
monochrome display and optical sizing. Brand trademarks remain with their owners.

## Apple Weather marks

`design/assets/icons/service/apple-weather-black.png` and `apple-weather-white.png` are official, unmodified PNGs from Apple's [WeatherKit attribution endpoint](https://weatherkit.apple.com/attribution/en):

- [Black mark](https://weatherkit.apple.com/assets/branding/en/Apple_Weather_blk_en_3X_090122.png)
- [White mark](https://weatherkit.apple.com/assets/branding/en/Apple_Weather_wht_en_3X_090122.png)

Apple retains rights to the artwork and trademarks. These assets are outside the repository's open-source license and the Simple Icons CC0 set. The gallery imports the PNGs directly for WeatherKit attribution; the native app retrieves marks and the legal link through WeatherKit.

## TestFlight icon

`src/eigin_website/src/lib/assets/badges/testflight.png` is Apple's TestFlight
app icon, sourced from https://testflight.apple.com/images/tf-web-ios-512-dark.png.
Apple retains rights to the artwork and TestFlight mark; it is not covered by
this repository's open-source license. The legacy badge at `docs/src/images/testflight-badge.svg` embeds it to
identify the beta installation service. The surrounding badge is custom, not an Apple-issued badge.

## App Store badges

`src/eigin_website/src/lib/assets/badges/app-store-*.svg` and
`docs/src/images/app-store-badge.svg` contain Apple's App Store badge artwork.
The English badges are Apple's US-UK artwork; the Danish black badge is from
[Apple's badge service](https://tools.applemediaservices.com/api/badges/download-on-the-app-store/black/da-dk?size=250x83).
Artwork is used under Apple's [App Store Marketing Artwork License Agreement](https://developer.apple.com/app-store/marketing/guidelines/), outside this repository's open-source license.

Apple, the Apple logo, iPhone and App Store are trademarks of Apple Inc.,
registered in the U.S. and other countries.
