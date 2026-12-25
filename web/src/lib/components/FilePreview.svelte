<script lang="ts" module>
	const WEB_IMAGES = ['jpg', 'jpeg', 'png', 'gif', 'webp', 'avif', 'bmp', 'svg', 'ico'];
	/** Pictures the browser cannot show: through the hub's thumbnail. */
	const PICTURES = [
		'tif',
		'tiff',
		'heic',
		'heif',
		'nef',
		'nrw',
		'cr2',
		'cr3',
		'arw',
		'srf',
		'sr2',
		'dng',
		'orf',
		'rw2',
		'raf',
		'pef',
		'srw',
		'x3f',
		'3fr',
		'iiq',
		'erf',
		'kdc',
		'mrw'
	];
	const VIDEO = ['mp4', 'm4v', 'webm', 'mov', 'ogv', 'mkv'];
	const AUDIO = ['mp3', 'm4a', 'aac', 'ogg', 'oga', 'opus', 'flac', 'wav'];
	const TEXT = [
		'txt',
		'md',
		'csv',
		'tsv',
		'log',
		'json',
		'xml',
		'yml',
		'yaml',
		'toml',
		'ini',
		'cfg',
		'conf',
		'html',
		'htm',
		'css',
		'js',
		'ts',
		'py',
		'rs',
		'sh',
		'c',
		'h',
		'cpp',
		'java',
		'go',
		'srt',
		'nfo'
	];
	export type PreviewKind = 'image' | 'picture' | 'video' | 'audio' | 'pdf' | 'text' | null;

	export function previewKind(name: string): PreviewKind {
		const ext = name.includes('.') ? name.split('.').pop()!.toLowerCase() : '';
		if (WEB_IMAGES.includes(ext)) return 'image';
		if (PICTURES.includes(ext)) return 'picture';
		if (VIDEO.includes(ext)) return 'video';
		if (AUDIO.includes(ext)) return 'audio';
		if (ext === 'pdf') return 'pdf';
		if (TEXT.includes(ext)) return 'text';
		return null;
	}

	/** A small thumbnail can be made of it. */
	export const hasThumb = (name: string) => {
		const k = previewKind(name);
		return k === 'image' || k === 'picture';
	};
</script>

<script lang="ts">
	import { api } from '#lib/api.ts';
	import { t } from '#lib/i18n.svelte.ts';

	/** The contents of one file: picture, player, PDF or start of a text. */
	let { id, name, remote = false }: { id: number; name: string; remote?: boolean } = $props();

	const TEXT_BYTES = 64 * 1024;
	const kind = $derived(previewKind(name));
	let failed = $state(false);
	let text = $state<string | null>(null);
	let truncated = $state(false);

	$effect(() => {
		failed = false;
		text = null;
		truncated = false;
		if (kind !== 'text' || remote) return;
		const ctl = new AbortController();
		fetch(api.fileUrl(id), { headers: { Range: `bytes=0-${TEXT_BYTES - 1}` }, signal: ctl.signal })
			.then(async (r) => {
				if (!r.ok) throw new Error(String(r.status));
				const total = Number(r.headers.get('content-range')?.split('/')[1] ?? 0);
				truncated = total > TEXT_BYTES;
				text = new TextDecoder().decode(await r.arrayBuffer());
			})
			.catch((e: Error) => {
				if (e.name !== 'AbortError') failed = true;
			});
		return () => ctl.abort();
	});
</script>

<div class="preview">
	{#if failed}
		<p class="msg">{t('preview.failed')}</p>
	{:else if remote && kind !== 'image' && kind !== 'picture'}
		<p class="msg">{kind ? t('preview.remote') : t('preview.none')}</p>
	{:else if kind === 'image' && !remote}
		<img src={api.fileUrl(id)} alt={name} onerror={() => (failed = true)} />
	{:else if kind === 'image' || kind === 'picture'}
		<img src={api.thumbUrl(id, true)} alt={name} onerror={() => (failed = true)} />
	{:else if kind === 'video'}
		<!-- svelte-ignore a11y_media_has_caption -->
		<video controls preload="metadata" src={api.fileUrl(id)} onerror={() => (failed = true)}
		></video>
	{:else if kind === 'audio'}
		<audio controls preload="metadata" src={api.fileUrl(id)} onerror={() => (failed = true)}
		></audio>
	{:else if kind === 'pdf'}
		<iframe src={api.fileUrl(id)} title={name}></iframe>
	{:else if kind === 'text'}
		{#if text !== null}
			<pre>{text}</pre>
			{#if truncated}<p class="msg small">{t('preview.truncated')}</p>{/if}
		{/if}
	{:else}
		<p class="msg">{t('preview.none')}</p>
	{/if}
	{#if !remote && kind}
		<a class="open" href={api.fileUrl(id)} target="_blank" rel="noopener">{t('preview.open')} ↗</a>
	{/if}
</div>

<style>
	.preview {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 8px;
		min-width: 0;
		height: 100%;
	}
	img,
	video {
		max-width: 100%;
		max-height: 100%;
		min-height: 0;
		object-fit: contain;
		background: var(--surface-2);
		border-radius: 6px;
	}
	audio {
		width: 100%;
		margin-top: 20px;
	}
	iframe {
		width: 100%;
		flex: 1;
		min-height: 300px;
		border: 1px solid var(--border);
		border-radius: 6px;
	}
	pre {
		align-self: stretch;
		flex: 1;
		margin: 0;
		overflow: auto;
		padding: 10px;
		background: var(--surface-2);
		border-radius: 6px;
		font-size: 12px;
		white-space: pre-wrap;
		word-break: break-word;
	}
	.msg {
		color: var(--muted);
		margin: 24px 0;
		text-align: center;
	}
	.small {
		margin: 0;
		font-size: 12px;
	}
	.open {
		font-size: 12.5px;
	}
</style>
