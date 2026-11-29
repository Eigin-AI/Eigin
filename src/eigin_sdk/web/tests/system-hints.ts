import {
  initialize,
  HintMessageRole as Role,
  systemHintMessageRole,
  GuidanceCapability,
  SystemHintEffect as Effect,
  SystemHintEffectResult as EffectResult,
  SystemHint,
  conversationAppendHint,
  SystemHintComposer,
  SystemHintSection as S,
  SystemHintProfile as P,
  SystemHintInteractionMode as Mode,
  SystemHintDataRequest as Request,
  SystemHintDataResult as Response,
  HintSkillSearchResult,
  KnowledgeWorkspace,
  knowledgeSnapshotScopeKey,
  type SystemHintTurn,
  type SystemHintHost,
} from "../src";

function turn(): SystemHintTurn {
  return {
    conversation: {
      scope: { agentId: "agent", spaceId: undefined },
      chatId: undefined,
      messages: [{ role: Role.User.new(), content: "tell me about alice" }],
      space: undefined,
      interaction: {
        language: "Danish",
        mode: Mode.Text,
        vocabulary: undefined,
      },
    },
    runtime: {
      now: 100,
      profile: P.Full,
      locale: "en",
      environment: undefined,
      model: undefined,
    },
    agent: { skills: undefined, intents: undefined, guidance: undefined },
    sources: { knowledge: false, initiatives: false },
  };
}
const noAcquisition: SystemHintHost = {
  async read() {
    throw new Error("Unexpected acquisition");
  },
};

