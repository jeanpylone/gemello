<script lang="ts">
	import { page } from '$app/state';
	import {
		api,
		PEER_ROLES,
		ROLES,
		type RoleName,
		type RoleView,
		type Rules,
		type Settings
	} from '#lib/api.ts';
	import { toast } from '#lib/cart.svelte.ts';
	import { t, type Key } from '#lib/i18n.svelte.ts';
	import FolderPicker from '#lib/components/FolderPicker.svelte';

	type Folder = { entry_id: number; path: string };

	let roles = $state<RoleView[] | null>(null);
	let settings = $state<Settings | null>(null);
	let folder = $state<Folder | null>(null);
	let peer = $state<Folder | null>(null);
	let role = $state<RoleName>('sync');
	let saving = $state(false);

	// Keep rules, edited as text (one path per line).
	let prefer = $state('');
	let avoid = $state('');
	let copyNames = $state(true);
	let tie = $state<Rules['tie']>('oldest');

	async function load() {
		roles = await api.roles();
	}
	$effect(() => {
		load();
		api.settings().then((s) => {
			settings = s;
			prefer = s.keep_rules.prefer.join('\n');
			avoid = s.keep_rules.avoid.join('\n');
			copyNames = s.keep_rules.avoid_copy_names;
			tie = s.keep_rules.tie;
		});
		// From a suggestion: the folder and role are known, the other side is not.
		const entry = Number(page.url.searchParams.get('entry'));
		const r = page.url.searchParams.get('role') as RoleName | null;
		if (entry) {
			folder = { entry_id: entry, path: page.url.searchParams.get('path') ?? `#${entry}` };
			if (r && ROLES.includes(r)) role = r;
		}
	});

	const needsPeer = $derived(PEER_ROLES.includes(role));
	const ready = $derived(folder !== null && (!needsPeer || peer !== null));

	async function save() {
		if (!folder) return;
		saving = true;
		try {
			await api.setRole(folder.entry_id, role, needsPeer ? (peer?.entry_id ?? null) : null);
			toast(t('rules.saved'));
			folder = null;
			peer = null;
			await load();
		} catch (e) {
			toast((e as Error).message, true);
		}
		saving = false;
	}
	async function remove(r: RoleView) {
		await api.clearRole(r.entry_id).catch((e: Error) => toast(e.message, true));
		await load();
	}

	const lines = (s: string) =>
		s
			.split('\n')
			.map((l) => l.trim())
			.filter(Boolean);
	async function saveKeep() {
		if (!settings) return;
		const next: Settings = {
			...settings,
			keep_rules: { prefer: lines(prefer), avoid: lines(avoid), avoid_copy_names: copyNames, tie }
		};
		try {
			await api.saveSettings(next);
			settings = next;
			toast(t('rules.saved'));
		} catch (e) {
			toast((e as Error).message, true);
		}
	}
</script>

<svelte:head><title>{t('rules.title')} · Gemello</title></svelte:head>

<h1>{t('rules.title')}</h1>
<p class="sub">{t('rules.intro')}</p>

