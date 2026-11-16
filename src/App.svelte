<script lang="ts">
  import { commands } from "./lib/bindings";

  let reply = $state<string>("not pinged yet");

  async function ping() {
    const pong = await commands.ping("octoloco");
    reply = `${pong.message} (v${pong.app_version})`;
  }
</script>

<main>
  <h1>Octoloco</h1>
  <button onclick={ping}>Ping</button>
  <p data-testid="reply">{reply}</p>
</main>
