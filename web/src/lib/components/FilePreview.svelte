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
	const VIDEO = [
		'mp4',
		'm4v',
		'mov',
		'qt',
		'mkv',
		'webm',
		'avi',
		'wmv',
		'mpg',
		'mpeg',
		'm2ts',
		'mts',
		'ts',
		'3gp',
		'3g2',
		'flv',
		'ogv',
		'vob',
		'asf',
		'dv',
		'mxf'
	];
	const AUDIO = [
		'mp3',
		'm4a',
		'm4b',
		'aac',
		'flac',
		'ogg',
		'oga',
		'opus',
		'wav',
		'wma',
		'aiff',
		'aif',
		'ape',
		'wv',
		'alac',
		'mka'
	];
	/** Office documents and e-books: their words, read by the hub. */
	const DOCS = [
		'docx',
		'docm',
		'dotx',
		'xlsx',
		'xlsm',
		'pptx',
		'pptm',
		'odt',
		'ott',
		'ods',
		'odp',
		'odg',
		'epub',
		'pages'
	];
	/** Zip archives under other names: their list. */
	const ARCHIVES = ['zip', 'jar', 'war', 'apk', 'ipa', 'cbz', 'xpi', 'whl', 'nupkg', 'kmz', 'aar'];
	export type PreviewKind =
		| 'image'
		| 'picture'
		| 'video'
		| 'audio'
		| 'pdf'
		| 'doc'
		| 'archive'
		/** Anything else: shown as text when it is text, else its first bytes. */
		| 'other';

	export function previewKind(name: string): PreviewKind {
		const ext = name.includes('.') ? name.split('.').pop()!.toLowerCase() : '';
		if (WEB_IMAGES.includes(ext)) return 'image';
		if (PICTURES.includes(ext)) return 'picture';
		if (VIDEO.includes(ext)) return 'video';
		if (AUDIO.includes(ext)) return 'audio';
		if (ext === 'pdf') return 'pdf';
		if (DOCS.includes(ext)) return 'doc';
		if (ARCHIVES.includes(ext)) return 'archive';
		return 'other';
	}

	/** A small thumbnail can be made of it (videos: one of their frames). */
	export const hasThumb = (name: string) => {
		const k = previewKind(name);
		return k === 'image' || k === 'picture' || k === 'video';
	};

	/** Text, by its first bytes: no zero byte, hardly any control character. */
	function textual(b: Uint8Array): boolean {
		const n = Math.min(b.length, 8192);
		if (b[0] === 0xff && b[1] === 0xfe) return true;
		if (b[0] === 0xfe && b[1] === 0xff) return true;
		let odd = 0;
		for (let i = 0; i < n; i++) {
			const c = b[i];
			if (c === 0) return false;
			if (c < 9 || (c > 13 && c < 32 && c !== 27)) odd++;
		}
		return odd <= n / 100;
	}

	/** UTF-8, UTF-16 by its mark, else the Western legacy encoding. */
	function decode(b: Uint8Array): string {
		if (b[0] === 0xff && b[1] === 0xfe) return new TextDecoder('utf-16le').decode(b);
		if (b[0] === 0xfe && b[1] === 0xff) return new TextDecoder('utf-16be').decode(b);
		try {
			return new TextDecoder('utf-8', { fatal: true }).decode(b, { stream: true });
		} catch {
			return new TextDecoder('windows-1252').decode(b);
		}
	}

	/** Offset, bytes and characters, 16 a line. */
	function hexdump(b: Uint8Array): string {
		const lines: string[] = [];
		for (let o = 0; o < b.length; o += 16) {
			const row = [...b.subarray(o, o + 16)];
			const hex = row.map((x) => x.toString(16).padStart(2, '0')).join(' ');
			const chars = row.map((x) => (x >= 32 && x < 127 ? String.fromCharCode(x) : '·')).join('');
			lines.push(`${o.toString(16).padStart(6, '0')}  ${hex.padEnd(47)}  ${chars}`);
		}
		return lines.join('\n');
	}

	/** 3:07 or 1:02:03. */
	function clock(secs: number): string {
		const s = Math.round(secs);
		const mm = String(Math.floor(s / 60) % 60);
		const ss = String(s % 60).padStart(2, '0');
		return s >= 3600 ? `${Math.floor(s / 3600)}:${mm.padStart(2, '0')}:${ss}` : `${mm}:${ss}`;
	}
</script>

