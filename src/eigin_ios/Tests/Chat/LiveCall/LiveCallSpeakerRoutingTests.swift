@preconcurrency import AVFoundation
@testable import Eigin
import Testing

@Suite("Live call speaker routing") @MainActor
struct LiveCallSpeakerRoutingTests {
    @Test func initialPhoneCallUsesSpeakerOnlyOnce() {
        let fixture = RouteFixture()
        fixture.routing.activate()
        fixture.routing.activate()
        fixture.routing.routeChanged(.categoryChange)
        #expect(fixture.overrides == [.speaker])
    }

    @Test(arguments: [AVAudioSession.Port.bluetoothHFP, .headsetMic, .carAudio, .usbAudio])
    func availableAccessorySuppressesSpeakerBeforeOutputSwitches(port: AVAudioSession.Port) {
        let fixture = RouteFixture()
        fixture.route.availableInputs.append(port)
        fixture.routing.activate()
        #expect(fixture.overrides.isEmpty)
    }

    @Test func externalOutputSuppressesSpeaker() {
        let fixture = RouteFixture()
        fixture.route.outputs = [.headphones]
        fixture.routing.activate()
        #expect(fixture.overrides.isEmpty)
    }

    @Test func accessoryArrivalReleasesOnlyOwnedOverride() {
        let fixture = RouteFixture()
        fixture.routing.activate()
        fixture.route.outputs = [.bluetoothHFP]
        fixture.route.availableInputs.append(.bluetoothHFP)
        fixture.routing.routeChanged(.newDeviceAvailable)
        fixture.routing.routeChanged(.newDeviceAvailable)
        #expect(fixture.overrides == [.speaker, .none])
    }

    @Test(arguments: [AVAudioSession.Port.builtInReceiver, .builtInSpeaker])
    func userRouteChoiceSurvivesRecoveryAndAccessoryArrival(selectedOutput: AVAudioSession.Port) {
        let fixture = RouteFixture()
        fixture.routing.activate()
        fixture.route.outputs = [selectedOutput]
        if selectedOutput == .builtInSpeaker {
            fixture.routing.routeChanged(.override)
        }
        fixture.routing.routeChanged(.override)
        fixture.routing.activate()
        fixture.routing.routeChanged(.categoryChange)
        fixture.route.availableInputs.append(.bluetoothHFP)
        fixture.routing.routeChanged(.newDeviceAvailable)
        #expect(fixture.overrides == [.speaker])
    }

    @Test func accessoryRemovalRestoresFallbackOnlyWithoutExternalRoutes() {
        let fixture = RouteFixture()
        fixture.route.availableInputs.append(.bluetoothHFP)
        fixture.routing.activate()
        fixture.routing.routeChanged(.oldDeviceUnavailable)
        #expect(fixture.overrides.isEmpty)
        fixture.route.availableInputs = [.builtInMic]
        fixture.routing.routeChanged(.oldDeviceUnavailable)
        #expect(fixture.overrides == [.speaker])
    }

    @Test func teardownDropsOwnershipWithoutChangingSession() {
        let fixture = RouteFixture()
        fixture.routing.activate()
        fixture.routing.stop()
        fixture.routing.routeChanged(.newDeviceAvailable)
        #expect(fixture.overrides == [.speaker])
        fixture.routing.activate()
        #expect(fixture.overrides == [.speaker, .speaker])
    }
}

@MainActor private final class RouteFixture {
    var route = LiveCallSpeakerRouting.Route(
        inputs: [.builtInMic], outputs: [.builtInReceiver], availableInputs: [.builtInMic]
    )
    var overrides: [AVAudioSession.PortOverride] = []
    lazy var routing = LiveCallSpeakerRouting(
        route: { [unowned self] in route }, override: { [unowned self] in overrides.append($0) }
    )
}
