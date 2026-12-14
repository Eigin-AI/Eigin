import type { ShotEntry } from "./shots";

/** The screen id that draws a shot's own conversation. */
export const conversationScreen = "conversation";

/** Every shot `just generate gallery showcase` renders. Copy stays fictional, per App Store rules. */
export const shotEntries: ShotEntry[] = [
  {
    id: "hero",
    title: "Hero",
    platform: "ios",
    screen: "chat",
    layout: "tilt",
    background: "deep",
    scheme: "light",
    size: "16x9",
    headline: "Personal AI that's truly yours.",
    headlineAt: "center-left",
    headlineSize: "m",
    tilt: { yaw: -24, pitch: 10, roll: 6 },
    placement: { x: 0, y: 0, scale: 1 },
    glare: 0.15,
    light: { angle: -40, height: 35 },
  },
  {
    id: "chat-builder",
    title: "Chat builder",
    platform: "ios",
    screen: conversationScreen,
    layout: "tilt",
    background: "warm",
    scheme: "light",
    size: "16x9",
    headline: "Plans that\nfit your week.",
    headlineAt: "center-left",
    headlineSize: "m",
    tilt: { yaw: -24, pitch: 10, roll: 6 },
    placement: { x: 0, y: 0, scale: 1 },
    glare: 0.15,
    light: { angle: -40, height: 35 },
    conversation: [
      { kind: "user", text: "Can you plan a slow Saturday in Lisbon? I land Friday night." },
      { kind: "tools", text: "Check weather | Sunny, 24°\nSearch notes | lisbon-ideas.md" },
      {
        kind: "agent",
        text: "Sunny all day, so here's an easy one from your notes:\n\n- **Morning:** coffee in Príncipe Real, then wander down to Alfama.\n- **Afternoon:** lunch by the river and a long sit at the Gulbenkian garden.\n- **Evening:** sunset at the Graça viewpoint.\n\nWant me to keep it this loose?",
      },
      {
        kind: "options",
        text: "Keep it loose | Nothing booked, just the outline\nBook dinner | A table near Graça for eight\nSlower still | Drop the evening plans",
      },
    ],
  },
  // The README and docs hero: something the app does today, left to run on its own.
  {
    id: "get-eigin",
    title: "Get Eigin",
    platform: "ios",
    screen: conversationScreen,
    layout: "tilt",
    background: "impact",
    scheme: "light",
    size: "16x9",
    headline: "Your AI.\nOn your terms.",
    headlineAt: "center-left",
    headlineSize: "l",
    tilt: { yaw: -24, pitch: 10, roll: 6 },
    placement: { x: 4, y: 0, scale: 1 },
    glare: 0.15,
    light: { angle: -40, height: 35 },
    scroll: 0,
    conversation: [
      { kind: "user", text: "Keep an eye on school emails for me?" },
      {
        kind: "agent",
        text: "OK, I'll keep an eye on it. For now, there's a **trip form** and Thursday's **bake sale**. What should we tackle first?",
      },
      {
        kind: "options",
        text: "Fill in the form | I'll draft it for you to check. | create\nRemind me Thursday | For the bake sale | focus",
      },
    ],
  },
  // The website's "Get Eigin" section: the same moment, unframed, for a dark page.
  {
    id: "website-get",
    title: "Website: Get Eigin",
    platform: "ios",
    screen: conversationScreen,
    layout: "tilt",
    background: "transparent",
    scheme: "light",
    size: "1x1",
    headline: "",
    headlineAt: "center-left",
    headlineSize: "l",
    tilt: { yaw: -24, pitch: 10, roll: 6 },
    placement: { x: 0, y: -1.5, scale: 1.33 },
    glare: 0.15,
    light: { angle: -40, height: 35 },
    scroll: 0,
    conversation: [
      { kind: "user", text: "Keep an eye on school emails for me?" },
      {
        kind: "agent",
        text: "OK, I'll keep an eye on it. For now, there's a **trip form** and Thursday's **bake sale**. What should we tackle first?",
      },
      {
        kind: "options",
        text: "Fill in the form | I'll draft it for you to check. | create\nRemind me Thursday | For the bake sale | focus",
      },
    ],
  },
];
