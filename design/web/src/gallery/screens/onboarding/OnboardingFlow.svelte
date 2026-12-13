<script lang="ts">
  import { Button, OptionsCarousel } from "@lib";
  import OptionSelector from "@gallery/catalog/OptionSelector.svelte";
  import { useStageControls } from "@gallery/screens/stageControls.svelte";
  import RelaySetupScreen from "@gallery/screens/relay/RelaySetupScreen.svelte";
  import NameStep from "@gallery/screens/onboarding/NameStep.svelte";
  import OnboardingChat from "@gallery/screens/onboarding/OnboardingChat.svelte";
  import OnboardingScaffold from "@gallery/screens/onboarding/OnboardingScaffold.svelte";
  import { introductions, type IntroductionLength } from "@gallery/screens/onboarding/conversation";
  import { TURN_TITLE_DELAY_MS, WELCOME_TITLE_DELAY_MS } from "@gallery/screens/onboarding/opening";
  import {
    avatarProgress,
    isSetupStep,
    priorities,
    speech,
    type OnboardingStep,
  } from "@gallery/screens/onboarding/steps";

  let { start = "welcome" }: { start?: OnboardingStep } = $props();

  const order: OnboardingStep[] = [
    "welcome",
    "name",
    "priority",
    "relay-setup",
    "conversation",
    "reveal",
  ];

  /* Jumping in past the name step, the flow has a name to use. */
  // svelte-ignore state_referenced_locally
  const startsPastName = order.indexOf(start) > order.indexOf("name");

  // svelte-ignore state_referenced_locally
  let step = $state<OnboardingStep>(start);
  let name = $state(startsPastName ? "Alex" : "");
  let priority = $state(priorities[0].title);
  const speeds = { "1×": 1, "½×": 0.5, "¼×": 0.25 };
  let speed = $state<keyof typeof speeds>("1×");
  let introduction = $state<IntroductionLength>("typical");
  /* Bumped to replay the flow from where this page starts it. */
  let run = $state(0);

  let scenario = $state("Offer available");
  let claimed = $state(false);
  let paid = $state(false);
  let consented = $state(false);
  let downloadStage = $state<import("@gallery/screens/localModel").DownloadStage>("not installed");

  const line = $derived(speech(step, name.trim()));

  const isRelayStep = $derived(step === "relay-setup");
  useStageControls(() => (isRelayStep ? undefined : controls));

  function replay() {
    step = start;
    name = startsPastName ? "Alex" : "";
    scenario = "Offer available";
    claimed = false;
    paid = false;
    consented = false;
    downloadStage = "not installed";
    run += 1;
  }
</script>

<!-- The app drives these from storage and the network; here they are by hand. -->
{#snippet controls()}
  <Button label="Replay" variant="secondary" size="small" onclick={replay} />
  {#if step === "reveal"}
    <OptionSelector options={Object.keys(speeds)} bind:value={speed} />
    <OptionSelector options={Object.keys(introductions)} bind:value={introduction} />
  {/if}
{/snippet}

<!--
  First launch, as one flow. The setup steps share one scaffold, so the
  avatar stays put and keeps filling as each line is spoken; the conversation
  takes over from there and ends in the agent's reveal.
-->
<!-- A new speed or introduction replays the reveal with it. -->
{#key `${run}-${speed}-${introduction}`}
  {#if isRelayStep}
    <RelaySetupScreen
      bind:scenario
      bind:claimed
      bind:paid
      bind:consented
      bind:downloadStage
      onComplete={() => (step = "conversation")}
      onReplay={replay}
    />
  {:else if isSetupStep(step)}
    <OnboardingScaffold
      progress={avatarProgress[step]}
      showsProgress={step !== "welcome"}
      entrance={step === "welcome"}
      turnId={step}
      title={line.title}
      text={line.text}
      titleDelay={step === "welcome" ? WELCOME_TITLE_DELAY_MS : TURN_TITLE_DELAY_MS}
    >
      {#if step === "welcome"}
        <div class="actions">
          <Button label="Begin" onclick={() => (step = "name")} />
        </div>
      {:else if step === "name"}
        <NameStep bind:name onContinue={() => (step = "priority")} />
      {:else if step === "priority"}
        <div class="carousel">
          <OptionsCarousel
            presentation="visual"
            options={priorities.slice(0, 3).map((option) => ({
              label: option.title,
              description: option.explainer,
              symbol: option.symbol,
            }))}
            somethingElse={{
              label: priorities[3].title,
              description: priorities[3].explainer,
              symbol: priorities[3].symbol,
            }}
            focus="center"
            gap="var(--spacing-n16)"
            onSelect={(label) => {
              priority = label;
              step = "relay-setup";
            }}
            onSomethingElse={() => {
              priority = priorities[3].title;
              step = "relay-setup";
            }}
          />
        </div>
      {/if}
    </OnboardingScaffold>
  {:else}
    <OnboardingChat
      name={name.trim()}
      {priority}
      revealing={step === "reveal"}
      speed={speeds[speed]}
      introduction={introductions[introduction]}
      onFinish={() => (step = "reveal")}
      onBack={() => (step = "relay-setup")}
    />
  {/if}
{/key}

<style>
  .actions {
    display: flex;
    flex-direction: column;
    gap: var(--sizing-pageLayout-contentGrouping-gap);
    margin-top: auto;
  }

  /* Centred in the room under the line, bleeding past the padding so the
     neighbours peek in from the screen edges. */
  .carousel {
    display: flex;
    flex: 1;
    align-items: center;
    margin: 0 calc(-1 * var(--spacing-n24));
  }
</style>
