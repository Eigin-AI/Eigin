import Foundation

struct GetHealthLogTool: Tool {
    static let capability = ToolCapability(
        kind: .builtIn, key: "get_health_log",
        displayName: Localized.Tools.Get.Health.log,
        description: Localized.Tools.Description.getHealthLog,
        defaultPermissionLevel: .ask, category: .health
    )

    let name = "get_health_log"
    var isSmallContext: Bool = false
    let healthService: (any HealthService)?
    let canPromptUser: Bool
    var displayName: String {
        Self.capability.displayName
    }

    var capabilities: [ToolCapability] {
        [Self.capability]
    }

    var category: ToolCapability.Category {
        .health
    }

    var defaultPermissionLevel: ToolPermissionLevel {
        .ask
    }

    private static let validFields: Set<String> = [
        "weight", "calories_consumed", "active_calories",
        "resting_calories", "dietary_entries",
        "steps", "exercise_minutes", "workouts",
        "resting_heart_rate", "hrv", "sleep",
    ]

    func definition() -> ToolDefinition {
        ToolDefinition(
            name: name,
            description: "Read health data from Apple Health: nutrition, activity, sleep, vitals, and body metrics. Only request the specific data points you need.",
            parameters: JSONSchema(
                type: "object",
                properties: [
                    "include": .init(
                        type: "array",
                        description: "Data points to return: \"weight\", \"calories_consumed\", \"active_calories\", \"resting_calories\", \"dietary_entries\", \"steps\", \"exercise_minutes\", \"workouts\", \"resting_heart_rate\", \"hrv\", \"sleep\".",
                        items: .init(type: "string")
                    ),
                    "date": .init(
                        type: "string",
                        description: "Date to query (e.g. \"2026-04-12\"). Defaults to today."
                    ),
                ],
                required: ["include"]
            )
        )
    }

    @MainActor func execute(_ toolCall: ToolCall, agent: Agent) async -> ToolResult {
        let id = toolCall.id

        guard let service = healthService else {
            return failure("Health service unavailable.", callID: id)
        }

        let auth = await service.authorize(canPromptUser: canPromptUser)
        if case .denied(let reason) = auth {
            return failure(reason, callID: id)
        }

        guard let args = ToolHelpers.parseArguments(toolCall.function.arguments) else {
            return failure("Invalid JSON arguments.", callID: id)
        }

        guard let includeArray = args["include"] as? [String], !includeArray.isEmpty else {
            return failure("Missing or empty 'include' array.", callID: id)
        }

        let fields = Set(includeArray).intersection(Self.validFields)
        if fields.isEmpty {
            return ToolResult(
                toolCallID: id,
                content: ToolHelpers
                    .output(
                        errors: [
                            "No valid fields in 'include'. Valid: \(Self.validFields.sorted().joined(separator: ", "))",
                        ]
                    ),
                isError: true
            )
        }

        let date: Date = if let dateString = args["date"] as? String,
                            let parsed = LocalDateFormatter.parse(dateString)
        {
            parsed
        } else {
            Date()
        }

        do {
            var log = HealthLog(result: ["date": LocalDateFormatter.string(from: date)])
            try await readWeightEnergyAndDiet(fields, from: service, date: date, into: &log)
            try await readActivity(fields, from: service, date: date, into: &log)
            try await readWorkoutsAndSleep(fields, from: service, date: date, into: &log)
            return ToolResult(
                toolCallID: id,
                content: ToolHelpers.output(
                    result: log.result,
                    warnings: log.warnings.isEmpty ? nil : log.warnings
                ),
                isError: false
            )
        } catch {
            return failure(error.localizedDescription, callID: id)
        }
    }

    private func failure(_ message: String, callID: String) -> ToolResult {
        ToolResult(
            toolCallID: callID,
            content: ToolHelpers.output(errors: [message]),
            isError: true
        )
    }

    private struct HealthLog {
        var result: [String: Any]
        var warnings: [String] = []
    }

    private struct Metric {
        let requested: String
        let key: String
        var missing: String?
        let read: @MainActor (Date) async throws -> Double?
    }

