<script lang="ts">
  import { Button, Icon, Notice, Sheet } from "@lib";
  import CreditPacks from "@gallery/screens/relay/CreditPacks.svelte";

  let {
    open = $bindable(false),
    onPurchase = () => {},
    onRestore = () => {},
    onRetry = () => {},
    status = "ready",
    title = "Get more credits",
  }: {
    open?: boolean;
    /** A pack was bought. */
    onPurchase?: () => void;
    onRestore?: () => void;
    onRetry?: () => void;
    status?: string;
    title?: string;
  } = $props();
</script>

<!--
  Purchase options for Eigin credits. The pricing note lives in the sheet's
  description, and restore sits under the packs as its own quieter action.
-->
<Sheet bind:open {title} description="Credits let you chat with cloud AI in Eigin.">
  {#snippet primary()}
    <div class="packs">
      <!-- One card of rows, as the relay sheet uses: three prices are a list
           to compare, not three separate offers. -->
      {#if status === "loading" || status === "purchasing"}
        <p class="t-description" role="status">
          {status === "loading" ? "Loading credit packs…" : "Completing your purchase…"}
        </p>
        <Button label="Try again" variant="secondary" onclick={onRetry} />
      {:else}
        {#if status !== "ready"}
          <Notice
            tone={status === "failed" ? "error" : "info"}
            title={status === "pending"
              ? "Waiting for approval"
              : status === "failed"
                ? "Purchase didn’t complete"
                : "Purchase cancelled"}
            body={status === "pending"
              ? "Your purchase is pending. You can close this sheet and return later."
              : "No credits were added. You can try again when you’re ready."}
          />
        {/if}
        {#if status !== "pending"}<CreditPacks {onPurchase} />{/if}
      {/if}

      <button class="restore" type="button" onclick={onRestore}>
        <Icon name="functional/refresh" size={14} />
        <span class="t-note">Restore credits</span>
      </button>
    </div>
  {/snippet}
</Sheet>

<style>
  .packs {
    display: flex;
    flex-direction: column;
    gap: var(--spacing-n12);
    /* Cards run to the page inset, as they do on a settings screen: the
       card is the wide thing and its own padding holds the content to the
       grid. The header above keeps the sheet's deeper text inset. */
    padding: 0 var(--spacing-n16);
  }

  /* Lifted off the packs so it reads as its own secondary action, and inset
     by a pack's own padding so it starts on the same column the pack labels
     do rather than at the card's edge. */
  .restore {
    display: flex;
    align-items: center;
    gap: var(--spacing-n4);
    margin: var(--spacing-n16) var(--spacing-n24) 0;
    padding: 0;
    border: none;
    background: transparent;
    color: var(--color-text-standard-muted);
    font-family: inherit;
    cursor: pointer;
  }
</style>
