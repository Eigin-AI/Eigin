import Factory
import Foundation
import Observation

/// Owns eligibility requests; only explicit claiming starts an allowance.
@MainActor @Observable
final class OnboardingCreditsModel {
    enum State: Equatable {
        case checking
        case available(StarterCreditOffer)
        case ready(CreditWallet)
        case purchased
        case unavailable
    }

    enum InspectionFailure {
        case timeout
        case failed(any Error)
    }

    private(set) var inspectionFailure: InspectionFailure?
    private(set) var state: State = .checking
    private(set) var isWorking = false
    private(set) var isClaiming = false
    var error: String?

    private let starter: any StarterCreditsService
    private let wallets: any CreditWalletManager
    private let relay: any RelayClient
    private let inspectionTimeout: Duration
    private let claimTimeout: Duration

    private var generation = 0
    private var inspection: Task<State, Error>?
    private var pendingClaim: Task<CreditWallet, Error>?

    init(
        starter: any StarterCreditsService = Container.shared.starterCreditsService(),
        wallets: any CreditWalletManager = Container.shared.creditWalletManager(),
        relay: any RelayClient = Container.shared.relayClient(),
        inspectionTimeout: Duration = .seconds(10),
        claimTimeout: Duration = .seconds(30)
    ) {
        self.starter = starter
        self.wallets = wallets
        self.relay = relay
        self.inspectionTimeout = inspectionTimeout
        self.claimTimeout = claimTimeout
    }

    // MARK: - Inspection

    func refresh(superseding: Bool = false) async {
        if superseding {
            cancel()
        }
        guard !isWorking else { return }

        generation += 1
        let request = generation
        let previousWallets = wallets.wallets()
        isWorking = true
        inspectionFailure = nil
        defer {
            if request == generation {
                isWorking = false
            }
        }

        let work = Task { try await loadInspectionState() }
        inspection = work
        let deadline = startTimeout(for: work, after: inspectionTimeout, request: request) {
            StarterCreditDiagnostics().report(.inspect, .operation, .timeout)
            self.inspectionFailure = .timeout
            self.state = self.newlyAcquiredState(since: previousWallets) ?? .unavailable
        }
        defer { deadline.cancel() }

        do {
            let result = try await withTaskCancellationHandler {
                try await work.value
            } onCancel: {
                work.cancel()
            }

            try Task.checkCancellation()
            guard request == generation else { return }
            state = newlyAcquiredState(since: previousWallets) ?? result
        } catch {
            guard request == generation, !Task.isCancelled else { return }
            inspectionFailure = .failed(error)
            state = newlyAcquiredState(since: previousWallets) ?? .unavailable
        }
    }

    private func loadInspectionState() async throws -> State {
        if let wallet = try? await refreshSpendableWallet() {
            try Task.checkCancellation()
            return wallet.kind == "starter" ? .ready(wallet) : .purchased
        }
        try Task.checkCancellation()
        let availability = try await starter.inspect()
        try Task.checkCancellation()
        switch availability {
        case .available(let offer):
            return .available(offer)
        case .wallet(let wallet):
            return wallet.isSpendable ? .ready(wallet) : .unavailable
        case .unavailable:
            return .unavailable
        }
    }

    // MARK: - Claiming

    func claim() async {
        guard !isWorking, case .available = state else { return }
        generation += 1
        let request = generation
        isWorking = true
        isClaiming = true
        error = nil
        defer {
            if request == generation {
                isWorking = false
                isClaiming = false
            }
        }

        let work = Task { try await starter.claim() }
        pendingClaim = work
        let deadline = startTimeout(for: work, after: claimTimeout, request: request) {
            StarterCreditDiagnostics().report(.claim, .operation, .timeout)
            self.state = .unavailable
        }
        defer { deadline.cancel() }

        do {
            let wallet = try await withTaskCancellationHandler {
                try await work.value
            } onCancel: {
                work.cancel()
            }

            try Task.checkCancellation()
            guard request == generation else { return }
            state = wallet.isSpendable ? .ready(wallet) : .unavailable
        } catch RelayClientError.offerUnavailable {
            if request == generation {
                state = .unavailable
            }
        } catch {
            guard request == generation, !Task.isCancelled else { return }
            state = .unavailable
        }
    }

    private func startTimeout(
        for work: Task<some Sendable, Error>,
        after timeout: Duration,
        request: Int,
        onTimeout: @escaping @MainActor () -> Void
    ) -> Task<Void, Never> {
        Task {
            try? await Task.sleep(for: timeout)
            guard !Task.isCancelled, request == generation else { return }
            work.cancel()
            generation += 1
            isWorking = false
            isClaiming = false
            onTimeout()
        }
    }

    // MARK: - Purchase and restore

    /// Supersede foreground checks when a purchase or restore completes.
    func acquisitionCompleted(wallet: CreditWallet? = nil, offer: StarterCreditOffer? = nil) {
        cancel()
        inspectionFailure = nil
        if let wallet, wallet.isSpendable {
            state = wallet.kind == "starter" ? .ready(wallet) : .purchased
        } else {
            state = offer.map(State.available) ?? .unavailable
        }
    }

    private func newlyAcquiredState(since previous: [CreditWallet]) -> State? {
        let usable = wallets.wallets().filter { $0.isSpendable && !previous.contains($0) }
        if usable.contains(where: { $0.kind != "starter" }) {
            return .purchased
        }
        return usable.first.map(State.ready)
    }

    // MARK: - Continue and cancellation

    /// Require a successful server refresh before starting cloud inference.
    func prepareContinue() async throws {
        guard let wallet = try await refreshSpendableWallet() else {
            state = .unavailable
            throw CreditsError.noCreditsRemaining
        }
        try Task.checkCancellation()
        state = wallet.kind == "starter" ? .ready(wallet) : .purchased
    }

    /// Invalidate late eligibility results when navigation cancels the screen.
    func cancel() {
        inspection?.cancel()
        pendingClaim?.cancel()
        generation += 1
        isWorking = false
        isClaiming = false
    }

    // MARK: - Wallet refresh

    private func refreshSpendableWallet() async throws -> CreditWallet? {
        var lastError: Error?
        // Purchases can resolve setup without waiting for Apple entitlement verification.
        let candidates = wallets.wallets().sorted { $0.kind != "starter" && $1.kind == "starter" }
        for wallet in candidates where wallet.status == .active {
            do {
                if let refreshed = try await refreshWallet(wallet) {
                    return refreshed
                }
            } catch {
                try Task.checkCancellation()
                StarterCreditDiagnostics().failed(.refresh, .wallet, error)
                lastError = error
            }
        }
        if let lastError {
            throw lastError
        }
        return nil
    }

    private func refreshWallet(_ previous: CreditWallet) async throws -> CreditWallet? {
        StarterCreditDiagnostics().report(.refresh, .wallet, .started)
        var wallet = previous
        try await wallet.refresh(relay.balance(token: wallet.token))
        try Task.checkCancellation()
        wallet = try wallets.reconcile(wallet, replacing: previous)
        StarterCreditDiagnostics().report(
            .refresh,
            .wallet,
            wallet.isSpendable ? .ready : .unavailable
        )
        return wallet.isSpendable ? wallet : nil
    }
}
