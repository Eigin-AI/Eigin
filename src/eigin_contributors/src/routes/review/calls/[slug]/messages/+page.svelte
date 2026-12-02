<script lang="ts">
  import { Button } from "@eigin/ui";
  import { enhance, deserialize } from "$app/forms";
  import type { SubmitFunction } from "$app/forms";
  import { invalidateAll } from "$app/navigation";
  import type { PageProps } from "./$types";
  let { data, form }: PageProps = $props();
  let subject = $state("");
  let markdown = $state("");
  let sending = $state(false);
  let busy = $state(false);
  let pause = $state(false);
  const enhanceAction: SubmitFunction = ({ cancel }) => {
    if (busy || sending) {
      cancel();
      return;
    }
    busy = true;
    return async ({ update }) => {
      try {
        await update({ reset: false });
      } finally {
        busy = false;
      }
    };
  };
  const confirmAction: SubmitFunction = ({ formData, cancel }) => {
    if (busy || sending) {
      cancel();
      return;
    }
    busy = true;
    const id = String(formData.get("id"));
    return async ({ result, update }) => {
      try {
        await update();
      } finally {
        busy = false;
      }
      if (result.type === "success") await send(id);
    };
  };
  let progressError = $state("");
  async function send(id: string) {
    if (sending || busy) return;
    sending = true;
    pause = false;
    progressError = "";
    try {
      while (!pause) {
        const body = new FormData();
        body.set("id", id);
        const response = await fetch("?/next", { method: "POST", body });
        const result = deserialize(await response.text());
        await invalidateAll();
        if (result.type !== "success") {
          progressError =
            "Sending paused. Reload to check outcomes before continuing.";
          break;
        }
        if (!result.data?.more) break;
      }
    } catch {
      progressError =
        "Connection lost. Reload to check progress before continuing.";
    } finally {
      sending = false;
    }
  }
</script>

<noscript
  ><p>
    JavaScript is required to send the contributor emails. You can prepare
    a preview without it.
  </p></noscript
>
<p>
  Send a private email to this call’s submitters. Publishing results never
  sends an email.
