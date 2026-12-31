<script lang="ts">
	import { api, UnknownCertificate, type Source } from '#lib/api.ts';
	import { t } from '#lib/i18n.svelte.ts';

	/** Adds a place without Gemello: SFTP, WebDAV, S3. */
	let { onadded }: { onadded: (name: string) => void } = $props();

	const KINDS = [
		{ id: 'sftp', label: 'SFTP', example: 'nas.local:22/photos' },
		{
			id: 'webdav',
			label: 'WebDAV',
			example: 'https://cloud.example.com/remote.php/dav/files/me'
		},
		{ id: 's3', label: 'S3', example: 'https://s3.eu-west-3.amazonaws.com/bucket/folder' }
	] as const;
	let source = $state<Source>({
		kind: 'sftp',
		name: '',
		address: '',
		user: '',
		password: '',
		region: ''
	});
	const kind = $derived(KINDS.find((k) => k.id === source.kind) ?? KINDS[0]);
	let busy = $state(false);
	let error = $state('');
	/** Of the server at this address, for the user to accept. */
	let certificate = $state<{ print: string; address: string } | null>(null);

	async function add(e: SubmitEvent) {
		e.preventDefault();
		await connect();
	}
	async function connect(accepted?: string) {
		busy = true;
		error = '';
		certificate = null;
		try {
			const { name } = await api.addSource({ ...source, certificate: accepted });
			source = { ...source, name: '', address: '', user: '', password: '', region: '' };
			onadded(name);
		} catch (err) {
			if (err instanceof UnknownCertificate)
				certificate = { print: err.certificate, address: source.address };
			else error = (err as Error).message;
		}
		busy = false;
	}
</script>

<form class="card" onsubmit={add}>
	<h2>{t('nodes.source')}</h2>
	<p class="hint">{t('nodes.source_intro')}</p>
	<div class="seg" role="group" aria-label={t('nodes.source')}>
		{#each KINDS as k (k.id)}
			<button type="button" aria-pressed={source.kind === k.id} onclick={() => (source.kind = k.id)}
				>{k.label}</button
			>
		{/each}
	</div>
	<div class="fields">
		<label class="wide"
			>{t('nodes.source_address')}
			<input
				bind:value={source.address}
				placeholder={kind.example}
				required
				dir="ltr"
				spellcheck="false"
				autocapitalize="off"
				autocomplete="off"
			/></label
		>
		<label
			>{t(source.kind === 's3' ? 'nodes.source_access' : 'nodes.source_user')}
			<input
				bind:value={source.user}
				dir="ltr"
				spellcheck="false"
				autocapitalize="off"
				autocomplete="off"
			/></label
		>
		<label
			>{t(source.kind === 's3' ? 'nodes.source_secret' : 'nodes.source_password')}
			<input
				type="password"
				bind:value={source.password}
				placeholder={source.kind === 'sftp' ? t('nodes.source_keys') : ''}
				autocomplete="new-password"
			/></label
		>
		{#if source.kind === 's3'}
			<label
				>{t('nodes.source_region')}
				<input bind:value={source.region} dir="ltr" spellcheck="false" autocomplete="off" /></label
			>
		{/if}
		<label>{t('nodes.source_name')} <input bind:value={source.name} autocomplete="off" /></label>
	</div>
	<div class="row">
		<button class="primary" disabled={busy || !source.address.trim()}
			>{busy ? t('nodes.pairing') : t('nodes.source_add')}</button
		>
		<span class="hint">{t('nodes.source_cost')}</span>
	</div>
	{#if certificate && certificate.address === source.address}
		<div class="certificate" role="alert">
			<p>{t('nodes.certificate')}</p>
			<p class="mono" dir="ltr">
				SHA-256 {certificate.print.toUpperCase().match(/../g)?.join(':')}
			</p>
			<button type="button" disabled={busy} onclick={() => connect(certificate?.print)}
				>{t('nodes.certificate_accept')}</button
			>
		</div>
	{/if}
	{#if error}<p class="error" role="alert">{error}</p>{/if}
</form>

<style>
	form {
		margin-bottom: 20px;
	}
	.hint {
		color: var(--muted);
		font-size: 12.5px;
		margin: 0 0 12px;
		max-width: 80ch;
	}
	.seg {
		display: inline-flex;
		border: 1px solid var(--border);
		border-radius: 8px;
		overflow: hidden;
	}
	.seg button {
		border: 0;
		border-radius: 0;
		background: var(--surface);
		color: var(--muted);
	}
	.seg button[aria-pressed='true'] {
		background: var(--accent-soft);
		color: var(--accent);
		font-weight: 600;
	}
	.fields {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(200px, 1fr));
		gap: 10px 14px;
		margin-top: 12px;
	}
	.wide {
		grid-column: 1 / -1;
	}
	label {
		display: grid;
		gap: 4px;
		font-size: 12.5px;
		color: var(--muted);
	}
	input {
		width: 100%;
	}
	.row {
		display: flex;
		align-items: center;
		gap: 12px;
		margin-top: 14px;
	}
	.row .hint {
		margin: 0;
	}
	.primary {
		background: var(--accent);
		border-color: var(--accent);
		color: #fff;
		font-weight: 600;
		flex: none;
	}
	.primary:disabled {
		opacity: 0.5;
	}
	.certificate {
		margin-top: 14px;
		padding: 10px 14px;
		border: 1px solid var(--border);
		border-radius: 8px;
		font-size: 13px;
		overflow-wrap: anywhere;
	}
	.certificate p {
		margin: 0 0 8px;
		max-width: 80ch;
	}
	.error {
		color: var(--bad);
		overflow-wrap: anywhere;
	}
</style>
