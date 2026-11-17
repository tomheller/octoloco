<script lang="ts">
  let { name = "world" }: { name?: string } = $props();
  let count = $state(0);
</script>

<h1>Hello {name}</h1>
<button onclick={() => count++}>clicked {count}</button>
