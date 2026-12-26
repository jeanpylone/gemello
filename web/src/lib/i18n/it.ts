// Italian translation.
import type { Messages } from '../i18n.svelte.ts';

const messages: Messages = {
	'nav.overview': 'Panoramica',
	'nav.tree': 'Albero delle cartelle',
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

	'tree.title': 'Albero delle cartelle',
	'tree.intro':
		'Tutti i dischi di tutte le macchine in un unico albero, con lo spazio occupato dai file duplicati a ogni livello.',
	'tree.order': 'Ordina per',
	'tree.order.size': 'Dimensione',
	'tree.order.duplicated': 'Duplicati',
	'tree.order.name': 'Nome',
	'tree.col.name': 'Nome',
	'tree.col.size': 'Dimensione',
	'tree.col.files': 'File',
	'tree.col.dup': 'Duplicato',
	'tree.this_machine': '{name} (questa macchina)',
	'tree.open': 'Apri',
	'tree.close': 'Chiudi',
	'tree.twin': 'gemella',
	'tree.twin_title': 'Un’altra cartella contiene esattamente gli stessi file: confrontarle',
	'tree.all_dup': 'tutto duplicato',
	'tree.all_dup_title': 'Ogni file di questa cartella esiste anche altrove',
	'tree.map': 'Apri nella mappa dei duplicati',
	'tree.bar_title': '{share} della cartella superiore',
	'tree.more': {
		one: '{n} altra cartella',
		many: 'altre {n} di cartelle',
		other: 'altre {n} cartelle'
	},
	'tree.own_files': {
		one: '{n} file direttamente qui',
		many: '{n} di file direttamente qui',
		other: '{n} file direttamente qui'
	},
	'tree.empty': 'Cartella vuota.',
	'tree.not_analysed': 'Non ancora analizzata: i totali appariranno dopo la prossima analisi.',
	'tree.nothing': 'Ancora nulla di indicizzato.',
	'tree.choose_folders': 'Scegli le cartelle da analizzare →',
	'tree.legend_size': 'quota della cartella superiore',
	'tree.legend_dup': 'quota in file duplicati',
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
	'nodes.state.updating': 'invio dell’aggiornamento',
	'nodes.agent_version': 'Gemello {v}',
	'nodes.update': 'Aggiorna l’agent',
	'nodes.update_sent':
		'Aggiornamento {v} inviato: l’agent si riavvia con esso e torna alla versione precedente in caso di errore.',
	'nodes.update_failed': 'Aggiornamento non inviato: {msg}',
	'nodes.update_by_hand':
		'Più vecchio di questo hub ({hub}) e troppo vecchio per essere aggiornato da qui: aggiornalo a mano una volta.',
	'nodes.update_unsupervised':
		'Più vecchio di questo hub ({hub}). Non è eseguito da gemello daemon, quindi si aggiorna a mano.',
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
	'folders.adding': 'Aggiunta…',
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
	'overview.empty_cta': 'Aggiungi una cartella',
	'folders.disks': 'Dischi',
	'folders.disks_intro':
		'Scansiona un intero disco, oppure aprilo per spuntare le cartelle da scansionare. Ogni disco è separato: scansionare / non include i dischi montati al suo interno.',
	'folders.disk.system': 'Disco di sistema',
	'folders.disk.whole': 'Scansionato',
	'folders.disk.partial': 'Scansionato in parte',
	'folders.disk.none': 'Non scansionato',
	'folders.disk.space': '{used} usati su {total}',
	'folders.disk.add_whole': 'Scansiona tutto il disco',
	'folders.disk.choose': 'Scegli cartelle…',
	'folders.disk.hide_tree': 'Nascondi cartelle',
	'folders.tree.open': 'Mostra sottocartelle',
	'folders.tree.close': 'Nascondi sottocartelle',
	'folders.tree.mount': 'altro disco',
	'folders.tree.mount_title': 'Qui è montato un altro disco: viene scansionato separatamente.',
	'folders.tree.followed': 'seguita',
	'folders.tree.excluded': 'esclusa',
	'folders.tree.exclude_title': 'Deseleziona per lasciare questa cartella fuori dall’indice',
	'folders.err.not_followed':
		'Si può escludere solo una cartella che si trova in una cartella seguita.',
	'folders.exclude_confirm':
		'Escludere {path}? I suoi file escono dall’indice (può richiedere alcuni minuti per una cartella grande) e non viene più scansionata né monitorata. Puoi includerla di nuovo in qualsiasi momento.',
	'folders.included': '{path} è di nuovo seguita: scansione in corso.',
	'folders.exclusions': 'Esclusioni',
	'folders.exclusions_intro':
		'Cartelle lasciate fuori da quelle seguite: né indicizzate né monitorate. Per escluderne una, deselezionala nell’albero delle cartelle del suo disco qui sopra, oppure scegli un suggerimento.',
	'folders.no_exclusions': 'Nessuna esclusione.',
	'folders.removing': 'rimozione dall’indice…',
	'folders.include': 'Includi di nuovo',
	'folders.exclude': 'Escludi',
	'folders.suggestions': 'Suggerimenti',
	'folders.suggestions_intro':
		'Backup, cache, cestini e dipendenze di sviluppo trovati nelle tue cartelle. Contengono per lo più copie volute e gonfiano i duplicati.',
	'folders.kind.snapshots': 'snapshot di backup',
	'folders.kind.cache': 'cache',
	'folders.kind.trash': 'cestino',
	'folders.kind.dev': 'dipendenze di sviluppo',
	'folders.sugg_dup': '{size} in duplicati ({pct})',
	'folders.tree.unreadable': 'Illeggibile',
	'folders.other': 'Altra posizione (percorso)…',
	'folders.followed': 'Cartelle seguite',
	'folders.activity.scanning': 'Scansione di {path}: {files} file, {size}',
	'folders.activity.watching': 'Attivazione del monitoraggio di {path}: {n} cartelle',
	'folders.activity.hashing':
		'Calcolo delle impronte dei possibili duplicati: {done} file su {total}, {size} su {size_total}',
	'folders.activity.analysing': 'Ricerca di duplicati e cartelle gemelle…',
	'folders.dirs': { one: '{n} cartella', many: '{n} di cartelle', other: '{n} cartelle' },
	'folders.watched': { one: '{n} monitorata', many: '{n} di monitorate', other: '{n} monitorate' },
	'folders.budget': 'limite di monitoraggio {n}',
	'nav.home': 'Home',
	'nav.explore': 'Esplora',
	'nav.settings': 'Impostazioni',
	'nav.advanced': 'Viste avanzate',
	'nav.advanced_hint': 'Le pagine precedenti, mantenute fino alla fine della riprogettazione.',
	'nav.sources': 'Sorgenti',
	'nav.empty': 'Cartelle vuote',
	'nav.search': 'Cerca',
	'palette.open': 'Cerca o vai a…',
	'palette.placeholder': 'Vai a una pagina, esegui un’azione o cerca file e cartelle…',
	'palette.pages': 'Pagine',
	'palette.actions': 'Azioni',
	'palette.files': 'File e cartelle',
	'palette.search_all': 'Cerca ovunque «{q}»',
	'palette.rescan': 'Rianalizza tutte le cartelle seguite',
	'palette.rescan_done': 'Nuova analisi avviata',
	'palette.no_match': 'Nessun risultato.',
	'palette.hint': '↑↓ per spostarti · Invio per aprire · Esc per chiudere',
	'home.title': 'Home',
	'home.reclaimable': 'Recuperabile senza perdere alcun file',
	'home.explain':
		'Spazio liberato tenendo una sola copia di ogni file duplicato. Gli hard link contano una volta sola: non occupano spazio in più. Tutte le copie di questi file, compresa quella tenuta, occupano {dup}.',
	'home.groups': {
		one: '{n} file ha copie',
		many: '{n} di file hanno copie',
		other: '{n} file hanno copie'
	},
	'home.indexed': {
		one: '{bytes} indicizzati su {n} disco',
		many: '{bytes} indicizzati su {n} di dischi',
		other: '{bytes} indicizzati su {n} dischi'
	},
	'home.analysed': 'analizzato {when}',
	'home.never_analysed': 'non ancora analizzato',
	'home.computing': 'Calcolo di ciò che si può recuperare…',
	'home.by_kind': 'Per tipo di file',
	'home.by_size': 'Per dimensione del file',
	'home.size_at_least': '{size} e oltre',
	'home.size_below': 'sotto {size}',
	'home.files': { one: '{n} file', many: '{n} di file', other: '{n} file' },
	'home.kind.photos': 'Foto',
	'home.kind.videos': 'Video',
	'home.kind.music': 'Musica',
	'home.kind.documents': 'Documenti',
	'home.kind.archives': 'Archivi e immagini disco',
	'home.kind.other': 'Altri file',
	'home.disks': 'Dischi',
	'home.disk_dup': '{size} esistono anche altrove',
	'home.disk_used': '{used} su {total}',
	'home.offline': 'offline',
	'home.remote': 'su {node}',
	'home.next': 'Da dove iniziare',
	'home.next_twins': 'Cartelle identiche',
	'home.next_twins_hint': 'Intere cartelle presenti in più posti: prima i guadagni maggiori.',
	'home.next_dupes': 'File duplicati più grandi',
	'home.next_dupes_hint': 'Video, archivi e immagini disco, una copia alla volta.',
	'home.next_similar': 'Foto simili',
	'home.next_similar_hint': 'Raffiche e scatti quasi identici, da scegliere a occhio.',
	'home.next_clean': 'Fai pulizia',
	'home.next_clean_hint':
		'Un piano con tutte le cartelle e i file identici oltre 1 MiB, da rivedere prima che qualcosa venga spostato.',
	'home.soon':
		'Raccomandazioni ordinate per guadagno, un carrello e una coda di revisione da tastiera arriveranno nelle prossime versioni.',
	'cart.title': 'Carrello',
	'cart.intro':
		'Tutto ciò che hai deciso di rimuovere, da qualsiasi pagina. Nulla si sposta finché non esegui il carrello; dopo, tutto si può rimettere a posto dalla cronologia.',
	'cart.add': 'Aggiungi al carrello',
	'cart.in_cart': 'Nel carrello',
	'cart.added': 'Aggiunto al carrello: {size} da liberare',
	'cart.not_added': 'Non aggiunto: {reason}',
	'cart.empty': 'Il carrello è vuoto',
	'cart.empty_hint':
		'Aggiungi cartelle identiche o file duplicati dalle loro pagine con «Aggiungi al carrello». Qui rivedi tutto prima che qualcosa si sposti.',
	'cart.groups': { one: '{n} gruppo', many: '{n} di gruppi', other: '{n} gruppi' },
	'cart.removals': {
		one: '{n} copia da rimuovere',
		many: '{n} di copie da rimuovere',
		other: '{n} copie da rimuovere'
	},
	'cart.mode':
		'Le copie vanno in una cartella di quarantena sul loro disco, conservata per {days} giorni: fino ad allora, tutto si può rimettere a posto.',
	'cart.mode_forever':
		'Le copie vanno in una cartella di quarantena sul loro disco, conservata finché non la svuoti: fino ad allora, tutto si può rimettere a posto.',
	'cart.actions_off':
		'Le azioni sono disattivate su questo hub: avvialo con --allow-actions (il servizio lo fa).',
	'cart.execute': 'Sposta {size} in quarantena',
	'cart.confirm': {
		one: 'Spostare {n} copia ({size}) in quarantena, su {disks} disco/i? Ognuna viene confrontata byte per byte con la copia conservata subito prima.',
		many: 'Spostare {n} di copie ({size}) in quarantena, su {disks} disco/i? Ognuna viene confrontata byte per byte con la copia conservata subito prima.',
		other:
			'Spostare {n} copie ({size}) in quarantena, su {disks} disco/i? Ognuna viene confrontata byte per byte con la copia conservata subito prima.'
	},
	'cart.confirm_go': 'Sì, spostale',
	'cart.clear': 'Svuota il carrello',
	'cart.checks': 'Verifiche',
	'cart.check_keep': 'Ogni gruppo conserva una copia, mai dentro una cartella rimossa',
	'cart.check_bytes':
		'Ogni copia viene confrontata byte per byte con quella conservata subito prima dello spostamento',
	'cart.check_offline': {
		one: '{n} copia è su un disco non raggiungibile ora: verrà saltata',
		many: '{n} di copie sono su dischi non raggiungibili ora: verranno saltate',
		other: '{n} copie sono su dischi non raggiungibili ora: verranno saltate'
	},
	'cart.check_removable': {
		one: '{n} copia conservata è su un disco rimovibile: potrebbe diventare l’unica copia',
		many: '{n} di copie conservate sono su dischi rimovibili: potrebbero diventare le uniche copie',
		other: '{n} copie conservate sono su dischi rimovibili: potrebbero diventare le uniche copie'
	},
	'cart.by_disk': 'Liberato su ogni disco',
	'cart.contents': 'Contenuto',
	'cart.kind.twin': 'Cartelle identiche',
	'cart.kind.included': 'Cartella dentro un’altra',
	'cart.kind.dupe': 'File identici',
	'cart.kept': 'Conservata',
	'cart.removed': 'Rimossa',
	'cart.keep_this': 'Conserva questa',
	'cart.remove': 'Togli dal carrello',
	'cart.more': {
		one: 'Mostra {n} altro gruppo',
		many: 'Mostra altri {n} di gruppi',
		other: 'Mostra altri {n} gruppi'
	},
	'cart.history': 'Cronologia',
	'cart.no_history': 'Ancora nulla eseguito.',
	'cart.purged_on': 'quarantena svuotata il {date}',
	'cart.undo': 'Rimetti a posto',
	'cart.purge': 'Svuota ora la quarantena',
	'cart.undo_q': 'Rimettere ogni copia al suo posto?',
	'cart.purge_q': 'Eliminare definitivamente le copie in quarantena?',
	'cart.yes': 'Sì',
	'cart.keep_for': 'Conserva le quarantene per',
	'cart.days_hint': 'giorni (0: finché non vengono svuotate a mano)',
	'cart.saved': 'Salvato',
	'cart.details': 'Dettagli',
	'cart.job.execute': 'Spostamento in quarantena',
	'cart.job.undo': 'Ripristino',
	'cart.job.purge': 'Svuotamento della quarantena',
	'cart.job.result': 'Fatto: {done} spostate, {skipped} saltate, {failed} non riuscite.',
	'nav.rules': 'Regole',
	'role.sync': 'Sincronizzazione',
	'role.backup': 'Backup',
	'role.reference': 'Riferimento',
	'role.important': 'Importante',
	'role.transit': 'Transito',
	'role.archive': 'Archivio',
	'role.sync_hint':
		'Mantenuta identica a un’altra cartella da uno strumento di sincronizzazione (Qsync, Syncthing, Nextcloud…). I suoi duplicati sono previsti; Gemello avvisa quando i due lati divergono.',
	'role.backup_hint':
		'Una copia di un’altra cartella. Mai proposta per la rimozione; Gemello avvisa quando vi mancano file dell’originale.',
	'role.reference_hint':
		'La fonte di verità: sempre conservata, mai rimossa. Le copie altrove vanno via per prime.',
	'role.important_hint':
		'Deve esistere in due posti, uno su un’altra macchina. Gemello segnala i file con una sola copia.',
	'role.transit_hint':
		'Download, Scrivania, importazioni da scheda: le copie qui vengono rimosse per prime. Gemello segnala i file lasciati qui da più di 30 giorni.',
	'role.archive_hint':
		'Un disco o una cartella d’archivio: conta come copia di sicurezza, mai rimosso. Gemello avvisa quando contiene l’unica copia di un file.',
	'role.peer_sync': 'Altro lato',
	'role.peer_backup': 'Originale',
	'rules.title': 'Regole',
	'rules.intro':
		'Di’ a Gemello a cosa servono le tue cartelle. I duplicati voluti (sincronizzazioni, backup) escono dallo spazio recuperabile, e Gemello veglia su di loro.',
	'rules.roles': 'Ruoli delle cartelle',
	'rules.none': 'Nessuna cartella ha ancora un ruolo.',
	'rules.add': 'Assegna un ruolo a una cartella',
	'rules.folder': 'Cartella',
	'rules.role': 'Ruolo',
	'rules.pick': 'Digita parte del nome di una cartella…',
	'rules.no_match': 'Nessuna cartella corrisponde.',
	'rules.save': 'Salva',
	'rules.remove': 'Rimuovi',
	'rules.need_peer': 'Scegli l’altra cartella.',
	'rules.saved': 'Regola salvata',
	'rules.offline': 'offline',
	'keep.title': 'Quale copia conservare',
	'keep.intro':
		'In ogni gruppo, Gemello conserva una copia e rimuove le altre. I criteri si applicano in quest’ordine; il carrello mostra quale ha deciso.',
	'keep.order_reference':
		'Una copia in una cartella di riferimento (e mai una in una cartella di transito)',
	'keep.prefer': 'Una copia sotto queste cartelle, in quest’ordine',
	'keep.avoid': 'Non una copia sotto queste cartelle',
	'keep.copy_names': 'Non una copia con nome da copia («x (1).jpg», «Copia di x»)',
	'keep.tie': 'Poi',
	'keep.tie.oldest': 'la più vecchia',
	'keep.tie.newest': 'la più recente',
	'keep.tie.shortest': 'il percorso più corto',
	'keep.paths_hint': 'Un percorso per riga.',
	'keep.quarantine': 'Quarantena',
	'reason.reference': 'in una cartella di riferimento',
	'reason.others_in_transit': 'le altre copie sono in una cartella di transito',
	'reason.preferred': 'in una cartella preferita',
	'reason.others_avoided': 'le altre copie sono in cartelle da evitare',
	'reason.in_kept_folder': 'dentro una cartella già conservata',
	'reason.not_a_copy_name': 'le altre hanno nomi da copia',
	'reason.oldest': 'la più vecchia',
	'reason.newest': 'la più recente',
	'reason.shortest': 'il percorso più corto',
	'reason.first': 'la prima in ordine alfabetico',
	'reason.container': 'la cartella che contiene l’altra',
	'reason.chosen': 'scelta da te',
	'reason.why': 'Conservata: {why}',
	'alert.title': 'Da tenere d’occhio',
	'alert.sync_one_sided': {
		one: '{path} e {peer} non sono più sincronizzate: {n} file su un solo lato',
		many: '{path} e {peer} non sono più sincronizzate: {n} di file su un solo lato',
		other: '{path} e {peer} non sono più sincronizzate: {n} file su un solo lato'
	},
	'alert.sync_diverged': {
		one: '{n} file differisce tra {path} e {peer}',
		many: '{n} di file differiscono tra {path} e {peer}',
		other: '{n} file differiscono tra {path} e {peer}'
	},
	'alert.backup_missing': {
		one: '{n} file di {peer} manca nel suo backup {path}',
		many: '{n} di file di {peer} mancano nel loro backup {path}',
		other: '{n} file di {peer} mancano nel loro backup {path}'
	},
	'alert.single_copy': {
		one: '{n} file importante ha una sola copia, in {path}',
		many: '{n} di file importanti hanno una sola copia, in {path}',
		other: '{n} file importanti hanno una sola copia, in {path}'
	},
	'alert.transit_old': {
		one: '{n} file aspetta in {path} da più di 30 giorni, senza copia altrove',
		many: '{n} di file aspettano in {path} da più di 30 giorni, senza copia altrove',
		other: '{n} file aspettano in {path} da più di 30 giorni, senza copia altrove'
	},
	'alert.archive_only_copy': {
		one: 'L’archivio {path} contiene l’unica copia di {n} file',
		many: 'L’archivio {path} contiene l’unica copia di {n} di file',
		other: 'L’archivio {path} contiene l’unica copia di {n} file'
	},
	'alert.this_machine_only': {
		one: 'Altro {n} ha copie solo su questa macchina',
		many: 'Altri {n} hanno copie solo su questa macchina',
		other: 'Altri {n} hanno copie solo su questa macchina'
	},
	'alert.sides': 'solo qui: {here} · solo là: {there}',
	'alert.last_backup': 'ultima modifica nel backup {when}',
	'alert.examples': 'Per esempio:',
	'suggest.title': 'Gemello ha notato',
	'suggest.sync': '{path} sembra una cartella sincronizzata da {tool}',
	'suggest.backup': '{path} sembra un backup',
	'suggest.transit': '{path} sembra una cartella di transito',
	'suggest.card_import': '{path} sembra una scheda di fotocamera',
	'suggest.twin': 'Stesso contenuto di {peer}.',
	'suggest.declare': 'Dichiara «{role}»',
	'suggest.choose_peer': 'Scegli l’altro lato',
	'suggest.dismiss': 'Non stavolta',
	'suggest.more': {
		one: 'Mostra {n} altro suggerimento',
		many: 'Mostra altri {n} di suggerimenti',
		other: 'Mostra altri {n} suggerimenti'
	},
	'suggest.tool.syncthing': 'Syncthing',
	'suggest.tool.resilio': 'Resilio Sync',
	'suggest.tool.nextcloud': 'Nextcloud o ownCloud',
	'suggest.tool.dropbox': 'Dropbox',
	'suggest.tool.qsync': 'QNAP Qsync',
	'rec.title': 'Consigliato',
	'rec.twins': {
		one: '{n} cartella identica su {disks}',
		many: '{n} di cartelle identiche su {disks}',
		other: '{n} cartelle identiche su {disks}'
	},
	'rec.twins_hint':
		'Ogni cartella esiste per intero altrove: una copia viene conservata, scelta dalle tue regole.',
	'rec.big_files': {
		one: '{n} file copiato da 1 GiB o più',
		many: '{n} di file copiati da 1 GiB o più',
		other: '{n} file copiati da 1 GiB o più'
	},
	'rec.big_files_hint': 'Video, immagini disco, archivi: pochi file, tanto spazio.',
	'rec.copy_names': {
		one: '{n} file con nome da copia',
		many: '{n} di file con nome da copia',
		other: '{n} file con nome da copia'
	},
	'rec.copy_names_hint': '«x (1).jpg», «Copia di x»: l’originale viene conservato.',
	'rec.transit': {
		one: '{n} file in una cartella di transito già archiviato altrove',
		many: '{n} di file in cartelle di transito già archiviati altrove',
		other: '{n} file in cartelle di transito già archiviati altrove'
	},
	'rec.transit_hint': 'Copie in Download e sulla Scrivania di file che conservi già altrove.',
	'rec.add': 'Aggiungi {size} al carrello',
	'rec.more': {
		one: 'Mostra {n} altro consiglio',
		many: 'Mostra altri {n} di consigli',
		other: 'Mostra altri {n} consigli'
	},
	'rec.review': 'Rivedi',
	'rec.added': {
		one: '{n} gruppo aggiunto al carrello ({size})',
		many: '{n} di gruppi aggiunti al carrello ({size})',
		other: '{n} gruppi aggiunti al carrello ({size})'
	},
	'rec.none': 'Niente da consigliare per ora: ciò che resta va guardato, gruppo per gruppo.',
	'rec.safe':
		'Le copie dentro le applicazioni e le cartelle nascoste non vengono mai rimosse da qui.',
	'home.expected':
		'{size} di copie volute (sincronizzazioni, backup, archivi) non sono conteggiati.',
	'local.title': 'Impostazioni per posizione',
	'local.intro':
		'Impostale per tutto, poi regolale dove serve: Ovunque › Macchina › Disco › Cartella. Vale il valore più vicino; i modelli ignorati si sommano. I file esclusi restano indicizzati, ma non contano mai come duplicati.',
	'local.where': 'Dove',
	'local.global': 'Ovunque',
	'local.node': 'Macchina',
	'local.volume': 'Disco',
	'local.dir': 'Cartella',
	'local.min': 'File più piccolo',
	'local.min_hint': 'Vuoto: ereditato.',
	'local.ignore': 'Nomi ignorati',
	'local.ignore_hint':
		'Uno per riga: un nome (node_modules) o un modello (*.tmp). Le cartelle vengono escluse con tutto il loro contenuto.',
	'local.none': 'Ancora nulla di impostato: ogni file conta.',
	'local.edit': 'Modifica',
	'local.reset': 'Torna al valore ereditato',
	'local.save': 'Salva',
	'local.applying': 'Applicazione in corso: i duplicati vengono rianalizzati…',
	'local.saved': 'Salvato: i duplicati vengono rianalizzati.',
	'local.summary_min': 'file sotto {size} esclusi',
	'local.summary_ignore': 'ignorati: {names}',
	'local.unit': 'Unità',
	'nav.triage': 'Revisione',
	'triage.title': 'Revisione',
	'triage.intro':
		'Una decisione alla volta, prima il guadagno più grande: le cartelle, poi i file. Gemello propone la copia da conservare e dice perché; un tasto decide, arriva il gruppo successivo.',
	'triage.all': 'Tutto',
	'triage.folders': 'Cartelle',
	'triage.files': 'File',
	'triage.min': 'Almeno {size}',
	'triage.any_size': 'Qualsiasi dimensione',
	'triage.system': 'Cartelle di applicazioni e nascoste',
	'triage.planned': '{done} decisi · {size} previsti',
	'triage.left': {
		one: 'circa {n} gruppo rimasto',
		many: 'circa {n} di gruppi rimasti',
		other: 'circa {n} gruppi rimasti'
	},
	'triage.copies': { one: '{n} copia', many: '{n} di copie', other: '{n} copie' },
	'triage.files_in': { one: '{n} file', many: '{n} di file', other: '{n} file' },
	'triage.each': '{size} ciascuna',
	'triage.identical': 'contenuto identico',
	'triage.reorganised': 'stessi file, ordinati diversamente',
	'triage.gain': '{size} da liberare',
	'triage.keep': 'Conservata',
	'triage.remove': 'Da rimuovere',
	'triage.left_alone': 'Lasciata così com’è',
	'triage.modified': 'Modificata',
	'triage.disk': 'Disco',
	'triage.rules': 'Modifica le regole',
	'triage.pick_hint':
		'Fai clic su una copia, o premi il suo numero, per conservare quella al suo posto.',
	'triage.accept': 'Accetta',
	'triage.keep_this': 'conserva questa',
	'triage.later': 'Più tardi',
	'triage.not_dup': 'Non è un duplicato',
	'triage.undo': 'Annulla',
	'triage.loading': 'Ricerca dei gruppi successivi…',
	'triage.empty': 'Non resta nulla da rivedere con questi filtri.',
	'triage.empty_hint':
		'I gruppi rimandati a più tardi torneranno la prossima volta. Il carrello contiene ciò che hai accettato.',
	'triage.dismissed': {
		one: '{n} gruppo segnato come non duplicato',
		many: '{n} di gruppi segnati come non duplicati',
		other: '{n} gruppi segnati come non duplicati'
	},
	'triage.restore': 'Rimettili in coda',
	'triage.marked': 'Segnato come non duplicato: esce dalla coda e dallo spazio recuperabile.',
	'triage.undone': 'Annullato.',
	'triage.open_cart': 'Apri il carrello',
	'explore.pct_title': '{share} della cartella superiore',
	'explore.legend_actions': 'azioni su una cartella',
	'explore.actions': 'Azioni',
	'explore.clean': 'Ripulisci ciò che esiste altrove',
	'explore.clean_hint':
		'Mette nel carrello le copie di questa cartella che esistono anche fuori; le copie esterne vengono conservate.',
	'explore.clean_none': 'Niente in questa cartella esiste altrove.',
	'explore.compare': 'Confronta con la sua gemella',
	'explore.role': 'Assegnale un ruolo…',
	'explore.settings_dir': 'Impostazioni di questa cartella',
	'explore.settings_disk': 'Impostazioni di questo disco',
	'explore.exclude': 'Escludi dall’analisi',
	'explore.exclude_confirm':
		'Escludere {path}? I suoi file escono dall’indice; potrà essere incluso di nuovo da Impostazioni › Sorgenti.',
	'explore.excluded': 'Esclusa: {path}',
	'reason.outside_cleaned': 'fuori dalla cartella che si sta ripulendo',
	'triage.photos': 'Foto',
	'triage.pictures': {
		one: '{n} foto simile',
		many: '{n} di foto simili',
		other: '{n} foto simili'
	},
	'triage.photos_hint':
		'Simili, non identiche: guardale prima di accettare. ← → o un numero cambia la foto conservata.',
	'triage.resolution': 'Risoluzione',
	'triage.size': 'Dimensione',
	'triage.no_photos': 'Nessuna foto simile da rivedere. Le loro impronte si calcolano in',
	'reason.best_picture': 'la foto migliore (risoluzione più alta, poi file più grande)',
	'triage.zoom': 'Confronta i dettagli',
	'triage.preview': 'Mostra il file',
	'triage.preview_hide': 'Nascondi il file',
	'triage.zoom_hint':
		'Punta un dettaglio: tutte le foto vengono ingrandite nello stesso punto. Un numero conserva quella foto; Spazio o Esc chiude.',
	'triage.zoom_close': 'Chiudi',
	'sources.intro':
		'Ciò che Gemello indicizza, macchina per macchina: i dischi già noti, le cartelle seguite su questo computer e ciò che resta escluso.',
	'sources.indexed': 'Dischi indicizzati',
	'sources.indexed_intro':
		'Tutti i dischi che Gemello conosce, su questo computer e sulle altre macchine (agent). Un disco offline mantiene i suoi file nell’indice.',
	'sources.manage_node': 'Gestisci questa macchina',
	'sources.online': 'online',
	'sources.offline': 'offline',
	'sources.dup': '{size} in duplicati ({pct})',
	'sources.seen': 'visto l’ultima volta {when}',
	'sources.explore': 'Esplora',
	'sources.settings': 'Impostazioni di questo disco',
	'sources.none': 'Ancora nessun disco indicizzato: aggiungi un disco o una cartella qui sotto.',
	'sources.add': 'Aggiungi un disco o una cartella di questo computer',
	'local.ignored': {
		one: '{n} file escluso ({size})',
		many: '{n} di file esclusi ({size})',
		other: '{n} file esclusi ({size})'
	},
	'local.ignored_none': 'nessun file escluso',
	'local.ignored_detail':
		'troppo piccoli: {small} ({small_size}) · per nome: {named} ({named_size})',
	'local.ignored_total': 'In tutto:',
	'local.moved': 'Il file più piccolo e i nomi ignorati ora si impostano in',
	'sources.min': 'dimensione minima {size}',
	'compare.status.unverified': 'Stessa dimensione, contenuto non verificato',
	'compare.diff_only': 'Solo differenze',
	'compare.expand_all': 'Espandi tutto',
	'compare.collapse_all': 'Comprimi tutto',
	'compare.differences': {
		one: '{n} differenza',
		many: '{n} di differenze',
		other: '{n} differenze'
	},
	'compare.next': 'Differenza successiva (N)',
	'compare.prev': 'Differenza precedente (P)',
	'compare.moved_to': 'Spostato o rinominato: a destra in {path}',
	'compare.moved_from': 'Spostato o rinominato: a sinistra in {path}',
	'compare.keep_left': 'Conserva quello a sinistra, metti quello a destra nel carrello',
	'compare.keep_right': 'Conserva quello a destra, metti quello a sinistra nel carrello',
	'compare.too_many':
		'Sono mostrate solo le prime {n} righe: comprimi delle cartelle o mostra solo le differenze.',
	'triage.compare': 'Confronta fianco a fianco',
	'sources.forget': 'Dimentica questo disco',
	'sources.forget_confirm':
		'Dimenticare {name}? I suoi {n} file escono dall’indice. Se lo ricolleghi, aggiungilo di nuovo per indicizzarlo.',
	'sources.forgetting': 'Rimozione in corso…',
	'search.unplugged': 'disco scollegato',
	'search.unplugged_seen': 'disco scollegato, visto l’ultima volta {when}',
	'explore.where': 'Dove sono i duplicati?',
	'compare.thumbs': 'Miniature',
	'compare.preview_hint':
		'Fai clic su un file per vedere entrambi i lati; ← → da un file all’altro, Esc per chiudere.',
	'compare.preview': 'Anteprima',
	'compare.prev_file': 'File precedente (←)',
	'compare.next_file': 'File successivo (→)',
	'compare.close': 'Chiudi (Esc)',
	'compare.absent': 'Assente su questo lato',
	'preview.none': 'Nessuna anteprima per questo tipo di file.',
	'preview.remote': 'Su un’altra macchina: solo le immagini hanno un’anteprima.',
	'preview.failed': 'Questo file non può essere mostrato qui.',
	'preview.truncated': 'Viene mostrato solo l’inizio del file.',
	'preview.open': 'Apri in una nuova scheda',
	'preview.unplayable':
		'Il browser non può riprodurre il formato di questo video: al suo posto, uno dei suoi fotogrammi.',
	'preview.binary': 'Non è testo: i suoi primi byte.',
	'preview.archive': '{n} file, {size} una volta estratti:',
	'preview.more': '… e altri {n}.',
	'elsewhere.title': 'Dove sono i duplicati di {name}?',
	'elsewhere.summary': {
		one: '<strong>{n}</strong> file di questa cartella ({size}) ha una copia.',
		many: '<strong>{n}</strong> di file di questa cartella ({size}) hanno una copia.',
		other: '<strong>{n}</strong> file di questa cartella ({size}) hanno una copia.'
	},
	'elsewhere.inside': 'Di cui {size} all’interno della cartella stessa.',
	'elsewhere.share': '{pct} di questa cartella',
	'elsewhere.found': {
		one: '{n} file · {size}',
		many: '{n} di file · {size}',
		other: '{n} file · {size}'
	},
	'elsewhere.compare': 'Confronta',
	'elsewhere.none': 'Nessuna copia fuori da questa cartella.',
	'elsewhere.more': {
		one: 'e {n} altra cartella',
		many: 'e {n} di altre cartelle',
		other: 'e altre {n} cartelle'
	},
	'elsewhere.hint':
		'Ogni copia conta per la cartella che si trova allo stesso livello di questa: un albero copiato appare come una sola cartella.',
	'nav.tags': 'Etichette',
	'tag.protected': 'Protetto',
	'tag.keep': 'Da tenere',
	'tag.protected_hint':
		'Mai perso: resta sempre almeno una copia. Su una cartella: nulla di ciò che contiene viene rimosso.',
	'tag.keep_hint': 'Voluto: non viene proposto tra i file grandi.',
	'tags.button': 'Etichette',
	'tags.new': 'Nuova etichetta',
	'tags.create': 'Crea',
	'tags.color': 'Colore',
	'tags.inherited': 'da una cartella superiore',
	'tags.unreadable': {
		one: 'Impossibile leggere {n} file (fuori portata): non etichettato.',
		many: 'Impossibile leggere {n} di file (fuori portata): non etichettati.',
		other: 'Impossibile leggere {n} file (fuori portata): non etichettati.'
	},
	'tags.manage': 'Gestisci etichette…',
	'tags.title': 'Etichette',
	'tags.intro':
		'L’etichetta di un file riguarda il suo contenuto: tutte le sue copie, su tutti i dischi, e quelle trovate in seguito. L’etichetta di una cartella vale per tutto ciò che contiene.',
	'tags.contents': { one: '{n} file', many: '{n} di file', other: '{n} file' },
	'tags.folders': { one: '{n} cartella', many: '{n} di cartelle', other: '{n} cartelle' },
	'tags.rename': 'Rinomina',
	'tags.recolor': 'Cambia colore',
	'tags.save': 'Salva',
	'tags.cancel': 'Annulla',
	'tags.delete': 'Elimina',
	'tags.delete_confirm':
		'Eliminare l’etichetta «{name}»? Viene tolta da tutti i file e le cartelle.',
	'tags.empty': 'Ancora nulla ha questa etichetta.',
	'tags.copies': { one: '{n} copia', many: '{n} di copie', other: '{n} copie' },
	'tags.gone': 'Nessuna copia più indicizzata',
	'tags.untag': 'Togli l’etichetta',
	'tags.more': {
		one: '… e {n} altro file.',
		many: '… e altri {n} di file.',
		other: '… e altri {n} file.'
	},
	'tags.where': 'Le etichette si assegnano da Revisione, Esplora (menu ⋯ di una cartella) e Cerca.',
	'explore.tags': 'Etichette…',
	'cart.kind.purge': 'Tutte le copie eliminate',
	'cart.check_purges': {
		one: '{n} file perde tutte le copie: nessuna viene tenuta',
		many: '{n} di file perdono tutte le copie: nessuna viene tenuta',
		other: '{n} file perdono tutte le copie: nessuna viene tenuta'
	},
	'cart.no_copy_kept': 'Nessuna copia viene tenuta: vanno tutte in quarantena.',
	'purge.button': 'Elimina tutte le copie',
	'purge.key': 'Canc',
	'purge.title': 'Eliminare tutte le copie di {name}?',
	'purge.intro': {
		one: 'Se ne va l’unica copia ({size}):',
		many: 'Se ne vanno tutte le {n} di copie, {size} in totale:',
		other: 'Se ne vanno tutte le {n} copie, {size} in totale:'
	},
	'purge.safety':
		'Vanno in quarantena quando il carrello viene eseguito e possono essere ripristinate finché non viene svuotata. Le copie nelle cartelle protette restano.',
	'purge.sure': 'Ho capito che non resterà alcuna copia di questo file.',
	'purge.sure_n': 'Ho capito che non resterà alcuna copia di questi file.',
	'purge.title_n': {
		one: 'Eliminare tutte le copie di {n} file?',
		many: 'Eliminare tutte le copie di {n} di file?',
		other: 'Eliminare tutte le copie di {n} file?'
	},
	'purge.confirm': {
		one: 'Elimina la copia',
		many: 'Elimina le {n} di copie',
		other: 'Elimina le {n} copie'
	},
	'purge.cancel': 'Annulla',
	'purge.added': {
		one: '{n} copia nel carrello ({size} da liberare).',
		many: '{n} di copie nel carrello ({size} da liberare).',
		other: '{n} copie nel carrello ({size} da liberare).'
	},
	'purge.some_stay': {
		one: '{n} copia resta (protetta, fuori portata o già nel carrello).',
		many: '{n} di copie restano (protette, fuori portata o già nel carrello).',
		other: '{n} copie restano (protette, fuori portata o già nel carrello).'
	},
	'purge.protected': 'Questo file è protetto: le sue copie non possono essere eliminate tutte.',
	'nav.deleted': 'Contenuti eliminati',
	'triage.deleted': 'Già eliminati',
	'deleted.title': 'Contenuti eliminati',
	'deleted.intro':
		'Quando elimini tutte le copie di un file, Gemello ne ricorda l’impronta. Una copia trovata in seguito (un vecchio backup, un disco ricollegato) viene segnalata qui e in Revisione › Già eliminati.',
	'deleted.back': {
		one: '{n} copia ritrovata',
		many: '{n} di copie ritrovate',
		other: '{n} copie ritrovate'
	},
	'deleted.back_hint': 'Occupano {size}.',
	'deleted.review': 'Rivedile',
	'deleted.none_back': 'Nessuna copia di un contenuto eliminato è stata ritrovata.',
	'deleted.remembered': {
		one: '{n} contenuto ricordato',
		many: '{n} di contenuti ricordati',
		other: '{n} contenuti ricordati'
	},
	'deleted.empty':
		'Ancora nulla: un contenuto viene ricordato quando tutte le copie di un file vengono eliminate (Revisione › File › Elimina tutte le copie) e il carrello viene eseguito.',
	'deleted.name': 'Nome',
	'deleted.size': 'Dimensione',
	'deleted.date': 'Eliminato il',
	'deleted.copies': 'Copie attuali',
	'deleted.forget': 'Dimentica',
	'deleted.forgotten': 'Dimenticato: non verrà più segnalato.',
	'deleted.when': 'eliminato il {date}',
	'deleted.hint':
		'Avevi eliminato tutte le copie di questo contenuto. Queste copie sono comparse da allora: eliminale di nuovo o tienile questa volta.',
	'deleted.again': 'Elimina di nuovo',
	'deleted.keep': 'Tieni questa volta',
	'triage.big': 'File grandi',
	'big.keep': 'Tieni',
	'big.kind.all': 'Tutti i tipi',
	'big.kind.video': 'Video',
	'big.kind.archive': 'Archivi',
	'big.kind.image': 'Immagini disco',
	'big.kind.audio': 'Audio',
	'big.kind.other': 'Altri',
	'big.any_age': 'Qualsiasi data',
	'big.older': {
		one: 'Intatto da {n} anno',
		many: 'Intatto da {n} di anni',
		other: 'Intatto da {n} anni'
	},
	'big.kept': {
		one: 'Tenuto: etichettato «Da tenere», non verrà più proposto.',
		many: '{n} di file tenuti: etichettati «Da tenere», non verranno più proposti.',
		other: '{n} tenuti: etichettati «Da tenere», non verranno più proposti.'
	},
	'big.intro':
		'I file che occupano più spazio, duplicati o no, dal più grande. Spunta quelli che non ti servono più: nulla è spuntato in partenza.',
	'big.kind1.video': 'Video',
	'big.kind1.archive': 'Archivio',
	'big.kind1.image': 'Immagine disco',
	'big.kind1.audio': 'Audio',
	'big.kind1.other': 'File',
	'big.f.size': 'Dimensione',
	'big.f.kind': 'Tipo',
	'big.f.age': 'Data',
	'big.f.sort': 'Ordine',
	'big.sort.size': 'Prima i più grandi',
	'big.sort.oldest': 'Prima i più vecchi',
	'big.summary': {
		one: '{n} file · {size}',
		many: '{n} di file · {size} in totale',
		other: '{n} file · {size} in totale'
	},
	'big.hidden_system': {
		one: '{n} file dentro un’applicazione è nascosto (eliminarlo può danneggiarla)',
		many: '{n} di file dentro applicazioni sono nascosti (eliminarli può danneggiarle)',
		other: '{n} file dentro applicazioni sono nascosti (eliminarli può danneggiarle)'
	},
	'big.show': 'Mostra',
	'big.empty': 'Nessun file grande corrisponde a questi filtri.',
	'big.select_all': 'Spunta tutti i file mostrati',
	'big.col.file': 'File',
	'big.col.copies': 'Copie',
	'big.col.size': 'Spazio occupato',
	'big.col.modified': 'Modificato',
	'big.copies': { one: '{n} copia', many: '{n} di copie', other: '{n} copie' },
	'big.years': { one: '{n} anno fa', many: '{n} di anni fa', other: '{n} anni fa' },
	'big.app_warning': 'dentro un’applicazione: eliminarlo può danneggiarla',
	'big.in_cart': 'Nel carrello',
	'big.take_out': 'togli',
	'big.offline': 'disco non collegato',
	'big.more': { one: 'Mostra altri {n}', many: 'Mostra altri {n}', other: 'Mostra altri {n}' },
	'big.key_tick': 'spunta',
	'big.key_open': 'copie e anteprima',
	'big.selected': {
		one: '{n} file spuntato · {size}',
		many: '{n} di file spuntati · {size}',
		other: '{n} file spuntati · {size}'
	},
	'big.delete': 'Elimina tutte le copie…',
	'big.clear': 'Togli tutte le spunte',
	'big.added': {
		one: '{n} file nel carrello ({size} da liberare).',
		many: '{n} di file nel carrello ({size} da liberare).',
		other: '{n} file nel carrello ({size} da liberare).'
	},
	'big.refused': {
		one: 'Impossibile aggiungere {n} file (protetto, fuori portata o già nel carrello).',
		many: 'Impossibile aggiungere {n} di file (protetti, fuori portata o già nel carrello).',
		other: 'Impossibile aggiungere {n} file (protetti, fuori portata o già nel carrello).'
	}
};
export default messages;
