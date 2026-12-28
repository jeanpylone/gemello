<script lang="ts">
	// Searching moved to the explorer, with criteria: old links land there.
	import { page } from '$app/state';
	import { goto } from '$app/navigation';

	$effect(() => {
		const q = page.url.searchParams.get('q') ?? '';
		goto(q ? `/files?${new URLSearchParams({ q })}` : '/files', { replaceState: true });
	});
</script>
