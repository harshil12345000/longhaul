<!-- The Longhaul mark: an 8 tooth wheel, the 12 o'clock tooth in brass.
     `detents` turns it 45 degrees per step with the detent easing; change it on every retire. -->
<script lang="ts">
  interface Props {
    size?: number;
    /** Number of 45 degree steps already taken. Increment by one per retired step. */
    detents?: number;
    /** Accessible name. Leave empty when a wordmark sits next to it. */
    label?: string;
  }
  let { size = 16, detents = 0, label = "" }: Props = $props();
</script>

<svg
  class="wheel"
  width={size}
  height={size}
  viewBox="0 0 24 24"
  role={label ? "img" : undefined}
  aria-label={label || undefined}
  aria-hidden={label ? undefined : "true"}
  style:--turn="{detents * 45}deg"
>
  <path
    fill="currentColor"
    fill-rule="evenodd"
    d="M12 4.4 12 1 17.37 6.63 19.78 4.22 19.6 12 23 12 17.37 17.37 19.78 19.78 12 19.6 12 23 6.63 17.37 4.22 19.78 4.4 12 1 12 6.63 6.63 4.22 4.22Z M12 9.4a2.6 2.6 0 1 0 0 5.2a2.6 2.6 0 1 0 0-5.2Z"
  />
  <path fill="var(--accent)" d="M12 1 17.37 6.63 12 4.4Z" />
</svg>

<style>
  .wheel {
    flex: none;
    display: block;
    transform: rotate(var(--turn));
    transition: transform 220ms var(--ease-detent);
  }
</style>