export const hintTests = {
  async partial() {
    const composer = await SystemHintComposer.create({
      full: [S.Language, S.InteractionMode],
      small: [],
    });
    const first = await composer.compose(turn(), noAcquisition);
    const second = await composer.compose(turn(), noAcquisition);
    return { first: first?.render(), second: second?.render() };
  },
  async knowledgeAndSkills() {
    await initialize();
    const workspace = new KnowledgeWorkspace([
      {
        id: "schema",
        path: "schema.firm",
        readOnly: true,
        content:
          'schema actor { field { name = "name" type = "string" required = true } }',
      },
      {
        id: "alice",
        path: "alice.firm",
        readOnly: false,
        content: 'actor alice { name = "Alice" }',
      },
    ]);
    const input = turn();
    input.sources.knowledge = true;
    input.agent.skills = {
      flow: undefined,
      catalog: [
        {
          id: "mail",
          name: "Mail",
          instruction: "Read mail.",
          summary: "Find messages.",
          alwaysActive: false,
          requiredCapabilities: [],
          connectionPresetName: undefined,
        },
      ],
      activeIds: [],
      connectedCapabilities: [],
      declinedCapabilities: [],
      capabilityProviders: [],
      unavailableActive: [],
    };
    const provider: SystemHintHost = {
      async read(scope, request) {
        if (Request.Knowledge.instanceOf(request))
          return Response.Knowledge.new({
            snapshot: {
              workspace,
              metadata: [],
              scope: knowledgeSnapshotScopeKey(scope.agentId, scope.spaceId),
              accessRevision: "1",
            },
          });
        if (Request.Embedding.instanceOf(request))
          return Response.Embedding.new({ vector: [] });
        if (Request.ValidateKnowledge.instanceOf(request))
          return Response.KnowledgeValidated.new({ valid: true });
        if (Request.SkillSearch.instanceOf(request))
          return Response.Skills.new({
            result: HintSkillSearchResult.Unavailable.new(),
          });
        throw new Error("Unexpected request");
      },
    };
    const composer = await SystemHintComposer.create({
      full: [S.AvailableSkills, S.RelatedKnowledge],
      small: [S.RelatedKnowledge],
    });
    const full = await composer.compose(input, provider);
    input.runtime.profile = P.Small;
    const small = await composer.compose(input, provider);
    return { full: full?.render(), small: small?.render() };
  },
  async languages() {
    await initialize();
    const workspace = new KnowledgeWorkspace([
      {
        id: "schema",
        path: "schema.firm",
        readOnly: true,
        content:
          'schema actor { field { name = "name" type = "string" required = true } }',
      },
      {
        id: "japanese",
        path: "japanese.firm",
        readOnly: false,
        content: 'actor japanese { name = "こんにちは世界" }',
      },
      {
        id: "thai",
        path: "thai.firm",
        readOnly: false,
        content: 'actor thai { name = "ทุกสองสัปดาห์" }',
      },
    ]);
    const queries: string[][] = [];
    const host: SystemHintHost = {
      async read(scope, request) {
        if (Request.SkillSearch.instanceOf(request)) {
          queries.push(request.inner.query.parts);
          return Response.Skills.new({
            result: HintSkillSearchResult.Unavailable.new(),
          });
        }
        if (Request.Knowledge.instanceOf(request))
          return Response.Knowledge.new({
            snapshot: {
              workspace,
              metadata: [],
              scope: knowledgeSnapshotScopeKey(scope.agentId, scope.spaceId),
              accessRevision: "1",
            },
          });
        if (Request.Embedding.instanceOf(request))
          return Response.Embedding.new({ vector: [] });
        if (Request.ValidateKnowledge.instanceOf(request))
          return Response.KnowledgeValidated.new({ valid: true });
        throw new Error("Unexpected read");
      },
    };
    const composer = await SystemHintComposer.create({
      full: [S.AvailableSkills, S.RelatedKnowledge],
      small: [],
    });
    const input = turn();
    input.sources.knowledge = true;
    input.agent.skills = {
      flow: undefined,
      catalog: [
        {
          id: "connect",
          name: "Connect",
          instruction: "",
          summary: "Connect services",
          alwaysActive: false,
          requiredCapabilities: ["mail", "calendar"],
          connectionPresetName: undefined,
        },
      ],
      activeIds: [],
      connectedCapabilities: [],
      declinedCapabilities: [],
      unavailableActive: [],
      capabilityProviders: [
        { capability: "mail", providerNames: ["Mail"] },
        { capability: "calendar", providerNames: ["Calendar"] },
      ],
    };
    input.conversation.messages = [
      { role: Role.User.new(), content: "Dr. Smith left. Café. Next! Fifth?" },
    ];
    const english = (await composer.compose(input, host))?.render();
    input.runtime.locale = "da-DK";
    input.conversation.messages = [
      { role: Role.User.new(), content: "Hr. Jensen gik. Æbler? Ja! Mere." },
    ];
    const danish = (await composer.compose(input, host))?.render();
    input.conversation.messages = [
      { role: Role.User.new(), content: "Tell me about こんにちは" },
    ];
    const japanese = (await composer.compose(input, host))?.render();
    input.conversation.messages = [
      { role: Role.User.new(), content: "Tell me about ทุกสอง" },
    ];
    const thai = (await composer.compose(input, host))?.render();
    return { english, danish, japanese, thai, queries };
  },
  async roles() {
    const composer = await SystemHintComposer.create({
      full: [S.RelatedKnowledge],
      small: [],
    });
    const input = turn();
    input.sources.knowledge = true;
    let reads = 0;
    const host: SystemHintHost = {
      async read(_scope, request) {
        if (!Request.Knowledge.instanceOf(request))
          throw new Error("Unexpected read");
        reads++;
        return Response.Knowledge.new({ snapshot: undefined });
      },
    };
    const custom: string[] = [];
    for (const name of [
      "provider:critic",
      "User",
      "system",
      "developer",
      "tool",
      "assistant",
      "user",
    ]) {
      const role = systemHintMessageRole(name);
      if (Role.Other.instanceOf(role)) custom.push(role.inner.value);
      input.conversation.messages = [{ role, content: "tell me about alice" }];
      await composer.compose(input, host);
    }
    return { reads, custom };
  },
  async typedHint() {
    await initialize();
    const hint = new SystemHint(["one", "", "two"]);
    return {
      content: conversationAppendHint([], hint)[0].message.content,
      empty: conversationAppendHint([], new SystemHint([])).length,
    };
  },
  async effects() {
    const composer = await SystemHintComposer.create({
      full: [S.ChatGuidance],
      small: [],
    });
    const input = turn();
    input.conversation.messages = [
      { role: Role.Assistant.new(), content: "Hello" },
    ];
    input.agent.guidance = {
      bootstrapComplete: true,
      hasSpaces: true,
      isReactive: false,
      proactivityDecided: true,
      capabilities: [GuidanceCapability.CoreDocuments],
    };
    let reads = 0;
    let effects = 0;
    const host: SystemHintHost = {
      async read(_scope, request) {
        if (!Request.GuidanceHistory.instanceOf(request))
          throw new Error("Unexpected read");
        reads++;
        return Response.GuidanceHistory.new({ entries: [] });
      },
      async perform(_scope, effect) {
        if (!Effect.RecordGuidance.instanceOf(effect))
          throw new Error("Unexpected effect");
        effects++;
        return EffectResult.GuidanceRecorded.new({ accepted: effects === 3 });
      },
    };
    const hint = (await composer.compose(input, host))?.render();
    const recorded = { reads, effects, hint };
    let start!: () => void;
    const started = new Promise<void>((resolve) => {
      start = resolve;
    });
    let cancelled = false;
    host.perform = (_scope, _effect, signal) =>
      new Promise((_resolve, reject) => {
        signal.addEventListener(
          "abort",
          () => {
            cancelled = true;
            reject(new DOMException("cancelled", "AbortError"));
          },
          { once: true },
        );
        start();
      });
    const abort = new AbortController();
    const running = composer.compose(input, host, abort.signal);
    await started;
    abort.abort();
    let rejected = false;
    try {
      await running;
    } catch {
      rejected = true;
    }
    const next = await composer.compose(turn(), noAcquisition);
    return { recorded, cancelled, rejected, released: next === undefined };
  },
  async cancellation() {
    const composer = await SystemHintComposer.create({
      full: [S.RelatedKnowledge],
      small: [],
    });
    const input = turn();
    input.sources.knowledge = true;
    let start!: () => void;
    const started = new Promise<void>((resolve) => {
      start = resolve;
    });
    let cancelled = false;
    const provider: SystemHintHost = {
      read(_scope, _request, signal) {
        return new Promise((_resolve, reject) => {
          signal.addEventListener(
            "abort",
            () => {
              cancelled = true;
              reject(new DOMException("cancelled", "AbortError"));
            },
            { once: true },
          );
          start();
        });
      },
    };
    const abort = new AbortController();
    const pending = composer.compose(input, provider, abort.signal);
    await started;
    abort.abort();
    let rejected = false;
    try {
      await pending;
    } catch {
      rejected = true;
    }
    const next = await composer.compose(turn(), noAcquisition);
    return { rejected, cancelled, next: next?.render() };
  },
};
window.hintTests = hintTests;
