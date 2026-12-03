<script lang="ts">
  import { activeTypers, typingLabel, type TypingTarget } from "#lib/chat/typing";
  import { _ } from "#lib/i18n";
  import { getWorkspace } from "#lib/workspace";
  import type { TypingEntry } from "#lib/connection/client";

  let { target, received }: { target: TypingTarget; received?: readonly TypingEntry[] } = $props();
  const workspace = getWorkspace();
  let now = $state(Date.now());
  const entries = $derived(received ?? workspace.view.typing);
  const names = $derived(activeTypers(entries, target, now));
  const label = $derived(typingLabel(names, (key, values) => $_(key, values)));

  // A new ping restarts the clock, then it ticks so indicators lapse once their pings stop.
  $effect(() => {
    const current = entries;
    const conversation = target;
    const started = Date.now();
    now = started;
    if (!activeTypers(current, conversation, started).length) return;
    const timer = setInterval(() => {
      now = Date.now();
      if (!activeTypers(current, conversation, now).length) clearInterval(timer);
    }, 1000);
    return () => clearInterval(timer);
  });
</script>

<p class="typing-indicator" aria-live="polite">{label}</p>

<style>
  .typing-indicator {
    min-height: calc(var(--type-small) * 1.5);
    margin: 0;
    padding-inline: .75rem;
    overflow: hidden;
    color: var(--muted-foreground);
    font-size: var(--type-small);
    line-height: 1.5;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
</style>
