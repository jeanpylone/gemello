<script lang="ts">
	type Health = { status: string; version: string };

	let health = $state<Health | null>(null);
	let error = $state<string | null>(null);

	$effect(() => {
		fetch('/api/health')
			.then((r) => (r.ok ? r.json() : Promise.reject(new Error(`HTTP ${r.status}`))))
			.then((h: Health) => (health = h))
			.catch((e: Error) => (error = e.message));
	});
</script>

<svelte:head>
	<title>Gemello</title>
</svelte:head>

<main>
	<h1>Gemello</h1>
	<p>Find twin files and folder trees.</p>
	{#if health}
		<p>Hub <strong>{health.status}</strong> — v{health.version}</p>
	{:else if error}
		<p>Hub unreachable: {error}</p>
	{:else}
		<p>Connecting to hub…</p>
	{/if}
</main>

<style>
	main {
		font-family: system-ui, sans-serif;
		max-width: 40rem;
		margin: 4rem auto;
		padding: 0 1rem;
	}
</style>
