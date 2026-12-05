<script lang="ts">
  import { ContentGroup, Row } from "@lib";

  let { onPurchase }: { onPurchase: () => void } = $props();
  const packs = [
    { credits: "500", price: "€5.99" },
    { credits: "1 200", price: "€12.99" },
    { credits: "3 000", price: "€29.99" },
  ];
</script>

<ContentGroup>
  {#each packs as pack (pack.credits)}
    <Row title="{pack.credits} credits" onclick={onPurchase}>
      {#snippet trailing()}
        <span class="t-buttonSmall price">{pack.price}</span>
      {/snippet}
    </Row>
  {/each}
</ContentGroup>

<style>
  .price {
    min-width: 6.5ch;
    text-align: center;
    font-variant-numeric: tabular-nums;
    padding: var(--spacing-n12) var(--spacing-n20);
    border-radius: var(--radius-full);
    background: var(--color-button-spot-base);
    color: var(--color-text-button-onSpot);
  }
</style>
