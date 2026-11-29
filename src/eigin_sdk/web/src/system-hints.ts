import {
  SystemHintComposer as ComposerCore,
  SystemHintOperation,
  SystemHintProfile,
  systemHintDefaultSections,
  uniffiInitAsync,
  type SystemHintComposerLike,
  type SystemHintHost as HostCore,
  type SystemHintLike,
  type SystemHintEffect,
  type SystemHintEffectResult,
  type SystemHintEffectCompletionLike,
  type SystemHintReadCompletionLike,
  type HintScope,
  type SystemHintDataRequest,
  type SystemHintDataResult,
  type SystemHintSection,
  type SystemHintTurn,
} from "./generated";
import { withCancellation } from "./cancellation";

export {
  HintMessageRole,
  systemHintMessageRole,
  SystemHintSection,
  SystemHintProfile,
  SystemHintInteractionMode,
  SystemHintDataRequest,
  SystemHintDataResult,
  SystemHintError,
  GuidanceCapability,
  HintSkillSearchResult,
  SystemHintEffect,
  SystemHintEffectResult,
} from "./generated";
export type {
  HintScope,
  HintMessage,
  SystemHintTurn,
  HintConversation,
  HintInteraction,
  HintRuntime,
  HintAgentContext,
  HintSources,
  SystemHintEnvironment,
  SystemHintModel,
  SystemHintSpace,
  HintVocabularyEntry,
  HintSkill,
  HintSkills,
  HintCapabilityProviders,
  HintUnavailableSkill,
  HintFlow,
  HintFlowStage,
  HintSkillQuery,
  HintIntent,
  HintIntentTask,
  HintIntentEvent,
  HintIntentSchedule,
  GuidanceContext,
  GuidanceHistoryEntry,
  HintInitiative,
  HintInitiativeTask,
  HintInitiativeOccurrence,
  HintInitiativeOutput,
} from "./generated";

/** Host reads and effects are scoped and cancellable; section policy stays in the SDK. */
export interface SystemHintHost {
  read(
    scope: HintScope,
    request: SystemHintDataRequest,
    signal: AbortSignal,
  ): Promise<SystemHintDataResult>;
  perform?(
    scope: HintScope,
    effect: SystemHintEffect,
    signal: AbortSignal,
  ): Promise<SystemHintEffectResult>;
}

/** Session-local composition with configurable built-in sections. */
export class SystemHintComposer {
  private constructor(private readonly core: SystemHintComposerLike) {}

  static async create(
    configuration: {
      full?: SystemHintSection[];
      small?: SystemHintSection[];
    } = {},
  ): Promise<SystemHintComposer> {
    await uniffiInitAsync(
      new URL("./generated/eigin_sdk.wasm", import.meta.url),
    );
    return new SystemHintComposer(
      new ComposerCore(
        configuration.full ?? systemHintDefaultSections(SystemHintProfile.Full),
        configuration.small ??
          systemHintDefaultSections(SystemHintProfile.Small),
      ),
    );
  }

  async compose(
    turn: SystemHintTurn,
    host: SystemHintHost,
    signal?: AbortSignal,
  ): Promise<SystemHintLike | undefined> {
    const operation = new SystemHintOperation(
      this.core,
      turn,
      new HintHost(host),
    );
    return withCancellation(
      () => operation.cancel(),
      signal,
      () => operation.run(),
    );
  }
}

class HintHost implements HostCore {
  private readonly requests = new Map<bigint, AbortController>();
  constructor(private readonly host: SystemHintHost) {}

  startRead(
    id: bigint,
    scope: HintScope,
    request: SystemHintDataRequest,
    completion: SystemHintReadCompletionLike,
  ): void {
    this.start(
      id,
      (signal) => this.host.read(scope, request, signal),
      completion,
    );
  }

  startEffect(
    id: bigint,
    scope: HintScope,
    effect: SystemHintEffect,
    completion: SystemHintEffectCompletionLike,
  ): void {
    this.start(
      id,
      (signal) => {
        if (!this.host.perform)
          throw new Error("Effect capability unavailable");
        return this.host.perform(scope, effect, signal);
      },
      completion,
    );
  }

  private start<T>(
    id: bigint,
    run: (signal: AbortSignal) => Promise<T>,
    completion: {
      succeed(response: T): boolean;
      fail(message: string): boolean;
    },
  ): void {
    const controller = new AbortController();
    this.requests.set(id, controller);
    void (async () => {
      try {
        const response = await run(controller.signal);
        if (!controller.signal.aborted) completion.succeed(response);
      } catch (error) {
        if (!controller.signal.aborted) completion.fail(String(error));
      } finally {
        this.requests.delete(id);
      }
    })();
  }

  cancelRequest(id: bigint): void {
    const controller = this.requests.get(id);
    this.requests.delete(id);
    controller?.abort();
  }
}
