import {
  experimentalTurn as sdk,
  FetchTransport,
  initialize,
  OpenAICompatible,
} from "../src";

type Mode = "approve" | "deny" | "no-ui" | "pending-prompt" | "pending-native";
const baseUrl = "https://turn.test";

async function registry(canPrompt: boolean) {
  const session = new sdk.McpSession(
    `${baseUrl}/mcp`,
    "desk",
    new FetchTransport(),
    false,
  );
  const [remote] = await session.discover();
  const search = new sdk.SearchTool(
    new sdk.RelayApiClient(baseUrl, "test-key"),
    new FetchTransport(),
    "dk",
    false,
  );
  const bindings = [
    sdk.ToolBinding.Sdk.new({
      tool: sdk.SdkTool.WebSearch.new({ tool: search }),
    }),
    sdk.ToolBinding.Host.new({
      handle: "printer:1",
      definition: {
        name: "print",
        description: "Print once",
        parametersJson: '{"type":"object","properties":{}}',
      },
    }),
    sdk.ToolBinding.Mcp.new({ tool: remote }),
  ];
  return new sdk.TurnToolRegistry(
    bindings.map((binding, i) => ({
      binding,
      interactive: false,
      capabilities: [
        {
          key: ["web_search", "print", "mcp__desk__count"][i],
          defaultPermission: sdk.CallPermission.Ask,
          userConfigurable: true,
          discovered: i === 2,
        },
      ],
    })),
    {
      builtIn: new Map(),
      discovered: new Map(),
      chat: [],
      canPrompt,
      scope: sdk.ToolGrantScope.Chat,
    },
  );
}

async function run(mode: Mode) {
  await initialize();
  const tools = await registry(mode !== "no-ui");
  const provider = await OpenAICompatible.create({
    baseUrl,
    apiToken: "",
    extraHeaders: new Map(),
  });
  const controller = new AbortController();
  const prompts: string[] = [];
  const native: string[] = [];
  const saved: string[][] = [];
  const statuses: string[] = [];
  let pending: bigint | undefined;
  let cancelled = false;
  function suspend(id: bigint, resume: () => void) {
    pending = id;
    queueMicrotask(() => {
      controller.abort();
      resume();
    });
  }
  const host: sdk.ToolHost = {
    prompt(id, call, done) {
      prompts.push(call.name);
      if (mode === "pending-prompt") {
        suspend(id, () => done.succeed(sdk.CallGrant.ForChat));
      } else {
        done.succeed(mode === "deny" ? sdk.CallGrant.Deny : sdk.CallGrant.Once);
      }
    },
    invokeHostTool(id, handle, call, done) {
      native.push(handle);
      const finish = () =>
        done.succeed({
          toolCallId: call.id,
          content: "printed once",
          isError: false,
        });
      if (mode === "pending-native") suspend(id, finish);
      else finish();
    },
    saveGrant(_id, keys, done) {
      saved.push(keys);
      done.succeed();
    },
    toolStatus(_id, call, status, done) {
      statuses.push(`${call.name}:${sdk.ToolStatus[status]}`);
      done.succeed();
    },
    cancelOperation(id) {
      if (id === pending) cancelled = true;
    },
  };
  let answer: string | undefined;
  let aborted = false;
  try {
    const output = await sdk.runTurn(
      { provider, tools, host, model: "test", prompt: "Run the tools" },
      controller.signal,
    );
    answer = output.at(-1)?.message.content;
  } catch (error) {
    if (error !== controller.signal.reason) throw error;
    aborted = true;
  }
  return { prompts, native, saved, statuses, answer, aborted, cancelled };
}

declare global {
  interface Window {
    runTurnTest: typeof run;
  }
}
window.runTurnTest = run;
