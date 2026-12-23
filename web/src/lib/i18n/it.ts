// Italian translation.
import type { Messages } from '../i18n.svelte.ts';

const messages: Messages = {
	'nav.overview': 'Panoramica',
	'nav.map': 'Mappa dei duplicati',
	'nav.twins': 'Cartelle gemelle',
	'nav.dupes': 'File duplicati',
	'nav.similar': 'Foto simili',
	'nav.plans': 'Piani',
	'nav.nodes': 'Nodi',
	'nav.system': 'Sistema',
	'nav.update_available': 'Aggiornamento disponibile',
	'search.placeholder': 'Cerca file e cartelle…',
	'search.label': 'Cerca',
	'lang.label': 'Lingua',
	'login.intro':
		'Questo hub è raggiungibile dalla rete: inserisci la sua chiave di accesso. Viene mostrata all’avvio dell’hub (su un QNAP: <em>QTS › Log di sistema</em>).',
	'login.key': 'Chiave di accesso',
	'login.open': 'Apri',
	'login.qts': 'Accedi a QTS',
	'login.qts_intro':
		'Hai effettuato l’accesso a QTS come amministratore di questo NAS? Gemello si apre senza la chiave: accedi a QTS, poi torna qui.',
	'login.qts_retry': 'Ho effettuato l’accesso',
	'login.or_key': 'Oppure inserisci la chiave di accesso:',
	'common.never': 'mai',
	'common.loading': 'Caricamento…',
	'common.cancel': 'Annulla',
	'common.close': 'Chiudi',
	'common.save': 'Salva',
	'common.retry': 'Riprova',
	'common.files': { one: '{n} file', many: '{n} di file', other: '{n} file' },
	'common.folders': { one: '{n} cartella', many: '{n} di cartelle', other: '{n} cartelle' },

	'overview.title': 'Panoramica',
	'overview.last_analysis': 'Ultima analisi {when}',
	'overview.unreachable': 'Hub non raggiungibile: {error}',
	'overview.empty_title': 'Ancora nulla di indicizzato',
	'overview.empty_body':
		'Scegli le cartelle da analizzare: Gemello le scansiona, poi le mantiene aggiornate da solo.',
	'overview.indexed': 'Indicizzati',
	'overview.indexed_hint': {
		one: '{files} file su {n} volume',
		many: '{files} file su {n} di volumi',
		other: '{files} file su {n} volumi'
	},
	'overview.tile_twins': 'Cartelle gemelle',
	'overview.twins_hint': {
		one: '{n} gruppo di cartelle ≥ 1 MiB',
		many: '{n} di gruppi di cartelle ≥ 1 MiB',
		other: '{n} gruppi di cartelle ≥ 1 MiB'
	},
	'overview.tile_dupes': 'File duplicati',
	'overview.dupes_hint': {
		one: '{n} gruppo · {pct} dell’indicizzato',
		many: '{n} di gruppi · {pct} dell’indicizzato',
		other: '{n} gruppi · {pct} dell’indicizzato'
	},
	'overview.cta_title': 'Pronto a recuperare spazio?',
	'overview.cta_text':
		'Crea un piano a partire da cartelle gemelle, cartelle incluse e file duplicati oltre 1 MiB. Rivedi ogni gruppo; nulla viene spostato finché non applichi il piano, e tutto può essere annullato.',
	'overview.building': 'Creazione…',
	'overview.clean_up': 'Fai pulizia',
	'overview.included_link': 'Cartelle incluse in altre →',
	'overview.empty_link': {
		one: '{n} cartella vuota →',
		many: '{n} di cartelle vuote →',
		other: '{n} cartelle vuote →'
	},
	'overview.volumes': 'Volumi',
	'overview.col_volume': 'Volume',
	'overview.col_status': 'Stato',
	'overview.col_files': 'File',
	'overview.col_size': 'Dimensione',
	'overview.col_identity': 'Identità',
	'overview.removable': 'rimovibile',
	'overview.on_node': 'su {node}',
	'overview.online': 'online',
	'overview.largest_twins': 'Cartelle gemelle più grandi',
	'overview.largest_dupes': 'File duplicati più grandi',
	'overview.see_all': 'Vedi tutto →',
	'overview.no_twins': 'Nessuna cartella gemella.',
	'overview.no_dupes': 'Nessun file duplicato.',

	'map.title': 'Mappa dei duplicati',
	'map.intro':
		'L’area indica la dimensione, il colore la quota di contenuto presente anche altrove. Fai clic su una cartella per ingrandirla.',
	'map.volume': 'Volume',
	'map.not_found': 'Cartella non trovata: esegui `gemello analyze`.',
	'map.path': 'Percorso',
	'map.dup_stats': '{size} in file duplicati ({pct})',
	'map.tile_label': '{name}, {size}, {pct} duplicato',
	'map.no_files': 'Questa cartella non contiene file.',
	'map.legend_max': '{pct} duplicato',
	'map.tip_dup': '{size} duplicati ({pct})',

	'twins.title': 'Cartelle gemelle',
	'twins.intro':
		'Cartelle che contengono gli stessi file. Le copie <em>identiche</em> hanno anche gli stessi nomi e la stessa struttura; <em>stesso contenuto</em> significa che i file sono stati rinominati o riorganizzati (le lettere indicano ciascuna struttura). Le cartelle <em>incluse</em> sono interamente contenute in una più grande.',
	'twins.tab_twins': 'Gemelle',
	'twins.tab_included': 'Incluse',
	'twins.note':
		'I gruppi possono sovrapporsi (una cartella e una sua sottocartella possono comparire in gruppi diversi): i piani calcolano il risparmio esatto.',
	'twins.included_note':
		'Una cartella sparsa può contenere sottocartelle interamente contenute altrove: vengono elencate entrambe.',

	'dupes.title': 'File duplicati',
	'dupes.intro':
		'File con contenuto identico (BLAKE3), ovunque si trovino. Gli hard link contano una volta sola.',

	'groups.count_folders': {
		one: '<strong>{n}</strong> gruppo di cartelle',
		many: '<strong>{n}</strong> di gruppi di cartelle',
		other: '<strong>{n}</strong> gruppi di cartelle'
	},
	'groups.count_included': {
		one: '<strong>{n}</strong> gruppo di cartelle incluse',
		many: '<strong>{n}</strong> di gruppi di cartelle incluse',
		other: '<strong>{n}</strong> gruppi di cartelle incluse'
	},
	'groups.count_files': {
		one: '<strong>{n}</strong> gruppo di file',
		many: '<strong>{n}</strong> di gruppi di file',
		other: '<strong>{n}</strong> gruppi di file'
	},
	'groups.reclaimable': '<strong>{size}</strong> recuperabili',
	'groups.size': 'Dimensione',
	'groups.any_size': 'qualsiasi dimensione',
	'groups.at_least': '≥ {size}',
	'groups.nothing': 'Nessun risultato.',
	'groups.hidden': {
		one: '{n} gruppo più piccolo è nascosto dal filtro dimensione.',
		many: '{n} di gruppi più piccoli sono nascosti dal filtro dimensione.',
		other: '{n} gruppi più piccoli sono nascosti dal filtro dimensione.'
	},
	'groups.show_all': 'Mostra tutte le dimensioni',
	'groups.show_more': {
		one: 'Mostra ancora {n}',
		many: 'Mostra altri {n}',
		other: 'Mostra altri {n}'
	},

	'card.reclaimable': '{size} recuperabili',
	'card.identical': 'Copie identiche',
	'card.same_content': {
		one: 'Stesso contenuto · {n} struttura',
		many: 'Stesso contenuto · {n} di strutture',
		other: 'Stesso contenuto · {n} strutture'
	},
	'card.remote': 'remoto',
	'card.offline': 'offline',
	'card.compare': 'Confronta fianco a fianco →',
	'card.copies': { one: '{n} copia', many: '{n} di copie', other: '{n} copie' },
	'card.hardlink': 'hard link',
	'card.hardlink_title': 'Condivide i dati con un’altra copia',
	'card.contained': 'Contenuta in un’altra cartella',
	'card.scattered': 'Copiata altrove, in ordine sparso',
	'card.folder': 'cartella',
	'card.inside': '⊂ dentro',
	'card.share_of_it': '{pct} di essa',
	'card.scattered_note':
		'Ogni file di questa cartella esiste già altrove, ma non riunito in un’unica cartella.',

	'plans.title': 'Piani',
	'plans.intro':
		'Un piano sceglie una copia da conservare in ogni gruppo e decide cosa fare delle altre. Non succede nulla finché non lo applichi, e una quarantena può essere annullata finché non viene svuotata.',
	'plans.new': 'Nuovo piano',
	'plans.action': 'Azione',
	'plans.action.quarantine': 'Quarantena',
	'plans.action.quarantine_desc':
		'Sposta le copie in <code class="mono">.gemello-quarantine</code> sullo stesso volume. Reversibile; lo spazio si libera quando svuoti la quarantena.',
	'plans.action.hardlink': 'Hard link',
	'plans.action.hardlink_desc':
		'Sostituisce i file duplicati con collegamenti alla copia conservata (solo sullo stesso volume). Libera spazio subito; ogni percorso continua a funzionare.',
	'plans.include': 'Includi',
	'plans.include.twins': 'Cartelle gemelle',
	'plans.include.included': 'Cartelle contenute in una più grande (stesso limite di dimensione)',
	'plans.include.dupes': 'File duplicati',
	'plans.include.hint':
		'Le cartelle gemelle vengono gestite per prime; i file al loro interno non vengono contati due volte.',
	'plans.size.any': 'qualsiasi dimensione',
	'plans.size.min': '≥ {size}',
	'plans.keep': 'Quale copia conservare',
	'plans.prefer': 'Preferisci le copie in (un percorso per riga, in ordine)',
	'plans.avoid': 'Rimuovi prima le copie in',
	'plans.tie': 'Altrimenti conserva',
	'plans.tie.oldest': 'la copia più vecchia',
	'plans.tie.newest': 'la copia più recente',
	'plans.tie.shortest': 'il percorso più breve',
	'plans.avoid_copy_names': 'Evita di conservare nomi come «photo (1).jpg» o «Copia di …»',
	'plans.building': 'Creazione…',
	'plans.build': 'Crea piano',
	'plans.build.hint': 'Rivedrai ogni gruppo prima che venga modificato qualcosa.',
	'plans.yours': 'I tuoi piani',
	'plans.col.plan': 'Piano',
	'plans.col.created': 'Creato',
	'plans.col.action': 'Azione',
	'plans.col.status': 'Stato',
	'plans.col.groups': 'Gruppi',
	'plans.col.items': 'Elementi',
	'plans.col.space': 'Spazio',
	'plans.empty': 'Ancora nessun piano.',
	'plans.status.draft': 'bozza',
	'plans.status.executing': 'in corso…',
	'plans.status.done': 'applicato',
	'plans.status.partial': 'applicato in parte',
	'plans.status.undoing': 'annullamento…',
	'plans.status.undone': 'annullato',
	'plans.status.undo-partial': 'annullato in parte',
	'plans.status.purged': 'svuotato',

	'plan.title': 'Piano {id}',
	'plan.back': '← Piani',
	'plan.sub': '{action} · creato {ago} · <strong>{status}</strong>',
	'plan.to_reclaim': 'da recuperare',
	'plan.items_in_groups': {
		one: 'elementi in {n} gruppo',
		many: 'elementi in {n} di gruppi',
		other: 'elementi in {n} gruppi'
	},
	'plan.readonly':
		'Hub in sola lettura: rivedi il piano qui, poi esegui <code class="mono">gemello plan apply {id}</code>, oppure riavvia l’hub con <code class="mono">--allow-actions</code> per applicarlo da questa pagina.',
	'plan.confirm': 'Conferma',
	'plan.retry': 'Riprova gli elementi rimanenti',
	'plan.apply.quarantine': {
		one: 'Applica: metti in quarantena {n} elemento',
		many: 'Applica: metti in quarantena {n} di elementi',
		other: 'Applica: metti in quarantena {n} elementi'
	},
	'plan.apply.hardlink': {
		one: 'Applica: hard link per {n} elemento',
		many: 'Applica: hard link per {n} di elementi',
		other: 'Applica: hard link per {n} elementi'
	},
	'plan.undo': 'Annulla',
	'plan.purge': 'Svuota la quarantena ({size})',
	'plan.delete': 'Elimina piano',
	'plan.report': '{kind}: {done} completati, {skipped} saltati, {failed} non riusciti — {size}',
	'plan.kind.twin': 'Cartelle gemelle',
	'plan.kind.included': 'Cartella inclusa',
	'plan.kind.dupe': 'File duplicato',
	'plan.include': 'includi',
	'plan.keep_this': 'Conserva questa copia',
	'plan.nothing': 'Questo piano non ha nulla da fare.',
	'plan.more': 'Mostra altri gruppi',
	'plan.status.draft': 'Bozza: rivedi, poi applica',
	'plan.status.executing': 'Applicazione…',
	'plan.status.done': 'Applicato',
	'plan.status.partial': 'Applicato in parte',
	'plan.status.undoing': 'Annullamento…',
	'plan.status.undone': 'Annullato',
	'plan.status.undo-partial': 'Annullato in parte',
	'plan.status.purged': 'Svuotato: definitivo',
	'plan.op.keep': 'conserva',
	'plan.op.quarantine': 'quarantena',
	'plan.op.hardlink': 'hard link',
	'plan.item.planned': 'previsto',
	'plan.item.done': 'completato',
	'plan.item.skipped': 'saltato',
	'plan.item.failed': 'non riuscito',
	'plan.item.undone': 'annullato',
	'plan.item.purged': 'svuotato',
	'plan.job.execute': 'applicazione',
	'plan.job.undo': 'annullamento',
	'plan.job.purge': 'svuotamento',
	'plan.confirm.execute': 'Applicare il piano?',
	'plan.confirm.undo': 'Ripristinare tutti gli elementi?',
	'plan.confirm.purge': 'Eliminare definitivamente la quarantena? L’operazione è irreversibile.',

	'similar.title': 'Foto simili',
	'similar.intro':
		'La stessa immagine ridimensionata, ricompressa, ruotata o leggermente modificata: Gemello confronta l’aspetto delle foto, non i loro byte. Le copie esatte sono elencate in file duplicati.',
	'similar.analyse': 'Analizza le foto',
	'similar.analyse_new': 'Analizza le nuove foto',
	'similar.running': 'Analisi delle foto… {done} / {total}',
	'similar.stats': {
		one: '<strong>{n}</strong> foto analizzata',
		many: '<strong>{n}</strong> di foto analizzate',
		other: '<strong>{n}</strong> foto analizzate'
	},
	'similar.undecodable': {
		one: '{n} illeggibile',
		many: '{n} illeggibili',
		other: '{n} illeggibili'
	},
	'similar.tolerance': 'Tolleranza',
	'similar.strict': 'Rigorosa',
	'similar.loose': 'Ampia',
	'similar.groups': {
		one: '<strong>{n}</strong> gruppo di foto simili',
		many: '<strong>{n}</strong> di gruppi di foto simili',
		other: '<strong>{n}</strong> gruppi di foto simili'
	},
	'similar.reclaimable': '{size} recuperabili conservando solo la versione migliore di ciascuna',
	'similar.best': 'Qualità migliore',
	'similar.best_title': 'Risoluzione più alta, poi file più grande',
	'similar.difference': 'Δ {n}',
	'similar.difference_title':
		'Differenza visiva rispetto alla versione migliore (0 = identica alla vista)',
	'similar.copies': {
		one: '+{n} copia esatta',
		many: '+{n} di copie esatte',
		other: '+{n} copie esatte'
	},
	'similar.open': 'Apri l’immagine intera',
	'similar.none': 'Nessuna foto simile trovata con questa tolleranza.',
	'similar.never':
		'Le foto non sono ancora state analizzate. L’analisi legge ogni immagine una volta (JPEG, PNG, WebP, GIF, BMP, TIFF); le analisi successive considerano solo quelle nuove o modificate.',
	'similar.remote_note': 'Le foto sugli altri nodi non vengono ancora analizzate.',

	'nodes.title': 'Nodi',
	'nodes.intro':
		'Altre macchine (un NAS, un altro computer) eseguono <code class="mono">{cmd}</code>: indicizzano i propri dischi e inviano qui solo metadati e impronte, mai il contenuto dei file.',
	'nodes.add': 'Aggiungi un nodo',
	'nodes.found': 'Trovati sulla tua rete',
	'nodes.found_intro':
		'Questi agent si annunciano sulla rete locale. Inserisci il codice di associazione mostrato dall’agent (su un QNAP: <em>QTS › Log di sistema</em>) per associarlo.',
	'nodes.code': 'Codice di associazione',
	'nodes.code_placeholder': 'ABCD-EFGH-IJKL-MNOP',
	'nodes.step_run':
		'Sull’altra macchina esegui <code class="mono">{cmd}</code> (oppure l’immagine Docker <em>agent</em> su un NAS).',
	'nodes.step_paste':
		'Copia la riga <code class="mono">{prefix}</code> che viene mostrata e incollala qui.',
	'nodes.pair': 'Associa',
	'nodes.pairing': 'Associazione…',
	'nodes.encrypted':
		'La connessione è cifrata ed entrambe le macchine sono autenticate tramite il loro ID dispositivo.',
	'nodes.hub': 'Questo hub',
	'nodes.device_id': 'ID dispositivo',
	'nodes.hub_hint':
		'Gli agent rispondono solo agli hub associati con il loro token. I nodi vengono sincronizzati ogni 15 minuti.',
	'nodes.paired': 'Associato a {name}. Il suo indice è in fase di sincronizzazione.',
	'nodes.confirm_remove':
		'Dimenticare {name} e tutto ciò che è stato indicizzato da lì? I suoi file non verranno toccati.',
	'nodes.sync': 'Sincronizza',
	'nodes.rescan': 'Ripeti scansione',
	'nodes.remove': 'Rimuovi',
	'nodes.volumes': {
		one: '<strong>{n}</strong> volume',
		many: '<strong>{n}</strong> di volumi',
		other: '<strong>{n}</strong> volumi'
	},
	'nodes.files': {
		one: '<strong>{n}</strong> file',
		many: '<strong>{n}</strong> di file',
		other: '<strong>{n}</strong> file'
	},
	'nodes.state.syncing': 'sincronizzazione',
	'nodes.state.scanning': 'scansione',
	'nodes.last_sync': 'ultima sincronizzazione {ago}',
	'nodes.none': 'Ancora nessun nodo.',

	'system.title': 'Sistema',
	'system.intro': 'Stato del servizio Gemello e dei suoi aggiornamenti.',
	'system.not_supervised': 'Non supervisionato',
	'system.not_supervised_text':
		'Questo hub (v{version}) è in esecuzione senza <code class="mono">{cmd}</code>: nessun riavvio automatico, monitoraggio dello stato o aggiornamento.',
	'system.start_with':
		'Avvialo con <code class="mono">{daemon}</code> invece di <code class="mono">{serve}</code>.',
	'system.service': 'Servizio',
	'system.state.starting': 'Avvio',
	'system.state.running': 'In esecuzione',
	'system.state.probation': 'Test della nuova versione',
	'system.state.restarting': 'Riavvio',
	'system.state.degraded': 'Degradato',
	'system.state.updating': 'Aggiornamento',
	'system.state.stopping': 'Arresto',
	'system.worker': 'v{version} · attivo da {uptime} · pid {pid}',
	'system.worker_down': 'worker non in esecuzione',
	'system.worker_down_exit': 'worker non in esecuzione — {exit}',
	'system.health': 'Stato',
	'system.healthy': 'Funzionante',
	'system.not_responding': 'Non risponde',
	'system.last_health': 'ultimo controllo {ago}',
	'system.no_answer': 'nessuna risposta per ora',
	'system.restarts': { one: '{n} riavvio', many: '{n} di riavvii', other: '{n} riavvii' },
	'system.ram': '{size} di RAM',
	'system.index': 'Indice',
	'system.free': '{size} liberi',
	'system.integrity.ok': 'integrità ok {ago}',
	'system.integrity.failed': 'integrità: {message}',
	'system.integrity.none': 'integrità non ancora verificata',
	'system.updates': 'Aggiornamenti',
	'system.disabled': 'Disattivati (<code class="mono">{flag}</code>).',
	'system.available': '<strong>La versione {version}</strong> è disponibile {details}.',
	'system.released': '(pubblicata {ago}, {source})',
	'system.schema_change':
		'Aggiorna il formato dell’indice: l’indice viene salvato prima e ripristinato se la nuova versione non funziona.',
	'system.up_to_date': 'Aggiornato (v{version}).',
	'system.last_check': 'Ultimo controllo {ago}.',
	'system.mode':
		'Modalità: <strong>{mode}</strong>. Le release vengono verificate (firma Ed25519, SHA-256), testate per 60 s e ripristinate automaticamente se non funzionano correttamente.',
	'system.policy.auto': 'automatica',
	'system.policy.notify': 'chiedi prima di installare',
	'system.policy.off': 'disattivata',
	'system.no_source':
		'Nessuna sorgente di aggiornamento configurata (<code class="mono">{flag}</code>).',
	'system.install': 'Installa {version}',
	'system.installing': 'Installazione…',
	'system.check_now': 'Controlla ora',
	'system.checking': 'Controllo…',
	'system.versions': 'Versioni',
	'system.current': 'attuale',
	'system.previous': 'precedente',
	'system.bootstrap': 'installazione iniziale',
	'system.blocked': 'non riuscita, bloccata',
	'system.restart': 'Riavvia il servizio',
	'system.rollback': 'Torna alla {version}',
	'system.events': 'Eventi',

	'compare.head_title': 'Confronta',
	'compare.title': 'Confronta cartelle',
	'compare.intro':
		'I file vengono abbinati in base al contenuto: un file rinominato o spostato risulta comunque presente su entrambi i lati.',
	'compare.left': 'Sinistra',
	'compare.right': 'Destra',
	'compare.swap': 'Scambia i lati',
	'compare.coverage': '<strong>{pct}</strong> della cartella di sinistra esiste già a destra',
	'compare.coverage_label': 'Copertura della cartella di sinistra da parte di quella di destra',
	'compare.filter.diff': 'Differenze',
	'compare.filter.same': 'Identici',
	'compare.filter.moved': 'Spostati / rinominati',
	'compare.filter.changed': 'Modificati',
	'compare.filter.only_a': 'Solo a sinistra',
	'compare.filter.only_b': 'Solo a destra',
	'compare.filter.all': 'Tutti',
	'compare.status.same': 'Identico',
	'compare.status.moved': 'Spostato o rinominato',
	'compare.status.changed': 'Modificato',
	'compare.status.only_a': 'Solo a sinistra',
	'compare.status.only_b': 'Solo a destra',
	'compare.nothing': 'Nulla in questa categoria.',
	'compare.truncated': 'Vengono mostrate solo le prime righe.',
	'compare.comparing': 'Confronto…',

	'search.title': 'Cerca',
	'search.intro': 'Nomi che contengono «{q}», su tutti i volumi indicizzati e i nodi.',
	'search.remote': 'remoto',
	'search.copies': { one: '{n} copia', many: '{n} di copie', other: '{n} copie' },
	'search.none': 'Nessun risultato.',
	'search.limit': {
		one: 'Primo risultato.',
		many: 'Primi {n} di risultati.',
		other: 'Primi {n} risultati.'
	},
	'search.searching': 'Ricerca…',

	'empty.title': 'Cartelle vuote',
	'empty.intro':
		'Cartelle che non contengono nemmeno un file, spesso residui di vecchie riorganizzazioni. Viene elencata solo la più alta di ogni ramo.',
	'empty.total': {
		one: '<strong>{n}</strong> cartella vuota',
		many: '<strong>{n}</strong> di cartelle vuote',
		other: '<strong>{n}</strong> cartelle vuote'
	},
	'empty.none': 'Nessuna cartella vuota.',

	'nav.folders': 'Cartelle',
	'folders.title': 'Cartelle',
	'folders.intro':
		'Gemello mantiene aggiornate queste cartelle da solo: le modifiche vengono indicizzate man mano che avvengono e i duplicati vengono rianalizzati poco dopo.',
	'folders.add': 'Aggiungi una cartella',
	'folders.add_hint': 'Viene scansionata subito, poi mantenuta aggiornata.',
	'folders.browse': 'Sfoglia…',
	'folders.adding': 'Aggiunta…',
	'folders.choose': 'Scegli questa cartella',
	'folders.up': 'Su',
	'folders.places': 'Posizioni',
	'folders.no_subfolders': 'Nessuna sottocartella',
	'folders.none': 'Ancora nessuna cartella. Aggiungine una per iniziare a cercare i duplicati.',
	'folders.rescan_all': 'Riscansiona tutto',
	'folders.rescan_started': 'Tutte le cartelle vengono riscansionate.',
	'folders.remove': 'Rimuovi',
	'folders.remove_confirm': 'Smettere di mantenere aggiornata {path}?',
	'folders.forget_confirm':
		'Rimuovere anche i suoi file dall’indice? OK li rimuove; Annulla li lascia come sono ora.',
	'folders.badge.pending': 'In attesa',
	'folders.badge.scanning': 'Scansione',
	'folders.badge.watching': 'In tempo reale',
	'folders.badge.polling': 'Periodica',
	'folders.badge.offline': 'Offline',
	'folders.mode.pending': 'In attesa della prima scansione.',
	'folders.mode.watching': 'Monitorata: le modifiche vengono indicizzate man mano che avvengono.',
	'folders.mode.polling': 'Riscansionata periodicamente: {reason}.',
	'folders.mode.offline':
		'Non raggiungibile (unità scollegata o condivisione smontata): verrà riscansionata appena torna disponibile.',
	'folders.reason.disabled': 'il monitoraggio è disattivato',
	'folders.reason.network_fs':
		'condivisione di rete, le modifiche fatte altrove non vengono segnalate',
	'folders.reason.too_many_dirs': 'troppe sottocartelle da monitorare',
	'folders.reason.watch_limit':
		'è stato raggiunto il limite di monitoraggio del sistema (fs.inotify.max_user_watches)',
	'folders.reason.watch_failed': 'il monitoraggio non è disponibile qui',
	'folders.scanning': '{files} file, {size} finora',
	'folders.pending': {
		one: '{n} cartella modificata in attesa di indicizzazione',
		many: '{n} di cartelle modificate in attesa di indicizzazione',
		other: '{n} cartelle modificate in attesa di indicizzazione'
	},
	'folders.last_scan': 'Ultima scansione {when}',
	'folders.next_scan': 'la prossima {when}',
	'folders.analysing': 'Analisi dei duplicati…',
	'folders.last_analysis': 'Duplicati analizzati {when}',
	'folders.err.not_a_folder': 'Questa non è una cartella.',
	'folders.err.inside': 'Già mantenuta aggiornata come parte di {path}.',
	'folders.err.unreachable': 'Questa cartella non è raggiungibile.',
	'folders.busy': 'Questa cartella è in fase di scansione: riprova al termine della scansione.',
	'overview.empty_cta': 'Aggiungi una cartella'
};
export default messages;
