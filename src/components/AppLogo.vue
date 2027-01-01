<!-- The same drawing as `src-tauri/icons/icon.svg`, without its background and in the main color: a
     block of the stone whose outline is also the symbol of a power button -->
<template>
  <svg viewBox="196 140 632 728" aria-hidden="true">
    <path class="left" d="M252 362 512 512V812L252 662Z" />
    <path class="right" d="M772 362 512 512V812L772 662Z" />
    <path class="sparkle" d="M252 362 382 437V737L252 662Z" />
    <g
      fill="none"
      class="stroke-brand"
      stroke-width="76"
      stroke-linecap="round"
      stroke-linejoin="round"
    >
      <path d="M634 282 772 362V662L512 812 252 662V362L390 282" />
      <path d="M512 196V512" />
    </g>
  </svg>
</template>

<style scoped>
.left {
  fill: color-mix(in oklab, var(--fill-top), transparent 15%);
}

.right {
  fill: color-mix(in oklab, var(--fill-bottom), black 20%);
}

.sparkle {
  fill: color-mix(in oklab, var(--facet), transparent 62%);
}
</style>
