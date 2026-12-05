<script lang="ts">
  import { ContentGroup, Icon, OptionsCarousel, Row, Sheet } from "@lib";
  import { availableProfiles, type Profile } from "./profiles";

  let { catalog, onSelect }: { catalog: string; onSelect: (profile: Profile) => void } = $props();
  let privacyOpen = $state(false);
  const available = $derived(availableProfiles(catalog));
</script>

<div class="profile-carousel">
  {#key catalog}
    <OptionsCarousel
      presentation="visual"
      options={available.map((profile) => ({
        ...profile,
        label: profile.label === "European" ? "Go European" : profile.label,
      }))}
      focus="center"
      gap="var(--spacing-n16)"
      onSelect={(label) => onSelect(label === "Go European" ? "European" : (label as Profile))}
    />
  {/key}
</div>
<button class="t-note privacy" type="button" onclick={() => (privacyOpen = true)}>
  <Icon name="functional/lock" size={14} />
  <span>Private by design</span>
</button>

<Sheet
  bind:open={privacyOpen}
  title="Private by design"
  description="The same privacy promise, whichever AI you choose."
>
  {#snippet primary()}
    <div class="privacy-details">
      <ContentGroup>
        <Row
          title="No chat retention"
          icon="functional/lock"
          description="Cloud providers don’t keep your chats."
          accessory="none"
        />
        <Row
          title="No AI training"
          icon="functional/sparkles"
          description="Your chats aren’t used to train AI models."
          accessory="none"
        />
      </ContentGroup>
    </div>
  {/snippet}
</Sheet>

<style>
  .privacy {
    display: inline-flex;
    align-items: center;
    align-self: center;
    gap: var(--spacing-n8);
    min-height: 44px;
    margin-top: var(--spacing-n8);
    padding: 0 var(--spacing-n12);
    border: none;
    background: none;
    color: var(--color-text-standard-muted);
    cursor: pointer;
  }

  .privacy-details {
    padding: 0 var(--spacing-n16);
  }

  .profile-carousel {
    margin: 0 calc(-1 * var(--spacing-n24));
  }

  .profile-carousel :global(.visual .t-description) {
    text-wrap: balance;
  }

  /* Gallery color study: European is always the first profile. */
  .profile-carousel :global(.slot:first-child .visual) {
    background: var(--color-surface-impact-european);
    color: #ffffff;
  }
</style>
