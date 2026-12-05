<script lang="ts">
  import { untrack } from "svelte";
  import { Button, Notice } from "@lib";
  import OptionSelector from "@gallery/catalog/OptionSelector.svelte";
  import { useStageControls } from "@gallery/screens/stageControls.svelte";
  import OnboardingScaffold from "@gallery/screens/onboarding/OnboardingScaffold.svelte";
  import { avatarProgress } from "@gallery/screens/onboarding/steps";
  import GetCreditsSheet from "@gallery/screens/GetCreditsSheet.svelte";
  import OfflineDownloadSheet from "@gallery/screens/onboarding/OfflineDownloadSheet.svelte";
  import { downloadStates, type DownloadStage } from "@gallery/screens/localModel";
  import RelayProfiles from "./RelayProfiles.svelte";

  let {
    start = "credits",
    onComplete,
    onReplay,
  }: {
    start?: "credits" | "profiles";
    onComplete?: () => void;
    onReplay?: () => void;
  } = $props();
  let step = $state<string>(untrack(() => start));
  let catalog = $state("All three profiles");
  let balance = $state("no credits");
  let outcome = $state("successful");
  let purchase = $state("ready");
  let offline = $state(false);
  let downloadStage = $state<DownloadStage>("not installed");
  let hardware = $state("supported device");
  let sheet = $state(false);

  useStageControls(() => controls);

  function buy() {
    purchase = outcome;
    if (outcome === "successful") {
      sheet = false;
      balance = "has credits";
      step = "profiles";
    }
  }
</script>

{#snippet controls()}
  <Button
    label="Replay"
    size="small"
    variant="secondary"
    onclick={() => {
      if (onReplay) {
        onReplay();
        return;
      }
      step = start;
      purchase = "ready";
      sheet = false;
      offline = false;
    }}
  />
  <OptionSelector options={["All three profiles", "European only"]} bind:value={catalog} />
  {#if step === "credits"}
    <OptionSelector options={["no credits", "has credits"]} bind:value={balance} />
    <OptionSelector options={["supported device", "unsupported device"]} bind:value={hardware} />
    {#if offline && hardware === "supported device"}
      <OptionSelector options={Object.keys(downloadStates)} bind:value={downloadStage} />
    {/if}
    {#if !offline}
      <OptionSelector
        options={["successful", "loading", "purchasing", "cancelled", "pending", "failed"]}
        bind:value={outcome}
      />
    {/if}
  {/if}
{/snippet}

<div class="relay-setup">
  <OnboardingScaffold
    progress={avatarProgress[step === "profiles" ? "relay-profile" : "relay-setup"]}
    turnId={step}
    title={step === "profiles" ? "Any preference?" : "Let’s connect."}
    text={step === "profiles"
      ? "Go European, or choose an AI you already know. You can change this later."
      : "I can use private cloud AI or run on your device. Get credits for our first chat."}
  >
    {#if step === "profiles"}
      <div class="profile-choice">
        <RelayProfiles {catalog} onSelect={() => onComplete?.()} />
      </div>
    {:else}
      <div class="credit-actions">
        {#if balance === "has credits"}
          <Notice
            tone="info"
            title="You have 480 credits"
            body="You’re ready to continue. No purchase needed."
          />
        {/if}
        {#if balance !== "has credits"}
          <button class="link t-navTab" type="button" onclick={() => (offline = true)}
            >Use Eigin offline</button
          >
        {/if}
        {#if balance === "has credits"}
          <Button label="Continue" onclick={() => (step = "profiles")} />
        {:else}
          <Button
            label="Get credits"
            onclick={() => {
              purchase = outcome === "loading" ? "loading" : purchase;
              sheet = true;
            }}
          />
        {/if}
      </div>
    {/if}
  </OnboardingScaffold>
  <GetCreditsSheet
    bind:open={sheet}
    title="Get credits"
    status={purchase}
    onPurchase={buy}
    onRetry={() => {
      purchase = "ready";
      outcome = "successful";
    }}
    onRestore={() => {
      balance = "has credits";
      purchase = "ready";
      sheet = false;
    }}
  />
  <OfflineDownloadSheet
    bind:open={offline}
    bind:downloadStage
    isSupported={hardware === "supported device"}
    requiresCredits
  />
</div>

<style>
  .relay-setup {
    position: relative;
    display: flex;
    flex-direction: column;
    height: 100%;
    background: var(--color-surface-standard-base);
  }
  .credit-actions {
    display: flex;
    flex-direction: column;
    gap: var(--spacing-n16);
    margin-top: auto;
  }
  .profile-choice {
    display: flex;
    flex-direction: column;
    justify-content: center;
    flex: 1;
  }
  .link {
    align-self: center;
    padding: 0;
    border: none;
    background: none;
    color: var(--color-text-standard-link);
    cursor: pointer;
  }
</style>