<script lang="ts">
	import { api, type Peek } from '#lib/api.ts';
	import { bytes, count } from '#lib/format.ts';
	import { t } from '#lib/i18n.svelte.ts';

	/** The contents of one file: picture, player, PDF, text, document,
	 * archive, or its first bytes. */
	let { id, name, remote = false }: { id: number; name: string; remote?: boolean } = $props();

	const TEXT_BYTES = 64 * 1024;
	const kind = $derived(previewKind(name));
	let failed = $state(false);
	let text = $state<string | null>(null);
	let hex = $state<string | null>(null);
	let truncated = $state(false);
	let peek = $state<Peek | null>(null);
	/** A video the browser cannot play (codec): one of its frames instead. */
	let unplayable = $state(false);
	let cover = $state(true);

	$effect(() => {
		failed = unplayable = truncated = false;
		cover = true;
		text = hex = null;
		peek = null;
		if (remote) return;
		const ctl = new AbortController();
		const k = kind;
		const look = () =>
			api.peek(id).then((p) => {
				if (ctl.signal.aborted) return;
				peek = p;
				if (p.kind === 'text') {
					text = p.text;
					truncated = p.truncated;
				}
			});
		if (k === 'video' || k === 'audio' || k === 'doc' || k === 'archive')
			look().catch(() => k !== 'video' && k !== 'audio' && (failed = true));
		else if (k === 'other')
			fetch(api.fileUrl(id), {
				headers: { Range: `bytes=0-${TEXT_BYTES - 1}` },
				signal: ctl.signal
			})
				.then(async (r) => {
					if (!r.ok) throw new Error(String(r.status));
					const total = Number(r.headers.get('content-range')?.split('/')[1] ?? 0);
					const b = new Uint8Array(await r.arrayBuffer());
					if (b[0] === 0x50 && b[1] === 0x4b && b[2] === 3 && b[3] === 4) return look();
					if (textual(b)) {
						truncated = total > TEXT_BYTES;
						text = decode(b);
					} else hex = hexdump(b.subarray(0, 512));
				})
				.catch((e: Error) => {
					if (e.name !== 'AbortError') failed = true;
				});
		return () => ctl.abort();
	});

	function checkVideo(e: Event) {
		// Sound only: the picture's codec is not one the browser knows.
		if ((e.currentTarget as HTMLVideoElement).videoWidth === 0) unplayable = true;
	}
</script>

{#snippet facts()}
	{#if peek?.kind === 'media'}
		<p class="facts">
			{#if peek.duration}<b>{clock(peek.duration)}</b>{/if}
			{#if peek.format}<span>{peek.format}</span>{/if}
			{#each peek.streams as s, i (i)}<span>{s}</span>{/each}
		</p>
	{/if}
{/snippet}

<div class="preview">
	{#if failed}
		<p class="msg">{t('preview.failed')}</p>
	{:else if remote && kind !== 'image' && kind !== 'picture'}
		<p class="msg">{t('preview.remote')}</p>
	{:else if kind === 'image' && !remote}
		<img src={api.fileUrl(id)} alt={name} onerror={() => (failed = true)} />
	{:else if kind === 'image' || kind === 'picture'}
		<img src={api.thumbUrl(id, true)} alt={name} onerror={() => (failed = true)} />
	{:else if kind === 'video'}
		{#if unplayable}
			<img src={api.thumbUrl(id, true)} alt={name} onerror={() => (failed = true)} />
			<p class="msg small">{t('preview.unplayable')}</p>
		{:else}
			<!-- svelte-ignore a11y_media_has_caption -->
			<video
				controls
				preload="metadata"
				poster={api.thumbUrl(id, true)}
				src={api.fileUrl(id)}
				onloadedmetadata={checkVideo}
				onerror={() => (unplayable = true)}
			></video>
		{/if}
		{@render facts()}
	{:else if kind === 'audio'}
		{#if cover}
			<img class="cover" src={api.thumbUrl(id, true)} alt="" onerror={() => (cover = false)} />
		{/if}
		<audio controls preload="metadata" src={api.fileUrl(id)} onerror={() => (failed = true)}
		></audio>
		{@render facts()}
	{:else if kind === 'pdf'}
		<iframe src={api.fileUrl(id)} title={name}></iframe>
	{:else if text !== null}
		<pre>{text}</pre>
		{#if truncated}<p class="msg small">{t('preview.truncated')}</p>{/if}
	{:else if peek?.kind === 'archive'}
		<p class="msg small">
			{t('preview.archive', { n: count(peek.total), size: bytes(peek.bytes) })}
		</p>
		<ul class="members">
			{#each peek.entries.filter((m) => !m.dir) as m, i (i)}
				<li><span class="mname">{m.name}</span><span>{bytes(m.size)}</span></li>
			{/each}
		</ul>
		{#if peek.total > peek.entries.length}
			<p class="msg small">{t('preview.more', { n: count(peek.total - peek.entries.length) })}</p>
		{/if}
	{:else if hex !== null}
		<p class="msg small">{t('preview.binary')}</p>
		<pre class="hex">{hex}</pre>
	{:else if peek}
		<p class="msg">{t('preview.none')}</p>
	{/if}
	{#if !remote}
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
		margin-top: 12px;
	}
	.cover {
		max-height: 50%;
	}
	.facts {
		display: flex;
		flex-wrap: wrap;
		justify-content: center;
		gap: 4px 12px;
		margin: 0;
		color: var(--muted);
		font-size: 12px;
	}
	.facts b {
		color: var(--text);
	}
	.members {
		align-self: stretch;
		flex: 1;
		margin: 0;
		padding: 6px 10px;
		overflow: auto;
		list-style: none;
		background: var(--surface-2);
		border-radius: 6px;
		font-size: 12px;
	}
	.members li {
		display: flex;
		justify-content: space-between;
		gap: 12px;
	}
	.mname {
		overflow-wrap: anywhere;
	}
	.hex {
		flex: 0 1 auto;
		white-space: pre;
		font-family: var(--mono);
		font-size: 11.5px;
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
