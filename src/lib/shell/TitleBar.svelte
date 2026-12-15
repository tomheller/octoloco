<script module lang="ts">
  const ORG = /^[A-Za-z0-9](?:[A-Za-z0-9-]{0,38})$/;

  /** The browser SSO authorization page for an org; null for a name that is not an org. */
  export function ssoUrl(org: string): string | null {
    return ORG.test(org) ? `https://github.com/orgs/${encodeURIComponent(org)}/sso` : null;
  }
</script>

<script lang="ts">
  import Icon from "./Icon.svelte";
  import Kbd from "../ui/Kbd.svelte";
  import type { Pill } from "../status/pill";
  import { THEMES, type ThemeChoice } from "../theme";
  import { openExternal, type OpenUrl } from "../opener";

  // U33: the title bar shows the sync state. A banner appears only when sync
  // is blocked: gh is not signed in, or an org enforces SAML SSO for the
  // token (a per-org link opens browser SSO authorization).
  let {
    pill,
    user = null,
    theme,
    onTheme,
    samlOrgs = [],
    openUrl = openExternal,
    onCommands = () => {},
    onSearch = () => {},
  }: {
    /** Opens search: the inbox filter, or the open list's own filter. */
    onSearch?: () => void;
    /** Opens the command palette (the same as pressing the palette key). */
    onCommands?: () => void;
    pill: Pill;
    user?: string | null;
    theme: ThemeChoice;
    onTheme: (t: ThemeChoice) => void;
    samlOrgs?: string[];
    openUrl?: OpenUrl;
  } = $props();

  const THEME_ICON: Record<ThemeChoice, string> = { system: "monitor", light: "sun", dark: "moon" };
  const initials = $derived(user ? user.slice(0, 2).toUpperCase() : "?");
  const blockedBySignIn = $derived(pill.kind === "unauthenticated");
  const blocked = $derived(blockedBySignIn || samlOrgs.length > 0);
</script>

<header class="titlebar">
  <div class="brand">
    <span class="logo"><Icon name="mark" size={16} /></span>Octoloco
  </div>
  <button type="button" class="search" data-testid="search-button" aria-label="Search pull requests" onclick={() => onSearch()}>
    <Icon name="search" />
    <span class="ph">Search pull requests, repos, people</span>
    <kbd>/</kbd>
  </button>
  <button type="button" class="commands" data-testid="commands-button" onclick={() => onCommands()}>
    <Icon name="command" size={13} />Commands<Kbd keys="⌘K" />
  </button>
  <div class="right">
    <span
      class="pill tone-{pill.tone}"
      role="status"
      aria-live="polite"
      data-testid="sync-pill"
      data-kind={pill.kind}
    >
      <Icon name={pill.icon} size={13} />{pill.label}
    </span>
    <div class="theme" role="group" aria-label="Theme">
      {#each THEMES as t (t)}
        <button
          type="button"
          aria-pressed={theme === t}
          aria-label="{t} theme"
          title="{t} theme"
          onclick={() => onTheme(t)}
        >
          <Icon name={THEME_ICON[t]} size={13} />
        </button>
      {/each}
    </div>
    <span class="avatar" aria-label={user ? `Signed in as ${user}` : "Not signed in"}>{initials}</span>
  </div>
</header>

{#if blocked}
  <div class="banner" role="alert" data-testid="blocked-banner">
    <Icon name="warn" size={16} />
    {#if blockedBySignIn}
      <span>Sign in to GitHub to sync.</span>
    {/if}
    {#each samlOrgs as org (org)}
      <span>SAML SSO blocks {org}.</span>
      {#if ssoUrl(org)}
        <button type="button" data-testid="saml-link" onclick={() => openUrl(ssoUrl(org)!)}>
          Authorize SSO for {org}
        </button>
      {/if}
    {/each}
  </div>
{/if}

<style>
  .titlebar {
    height: var(--titlebar-h);
    flex: 0 0 var(--titlebar-h);
    display: flex;
    align-items: center;
    gap: var(--s-4);
    padding: 0 var(--s-4);
    background: var(--rail);
    border-bottom: 1px solid var(--border);
    box-sizing: border-box;
  }
  .brand {
    display: flex;
    align-items: center;
    gap: var(--s-2);
    width: 200px;
    font: var(--t-heading);
    font-size: 14px;
    color: var(--text);
  }
  .logo {
    width: 22px;
    height: 22px;
    border-radius: var(--r-sm);
    background: var(--primary);
    color: var(--on-primary);
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }
  .search {
    flex: 1 1 auto;
    max-width: 520px;
    height: 30px;
    display: flex;
    align-items: center;
    gap: var(--s-2);
    padding: 0 10px;
    border-radius: var(--r-md);
    background: var(--surface);
    border: 1px solid var(--border);
    color: var(--muted);
    box-sizing: border-box;
  }
  .search { cursor: pointer; text-align: left; font: var(--t-body); }
  .search:hover { background: var(--hover); }
  .search .ph { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  kbd {
    font: var(--t-mono);
    font-size: 10.5px;
    padding: 1px 6px;
    border-radius: var(--r-xs);
    border: 1px solid var(--border-2);
    background: var(--kbd);
    color: var(--text-2);
  }
  .commands {
    display: inline-flex;
    align-items: center;
    gap: var(--s-2);
    height: 30px;
    padding: 0 var(--s-2) 0 10px;
    border: 1px solid var(--border);
    border-radius: var(--r-md);
    background: var(--surface);
    color: var(--text-2);
    font: var(--t-body);
    cursor: pointer;
  }
  .commands:hover {
    background: var(--hover);
  }
  .right {
    margin-left: auto;
    display: flex;
    align-items: center;
    gap: var(--s-3);
  }
  .pill {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    height: 26px;
    padding: 0 10px;
    border-radius: var(--r-pill);
    font: var(--t-chip);
    font-weight: 500;
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }
  .tone-neutral { background: var(--neutral-bg); color: var(--neutral-fg); }
  .tone-needs { background: var(--needs-bg); color: var(--needs-fg); }
  .tone-wait { background: var(--wait-bg); color: var(--wait-fg); }
  .tone-attn { background: var(--attn-bg); color: var(--attn-fg); }
  .tone-fail { background: var(--fail-bg); color: var(--fail-fg); }
  .theme {
    display: inline-flex;
    border: 1px solid var(--border);
    border-radius: var(--r-md);
    background: var(--surface);
    overflow: hidden;
  }
  .theme button {
    width: 26px;
    height: 24px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    border: 0;
    background: transparent;
    color: var(--muted);
    cursor: pointer;
  }
  .theme button[aria-pressed="true"] {
    background: var(--sel);
    color: var(--text);
  }
  .banner {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--s-2) var(--s-3);
    padding: 10px var(--s-4);
    background: var(--attn-bg);
    color: var(--attn-fg);
    font: var(--t-body);
    font-weight: 500;
    border-bottom: 1px solid var(--border);
  }
  .banner button {
    margin-left: auto;
    height: 28px;
    padding: 0 12px;
    border: 1px solid currentColor;
    border-radius: var(--r-md);
    background: var(--surface);
    color: var(--attn-fg);
    font: var(--t-chip);
    font-weight: 600;
    cursor: pointer;
  }
  .avatar {
    width: 24px;
    height: 24px;
    border-radius: 50%;
    background: var(--neutral-bg);
    color: var(--text);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    font: var(--t-label);
    font-size: 10.5px;
  }
</style>