    @MainActor private func readMetrics(
        _ metrics: [Metric],
        requested fields: Set<String>,
        date: Date,
        into log: inout HealthLog
    ) async throws {
        for metric in metrics where fields.contains(metric.requested) {
            let value = try await metric.read(date)
            if let value {
                log.result[metric.key] = value
            } else if let missing = metric.missing {
                log.warnings.append(missing)
            }
        }
    }

    @MainActor private func readWeightEnergyAndDiet(
        _ fields: Set<String>, from service: any HealthService, date: Date,
        into log: inout HealthLog
    ) async throws {
        try await readMetrics([
            Metric(requested: "weight", key: "weight_kg", missing: "No weight data available.") {
                try await service.readWeight(for: $0)
            },
            Metric(requested: "calories_consumed", key: "calories_consumed") {
                try await service.readDietaryEnergy(for: $0)
            },
            Metric(requested: "active_calories", key: "active_calories_burned") {
                try await service.readActiveEnergy(for: $0)
            },
            Metric(requested: "resting_calories", key: "resting_calories_burned") {
                try await service.readBasalEnergy(for: $0)
            },
        ], requested: fields, date: date, into: &log)
        if fields.contains("dietary_entries") {
            let samples = try await service.readDietarySamples(for: date)
            log.result["dietary_entries"] = samples.map(dietaryEntry)
        }
    }

    @MainActor private func readActivity(
        _ fields: Set<String>, from service: any HealthService, date: Date,
        into log: inout HealthLog
    ) async throws {
        try await readMetrics([
            Metric(requested: "steps", key: "steps") { try await service.readSteps(for: $0) },
            Metric(requested: "exercise_minutes", key: "exercise_minutes") {
                try await service.readExerciseMinutes(for: $0)
            },
            Metric(
                requested: "resting_heart_rate",
                key: "resting_heart_rate_bpm",
                missing: "No resting heart rate data available."
            ) { try await service.readRestingHeartRate(for: $0) },
            Metric(
                requested: "hrv",
                key: "hrv_ms",
                missing: "No heart rate variability data available."
            ) { try await service.readHeartRateVariability(for: $0) },
        ], requested: fields, date: date, into: &log)
    }

    @MainActor private func readWorkoutsAndSleep(
        _ fields: Set<String>,
        from service: any HealthService,
        date: Date,
        into log: inout HealthLog
    ) async throws {
        if fields.contains("workouts") {
            let workouts = try await service.readWorkouts(for: date)
            log.result["workouts"] = workouts.map(workoutEntry)
        }
        guard fields.contains("sleep") else { return }
        guard let sleep = try await service.readSleep(for: date) else {
            log.warnings.append("No sleep data available.")
            return
        }
        log.result["sleep"] = sleepEntry(sleep)
    }

    private func workoutEntry(_ workout: WorkoutSample) -> [String: Any] {
        var entry: [String: Any] = [
            "type": workout.type,
            "start": LocalDateFormatter.string(from: workout.start),
            "duration_min": workout.duration / 60,
        ]
        if let energy = workout.activeEnergy { entry["active_calories"] = energy }
        if let distance = workout.distance { entry["distance_m"] = distance }
        return entry
    }

    private func sleepEntry(_ sleep: SleepSummary) -> [String: Any] {
        var entry: [String: Any] = [
            "asleep_hours": sleep.asleep,
            "deep_hours": sleep.deep,
            "core_hours": sleep.core,
            "rem_hours": sleep.rem,
            "awake_hours": sleep.awake,
        ]
        if sleep.inBed > 0 { entry["in_bed_hours"] = sleep.inBed }
        return entry
    }

    private func dietaryEntry(_ sample: DietarySample) -> [String: Any] {
        var entry: [String: Any] = [
            "time": LocalDateFormatter.string(from: sample.date),
            "calories": sample.calories,
        ]
        if let name = sample.mealName { entry["meal_name"] = name }
        if let p = sample.protein { entry["protein_g"] = p }
        if let f = sample.fat { entry["fat_g"] = f }
        if let c = sample.carbs { entry["carbs_g"] = c }
        return entry
    }
}
