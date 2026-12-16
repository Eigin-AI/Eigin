# iOS

Eigin's iOS app is built with Swift 6, SwiftUI, SwiftData, and targets iOS 26. It provides the native UI and Apple platform integration for Eigin.

The app hosts the [Eigin SDK](../sdk/README.md). Shared agent behavior is moving into the SDK; iOS still owns most orchestration, provider integration, and persistence today. Start with the SDK guide for portable capabilities and this page for the host implementation.

## Worth knowing

**Domain-first layout.** The codebase is organised into vertical slices under `Sources/`: each domain owns its models, services, views, and tools. Dependency order runs `Core → Inference → Provider → Agent → Chat → Onboarding → App`.

**Dependency injection via Factory.** Services are singletons in a [Factory](https://github.com/hmlongco/Factory) container, resolved with `@Injected` in views or `Container.shared` in services. Registrations live in `App/Container+Services.swift`. Test doubles are registered in test setup and called Fakes, not Mocks.

**Knowledge via Firm.** The knowledge graph is backed by [Firm](https://github.com/42futures/firm), a plain-text DSL for structured knowledge. Each entity is a `.firm` source file, persisted as a `FirmSource` SwiftData model with an embedding vector for semantic search.

**Live call via CallKit.** The live call session uses CallKit to stay alive when the device is locked, showing native call UI on the lock screen. This is what makes it feel like a phone call rather than a foreground-only feature.

**Local ML via LiteRT-LM.** On-device models run through Google's LiteRT-LM runtime on the GPU/Metal backend, using a quantization-aware-trained Gemma 4 E2B build. See [Local model](local-model.md). The SDK invokes the host's Gemma execution capability and owns offline fallback and recovery policy.

**Localisation via a generated enum.** User-facing strings live in `Localizable.xcstrings`, accessed through the generated `Localized` enum. The app switches language at runtime via `Bundle.appLanguage` rather than the system locale. Run `just generate` after catalog changes.

## Build

The Xcode project is generated from `project.yml` by [XcodeGen](https://github.com/yonaskolb/XcodeGen). Don't edit the `.xcodeproj` directly: edit `project.yml` and regenerate. Generation sets Xcode's project-specific DerivedData location to `src/eigin_ios/DerivedData/`, so it is removed with the worktree.

| Command | Use |
| --- | --- |
| `just generate ios` | Regenerate the Xcode project and resolve changed Swift requirements. |
| `just build ios` | Compile for a generic simulator destination without creating a device. |
| `just run ios simulator` | Run on this worktree's isolated development simulator; reuse its app data. |
| `just run ios device` | Run on a paired iPhone. |
| `just test ios` | Run local tests on a fresh disposable simulator, with simulator parallelism disabled. |
| `just test ios EiginTests/SomeSuite` | Run a suite; append `/testName` to select one test. |
| `just logs ios simulator --follow` | Stream this worktree's simulator logs. |

Local tests retain logs and `.xcresult` under `logs/ios-tests/<invocation>/` and remove temporary build products. Add `--verbose` for live output. CI destinations and explicitly configured build directories stay caller-owned. Rust build caches and old unowned simulators are outside this cleanup.

For device selection and environment options, see [Run](../contributing/build-from-source.md#run).

Releasing to TestFlight / the App Store is automated via Fastlane — see
[Releasing](releasing.md).

### Update Swift packages

Edit `src/eigin_ios/project.yml`, then run `just generate ios`. Review and commit the changes to `project.yml` and `src/eigin_ios/Package.resolved` together. Builds and tests use the locked versions.
