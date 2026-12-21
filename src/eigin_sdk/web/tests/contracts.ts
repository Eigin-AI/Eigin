import {
  prepareForSpeech,
  SpokenTextLocale,
  htmlToMarkdown,
  initialize,
  rankSkills,
  skillRankingDefaults,
  SkillRanking,
  truncateMarkdown,
} from "../src";
import { diagnostics } from "./diagnostics";
import { knowledgeWorkspaceContract } from "./knowledge";
import {
  prepareToolScreening,
  relayScreeningSource,
  ToolPartOrigin,
  BindingTestError,
  InferenceEvent,
  performanceEventsFixture,
  InitializationError,
  PendingOperation,
  ToolCallDeadline,
  failInitializationFixture,
  uniffiInitAsync,
} from "./generated";

function assert(condition: boolean, message: string): asserts condition {
  if (!condition) throw new Error(message);
}

async function rejection(operation: Promise<unknown>): Promise<unknown> {
  try {
    await operation;
  } catch (error) {
    return error;
  }
  throw new Error("Expected a typed error, but operation succeeded");
}

export const contracts = {
  knowledgeWorkspaceContract,
  async skillRanking() {
    await initialize();
    const embeddingSpace = { model: "test", revision: "1", encoding: "mean" };
    const query = {
      text: "git",
      embedding: { embeddingSpace, values: [1, 0] },
    };
    const candidate = {
      id: "server",
      name: "GitLab",
      descriptor: "",
      toolKeys: [],
      embedding: { embeddingSpace, values: [0, 1] },
    };
    const defaults = skillRankingDefaults();
    const result = rankSkills(
      [query],
      [candidate],
      defaults.hintThreshold,
      defaults.hintLimit,
    );
    assert(SkillRanking.Matches.instanceOf(result), "expected matches");
    return result.inner.hits;
  },
  screening(content: string) {
    const parts = prepareToolScreening(
      "fixture",
      { toolCallId: "search", content, isError: false },
      {
        errorOrigin: undefined,
        fields: [
          {
            name: "query",
            origin: ToolPartOrigin.Unknown,
            sources: [],
          },
          {
            name: "content",
            origin: ToolPartOrigin.External,
            sources: [relayScreeningSource("search")],
          },
        ],
      },
    );
    return parts.map(({ id, text, origin, sources }) => ({
      id,
      text,
      origin: ToolPartOrigin[origin],
      sources,
    }));
  },
  async spokenText() {
    await initialize();
    assert(
      prepareForSpeech("**5**", SpokenTextLocale.UsEnglish) === "five",
      "English pronunciation",
    );
    assert(
      prepareForSpeech("**5**", SpokenTextLocale.Danish) === "fem",
      "Danish pronunciation",
    );
  },
  async markdownConversion() {
    await initialize();
    const html = '<p><a href="/guide">Guide</a></p><p>More words here</p>';
    const first = "[Guide](https://example.org/guide)";
    const limit = first.length + 4;
    const result = htmlToMarkdown(html, "https://example.org/page", limit);
    assert(
      result.markdown === first,
      "Relative link or paragraph boundary changed",
    );
    assert(
      result.warnings[0] === `Content truncated to ${limit} characters.`,
      "Missing warning",
    );
    for (const tag of ["div", "article"]) {
      const nested =
        `<${tag}>`.repeat(1024) +
        '<h2><a href="/guide"><strong>Guide</strong></a></h2>' +
        `</${tag}>`.repeat(1024);
      assert(
        htmlToMarkdown(nested, "https://example.org", undefined).markdown ===
          "## [**Guide**](https://example.org/guide)",
        `Deep ${tag} semantics changed`,
      );
    }
    const wide = "<tr>" + "<td>field</td>".repeat(512) + "</tr>";
    const sparse =
      "<table>" + wide + "<tr><td>value</td></tr>".repeat(512) + "</table>";
    const table = htmlToMarkdown(sparse, undefined, undefined).markdown;
    assert(
      table.endsWith("| value |") && table.length < sparse.length,
      "Sparse rows expanded",
    );
    assert(truncateMarkdown("a👩🏽‍💻b", 2).markdown === "a👩🏽‍💻", "Split grapheme");
  },
  async performanceEventsPreserveOptionalMeasurements() {
    const events = performanceEventsFixture();
    assert(events.length === 3, "Expected three operational events");
    const values = events.map((event) => {
      assert(
        InferenceEvent.Performance.instanceOf(event),
        "Expected typed performance event",
      );
      return event.inner.measurement;
    });
    assert(
      values[0].timeToFirstTokenMs === 125.5,
      "TTFT precision or units changed",
    );
    assert(values[0].tokensPerSecond === 8.25, "Throughput changed");
    assert(
      values[1].timeToFirstTokenMs === undefined &&
        values[1].tokensPerSecond === undefined,
      "Missing measurements became values",
    );
    assert(
      values[2].timeToFirstTokenMs === 0 &&
        values[2].tokensPerSecond === undefined,
      "Zero TTFT became missing",
    );
  },
  diagnostics,
  async toolDeadlinesSettleOnce() {
    const pending = new ToolCallDeadline(5);
    assert(!(await pending.completedInTime()), "Deadline did not expire");
    pending.complete();
    assert(!(await pending.completedInTime()), "Late result replaced timeout");
    const finished = new ToolCallDeadline(0xffff_ffff);
    const result = finished.completedInTime();
    // Give an overflowing signed browser timer time to fire.
    await new Promise((resolve) => setTimeout(resolve, 20));
    finished.complete();
    assert(await result, "Host completion did not wake the runner");
  },
  async initializationErrorPreservesReason() {
    const error = await rejection(failInitializationFixture());
    assert(
      InitializationError.Unavailable.instanceOf(error),
      "Expected InitializationError.Unavailable",
    );
    assert(
      InitializationError.Unavailable.getInner(error).reason ===
        "binding fixture",
      "Initialization error lost its reason",
    );
  },

  async pendingSuccessPreservesValue() {
    const operation = new PendingOperation();
    const result = operation.run();
    await operation.waitUntilPending();
    operation.succeed("host completion");
    assert((await result) === "host completion", "Success payload changed");
  },

  async pendingFailurePreservesVariantAndPayload() {
    const operation = new PendingOperation();
    const result = rejection(operation.run());
    await operation.waitUntilPending();
    operation.fail(42, "host failure");
    const error = await result;
    assert(
      BindingTestError.Rejected.instanceOf(error),
      "Expected BindingTestError.Rejected",
    );
    const payload = BindingTestError.Rejected.getInner(error);
    assert(payload.code === 42, "Error code changed");
    assert(payload.reason === "host failure", "Error reason changed");
  },

  async operationsCompleteIndependently() {
    const first = new PendingOperation();
    const second = new PendingOperation();
    let firstCompleted = false;
    const firstResult = first.run().then((value) => {
      firstCompleted = true;
      return value;
    });
    const secondResult = second.run();
    await Promise.all([first.waitUntilPending(), second.waitUntilPending()]);
    second.succeed("second");
    assert((await secondResult) === "second", "Second payload changed");
    assert(!firstCompleted, "Completing second also completed first");
    first.succeed("first");
    assert((await firstResult) === "first", "First payload changed");
  },
};

await uniffiInitAsync(new URL("./generated/eigin_sdk.wasm", import.meta.url));
window.contracts = contracts;
