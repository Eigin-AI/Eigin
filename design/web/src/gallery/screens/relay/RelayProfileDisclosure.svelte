<script lang="ts">
  import { Notice, OptionPicker } from "@lib";
  import { availableProfiles, type Profile } from "./profiles";

  let {
    catalog,
    selected,
    onSelect,
  }: {
    catalog: string;
    selected: Profile;
    onSelect: (profile: Profile) => void;
  } = $props();
  const available = $derived(availableProfiles(catalog));
  const unavailable = $derived(!available.some((profile) => profile.label === selected));

  function choose(value: string) {
    const profile = available.find((profile) => profile.label === value);
    if (profile && profile.label !== selected) onSelect(profile.label);
  }
</script>

<div class="preference">
  <OptionPicker
    title="AI preference"
    variant="open"
    description={selected}
    selection={selected}
    options={available.map((profile) => ({ value: profile.label, label: profile.label }))}
    onSelect={choose}
  />
  {#if unavailable}
    <Notice
      tone="warning"
      title="Your preference is unavailable"
      body="Choose an available profile to resume Relay chats. We won’t switch for you."
    />
  {/if}
</div>

<style>
  .preference {
    display: flex;
    flex-direction: column;
    gap: var(--spacing-n12);
  }
</style>
