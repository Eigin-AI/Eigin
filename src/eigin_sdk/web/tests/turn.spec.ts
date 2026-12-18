import { expect, test, type Page, type Route } from "@playwright/test";

const names = ["web_search", "print", "mcp__desk__count"];
const handshake = ["initialize", "notifications/initialized", "tools/list"];
type Message = { role: string; content: string; tool_call_id?: string };
type RequestBody = {
  messages: Message[];
  tools: { function: { name: string } }[];
};

function delta(delta: object, finish_reason: string | null = null) {
  return `data: ${JSON.stringify({ choices: [{ index: 0, delta, finish_reason }] })}\n\n`;
}

function calls(round: number, tools: string[]) {
  const args = [{ query: `books ${round}`, focus: "books" }, {}, { n: round }];
  const tool_calls = tools.map((name, index) => ({
    index,
    id: `call-${round}-${index}`,
    type: "function",
    function: { name, arguments: JSON.stringify(args[names.indexOf(name)]) },
  }));
  return delta({ role: "assistant", tool_calls }) + delta({}, "tool_calls");
}

const headers = { "access-control-allow-origin": "*" };
async function mcp(route: Route, method: string, id: number) {
  if (method === "notifications/initialized")
    return route.fulfill({ status: 202, headers });
  const results: Record<string, object> = {
    initialize: {
      protocolVersion: "2025-06-18",
      capabilities: { tools: {} },
      serverInfo: { name: "desk", version: "1" },
    },
    "tools/list": {
      tools: [
        {
          name: "count",
          description: "Count",
          inputSchema: {
            type: "object",
            properties: { n: { type: "integer" } },
            required: ["n"],
          },
        },
      ],
    },
    "tools/call": { content: [{ type: "text", text: "counted one" }] },
  };
  return route.fulfill({
    headers,
    json: { jsonrpc: "2.0", id, result: results[method] },
  });
}

async function endpoints(page: Page, rounds = 1, tools = names) {
  const requests: RequestBody[] = [];
  const methods: string[] = [];
  const remote: unknown[] = [];
  const searches: object[] = [];
  await page.route("https://turn.test/**", async (route) => {
    const request = route.request();
    const url = new URL(request.url());
    if (request.method() === "OPTIONS")
      return route.fulfill({
        status: 204,
        headers: {
          ...headers,
          "access-control-allow-methods": "POST, GET",
          "access-control-allow-headers": "*",
        },
      });
    if (url.pathname === "/v1/search") {
      searches.push(Object.fromEntries(url.searchParams));
      return route.fulfill({ headers, body: "found one book" });
    }
    if (url.pathname === "/mcp") {
      const { method, id, params } = request.postDataJSON();
      methods.push(method);
      if (method === "tools/call") remote.push(params);
      return mcp(route, method, id);
    }
    if (!url.pathname.endsWith("/chat/completions")) return route.abort();
    requests.push(request.postDataJSON());
    const body =
      requests.length <= rounds
        ? calls(requests.length, tools)
        : delta({ content: "All done" }) + delta({}, "stop");
    return route.fulfill({
      headers,
      contentType: "text/event-stream",
      body: body + "data: [DONE]\n\n",
    });
  });
  await page.goto("/tests/turn.html");
  await page.waitForFunction(() => window.runTurnTest !== undefined);
  return { requests, methods, remote, searches };
}

function results(body: RequestBody) {
  return body.messages.filter((message) => message.role === "tool");
}

test("one WASM turn returns search, JS and MCP results to the model in call order", async ({
  page,
}) => {
  const wire = await endpoints(page);
  const result = await page.evaluate(() => window.runTurnTest("approve"));
  expect(result.answer).toBe("All done");
  expect(result.native).toEqual(["printer:1"]);
  expect(result.prompts).toEqual(names);
  expect(wire.searches).toEqual([
    { q: "books 1", focus: "books", region: "dk" },
  ]);
  expect(wire.methods).toEqual([...handshake, "tools/call"]);
  expect(wire.remote).toEqual([{ name: "count", arguments: { n: 1 } }]);
  expect(wire.requests).toHaveLength(2);
  expect(wire.requests[0].tools.map((tool) => tool.function.name)).toEqual(
    names,
  );
  expect(results(wire.requests[1])).toMatchObject([
    {
      tool_call_id: "call-1-0",
      content: expect.stringContaining("found one book"),
    },
    { tool_call_id: "call-1-1", content: "printed once" },
    {
      tool_call_id: "call-1-2",
      content: expect.stringContaining("counted one"),
    },
  ]);
});

test("denials survive changed arguments and registry refresh for every origin", async ({
  page,
}) => {
  const wire = await endpoints(page, 2);
  const result = await page.evaluate(() => window.runTurnTest("deny"));
  expect(result.answer).toBe("All done");
  expect(result.prompts).toEqual(names);
  expect(result.saved).toEqual([]);
  expect(result.native).toEqual([]);
  expect(wire.searches).toEqual([]);
  expect(wire.methods).toEqual(handshake);
  const repeated = [...names, ...names];
  expect(
    result.statuses.filter((status) => status.endsWith(":Denied")),
  ).toEqual(repeated.map((name) => `${name}:Denied`));
  expect(results(wire.requests[2]).map((message) => message.content)).toEqual(
    repeated.map((name) =>
      expect.stringContaining(
        `The user denied \`${name}\`. Do not call it again in this turn. Continue with what you have. If you need the tool to answer, explain why and ask the user how they’d like you to proceed.`,
      ),
    ),
  );
});

test("missing prompt UI never claims user denial", async ({ page }) => {
  const wire = await endpoints(page, 1, ["print"]);
  const result = await page.evaluate(() => window.runTurnTest("no-ui"));
  expect(result.prompts).toEqual([]);
  expect(result.native).toEqual([]);
  const [message] = results(wire.requests[1]);
  expect(message.content).not.toContain("user denied");
  expect(message.content).toMatch(/unavailable|approval|permission/i);
});

for (const mode of ["pending-prompt", "pending-native"] as const) {
  test(`abort cancels ${mode} and a late completion cannot advance the turn`, async ({
    page,
  }) => {
    const wire = await endpoints(page, 1, ["print"]);
    const result = await page.evaluate(
      (mode) => window.runTurnTest(mode),
      mode,
    );
    expect(result.aborted).toBe(true);
    expect(result.cancelled).toBe(true);
    expect(result.saved).toEqual([]);
    expect(result.native).toEqual(
      mode === "pending-native" ? ["printer:1"] : [],
    );
    expect(wire.requests).toHaveLength(1);
  });
}
