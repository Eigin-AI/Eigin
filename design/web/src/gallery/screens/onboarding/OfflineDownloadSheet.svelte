<script lang="ts">
  import { AssetRow, Button, Sheet } from "@lib";
  import {
    downloadStates,
    hardwareGuidance,
    unsupportedDescription,
    type DownloadStage,
  } from "@gallery/screens/localModel";

  let {
    open = $bindable(false),
    isSupported = true,
    requiresCredits = false,
    downloadStage = $bindable<DownloadStage>("not installed"),
  }: {
    open?: boolean;
    isSupported?: boolean;
    requiresCredits?: boolean;
    downloadStage?: DownloadStage;
  } = $props();
  const download = $derived(downloadStates[downloadStage]);
  const offersAction = $derived(
    isSupported && ["notDownloaded", "failed", "unavailable"].includes(download.kind),
  );
</script>

<Sheet
  bind:open
  title="Use Eigin offline"
  description={isSupported ? "Chat locally without using credits." : unsupportedDescription}
>
  {#snippet primary()}
    <div class="offline">
      {#if isSupported}
        <AssetRow
          name="Gemma 4 E2B"
          state={download}
          sizeDescription="~2.6 GB"
          showsAction={false}
        />
      {/if}
      <p class="t-description pitch">
        {isSupported
          ? requiresCredits
            ? "Download a local model to use later. You’ll still need credits to finish setup."
            : "It downloads in the background while you get started. After onboarding, you can switch to the local model once it’s ready."
          : hardwareGuidance}
      </p>
      {#if offersAction}
        <Button
          label={download.kind === "notDownloaded" ? "Download" : "Retry"}
          onclick={() => (downloadStage = "downloading")}
        />
      {:else}
        <Button
          label={requiresCredits ? "Back to setup" : "Continue"}
          onclick={() => (open = false)}
        />
      {/if}
    </div>
  {/snippet}
</Sheet>

<style>
  .offline {
    display: flex;
    flex-direction: column;
    gap: var(--spacing-n24);
    padding: 0 var(--spacing-n24);
  }
  .pitch {
    margin: 0;
    color: var(--color-text-standard-muted);
  }
</style>
