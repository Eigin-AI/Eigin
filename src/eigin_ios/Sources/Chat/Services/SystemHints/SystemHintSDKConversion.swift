import EiginSDK
import Foundation

/// Maps host facts into SDK domain records; section policy remains in the SDK.
@MainActor
enum SystemHintSDKConversion {
    typealias SDK = EiginSDK.Experimental.SystemHints

    static func turn(_ input: SystemHintInput, proactivity: ProactivityLevel, now: Date) -> SDK
        .Turn
    {
        .init(
            conversation: conversation(input),
            runtime: runtime(input, now: now),
            agent: agent(input, proactivity: proactivity, now: now),
            sources: .init(knowledge: true, initiatives: true)
        )
    }

    private static func conversation(_ input: SystemHintInput) -> SDK.Conversation {
        .init(
            scope: .init(agentId: input.agentID.uuidString, spaceId: input.spaceID?.uuidString),
            chatId: input.chatID?.uuidString,
            messages: input.messages
                .map { .init(role: SDK.messageRole($0.role), content: $0.content) },
            space: input.space.map { .init(name: $0.name, instructions: $0.instructions) },
            interaction: .init(
                language: input.language?.displayName, mode: mode(input.mode),
                vocabulary: input.vocabulary.map { .init(word: $0.word, aliases: $0.aliases) }
            )
        )
    }

    private static func runtime(_ input: SystemHintInput, now: Date) -> SDK.Runtime {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = .current
        let date = calendar.dateComponents([.year, .month, .day], from: now)
        return .init(
            now: now.timeIntervalSince1970,
            profile: input.isSmallContext ? .small : .full,
            locale: Locale.current.identifier(.bcp47),
            environment: .init(
                localYear: Int32(date.year!), localMonth: UInt32(date.month!),
                localDay: UInt32(date.day!),
                localTimeDisplay: LocalDateFormatter.stringWithWeekday(from: now),
                timeZoneDisplay: TimeZone.current.abbreviation() ?? "UTC",
                timeZoneIdentifier: TimeZone.current.identifier,
                region: Locale.current.region?.identifier
            ),
            model: .init(
                modelName: EiginSDK.Experimental.Agent.profile(model: input.modelID).displayName,
                providerName: input.provider.name, isLocal: input.provider.isLocal
            )
        )
    }

    private static func agent(
        _ input: SystemHintInput,
        proactivity: ProactivityLevel,
        now: Date
    ) -> SDK.AgentContext {
        .init(
            skills: skills(input), intents: input.activeIntents.map { intent($0, now: now) },
            guidance: .init(
                bootstrapComplete: input.bootstrapComplete, hasSpaces: input.hasSpaces,
                isReactive: proactivity == .reactive,
                proactivityDecided: ProactivityDecision.isDecided(),
                capabilities: [.coreDocuments, .knowledge, .configuration, .spaces, .initiatives]
            )
        )
    }

    private static func skills(_ input: SystemHintInput) -> SDK.Skills {
        var catalog = input.activeSkills
        let activeIDs = Set(catalog.map(\.id))
        catalog += input.availableSkills.filter { !activeIDs.contains($0.id) }
        return .init(
            flow: flow(input), catalog: catalog.map(skill), activeIds: input.activeSkills.map(\.id),
            connectedCapabilities: input.connectedCapabilities.map(\.rawValue),
            declinedCapabilities: input.declinedCapabilities.map(\.rawValue),
            capabilityProviders: Capability.allCases.map { capability in
                .init(
                    capability: capability.rawValue,
                    providerNames: BundledIntegrationType.all
                        .filter { $0.providedCapabilities.contains(capability) }.map(\.displayName)
                )
            }, unavailableActive: input.unavailableSkills
        )
    }

    private static func flow(_ input: SystemHintInput) -> SDK.Flow? {
        guard let state = input.activeFlow,
              let definition = FlowRegistry.all[state.flowID], state.stage >= 0 else { return nil }
        return .init(
            name: definition.name,
            stages: definition.stages.map { .init(
                name: $0.name,
                instructions: $0.render(),
                showNotes: $0.showNotes
            ) },
            stage: UInt32(state.stage), notes: state.notes
        )
    }

    private static func mode(_ mode: InteractionMode) -> SDK.Mode {
        switch mode {
        case .text: .text; case .dictation: .dictation; case .liveCall: .liveCall; case .headless: .headless
        }
    }

    private static func skill(_ skill: Skill) -> SDK.Skill {
        .init(
            id: skill.id,
            name: skill.displayName,
            instruction: skill.instruction,
            summary: skill.smallInstruction,
            alwaysActive: skill.alwaysActive,
            requiredCapabilities: skill.requiredCapabilities.map(\.rawValue),
            connectionPresetName: skill.connectionPresetID
                .flatMap { id in MCPPreset.all.first { $0.id == id }?.displayName }
        )
    }

    private static func intent(_ intent: IntentSnapshot, now: Date) -> SDK.Intent {
        let calendar = Calendar.current
        func dayOffset(_ date: Date) -> Int64 {
            Int64(calendar.dateComponents(
                [.day],
                from: calendar.startOfDay(for: now),
                to: calendar.startOfDay(for: date)
            ).day ?? 0)
        }
        return .init(
            content: intent.content,
            tasks: intent.tasks
                .map { .init(content: $0.content, completed: $0.completed) },
            events: intent.events.map { .init(
                at: $0.at.timeIntervalSince1970,
                calendarDaysFromNow: Int64(calendar.dateComponents(
                    [.day],
                    from: now,
                    to: $0.at
                ).day ?? 0)
            ) },
            schedules: intent.schedules.map { schedule in
                .init(
                    nextLocalDayOffset: schedule.nextOccurrence(onOrAfter: now)
                        .map(dayOffset),
                    previousLocalDayOffset: schedule.lastOccurrence(onOrBefore: now)
                        .map(dayOffset)
                )
            }
        )
    }
}
