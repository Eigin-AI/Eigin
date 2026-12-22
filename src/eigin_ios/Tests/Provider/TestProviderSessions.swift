@testable import Eigin
import EiginSDK
import Foundation

/// Uses the same keychain instance for sign-in and SDK requests.
private final class TestSecrets: EiginSDK.Host.Secrets {
    let store: FakeKeychainService
    init(_ store: FakeKeychainService) {
        self.store = store
    }

    func read(key: String) throws -> String? {
        store.read(key: String(key.dropFirst(5)))
    }

    func write(key: String, value: String) throws {
        store.save(
            key: String(key.dropFirst(5)),
            value: value
        )
    }

    func remove(key: String) throws {
        store.delete(key: String(key.dropFirst(5)))
    }
}

func testProviderSessions(
    _ keychain: FakeKeychainService,
    session: URLSession = FakeURLProtocol.fakeSession()
) -> ProviderSessions {
    Task { try await EiginSDK.initialize(host: .init(
        service: "test",
        secrets: TestSecrets(keychain),
        clock: ProviderClock(),
        session: session
    )) }
}
