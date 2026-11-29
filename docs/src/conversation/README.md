# Conversation

A conversation is a persistent sequence of messages between the user and the agent. The conversation system is the runtime that turns each user message into a reply, whether the user is typing, dictating, or on a live call.

```mermaid
flowchart LR
    User["<b>User message</b><br/>type, talk, attach"]
    History["<b>Chat history</b><br/>stored in full"]

    subgraph Turn["Each turn"]
        direction TB
        HintComposer["<b>System hints</b><br/>hydrates context<br/>as a system hint"]
        Loop["<b>Agentic loop</b><br/>stream + tool calls"]
        HintComposer --> Loop
    end

    Provider["<b>Inference<br/>provider</b>"]
    Tools["<b>Tools</b><br/>permission-gated"]

    User --> HintComposer
    History --> HintComposer
    Loop <-->|stream| Provider
    Loop <-->|call| Tools
    Loop -->|reply| User
    Loop -.->|append| History
```

Each turn, the [system-hint composer](./context.md) hydrates the user's message with dynamic context (active skills, intents, interaction mode, space) as a system hint. The [agentic loop](./agentic-loop.md) then streams a response from the [provider](../providers.md), running any [tool calls](../tools/permissions.md) until the reply is complete. The exchange is stored in the chat history, which feeds the next turn. [Context paging](./context-paging.md) bounds the outgoing request as the history grows.

## The pieces

| Piece | Role |
|---|---|
| [The agentic loop](./agentic-loop.md) | Drives the request → stream → tool-call → response cycle each turn. |
| [System hints](./context.md) | Hydrates each turn with dynamic context via the system hint. |
| [Context paging](./context-paging.md) | Bounds requests while preserving stored history and supporting text recovery. |
| [Spaces](./spaces.md) | Organise chats and isolate knowledge by domain. |
| [Attachments](./attachments.md) | Files a message can carry, images today. |

## Message rendering

Chat renders Markdown as native content blocks. A standalone `eigin` fence carries typed JSON for app-rendered components. Currently, Apple Weather attribution is the only supported component:

````markdown
```eigin
{"type":"attribution","source":"apple-weather"}
```
````

The app renders the official mark and legal link. Incomplete blocks wait while streaming; unsupported or invalid blocks remain code. The syntax is preserved in saved messages.
