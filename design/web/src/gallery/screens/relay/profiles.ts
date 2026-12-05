import type { IconName } from "@lib/generated/icons";

/** Model preferences shared by the gallery's onboarding and Relay connection. */
export type Profile = "European" | "Claude" | "ChatGPT";

export const relayProfiles: { label: Profile; description: string; symbol: IconName }[] = [
  {
    label: "European",
    description: "Use cloud AI models from European-owned providers.",
    symbol: "illustration/european-stars",
  },
  {
    label: "Claude",
    description: "Use Anthropic’s Claude models through Eigin.",
    symbol: "provider/anthropic",
  },
  {
    label: "ChatGPT",
    description: "Use OpenAI’s GPT models through Eigin.",
    symbol: "provider/openai",
  },
];

/** Preview catalogs always include the European profile. */
export function availableProfiles(catalog: string) {
  return relayProfiles.filter(
    (profile) => catalog === "All three profiles" || profile.label === "European",
  );
}
