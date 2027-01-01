<!-- The six dots of something that the user can drag -->
<template>
  <svg viewBox="0 0 10 14" fill="currentColor" aria-hidden="true">
    <template v-for="y in [2, 7, 12]" :key="y">
      <circle cx="2.500" :cy="y" r="1.300" />
      <circle cx="7.500" :cy="y" r="1.300" />
    </template>
  </svg>
</template>
