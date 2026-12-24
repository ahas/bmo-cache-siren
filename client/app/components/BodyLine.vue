<!-- The one line that is all a body holds — its list standing empty, or the unit it reads not answering —
     standing in that body's middle, across and down (docs/web.md, 「Where a list stands empty」). It places
     the line and styles no words of its own: an empty place hands it the layer's `EmptyState`, and a state
     the screen itself answers brings its own line. The body it stands in gives it the room to grow into. -->
<template>
  <div class="flex grow flex-col items-center justify-center py-16">
    <slot />
  </div>
</template>
