<script lang="ts">
  import Button from "../button/Button.svelte";
  import Sheet from "../sheet/Sheet.svelte";
  import { linkHost } from "./types";

  interface Props {
    /** Two-way bindable presentation state. */
    open?: boolean;
    href: string;
    onOpenLink?: (href: string) => void;
  }

  let { open = $bindable(false), href, onOpenLink }: Props = $props();

  let expanded = $state(false);

  $effect(() => {
    if (open) expanded = false;
  });

  /* The whole link where there is no host to shorten to. */
  const host = $derived(linkHost(href) || href);
</script>

<!--
  The check before a link leaves Eigin.

  The model chose the link, not you. So the host is named plainly, without the
  scheme and path to read past, and leaving is a second, deliberate tap.
-->
<Sheet
  bind:open
  title="Leave Eigin?"
  description="This opens {host} in your browser."
  showsDismissButton={false}
>
  {#snippet primary()}
    <div>
      <div class="disclosure">
        <button
          type="button"
          class="t-tag"
          aria-expanded={expanded}
          onclick={() => (expanded = !expanded)}
        >
          {expanded ? "Hide link" : "Show link"}
        </button>
        {#if expanded}
          <div class="t-code destination" dir="ltr">{href}</div>
        {/if}
      </div>
      <div class="choices">
        <Button
          label="Open link"
          onclick={() => {
            open = false;
            onOpenLink?.(href);
          }}
        />
        <Button label="Stay here" variant="secondary" onclick={() => (open = false)} />
      </div>
    </div>
  {/snippet}
</Sheet>

<style>
  .disclosure {
    margin: 0 var(--sizing-pageLayout-headerGrouping-px-mobile) var(--spacing-n16);
  }

  button {
    background: none;
    border: 0;
    padding-inline: 0;
    display: flex;
    align-items: center;
    gap: var(--spacing-n8);
    width: fit-content;
    padding-block: var(--spacing-n8);
    color: var(--color-text-standard-muted);
    cursor: pointer;
  }

  button::after {
    content: "";
    width: var(--spacing-n8);
    height: var(--spacing-n8);
    border-right: 1px solid;
    border-bottom: 1px solid;
    transform: translateY(-25%) rotate(45deg);
  }

  button[aria-expanded="true"]::after {
    transform: translateY(25%) rotate(225deg);
  }

  .destination {
    color: var(--color-text-standard-base);
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 6;
    line-clamp: 6;
    text-box: normal;
    overflow: hidden;
    word-break: break-all;
    user-select: text;
    margin-block: var(--spacing-n8);
  }

  .choices {
    display: flex;
    flex-direction: column;
    gap: var(--spacing-n8);
    padding: 0 var(--sizing-pageLayout-contentGrouping-px-mobile);
  }
</style>
