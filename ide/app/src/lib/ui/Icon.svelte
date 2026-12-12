<!-- Renders a Lucide icon by its PascalCase name (as in ViewDef.icon). Prefer a direct per-icon import
     in your own components; use this only when the icon name is data. -->
<script lang="ts">
  import { iconFor } from "./icons";
  interface Props {
    name: string;
    size?: number;
    strokeWidth?: number;
  }
  let { name, size = 16, strokeWidth = 1.75 }: Props = $props();
  const C = $derived(iconFor(name));
</script>

<C {size} {strokeWidth} aria-hidden="true" />
