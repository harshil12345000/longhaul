<!-- Icon by file kind. Muted tints so the tree stays calm; folders use the open glyph when expanded. -->
<script lang="ts">
  import Folder from "@lucide/svelte/icons/folder";
  import FolderOpen from "@lucide/svelte/icons/folder-open";
  import FileCode from "@lucide/svelte/icons/file-code";
  import FileText from "@lucide/svelte/icons/file-text";
  import FileJson from "@lucide/svelte/icons/file-json";
  import FileImage from "@lucide/svelte/icons/file-image";
  import FlaskConical from "@lucide/svelte/icons/flask-conical";
  import FileCog from "@lucide/svelte/icons/file-cog";
  import FileLock from "@lucide/svelte/icons/file-lock";
  import Braces from "@lucide/svelte/icons/braces";
  import Hash from "@lucide/svelte/icons/hash";
  import File from "@lucide/svelte/icons/file";
  import { fileKind } from "./files.logic";

  let { name, dir = false, open = false, size = 14 }: { name: string; dir?: boolean; open?: boolean; size?: number } = $props();
  const kind = $derived(dir ? "dir" : fileKind(name));
  const Icon = $derived(
    dir ? (open ? FolderOpen : Folder)
    : kind === "code" ? FileCode
    : kind === "markup" ? Braces
    : kind === "style" ? Hash
    : kind === "data" ? FileJson
    : kind === "doc" ? FileText
    : kind === "image" ? FileImage
    : kind === "test" ? FlaskConical
    : kind === "config" ? FileCog
    : kind === "lock" ? FileLock
    : File,
  );
</script>

<span class="fi" data-kind={kind} aria-hidden="true"><Icon {size} strokeWidth={1.6} /></span>

<style>
  .fi { display: inline-flex; flex: none; color: var(--text-3); }
  .fi[data-kind="dir"] { color: oklch(from var(--accent) l calc(c * 0.6) h); }
  .fi[data-kind="code"] { color: oklch(from var(--info) l calc(c * 0.8) h); }
  .fi[data-kind="markup"] { color: oklch(from var(--warn) l calc(c * 0.75) h); }
  .fi[data-kind="style"] { color: oklch(from var(--info) l 0.1 300); }
  .fi[data-kind="data"] { color: oklch(from var(--accent) l calc(c * 0.8) h); }
  .fi[data-kind="test"] { color: oklch(from var(--success) l calc(c * 0.8) h); }
</style>
