<script lang="ts">
  import { Button, ContentGroup, Notice, Row, Sheet } from "@lib";
  import OptionSelector from "@gallery/catalog/OptionSelector.svelte";
  import { useStageControls } from "@gallery/screens/stageControls.svelte";
  import OnboardingScaffold from "@gallery/screens/onboarding/OnboardingScaffold.svelte";
  import OfflineDownloadSheet from "@gallery/screens/onboarding/OfflineDownloadSheet.svelte";
  import { downloadStates, type DownloadStage } from "@gallery/screens/localModel";
  import AiConsent from "@gallery/screens/AiConsent.svelte";
  import GetCreditsSheet from "@gallery/screens/GetCreditsSheet.svelte";

  import { avatarProgress } from "@gallery/screens/onboarding/steps";

  let {
    scenario = $bindable("Offer available"),
    claimed = $bindable(false),
    paid = $bindable(false),
    consented = $bindable(false),
    downloadStage = $bindable<DownloadStage>("not installed"),
    onComplete,
    onReplay,
  }: {
    scenario?: string;
    claimed?: boolean;
    paid?: boolean;
    consented?: boolean;
    downloadStage?: DownloadStage;
    onComplete: () => void;
    onReplay: () => void;
  } = $props();

  const scenarios = ["Offer available", "Offer redeemed", "Offer unavailable", "Purchased credits"];
  let consent = $state(false);
  let purchase = $state(false);
  let offline = $state(false);
  let details = $state(false);
  let policy = $state("European only");
  let hardware = $state("supported device");
  let outcome = $state("successful");
  let purchaseStatus = $state("ready");
  let requestState = $state("Ready");
  const busy = $derived(requestState !== "Ready");
  const hasPaid = $derived(paid || scenario === "Purchased credits");
  const restored = $derived(scenario === "Offer redeemed");
  const hasStarter = $derived(claimed || restored);
  const offer = $derived(scenario === "Offer available" && !hasStarter && !hasPaid);
  const canContinue = $derived(hasPaid || hasStarter);
  const title = $derived(
    hasStarter ? `${restored ? 120 : 100} starter credits ready` : "100 starter credits",
  );
  const description = $derived(
    hasStarter
      ? `You’re ready. Starter credits expire in ${restored ? 20 : 30} days.`
      : "Try Eigin for free with 100 credits for cloud AI.",
  );

  useStageControls(() => controls);

  function reset() {
    claimed = false;
    paid = false;
    consent = false;
    consented = false;
    purchase = false;
    offline = false;
    details = false;
  }

  function proceed() {
    if (busy) return;
    if (offer) {
      claimed = true;
    } else if (!canContinue) {
      purchaseStatus = "ready";
      purchase = true;
    } else if (!consented) {
      consent = true;
    } else {
      onComplete();
    }
  }
</script>

{#snippet controls()}
  <Button label="Replay" size="small" variant="secondary" onclick={onReplay} />
  <OptionSelector
    options={scenarios}
    bind:value={
      () => scenario,
      (value) => {
        scenario = value;
        reset();
      }
    }
  />
  <OptionSelector
    options={["Ready", "Checking credits", "Claiming credits"]}
    bind:value={requestState}
  />
  <OptionSelector options={["European only", "All three profiles"]} bind:value={policy} />
  <OptionSelector options={["supported device", "unsupported device"]} bind:value={hardware} />
  {#if offline && hardware === "supported device"}
    <OptionSelector options={Object.keys(downloadStates)} bind:value={downloadStage} />
  {/if}
  {#if scenario === "Offer unavailable"}
    <OptionSelector
      options={["successful", "cancelled", "pending", "failed"]}
      bind:value={outcome}
    />
  {/if}
{/snippet}

<div class="starter-setup">
  <OnboardingScaffold
    progress={avatarProgress["relay-setup"]}
    turnId="relay-setup"
    title="Let’s connect."
    text="Our first chat uses private cloud AI. You can download a local model for later, too."
  >
    <div class="actions">
      <div class="credit-status" aria-busy={busy}>
        {#if !busy && (offer || (hasStarter && !hasPaid))}
          <Notice
            {title}
            body={offer
              ? "Try free cloud AI. No subscription or automatic charge. Tap for details."
              : `You’re ready. Starter credits expire in ${restored ? "20" : "30"} days. Tap for details.`}
            onclick={() => (details = true)}
          />
        {/if}
      </div>
      {#if busy}
        <Button
          label={requestState === "Claiming credits" ? "Claiming credits…" : "Checking credits…"}
          disabled
        />
      {:else}
        <Button
          label={offer ? "Claim credits" : canContinue ? "Continue" : "Get credits"}
          onclick={proceed}
        />
      {/if}
      <Button label="Download for later" variant="secondary" onclick={() => (offline = true)} />
    </div>
  </OnboardingScaffold>
  <Sheet
    bind:open={details}
    title={hasPaid ? "Your cloud credits" : "Starter credits"}
    description={offer ? "Try Eigin for free with 100 credits for cloud AI." : description}
  >
    {#snippet primary()}
      <div class="consent-body">
        <ContentGroup>
          <Row
            icon="functional/lock"
            title={policy === "European only" && !hasPaid
              ? "Private European AI"
              : "Private cloud AI"}
            description={policy === "European only" && !hasPaid
              ? "Your first chat uses European-owned providers. They don’t save your chats or use them to train models."
              : "Cloud providers don’t save your chats or use them to train models."}
            accessory="none"
          />
          <Row
            icon="functional/avatar"
            title="Your agent is yours"
            description="Your agent runs on your device. Your chats and what it remembers about you are stored there too."
            accessory="none"
          />
          <Row
            icon={hasPaid ? "functional/check_circle" : "functional/timer"}
            title={hasPaid ? "You decide what’s next" : "Starter credit expiry"}
            description={hasPaid
              ? "Purchased credits never expire. Use a local model offline, or buy more credits when you need them. No subscription or automatic charge."
              : "Starter credits expire 30 days after claiming. Purchased credits don’t expire. Eigin is free with a local model."}
            accessory="none"
          />
        </ContentGroup>
      </div>
    {/snippet}
  </Sheet>
  <Sheet
    bind:open={consent}
    title="Share with Eigin?"
    description="To reply, Eigin sends your conversation to a private cloud AI."
  >
    {#snippet primary()}
      <div class="consent-body">
        <AiConsent
          recipient="relay"
          onAllow={() => {
            consented = true;
            consent = false;
            proceed();
          }}
          onDecline={() => (consent = false)}
        />
      </div>
    {/snippet}
  </Sheet>
  <GetCreditsSheet
    bind:open={purchase}
    title="Get credits"
    status={purchaseStatus}
    onPurchase={() => {
      purchaseStatus = outcome;
      if (outcome === "successful") {
        paid = true;
        purchase = false;
      }
    }}
    onRetry={() => {
      purchaseStatus = "ready";
      outcome = "successful";
    }}
    onRestore={() => {
      if (scenario === "Offer unavailable") scenario = "Offer redeemed";
      else paid = true;
      purchase = false;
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
  .starter-setup {
    position: relative;
    display: flex;
    flex-direction: column;
    height: 100%;
    background: var(--color-surface-standard-base);
  }
  .actions {
    display: flex;
    flex-direction: column;
    gap: var(--spacing-n16);
    margin-top: auto;
  }
  .credit-status {
    min-height: 144px;
    display: flex;
    flex-direction: column;
    justify-content: flex-end;
  }
  .consent-body {
    padding: 0 var(--spacing-n16);
  }
</style>
