import EiginSDK
import Factory
import Foundation
import SwiftData

final class ProviderClock: EiginSDK.Host.Clock {
    func wallTime() -> Double {
        Date().timeIntervalSince1970
    }
}

typealias ProviderSessions = Task<EiginSDK.Host.Services, Error>

extension Container {
    /// Early requests and credential mutations await the same startup result.
    var providerSessions: Factory<ProviderSessions> {
        self {
            let service = AppKeys.keychainServiceName
            let host = EiginSDK.Host(
                service: service,
                secrets: KeychainSecrets(keychain: .init(serviceKey: service)),
                clock: ProviderClock()
            )
            return Task { try await EiginSDK.initialize(host: host) }
        }.singleton
    }

    /// Serial, on-device PDF and text extraction shared by attachment tools.
    var documentReader: Factory<any DocumentReading> {
        self { DocumentReader() }.singleton
    }

    /// WeatherKit source metadata and marks, shared by chat and Settings.
    var weatherAttributionService: Factory<any WeatherAttributionServing> {
        self { AppleWeatherAttributionService() }.singleton
    }

    // MARK: - Infrastructure

    var keychainService: Factory<any KeychainService> {
        self { DefaultKeychainService(serviceKey: AppKeys.keychainServiceName) }.singleton
    }

    var modelContainer: Factory<ModelContainer> {
        self {
            let appSupport = FileManager.default.urls(
                for: .applicationSupportDirectory, in: .userDomainMask
            ).first!
            try? FileManager.default.createDirectory(
                at: appSupport,
                withIntermediateDirectories: true
            )
            return try! ModelContainer(
                for: Schema(SchemaV16.models, version: SchemaV16.versionIdentifier),
                migrationPlan: EiginMigrationPlan.self
            )
        }.singleton
    }

    // MARK: - View singletons

    /// View-reachable singletons behind @Injected, so tests and screenshot
    /// scenes override them like any other service.
    @MainActor
    var gemmaModelManager: Factory<any GemmaModelManaging> {
        self { @MainActor in
            GemmaModelManager.shared
        }.singleton
    }

    @MainActor
    var integrationHealthMonitor: Factory<any IntegrationHealthMonitoring> {
        self { @MainActor in
            IntegrationHealthMonitor.shared
        }.singleton
    }

    @MainActor
    var tabBarVisibility: Factory<TabBarVisibility> {
        self { @MainActor in
            TabBarVisibility.shared
        }.singleton
    }

    var markdownDocumentCache: Factory<MarkdownDocumentCache> {
        self { .shared }.singleton
    }

    // MARK: - Speech Engine

    /// Every downloadable on-device asset: the local model plus all voice
    /// engine models. The single source for the Local assets screen.
    @MainActor
    var localAssets: Factory<[any OnDemandAsset]> {
        self { @MainActor in
            [GemmaModelManager.shared] + Container.shared.speechEngineResolver().allAssets()
        }.singleton
    }

    @MainActor
    var speechEngineResolver: Factory<SpeechEngineResolver> {
        self { @MainActor in
#if !targetEnvironment(simulator)
            let pocketTTSManager = PocketTTSModelManager()
            pocketTTSManager.checkAvailability()
            let pocketTTSProvider = PocketTTSEngineProvider(modelManager: pocketTTSManager)

            let plaprePicoManager = PlaprePicoModelManager()
            plaprePicoManager.checkAvailability()
            let plaprePicoProvider = PlaprePicoEngineProvider(modelManager: plaprePicoManager)

            return SpeechEngineResolver(
                providers: [plaprePicoProvider, pocketTTSProvider, SystemEngineProvider()]
            )
#else
            return SpeechEngineResolver(providers: [SystemEngineProvider()])
#endif
        }.singleton
    }

    // MARK: - Audio Services

    @MainActor
    var voiceService: Factory<any VoiceService> {
        self { @MainActor in
            let voices = DefaultVoiceService()
            voices.resolver = Container.shared.speechEngineResolver()
            return voices
        }.singleton
    }

    @MainActor
    var speechService: Factory<any SpeechService> {
        self { @MainActor in
            DefaultSpeechService(resolver: Container.shared.speechEngineResolver())
        }.singleton
    }

    @MainActor
    var dictationService: Factory<any DictationService> {
        self { @MainActor in DefaultDictationService() }.singleton
    }

    // MARK: - App Services

    var languageManager: Factory<LanguageManager> {
        self { LanguageManager() }.singleton
    }

    // MARK: - Chat & Provider

    @MainActor
    var relayPurchaseApproval: Factory<RelayPurchaseApproval> {
        self { @MainActor in
            RelayPurchaseApproval()
        }.singleton
    }

    @MainActor
    var relayProfileStore: Factory<RelayProfileStore> {
        self { @MainActor in RelayProfileStore() }.singleton
    }

    var chatService: Factory<any ChatService> {
        self {
            DefaultChatService(
                sessions: self.providerSessions(),
                consentStore: self.aiConsentStore()
            )
        }.singleton
    }

    /// Keychain-backed storage and refresh for ChatGPT sign-in credentials.
    var chatGPTCredentialStore: Factory<any ChatGPTCredentialStoring> {
        self {
            DefaultChatGPTCredentialStore(
                keychain: self.keychainService(),
                serviceKey: AppKeys.keychainServiceName, sessions: self.providerSessions()
            )
        }.singleton
    }

    /// Keychain-backed storage and refresh for Infercom sign-in credentials.
    var infercomCredentialStore: Factory<any InfercomCredentialStoring> {
        self {
            DefaultInfercomCredentialStore(sessions: self.providerSessions())
        }.singleton
    }

    var aiConsentStore: Factory<any AIConsentStore> {
        self { DefaultAIConsentStore() }.singleton
    }

