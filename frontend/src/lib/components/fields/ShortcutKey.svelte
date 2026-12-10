<script lang="ts">
  import { _ } from "#lib/i18n";
  import { Button } from "#lib/components/ui/button/index.js";
  import { eventCode, isModifierCode, shortcutFromEvent, talkShortcutLabel, type TalkShortcut } from "#lib/media/talk-shortcut";

  let { label, shortcut, disabled = false, onchange }: {
    label: string;
    shortcut?: TalkShortcut;
    disabled?: boolean;
    onchange: (shortcut: TalkShortcut) => void;
  } = $props();
  let capturing = $state(false);
  const binding = $derived(shortcut ? talkShortcutLabel(shortcut) : $_("fields.shortcut.notSet"));
  /** Modifiers held while recording, and the one to record on release when it was pressed on its own. */
  let held = new Set<string>();
  let lone: string | undefined;

  function setCapturing(value: boolean) {
    capturing = value;
    held = new Set();
    lone = undefined;
  }

  function commit(next: TalkShortcut) {
    setCapturing(false);
    onchange(next);
  }

  function keyDown(event: KeyboardEvent) {
    if (!capturing) return;
    event.preventDefault();
    event.stopPropagation();
    if (event.key === "Escape") {
      setCapturing(false);
      return;
    }
    if (event.repeat) return;
    if (isModifierCode(event.code)) {
      lone = held.size ? undefined : event.code;
      held.add(event.code);
      return;
    }
    const next = shortcutFromEvent(event);
    if (next) commit(next);
  }

  function keyUp(event: KeyboardEvent) {
    if (!capturing) return;
    event.preventDefault();
    event.stopPropagation();
    held.delete(event.code);
    if (lone === event.code) commit({ keys: [event.code] });
  }

  function mouse(event: MouseEvent) {
    if (!capturing || !eventCode(event)) return;
    // Hold back the browser's back and forward navigation for the side buttons.
    event.preventDefault();
    event.stopPropagation();
    if (event.type !== "mousedown") return;
    const next = shortcutFromEvent(event);
    if (next) commit(next);
  }
</script>

<svelte:window onmousedown={mouse} onmouseup={mouse} onauxclick={mouse} />

<Button variant="outline" {disabled} aria-label={label + ": " + (capturing ? $_("fields.shortcut.press") : binding)}
  data-recording-shortcut={capturing || undefined}
  aria-pressed={capturing} onclick={() => { setCapturing(!capturing); }} onkeydown={keyDown} onkeyup={keyUp}
  onblur={() => { setCapturing(false); }}>
  {capturing ? $_("fields.shortcut.press") : binding}
</Button>
