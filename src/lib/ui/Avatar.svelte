<script lang="ts">
  // Human = round initials; team = outlined square with the users icon; bot =
  // filled --bot-bg square with the bot icon. Bot colour is never used for humans.
  import Icon from "../shell/Icon.svelte";
  import { initialsOf, tintOf, type Actor } from "./avatar";

  let { actor, size = 24 }: { actor: Actor; size?: number } = $props();
  const initials = $derived(actor.initials ?? initialsOf(actor.login));
</script>

{#if actor.kind === "bot"}
  <span class="av bot" style:width="{size}px" style:height="{size}px" title="Bot: {actor.login}" data-kind="bot">
    <Icon name="bot" size={Math.round(size * 0.6)} />
  </span>
{:else if actor.kind === "team"}
  <span class="av team" style:width="{size}px" style:height="{size}px" title="Team: {actor.login}" data-kind="team">
    <Icon name="users" size={Math.round(size * 0.6)} />
  </span>
{:else}
  <span
    class="av user"
    style:width="{size}px"
    style:height="{size}px"
    style:font-size="{Math.round(size * 0.42)}px"
    style:background="var(--av-{tintOf(actor.login)})"
    title={actor.login}
    data-kind="user"
  >{initials}</span>
{/if}

<style>
  .av {
    flex: none;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    font-weight: 600;
    color: var(--text-2);
  }
  .user {
    border-radius: var(--r-pill);
  }
  .team {
    border: 1.5px solid var(--border-2);
    border-radius: var(--r-sm);
    color: var(--text-2);
  }
  .bot {
    border-radius: var(--r-sm);
    background: var(--bot-bg);
    color: var(--bot-fg);
  }
</style>
