@preconcurrency import AVFoundation
import Factory
import SwiftData
import SwiftUI

/// Orchestrates turn-based voice conversation: listen → process → speak → repeat.
///
/// Uses ``CallManager`` (CallKit) to keep the session alive in the background
/// and show native call UI on the lock screen. Manages its own
/// ``DefaultDictationService`` instance and delegates streaming TTS to
/// ``DefaultSpeechService``. Uses ``ChatTurnPresentation`` for chat completion
/// with tool support.
@Observable
@MainActor
final class LiveCallService: @unchecked Sendable {
    enum Phase: Equatable {
        case idle
        case connecting
        case listening
        case processing
        case speaking
    }

    enum ResponseSpeed: CaseIterable {
        case fast, balanced, slow

        var silenceThreshold: TimeInterval {
            switch self {
            case .fast: 1.0
            case .balanced: 2.0
            case .slow: 3.5
            }
        }

        var label: String {
            switch self {
            case .fast: Localized.Ui.fast
            case .balanced: Localized.Settings.balanced
            case .slow: Localized.Ui.slow
            }
        }

        var icon: Image {
            switch self {
            case .fast: Iconography.Functional.Speed.fast
            case .balanced: Iconography.Functional.Speed.balanced
            case .slow: Iconography.Functional.Speed.slow
            }
        }
    }

    // MARK: - Public State

    var phase: Phase = .idle {
        didSet {
            guard phase != oldValue else { return }
            let elapsed = callStartedAt.map { Date.now.timeIntervalSince($0) } ?? 0
            LiveCallAudioDiagnostics.record("phase=\(phase) elapsed=\(elapsed)")
        }
    }

    var callStartedAt: Date?
    var transcription = ""
    var error: String?
    var isMuted = false
    var isForegrounded = true
    var speakingText: String {
        speech.speakingText
    }

    var dictationState: AppDictationState {
        dictation.state
    }

    /// Display name of the currently executing or awaiting-permission tool, if any.
    var activeToolDisplayName: String? {
        let active = turnPresentation.toolEvents.last(where: {
            $0.status == .executing || $0.status == .awaitingPermission
        })
        return active.map { ToolRegistry.displayName(for: $0.toolName) }
    }

    var messages: [ChatMessage] = []
    var responseSpeed: ResponseSpeed = .balanced

    // MARK: - Dependencies

    var agent: Agent?
    var provider: Provider?

    // MARK: - Permissions & Tool Context

    /// Permission policy inherited from the parent chat (with prompting disabled).
    var permissionPolicy: AgentPermissionPolicy?
    let skillConnectionGate = SkillConnectionGate()
    /// Chat ID inherited from the parent chat for chat-scoped tools.
    var chatID: UUID?
    /// Space ID inherited from the parent chat for space-scoped tools.
    var spaceID: UUID?
    /// Space context inherited from the parent chat for system prompt.
    var space: Space?
    /// Enabled MCP servers for per-turn tool discovery.
    var mcpServers: [MCPServer] = []
    /// Composes per-turn system hints for the agent.
    var hintComposer: SystemHintComposerAdapter?
    /// Per-turn persistence callback provided by the caller.
    var onPersist: (([ChatMessage]) -> Void)?
    /// Callback to persist chat-level tool grants to SwiftData.
    var onChatGrant: (([ToolCapability]) -> Void)?
    /// Callback invoked with the underlying error when the call ends abnormally,
    /// so the parent chat can surface it after the call dismisses.
    var onError: ((Error) -> Void)?

    // MARK: - CallKit

    let callManager: any LiveCallControl
    let requestMicrophone: @MainActor () async -> Bool
    let startupTimeout: Duration
    var startupTask: Task<Void, Never>?
    var readinessTask: Task<Void, Never>?
    var callGeneration = 0
    var ownsCall = false
    var audioActive = false
    var dictationRetryTask: Task<Void, Never>?

    // MARK: - Dictation (own instance)

    let dictation: any LiveCallDictation

    // MARK: - Audio Route

    let routeCoordinator = AudioRouteCoordinator()
    let speakerRouting = LiveCallSpeakerRouting()

    // MARK: - Silence Detection

