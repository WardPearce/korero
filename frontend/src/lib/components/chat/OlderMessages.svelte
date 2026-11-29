<script lang="ts">
    import InfiniteLoading, {
        type InfiniteEvent,
    } from "svelte-infinite-loading";
    import { onDestroy } from "svelte";
    import { Button } from "#lib/components/ui/button/index.js";
    import { messageFrom } from "#lib/connection/client";
    import { _ } from "#lib/i18n";

    let {
        available,
        load,
    }: { available: boolean; load: () => Promise<boolean> } = $props();
    let error = $state("");
    let pending = $state(0);
    let active = true;

    onDestroy(() => {
        active = false;
    });

    async function loadOlder({ detail }: InfiniteEvent) {
        if (!available) {
            detail.complete();
            return;
        }
        pending++;
        error = "";
        try {
            const loaded = await load();
            if (!active) return;
            // `loaded` restores the scroll position after a `direction="top"` prepend inside an
            // awaited microtask. Keep `pending` raised until it finishes so the wrapper is not
            // unmounted (and its saved scroll offset discarded) before the restore runs.
            if (loaded) await detail.loaded();
            else await detail.complete();
        } catch (cause) {
            if (!active) return;
            error = messageFrom(cause);
            detail.error();
        } finally {
            pending--;
        }
    }
</script>

<!-- The library dispatches a legacy component event and restores scroll position after a prepend. -->
{#if available || pending}
    <div class="relative">
        <InfiniteLoading
            direction="top"
            forceUseInfiniteWrapper
            on:infinite={loadOlder}
        >
            <svelte:fragment slot="spinner">
                <div
                    class="pointer-events-none absolute inset-x-0 z-10 text-center"
                >
                    <span
                        class="rounded-b-md bg-card px-2 py-1 text-sm text-muted-foreground"
                        role="status"
                    >
                        {$_("chat.view.loading")}
                    </span>
                </div>
            </svelte:fragment>
            <svelte:fragment slot="error" let:attemptLoad>
                <div class="px-3 py-2">
                    <p class="form-error" role="alert">{error}</p>
                    <Button variant="outline" size="sm" onclick={attemptLoad}>
                        {$_("dm.conversation.retryHistory")}
                    </Button>
                </div>
            </svelte:fragment>
            <svelte:fragment slot="noResults" />
            <svelte:fragment slot="noMore" />
        </InfiniteLoading>
    </div>
{/if}