    var networkReachability: Factory<any NetworkReachability> {
        self { DefaultNetworkReachability() }.singleton
    }

    var relayModelStatusCache: Factory<any RelayModelStatusSource> {
        self { DefaultRelayModelStatusCache(client: self.relayClient()) }.singleton
    }

    var modelRouter: Factory<any ModelRouter> {
        self {
            DefaultModelRouter(
                reachability: self.networkReachability(),
                localModelReadiness: { GemmaModelStore.isDownloaded },
                remoteHealthSource: self.relayModelStatusCache()
            )
        }.singleton
    }

    var imageCache: Factory<ImageCache> {
        self { ImageCache() }.singleton
    }

    var chatAttachmentStore: Factory<any ChatAttachmentStoring> {
        self {
            let appSupport = FileManager.default.urls(
                for: .applicationSupportDirectory, in: .userDomainMask
            ).first!
            let root = appSupport.appendingPathComponent("ChatAttachments")
            return DefaultChatAttachmentStore(root: root)
        }.singleton
    }

    var modelMetadataService: Factory<any ModelMetadataService> {
        self { CatalogModelMetadataService() }.singleton
    }

    @MainActor
    var providerModelRefresher: Factory<any ProviderModelRefresher> {
        self { @MainActor in
            DefaultProviderModelRefresher(sessions: self.providerSessions())
        }.singleton
    }

    var vocabularyStore: Factory<any VocabularyStore> {
        self { DefaultVocabularyStore() }.singleton
    }

    // MARK: - Knowledge & Intent

    var knowledgeService: Factory<any KnowledgeService> {
        self { DefaultKnowledgeService(modelContainer: self.modelContainer()) }.singleton
    }

    var intentService: Factory<any IntentService> {
        self { DefaultIntentService(modelContainer: self.modelContainer(), onChange: {
            await Container.shared.initiativeService().reconcile()
        }, initiatives: { Container.shared.initiativeService() }) }.singleton
    }

    @MainActor
    var initiativeService: Factory<InitiativeService> {
        self { @MainActor in InitiativeService(modelContainer: self.modelContainer()) }
            .singleton
    }

    @MainActor
    var backgroundActivityCoordinator: Factory<BackgroundActivityCoordinator> {
        self { @MainActor in BackgroundActivityCoordinator() }.singleton
    }

    @MainActor
    var followUpScheduler: Factory<any FollowUpScheduling> {
        self { @MainActor in DefaultFollowUpScheduler(container: self.modelContainer(), onChange: {
            do { try Container.shared.initiativeService().refreshWaiting() }
            catch { AppLogger.error(
                "Could not refresh follow-ups: \(private: error.localizedDescription)",
                category: .backgroundPrompt
            ) }
            Task { await Container.shared.initiativeService().cleanDeliveredNotifications() }
        }) }.singleton
    }

    // MARK: - Schedule & Health

    var calendarService: Factory<any CalendarService> {
        self { DefaultCalendarService() }.singleton
    }

    var reminderService: Factory<any ReminderService> {
        self { DefaultReminderService() }.singleton
    }

    var healthService: Factory<any HealthService> {
        self { DefaultHealthService() }.singleton
    }

    // MARK: - Relay & Credits

    var relayClient: Factory<any RelayClient> {
        self { DefaultRelayClient() }.singleton
    }

    var storeKitPurchaseService: Factory<any StoreKitPurchaseService> {
        self { DefaultStoreKitPurchaseService() }.singleton
    }

    var creditWalletManager: Factory<any CreditWalletManager> {
        self {
            DefaultCreditWalletManager(
                relayClient: self.relayClient(),
                keychain: self.keychainService()
            )
        }.singleton
    }

    var starterCreditsService: Factory<any StarterCreditsService> {
        self { DefaultStarterCreditsService(
            relay: self.relayClient(),
            wallets: self.creditWalletManager()
        ) }.singleton
    }

    var creditsService: Factory<any CreditsService> {
        self {
            DefaultCreditsService(
                relayClient: self.relayClient(),
                purchaseService: self.storeKitPurchaseService(),
                walletManager: self.creditWalletManager(),
                starterService: self.starterCreditsService()
            )
        }.singleton
    }

    // MARK: - MCP

    var mcpOAuthService: Factory<any MCPOAuthService> {
        self { DefaultMCPOAuthService(keychainService: self.keychainService()) }.singleton
    }

    var mcpServerManager: Factory<MCPServerManager> {
        self {
            MCPServerManager(
                keychainService: self.keychainService(),
                oauthService: self.mcpOAuthService()
            )
        }.singleton
    }

    // MARK: - Integrations

    var integrationOAuthService: Factory<any IntegrationOAuthService> {
        self { DefaultIntegrationOAuthService(keychainService: self.keychainService()) }.singleton
    }

    var imapCredentialStore: Factory<any IMAPCredentialStore> {
        self { DefaultIMAPCredentialStore(keychainService: self.keychainService()) }.singleton
    }

    var aulaCredentialStore: Factory<any AulaCredentialStore> {
        self { DefaultAulaCredentialStore(keychainService: self.keychainService()) }.singleton
    }

    @MainActor
    var integrationManager: Factory<IntegrationManager> {
        self { @MainActor in
            IntegrationManager(
                oauthService: self.integrationOAuthService(),
                imapCredentialStore: self.imapCredentialStore(),
                aulaCredentialStore: self.aulaCredentialStore()
            )
        }.singleton
    }

    // MARK: - Skills

    /// One index so hints and search hit one descriptor cache.
    var skillIndex: Factory<SkillIndex> {
        self { SkillIndex() }.singleton
    }

    // MARK: - Watch

    var watchLink: Factory<WatchLink> {
        self { WatchLink() }.singleton
    }
}
