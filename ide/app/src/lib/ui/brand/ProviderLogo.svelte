<!-- The logo of a provider: the Claude mark, the Codex mark, a terminal glyph for another command line agent and a
     cloud for an API. Always decorative (aria-hidden): put the provider name in text next to it.
     The Claude mark keeps its brand orange in both themes; the others follow `currentColor`.
     The shapes come from the plain .svg files in this folder (checked by svg.logic.ts), so nothing is fetched at
     run time. -->
<script module lang="ts">
  import { parseLogo } from "./svg.logic";
  import claudeRaw from "./claude.svg?raw";
  import codexRaw from "./codex.svg?raw";
  import genericRaw from "./generic.svg?raw";
  import apiRaw from "./api.svg?raw";

  export type LogoKind = "claude" | "codex" | "cli" | "api";

  const LOGOS = {
    claude: parseLogo(claudeRaw),
    codex: parseLogo(codexRaw),
    cli: parseLogo(genericRaw),
    api: parseLogo(apiRaw),
  };
</script>

<script lang="ts">
  type Rule = "evenodd" | "nonzero" | undefined;
  interface Props {
    kind: LogoKind;
    /** Width and height in px. */
    size?: number;
  }
  let { kind, size = 20 }: Props = $props();
  const logo = $derived(LOGOS[kind] ?? LOGOS.cli);
</script>

<svg
  class="logo {kind}"
  viewBox={logo.viewBox}
  width={size}
  height={size}
  fill="currentColor"
  fill-rule={logo.fillRule as Rule}
  aria-hidden="true"
  focusable="false"
>
  {#each logo.paths as p, i (i)}
    <path d={p.d} fill-rule={p.fillRule as Rule} clip-rule={p.clipRule as Rule} />
  {/each}
</svg>

<style>
  .logo { display: block; flex: none; }
  /* Brand color of the Claude mark, the one fixed color on this screen. Theme tokens do not apply to a logo. */
  .claude { color: var(--brand-claude, #d97757); }
</style>