<section>
	<h2>{t('rules.roles')}</h2>
	<div class="card">
		{#each roles ?? [] as r (r.entry_id)}
			<div class="row">
				<span class={['badge', `r-${r.role}`]}>{t(`role.${r.role}` as Key)}</span>
				<span class="paths">
					<code>{r.path}</code>
					{#if r.peer}<small
							>{t(r.role === 'sync' ? 'role.peer_sync' : 'role.peer_backup')} :
							<code>{r.peer.path}</code></small
						>{/if}
					{#if !r.online}<small class="muted">{t('rules.offline')}</small>{/if}
				</span>
				<button class="link" onclick={() => remove(r)}>{t('rules.remove')}</button>
			</div>
		{:else}
			<p class="muted">{t('rules.none')}</p>
		{/each}
	</div>
</section>

<section>
	<h2>{t('rules.add')}</h2>
	<div class="card form">
		<label for="rf">{t('rules.folder')}</label>
		<FolderPicker id="rf" bind:value={folder} />
		<span id="rr">{t('rules.role')}</span>
		<div class="roles" role="radiogroup" aria-labelledby="rr">
			{#each ROLES as r (r)}
				<label class={['choice', role === r && 'on']}>
					<input type="radio" name="role" value={r} bind:group={role} />
					<b>{t(`role.${r}` as Key)}</b>
					<small>{t(`role.${r}_hint` as Key)}</small>
				</label>
			{/each}
		</div>
		{#if needsPeer}
			<label for="rp">{t(role === 'sync' ? 'role.peer_sync' : 'role.peer_backup')}</label>
			<FolderPicker id="rp" bind:value={peer} />
		{/if}
		<span></span>
		<div>
			<button class="primary" disabled={!ready || saving} onclick={save}>{t('rules.save')}</button>
			{#if folder && needsPeer && !peer}<small class="muted">{t('rules.need_peer')}</small>{/if}
		</div>
	</div>
</section>

<section>
	<h2>{t('keep.title')}</h2>
	<p class="sub">{t('keep.intro')}</p>
	<div class="card">
		<ol class="order">
			<li>{t('keep.order_reference')}</li>
			<li>
				<label for="kp">{t('keep.prefer')}</label>
				<textarea id="kp" rows="3" bind:value={prefer} placeholder={t('keep.paths_hint')}
				></textarea>
			</li>
			<li>
				<label for="ka">{t('keep.avoid')}</label>
				<textarea id="ka" rows="3" bind:value={avoid} placeholder={t('keep.paths_hint')}></textarea>
			</li>
			<li>
				<label><input type="checkbox" bind:checked={copyNames} /> {t('keep.copy_names')}</label>
			</li>
			<li>
				<label for="kt">{t('keep.tie')}</label>
				<select id="kt" bind:value={tie}>
					<option value="oldest">{t('keep.tie.oldest')}</option>
					<option value="newest">{t('keep.tie.newest')}</option>
					<option value="shortest">{t('keep.tie.shortest')}</option>
				</select>
			</li>
		</ol>
		<button class="primary" disabled={!settings} onclick={saveKeep}>{t('rules.save')}</button>
	</div>
</section>

<p class="moved">{t('local.moved')} <a href="/folders#local">{t('nav.sources')}</a></p>

<style>
	section {
		margin-bottom: 28px;
	}
	h2 {
		font-size: 15px;
		margin: 0 0 10px;
	}
	.muted {
		color: var(--muted);
	}
	.row {
		display: flex;
		gap: 12px;
		align-items: center;
		padding: 8px 0;
		border-top: 1px solid var(--border);
		font-size: 13.5px;
	}
	.row:first-child {
		border-top: 0;
	}
	.paths {
		flex: 1;
		min-width: 0;
		display: flex;
		flex-direction: column;
		gap: 2px;
	}
	.paths code {
		overflow-wrap: anywhere;
	}
	.paths small {
		color: var(--muted);
	}
	.badge {
		flex: none;
	}
	.r-sync,
	.r-backup,
	.r-archive {
		background: var(--accent-soft);
		color: var(--accent);
	}
	.r-reference,
	.r-important {
		background: color-mix(in srgb, var(--ok) 15%, transparent);
		color: var(--ok);
	}
	.r-transit {
		background: var(--dup-soft);
		color: var(--dup);
	}
	.link {
		background: none;
		border: 0;
		color: var(--accent);
		cursor: pointer;
		font-size: 12.5px;
	}
	.form {
		display: grid;
		grid-template-columns: 9em minmax(0, 1fr);
		gap: 12px 16px;
		align-items: start;
		font-size: 13.5px;
	}
	.form > label,
	.form > span {
		padding-top: 6px;
		font-weight: 600;
	}
	.roles {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(15em, 1fr));
		gap: 8px;
	}
	.choice {
		display: flex;
		flex-direction: column;
		gap: 3px;
		padding: 9px 11px;
		border: 1px solid var(--border);
		border-radius: 9px;
		cursor: pointer;
	}
	.choice input {
		position: absolute;
		opacity: 0;
		pointer-events: none;
	}
	.choice small {
		color: var(--muted);
		font-size: 12px;
	}
	.choice.on {
		border-color: var(--accent);
		background: var(--accent-soft);
	}
	.primary {
		background: var(--accent);
		border-color: var(--accent);
		color: #fff;
		font-weight: 600;
	}
	.order {
		margin: 0 0 14px;
		padding-inline-start: 1.4em;
		display: grid;
		gap: 12px;
		font-size: 13.5px;
	}
	.order label {
		display: block;
		margin-bottom: 4px;
	}
	textarea {
		width: 100%;
		font-family: var(--mono, monospace);
		font-size: 12.5px;
	}
	@media (max-width: 700px) {
		.form {
			grid-template-columns: 1fr;
		}
	}
</style>
