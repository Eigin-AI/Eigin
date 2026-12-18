import { withCancellation } from "./cancellation";
import {
  ChatTurnOperation,
  InferenceError,
  ModelRouter,
  RequestError,
  TurnFailure,
  type InferenceCompletionInput,
  type InferenceEvent,
  type RequestHost,
  type TurnContext,
  type TurnHost,
  type TurnOutputEntry,
  type TurnToolRegistryLike,
} from "./generated";

export {
  CallGrant,
  CallPermission,
  McpSession,
  RelayApiClient,
  SearchTool,
  SdkTool,
  ToolGrantScope,
  ToolBinding,
  ToolStatus,
  TurnToolRegistry,
} from "./generated";
export type {
  GrantContext,
  ToolRegistration,
  TurnOutputEntry,
} from "./generated";

/** Host callbacks must complete once and stop pending work on cancelOperation. */
export type ToolHost = Pick<
  TurnHost,
  "invokeHostTool" | "prompt" | "saveGrant" | "toolStatus" | "cancelOperation"
>;

/** A single cloud provider and fixed registry for one text submission. */
export interface TurnOptions {
  provider: {
    stream(
      input: InferenceCompletionInput,
    ): AsyncIterableIterator<InferenceEvent>;
  };
  model: string;
  prompt: string;
  tools: TurnToolRegistryLike;
  host: ToolHost;
}

/** Run a complete SDK turn after initialize(), including subsequent tool rounds. */
export function runTurn(
  options: TurnOptions,
  signal?: AbortSignal,
): Promise<TurnOutputEntry[]> {
  const { model, prompt, tools, host, provider } = options;
  const operation = new ChatTurnOperation(
    {
      model,
      messages: [{ role: "user", content: prompt, isCompactionSummary: false }],
      tools,
      allowInterruptionRecovery: false,
      propagateStreamCancellation: true,
    },
    new ModelRouter(),
    {
      prepare(_id, context, _inline, done) {
        done.succeed(
          "browser",
          false,
          undefined,
          requestHost(provider, context),
        );
      },
      invokeHostTool: (...args) => host.invokeHostTool(...args),
      prompt: (...args) => host.prompt(...args),
      saveGrant: (...args) => host.saveGrant(...args),
      toolStatus: (...args) => host.toolStatus(...args),
      cancelOperation: (id) => host.cancelOperation(id),
      notify: (_id, _event, done) => done.succeed(),
      present: (_id, _work, done) => done.succeed(),
      refreshTools: (_id, done) => done.succeed(tools),
      signals: (_id, _boundary, done) =>
        done.succeed({
          cancelled: false,
          stopped: false,
          terminate: false,
        }),
      classifyFailure: () => TurnFailure.Terminal,
    },
  );
  return withCancellation(
    () => operation.cancel(),
    signal,
    () => operation.run(),
  );
}

function requestHost(
  provider: TurnOptions["provider"],
  context: TurnContext,
): RequestHost {
  const history = [
    ...context.initialMessages,
    ...context.output.map(({ message }) => message),
  ];
  const streams = new Map<bigint, AsyncIterableIterator<InferenceEvent>>();
  const reads = new Map<bigint, bigint>();
  function close(candidate: bigint) {
    const stream = streams.get(candidate);
    streams.delete(candidate);
    void stream?.return?.();
  }
  return {
    wallTime: () => Date.now() / 1000,
    reported() {},
    validate: (_id, _candidate, _model, done) => done.succeed(),
    refreshCatalog: (_id, _provider, done) => done.succeed(undefined),
    refreshHealth: (_id, _provider, done) => done.succeed([]),
    startCandidate(_id, candidate, model, _effort, done) {
      try {
        streams.set(
          candidate,
          provider.stream({
            model,
            messages: history.map((message) => ({
              ...message,
              images: [],
              hasAttachments: false,
              providerMetadata: message.providerMetadata ?? new Map(),
            })),
            tools: context.tools,
            isRelay: false,
            textOnly: false,
          }),
        );
        if (!done.succeed()) close(candidate);
      } catch (error) {
        done.fail(requestError(error));
      }
    },
    async read(id, candidate, done) {
      reads.set(id, candidate);
      try {
        const event = await streams.get(candidate)?.next();
        done.succeed(event?.done ? undefined : event?.value);
      } catch (error) {
        done.fail(requestError(error));
      } finally {
        reads.delete(id);
      }
    },
    cancelOperation(id) {
      const candidate = reads.get(id);
      if (candidate !== undefined) close(candidate);
    },
    cancelCandidate: close,
  };
}

function requestError(error: unknown): RequestError {
  return RequestError.Inference.new(
    InferenceError.instanceOf(error)
      ? error
      : InferenceError.Transport.new({ reason: String(error) }),
  );
}