    var silenceTask: Task<Void, Never>?
    var lastTranscription = ""
    var lastTranscriptionUpdate: Date = .now
    var recoveringStartedAt: Date?

    /// Upper bound on route-change recovery before we treat it as a hard
    /// failure. Longer than DictationService's internal retry ladder so a slow
    /// but working handover isn't cut off, while a wedged one surfaces instead
    /// of being masked.
    static let recoveryTimeout: TimeInterval = 12.0

    // MARK: - Chat

    var turnPresentation = ChatTurnPresentation(
        throttler: PassthroughThrottler()
    )
    var streamTask: Task<Void, Never>?

    // MARK: - Dictation Retry

    var dictationRetries = 0
    let maxDictationRetries = 5

    // MARK: - Error Termination

    /// True once a non-recoverable error has triggered the farewell + hang-up
    /// sequence, so `speech.onComplete` knows to end the call rather than
    /// resume listening.
    var isEndingCall = false
    /// Upper bound on how long we wait for the farewell to finish speaking
    /// before hanging up anyway (e.g. if the TTS engine itself is broken).
    static let errorFarewellWatchdogDuration: TimeInterval = 10.0

    /// How long tool execution waits for the spoken intent to finish after
    /// playback last made progress — long healthy speech keeps resetting the
    /// bound, only a stall releases the tool early.
    static let preToolSpeechWait: TimeInterval = 25.0

    // MARK: - Sound

    let soundManager = SoundManager()

    /// Play an audio cue to alert the user that a tool needs permission.
    func playPermissionSound() {
        soundManager.play(.attention)
    }

    // MARK: - Extracted Services

    @ObservationIgnored lazy var speech: any SpeechService = Container.shared
        .speechService()

    // MARK: - Init

    let modelRouter: any ModelRouter

    init(
        modelRouter: any ModelRouter = Container.shared.modelRouter(),
        dictation: any LiveCallDictation = DefaultDictationService(),
        callManager: any LiveCallControl = CallManager.shared,
        startupTimeout: Duration = .seconds(15),
        requestMicrophone: @escaping @MainActor () async -> Bool = {
            await AVAudioApplication.requestRecordPermission()
        }
    ) {
        self.requestMicrophone = requestMicrophone
        self.callManager = callManager
        self.startupTimeout = startupTimeout
        self.dictation = dictation
        self.modelRouter = modelRouter
        dictation.keepSessionActive = true
    }

    /// Installs conversation state and speech callbacks independently of CallKit transport.
    func configureConversation(_ context: LiveCallContext) {
        agent = context.agent
        provider = context.provider
        messages = context.messages
        speech = Container.shared.speechService()
        isEndingCall = false
        speech.onComplete = { [weak self] in
            guard let self else { return }
            if isEndingCall {
                stop()
                return
            }
            guard phase == .speaking || phase == .processing else { return }
            startListeningPhase()
        }
        speech.onAudioStarted = { [weak self] in
            guard let self, phase == .processing else { return }
            startSpeakingPhase()
        }
        // Warm up the voice model now so its cold load isn't on the reply path.
        speech.voiceIdentifier = context.agent.voiceIdentifier
        speech.prepare()
        error = nil

        // Inherit chat permissions — prompting is dynamically gated by isForegrounded
        permissionPolicy = AgentPermissionPolicy(
            builtInGrants: context.permissionPolicy.builtInGrants,
            discoveredGrants: context.permissionPolicy.discoveredGrants,
            chatGrants: context.permissionPolicy.chatGrants,
            canPromptUser: isForegrounded
        )
        chatID = context.chatID
        spaceID = context.spaceID
        space = context.space
        hintComposer = SystemHintComposerAdapter(
            proactivity: context.agent.proactivity,
            knowledgeService: Container.shared.knowledgeService()
        )
        mcpServers = context.mcpServers
        onPersist = context.onPersist
        onChatGrant = context.onChatGrant
        onError = context.onError
    }
}

// MARK: - Preview Configuration

extension LiveCallService {
    /// Configures a freshly-initialized service for canvas preview of a specific phase.
    /// Only safe for previews — never call after `start(context:)`.
    func configureForPreview(phase: Phase, transcription: String = "") {
        self.phase = phase
        self.transcription = transcription
    }
}