</p>
{#if !data.configured}<p role="status">
    Email sending is not configured. You can still prepare and preview a
    message.
  </p>{/if}
{#if form?.message}<p role="status">{form.message}</p>{/if}
<form method="POST" action="?/prepare" use:enhance={enhanceAction}>
  <h2>Write a message</h2>
  {#if data.resultsUrl}<Button
      size="medium"
      type="button"
      label="Use thank-you template"
      onclick={() => {
        subject = `Thank you for contributing to ${data.call.title}`;
        markdown = `Thank you for submitting to ${data.call.title}.\n\nThe call has closed and we have selected the specs.\n\n[Read the results](${data.resultsUrl})\n\nThank you for your time and ideas.\n\nEigin`;
      }}
    />{/if}
  <label
    >Subject<input
      name="subject"
      bind:value={subject}
      maxlength="200"
      required
    /></label
  >
  <label
    >Message (Markdown)<textarea
      name="markdown"
      bind:value={markdown}
      maxlength="20000"
      rows="12"
      required
    ></textarea></label
  >
  <details>
    <summary
      >{data.audience.length} distinct contact addresses — exclude anyone already
      contacted</summary
    >
    {#each data.audience as address}<label class="check"
        ><input type="checkbox" name="excluded" value={address} /> Exclude {address}</label
      >{/each}
  </details>
  <Button
    size="medium"
    type="submit"
    disabled={busy || sending || !data.audience.length}
    label={`Prepare preview`}
  />
</form>

{#each data.messages as message (message.id)}
  {@const deliveries = data.deliveries.filter(
    (item) => item.message_id === message.id && !item.is_test,
  )}
  <section class="message">
    <h2>{message.subject}</h2>
    <p>
      From: {message.sender} · {message.audience.length} recipients · {message.confirmed
        ? "Confirmed"
        : "Preview"}
    </p>
    <iframe title="Email preview" sandbox="" srcdoc={message.html}
    ></iframe>
    <details>
      <summary>Plain-text version</summary>
      <pre>{message.markdown}</pre>
    </details>
    <details>
      <summary>Recipients</summary>
      <ul>
        {#each message.audience as address}<li>{address}</li>{/each}
      </ul>
    </details>
    {#if !message.confirmed}
      <form
        method="POST"
        action="?/edit"
        use:enhance={() => {
          busy = true;
          return async ({ result, update }) => {
            try {
              await update();
              if (result.type === "success") {
                subject = message.subject;
                markdown = message.markdown;
                window.scrollTo({ top: 0, behavior: "instant" });
              }
            } finally {
              busy = false;
            }
          };
        }}
      >
        <input type="hidden" name="id" value={message.id} />
        <Button
          size="medium"
          disabled={busy || sending}
          label={`Edit message`}
        />
      </form>
      <p>
        Editing requires a new preview and test. Review exclusions again
        when preparing it.
      </p>
      <form method="POST" action="?/test" use:enhance={enhanceAction}>
        <input type="hidden" name="id" value={message.id} />
        <label
          >Your test email address<input
            name="address"
            type="email"
            required
          /></label
        >
        <Button
          size="medium"
          disabled={busy || !data.configured || sending}
          label={`Send test`}
        />
      </form>
      <form method="POST" action="?/confirm" use:enhance={confirmAction}>
        <input type="hidden" name="id" value={message.id} />
        <label class="check"
          ><input type="checkbox" name="acknowledged" required /> I checked the
          received test email and the recipient list.</label
        >
        <Button
          size="medium"
          disabled={busy || !data.configured || !message.tested || sending}
          label={`Send to ${message.audience.length} contributors`}
        />
      </form>
    {:else}
      <p aria-live="polite">
        {deliveries.filter((d) => d.status === "accepted").length} accepted by
        Scaleway · {deliveries.filter((d) => d.status === "pending")
          .length} remaining · {deliveries.filter((d) =>
          ["rejected", "uncertain", "submitting"].includes(d.status),
        ).length} need attention
      </p>
      <p>
        Keep this page open while sending. You can return and continue
        later. Acceptance does not guarantee inbox delivery.
      </p>
      {#if sending}<Button
          size="medium"
          type="button"
          disabled={pause}
          onclick={() => (pause = true)}
          label="Pause after this email"
        />
      {:else}<Button
          size="medium"
          type="button"
          disabled={busy ||
            !data.configured ||
            !deliveries.some((d) => d.status === "pending")}
          onclick={() => send(message.id)}
          label="Send remaining emails"
        />{/if}
      <details>
        <summary>Send outcomes</summary>
        <ul>
          {#each deliveries as delivery}<li>
              {delivery.address}: {delivery.status === "uncertain"
                ? "Needs checking in Scaleway — do not resend"
                : delivery.status}
            </li>{/each}
        </ul>
      </details>
      {#if deliveries.some((d) => d.status === "rejected")}<form
          method="POST"
          action="?/retry"
          use:enhance={enhanceAction}
        >
          <input type="hidden" name="id" value={message.id} /><Button
            size="medium"
            disabled={busy || sending || !data.configured}
            label={`Retry one rejected email`}
          />
        </form>{/if}
    {/if}
  </section>
{/each}
{#if progressError}<p role="alert">{progressError}</p>{/if}

<style>
  form,
  .message {
    display: grid;
    gap: var(--spacing-n16);
    margin-block: var(--spacing-n24);
  }
  label {
    display: grid;
    gap: var(--spacing-n8);
  }
  .check {
    display: flex;
    align-items: baseline;
    gap: var(--spacing-n8);
  }
  input:not([type="checkbox"]),
  textarea {
    width: 100%;
    padding: var(--spacing-n12);
    box-sizing: border-box;
    min-height: var(--sizing-input-height);
    border: 0;
    border-radius: var(--radius-card);
    color: inherit;
    background: var(--color-input-standard-active);
    font: inherit;
  }

  .message {
    border-top: 1px solid currentColor;
    padding-top: var(--spacing-n24);
  }
  iframe {
    width: 100%;
    height: 360px;
    background: var(--color-surface-standard-elevated);
    border: 1px solid var(--color-border-standard-base);
  }
  pre {
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
</style>
