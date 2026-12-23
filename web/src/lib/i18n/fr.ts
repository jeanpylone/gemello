// French translation.
import type { Messages } from '../i18n.svelte.ts';

const messages: Messages = {
	'nav.overview': 'Vue d’ensemble',
	'nav.map': 'Carte des doublons',
	'nav.twins': 'Dossiers jumeaux',
	'nav.dupes': 'Fichiers en double',
	'nav.similar': 'Photos similaires',
	'nav.plans': 'Plans',
	'nav.nodes': 'Nœuds',
	'nav.system': 'Système',
	'nav.update_available': 'Mise à jour disponible',
	'search.placeholder': 'Rechercher des fichiers et dossiers…',
	'search.label': 'Rechercher',
	'lang.label': 'Langue',
	'login.intro':
		'Ce hub est accessible depuis le réseau : saisissez sa clé d’accès. Elle est affichée au démarrage du hub (sur un QNAP : <em>QTS › Journaux système</em>).',
	'login.key': 'Clé d’accès',
	'login.open': 'Ouvrir',
	'login.qts': 'Se connecter à QTS',
	'login.qts_intro':
		'Connecté à QTS en tant qu’administrateur de ce NAS ? Gemello s’ouvre sans la clé : connectez-vous à QTS, puis revenez ici.',
	'login.qts_retry': 'Je suis connecté',
	'login.or_key': 'Ou saisissez la clé d’accès :',
	'common.never': 'jamais',
	'common.loading': 'Chargement…',
	'common.cancel': 'Annuler',
	'common.close': 'Fermer',
	'common.save': 'Enregistrer',
	'common.retry': 'Réessayer',
	'common.files': { one: '{n} fichier', many: '{n} fichiers', other: '{n} fichiers' },
	'common.folders': { one: '{n} dossier', many: '{n} dossiers', other: '{n} dossiers' },

	'overview.title': 'Vue d’ensemble',
	'overview.last_analysis': 'Dernière analyse {when}',
	'overview.unreachable': 'Hub injoignable : {error}',
	'overview.empty_title': 'Rien n’est encore indexé',
	'overview.empty_body':
		'Choisissez les dossiers à analyser : Gemello les parcourt, puis les tient à jour tout seul.',
	'overview.indexed': 'Indexé',
	'overview.indexed_hint': {
		one: '{files} fichiers sur {n} volume',
		many: '{files} fichiers sur {n} volumes',
		other: '{files} fichiers sur {n} volumes'
	},
	'overview.tile_twins': 'Dossiers jumeaux',
	'overview.twins_hint': {
		one: '{n} groupe de dossiers ≥ 1 MiB',
		many: '{n} groupes de dossiers ≥ 1 MiB',
		other: '{n} groupes de dossiers ≥ 1 MiB'
	},
	'overview.tile_dupes': 'Fichiers en double',
	'overview.dupes_hint': {
		one: '{n} groupe · {pct} de l’indexé',
		many: '{n} groupes · {pct} de l’indexé',
		other: '{n} groupes · {pct} de l’indexé'
	},
	'overview.cta_title': 'Prêt à libérer de l’espace ?',
	'overview.cta_text':
		'Créez un plan à partir des dossiers jumeaux, des dossiers inclus et des fichiers en double de plus de 1 MiB. Vous vérifiez chaque groupe ; rien ne bouge tant que vous ne l’appliquez pas, et tout peut être annulé.',
	'overview.building': 'Création…',
	'overview.clean_up': 'Faire le ménage',
	'overview.included_link': 'Dossiers inclus dans d’autres →',
	'overview.empty_link': {
		one: '{n} dossier vide →',
		many: '{n} dossiers vides →',
		other: '{n} dossiers vides →'
	},
	'overview.volumes': 'Volumes',
	'overview.col_volume': 'Volume',
	'overview.col_status': 'État',
	'overview.col_files': 'Fichiers',
	'overview.col_size': 'Taille',
	'overview.col_identity': 'Identité',
	'overview.removable': 'amovible',
	'overview.on_node': 'sur {node}',
	'overview.online': 'en ligne',
	'overview.largest_twins': 'Plus grands dossiers jumeaux',
	'overview.largest_dupes': 'Plus gros fichiers en double',
	'overview.see_all': 'Tout voir →',
	'overview.no_twins': 'Aucun dossier jumeau.',
	'overview.no_dupes': 'Aucun fichier en double.',

	'map.title': 'Carte des doublons',
	'map.intro':
		'La surface représente la taille, la couleur la part du contenu qui existe aussi ailleurs. Cliquez sur un dossier pour zoomer.',
	'map.volume': 'Volume',
	'map.not_found': 'Dossier introuvable — lancez `gemello analyze`.',
	'map.path': 'Chemin',
	'map.dup_stats': '{size} dans des fichiers en double ({pct})',
	'map.tile_label': '{name}, {size}, {pct} en double',
	'map.no_files': 'Ce dossier ne contient aucun fichier.',
	'map.legend_max': '{pct} en double',
	'map.tip_dup': '{size} en double ({pct})',

	'twins.title': 'Dossiers jumeaux',
	'twins.intro':
		'Des dossiers qui contiennent les mêmes fichiers. Les copies <em>identiques</em> ont aussi les mêmes noms et la même organisation ; <em>même contenu</em> signifie que les fichiers ont été renommés ou réorganisés (les lettres indiquent chaque organisation). Les dossiers <em>inclus</em> sont entièrement contenus dans un dossier plus grand.',
	'twins.tab_twins': 'Jumeaux',
	'twins.tab_included': 'Inclus',
	'twins.note':
		'Les groupes peuvent se chevaucher (un dossier et son sous-dossier peuvent figurer dans des groupes différents) : les plans calculent le gain exact.',
	'twins.included_note':
		'Un dossier dispersé peut contenir des sous-dossiers entièrement présents ailleurs : les deux sont listés.',

	'dupes.title': 'Fichiers en double',
	'dupes.intro':
		'Fichiers au contenu identique (BLAKE3), où qu’ils se trouvent. Les liens physiques ne comptent qu’une fois.',

	'groups.count_folders': {
		one: '<strong>{n}</strong> groupe de dossiers',
		many: '<strong>{n}</strong> groupes de dossiers',
		other: '<strong>{n}</strong> groupes de dossiers'
	},
	'groups.count_included': {
		one: '<strong>{n}</strong> groupe de dossiers inclus',
		many: '<strong>{n}</strong> groupes de dossiers inclus',
		other: '<strong>{n}</strong> groupes de dossiers inclus'
	},
	'groups.count_files': {
		one: '<strong>{n}</strong> groupe de fichiers',
		many: '<strong>{n}</strong> groupes de fichiers',
		other: '<strong>{n}</strong> groupes de fichiers'
	},
	'groups.reclaimable': '<strong>{size}</strong> récupérables',
	'groups.size': 'Taille',
	'groups.any_size': 'toutes tailles',
	'groups.at_least': '≥ {size}',
	'groups.nothing': 'Aucun résultat.',
	'groups.hidden': {
		one: '{n} groupe plus petit est masqué par le filtre de taille.',
		many: '{n} groupes plus petits sont masqués par le filtre de taille.',
		other: '{n} groupes plus petits sont masqués par le filtre de taille.'
	},
	'groups.show_all': 'Afficher toutes les tailles',
	'groups.show_more': {
		one: 'Afficher {n} de plus',
		many: 'Afficher {n} de plus',
		other: 'Afficher {n} de plus'
	},

	'card.reclaimable': '{size} récupérables',
	'card.identical': 'Copies identiques',
	'card.same_content': {
		one: 'Même contenu · {n} organisation',
		many: 'Même contenu · {n} organisations',
		other: 'Même contenu · {n} organisations'
	},
	'card.remote': 'distant',
	'card.offline': 'hors ligne',
	'card.compare': 'Comparer côte à côte →',
	'card.copies': { one: '{n} copie', many: '{n} copies', other: '{n} copies' },
	'card.hardlink': 'lien physique',
	'card.hardlink_title': 'Partage ses données avec une autre copie',
	'card.contained': 'Contenu dans un autre dossier',
	'card.scattered': 'Copié ailleurs, de façon dispersée',
	'card.folder': 'dossier',
	'card.inside': '⊂ dans',
	'card.share_of_it': '{pct} de celui-ci',
	'card.scattered_note':
		'Chaque fichier de ce dossier existe déjà ailleurs, mais pas regroupé dans un seul dossier.',

	'plans.title': 'Plans',
	'plans.intro':
		'Un plan choisit une copie à conserver dans chaque groupe et décide quoi faire des autres. Rien ne se passe tant que vous ne l’appliquez pas, et une mise en quarantaine peut être annulée jusqu’à sa purge.',
	'plans.new': 'Nouveau plan',
	'plans.action': 'Action',
	'plans.action.quarantine': 'Quarantaine',
	'plans.action.quarantine_desc':
		'Déplacer les copies dans <code class="mono">.gemello-quarantine</code> sur le même volume. Réversible ; l’espace est libéré lors de la purge.',
	'plans.action.hardlink': 'Liens physiques',
	'plans.action.hardlink_desc':
		'Remplacer les fichiers en double par des liens vers la copie conservée (même volume uniquement). Libère l’espace immédiatement ; tous les chemins restent valides.',
	'plans.include': 'Inclure',
	'plans.include.twins': 'Dossiers jumeaux',
	'plans.include.included': 'Dossiers contenus dans un plus grand (même seuil de taille)',
	'plans.include.dupes': 'Fichiers en double',
	'plans.include.hint':
		'Les dossiers jumeaux sont traités en premier ; leurs fichiers ne sont pas comptés deux fois.',
	'plans.size.any': 'toutes tailles',
	'plans.size.min': '≥ {size}',
	'plans.keep': 'Quelle copie conserver',
	'plans.prefer': 'Préférer les copies sous (un chemin par ligne, par ordre de priorité)',
	'plans.avoid': 'Retirer d’abord les copies sous',
	'plans.tie': 'Sinon, conserver',
	'plans.tie.oldest': 'la copie la plus ancienne',
	'plans.tie.newest': 'la copie la plus récente',
	'plans.tie.shortest': 'le chemin le plus court',
	'plans.avoid_copy_names':
		'Éviter de conserver les noms comme « photo (1).jpg » ou « Copie de … »',
	'plans.building': 'Création…',
	'plans.build': 'Créer le plan',
	'plans.build.hint': 'Vous vérifierez chaque groupe avant toute modification.',
	'plans.yours': 'Vos plans',
	'plans.col.plan': 'Plan',
	'plans.col.created': 'Créé',
	'plans.col.action': 'Action',
	'plans.col.status': 'État',
	'plans.col.groups': 'Groupes',
	'plans.col.items': 'Éléments',
	'plans.col.space': 'Espace',
	'plans.empty': 'Aucun plan pour l’instant.',
	'plans.status.draft': 'brouillon',
	'plans.status.executing': 'en cours…',
	'plans.status.done': 'appliqué',
	'plans.status.partial': 'appliqué en partie',
	'plans.status.undoing': 'annulation…',
	'plans.status.undone': 'annulé',
	'plans.status.undo-partial': 'annulé en partie',
	'plans.status.purged': 'purgé',

	'plan.title': 'Plan {id}',
	'plan.back': '← Plans',
	'plan.sub': '{action} · créé {ago} · <strong>{status}</strong>',
	'plan.to_reclaim': 'à récupérer',
	'plan.items_in_groups': {
		one: 'éléments dans {n} groupe',
		many: 'éléments dans {n} groupes',
		other: 'éléments dans {n} groupes'
	},
	'plan.readonly':
		'Hub en lecture seule : vérifiez le plan ici, puis lancez <code class="mono">gemello plan apply {id}</code>, ou redémarrez le hub avec <code class="mono">--allow-actions</code> pour l’appliquer depuis cette page.',
	'plan.confirm': 'Confirmer',
	'plan.retry': 'Réessayer les éléments restants',
	'plan.apply.quarantine': {
		one: 'Appliquer : mettre {n} élément en quarantaine',
		many: 'Appliquer : mettre {n} éléments en quarantaine',
		other: 'Appliquer : mettre {n} éléments en quarantaine'
	},
	'plan.apply.hardlink': {
		one: 'Appliquer : remplacer {n} élément par un lien physique',
		many: 'Appliquer : remplacer {n} éléments par des liens physiques',
		other: 'Appliquer : remplacer {n} éléments par des liens physiques'
	},
	'plan.undo': 'Annuler',
	'plan.purge': 'Purger la quarantaine ({size})',
	'plan.delete': 'Supprimer le plan',
	'plan.report': '{kind} : {done} effectués, {skipped} ignorés, {failed} en échec — {size}',
	'plan.kind.twin': 'Dossiers jumeaux',
	'plan.kind.included': 'Dossier inclus',
	'plan.kind.dupe': 'Fichier en double',
	'plan.include': 'inclure',
	'plan.keep_this': 'Conserver cette copie',
	'plan.nothing': 'Ce plan n’a rien à faire.',
	'plan.more': 'Afficher plus de groupes',
	'plan.status.draft': 'Brouillon — vérifiez, puis appliquez',
	'plan.status.executing': 'Application…',
	'plan.status.done': 'Appliqué',
	'plan.status.partial': 'Appliqué en partie',
	'plan.status.undoing': 'Annulation…',
	'plan.status.undone': 'Annulé',
	'plan.status.undo-partial': 'Annulé en partie',
	'plan.status.purged': 'Purgé — définitif',
	'plan.op.keep': 'conserver',
	'plan.op.quarantine': 'quarantaine',
	'plan.op.hardlink': 'lien physique',
	'plan.item.planned': 'prévu',
	'plan.item.done': 'effectué',
	'plan.item.skipped': 'ignoré',
	'plan.item.failed': 'en échec',
	'plan.item.undone': 'annulé',
	'plan.item.purged': 'purgé',
	'plan.job.execute': 'Application',
	'plan.job.undo': 'Annulation',
	'plan.job.purge': 'Purge',
	'plan.confirm.execute': 'Appliquer le plan ?',
	'plan.confirm.undo': 'Restaurer tous les éléments ?',
	'plan.confirm.purge': 'Supprimer définitivement la quarantaine ? C’est irréversible.',

	'similar.title': 'Photos similaires',
	'similar.intro':
		'La même image redimensionnée, recompressée, pivotée ou légèrement retouchée : Gemello compare l’apparence des photos, pas leurs octets. Les copies exactes sont listées dans les fichiers en double.',
	'similar.analyse': 'Analyser les photos',
	'similar.analyse_new': 'Analyser les nouvelles photos',
	'similar.running': 'Analyse des photos… {done} / {total}',
	'similar.stats': {
		one: '<strong>{n}</strong> photo analysée',
		many: '<strong>{n}</strong> photos analysées',
		other: '<strong>{n}</strong> photos analysées'
	},
	'similar.undecodable': { one: '{n} illisible', many: '{n} illisibles', other: '{n} illisibles' },
	'similar.tolerance': 'Tolérance',
	'similar.strict': 'Stricte',
	'similar.loose': 'Large',
	'similar.groups': {
		one: '<strong>{n}</strong> groupe de photos similaires',
		many: '<strong>{n}</strong> groupes de photos similaires',
		other: '<strong>{n}</strong> groupes de photos similaires'
	},
	'similar.reclaimable': '{size} récupérables en ne conservant que la meilleure version de chacune',
	'similar.best': 'Meilleure qualité',
	'similar.best_title': 'Résolution la plus élevée, puis fichier le plus volumineux',
	'similar.difference': 'Δ {n}',
	'similar.difference_title':
		'Différence visuelle avec la meilleure version (0 = visuellement identique)',
	'similar.copies': {
		one: '+{n} copie exacte',
		many: '+{n} copies exactes',
		other: '+{n} copies exactes'
	},
	'similar.open': 'Ouvrir l’image entière',
	'similar.none': 'Aucune photo similaire trouvée avec cette tolérance.',
	'similar.never':
		'Les photos n’ont pas encore été analysées. L’analyse lit chaque image une fois (JPEG, PNG, WebP, GIF, BMP, TIFF) ; les analyses suivantes ne traitent que les images nouvelles ou modifiées.',
	'similar.remote_note': 'Les photos des autres nœuds ne sont pas encore analysées.',

	'nodes.title': 'Nœuds',
	'nodes.intro':
		'D’autres machines (un NAS, un autre ordinateur) exécutent <code class="mono">{cmd}</code> : elles indexent leurs propres disques et n’envoient ici que des métadonnées et des empreintes, jamais le contenu des fichiers.',
	'nodes.add': 'Ajouter un nœud',
	'nodes.found': 'Trouvés sur votre réseau',
	'nodes.found_intro':
		'Ces agents s’annoncent sur le réseau local. Saisissez le code d’association affiché par l’agent (sur un QNAP : <em>QTS › Journaux système</em>) pour l’associer.',
	'nodes.code': 'Code d’association',
	'nodes.code_placeholder': 'ABCD-EFGH-IJKL-MNOP',
	'nodes.step_run':
		'Sur l’autre machine, lancez <code class="mono">{cmd}</code> (ou l’image Docker <em>agent</em> sur un NAS).',
	'nodes.step_paste':
		'Copiez la ligne <code class="mono">{prefix}</code> qu’elle affiche et collez-la ici.',
	'nodes.pair': 'Associer',
	'nodes.pairing': 'Association…',
	'nodes.encrypted':
		'La connexion est chiffrée et les deux machines sont authentifiées par leur identifiant d’appareil.',
	'nodes.hub': 'Ce hub',
	'nodes.device_id': 'Identifiant d’appareil',
	'nodes.hub_hint':
		'Les agents ne répondent qu’aux hubs associés avec leur jeton. Les nœuds sont synchronisés toutes les 15 minutes.',
	'nodes.paired': 'Associé à {name}. Son index est en cours de synchronisation.',
	'nodes.confirm_remove':
		'Oublier {name} et tout ce qui en a été indexé ? Ses fichiers ne sont pas modifiés.',
	'nodes.sync': 'Synchroniser',
	'nodes.rescan': 'Réanalyser',
	'nodes.remove': 'Retirer',
	'nodes.volumes': {
		one: '<strong>{n}</strong> volume',
		many: '<strong>{n}</strong> volumes',
		other: '<strong>{n}</strong> volumes'
	},
	'nodes.files': {
		one: '<strong>{n}</strong> fichier',
		many: '<strong>{n}</strong> fichiers',
		other: '<strong>{n}</strong> fichiers'
	},
	'nodes.state.syncing': 'synchronisation',
	'nodes.state.scanning': 'analyse',
	'nodes.last_sync': 'dernière synchro {ago}',
	'nodes.none': 'Aucun nœud pour l’instant.',

	'system.title': 'Système',
	'system.intro': 'État du service Gemello et de ses mises à jour.',
	'system.not_supervised': 'Non supervisé',
	'system.not_supervised_text':
		'Ce hub (v{version}) tourne sans <code class="mono">{cmd}</code> : pas de redémarrage automatique, de surveillance ni de mises à jour.',
	'system.start_with':
		'Démarrez-le avec <code class="mono">{daemon}</code> au lieu de <code class="mono">{serve}</code>.',
	'system.service': 'Service',
	'system.state.starting': 'Démarrage',
	'system.state.running': 'En marche',
	'system.state.probation': 'Test de la nouvelle version',
	'system.state.restarting': 'Redémarrage',
	'system.state.degraded': 'Dégradé',
	'system.state.updating': 'Mise à jour',
	'system.state.stopping': 'Arrêt',
	'system.worker': 'v{version} · actif depuis {uptime} · pid {pid}',
	'system.worker_down': 'processus arrêté',
	'system.worker_down_exit': 'processus arrêté — {exit}',
	'system.health': 'Santé',
	'system.healthy': 'En bonne santé',
	'system.not_responding': 'Ne répond pas',
	'system.last_health': 'dernière vérification {ago}',
	'system.no_answer': 'pas encore de réponse',
	'system.restarts': {
		one: '{n} redémarrage',
		many: '{n} redémarrages',
		other: '{n} redémarrages'
	},
	'system.ram': '{size} de RAM',
	'system.index': 'Index',
	'system.free': '{size} libres',
	'system.integrity.ok': 'intégrité ok {ago}',
	'system.integrity.failed': 'intégrité : {message}',
	'system.integrity.none': 'intégrité pas encore vérifiée',
	'system.updates': 'Mises à jour',
	'system.disabled': 'Désactivées (<code class="mono">{flag}</code>).',
	'system.available': 'La <strong>version {version}</strong> est disponible {details}.',
	'system.released': '(publiée {ago}, {source})',
	'system.schema_change':
		'Elle change le format de l’index : l’index est sauvegardé d’abord, puis restauré si la nouvelle version échoue.',
	'system.up_to_date': 'À jour (v{version}).',
	'system.last_check': 'Dernière vérification {ago}.',
	'system.mode':
		'Mode : <strong>{mode}</strong>. Les versions sont vérifiées (signature Ed25519, SHA-256), testées pendant 60 s et annulées automatiquement en cas de problème.',
	'system.policy.auto': 'automatique',
	'system.policy.notify': 'demander avant d’installer',
	'system.policy.off': 'désactivé',
	'system.no_source': 'Aucune source de mise à jour configurée (<code class="mono">{flag}</code>).',
	'system.install': 'Installer la version {version}',
	'system.installing': 'Installation…',
	'system.check_now': 'Vérifier maintenant',
	'system.checking': 'Vérification…',
	'system.versions': 'Versions',
	'system.current': 'actuelle',
	'system.previous': 'précédente',
	'system.bootstrap': 'initiale',
	'system.blocked': 'en échec, bloquée',
	'system.restart': 'Redémarrer le service',
	'system.rollback': 'Revenir à la version {version}',
	'system.events': 'Événements',

	'compare.head_title': 'Comparer',
	'compare.title': 'Comparer des dossiers',
	'compare.intro':
		'Les fichiers sont associés par contenu : un fichier renommé ou déplacé compte comme présent des deux côtés.',
	'compare.left': 'Gauche',
	'compare.right': 'Droite',
	'compare.swap': 'Inverser',
	'compare.coverage': '<strong>{pct}</strong> du dossier de gauche existe déjà à droite',
	'compare.coverage_label': 'Couverture du dossier de gauche par celui de droite',
	'compare.filter.diff': 'Différences',
	'compare.filter.same': 'Identiques',
	'compare.filter.moved': 'Déplacés / renommés',
	'compare.filter.changed': 'Modifiés',
	'compare.filter.only_a': 'Seulement à gauche',
	'compare.filter.only_b': 'Seulement à droite',
	'compare.filter.all': 'Tous',
	'compare.status.same': 'Identique',
	'compare.status.moved': 'Déplacé ou renommé',
	'compare.status.changed': 'Modifié',
	'compare.status.only_a': 'Seulement à gauche',
	'compare.status.only_b': 'Seulement à droite',
	'compare.nothing': 'Rien dans cette catégorie.',
	'compare.truncated': 'Seules les premières lignes sont affichées.',
	'compare.comparing': 'Comparaison…',

	'search.title': 'Recherche',
	'search.intro': 'Noms contenant « {q} », sur tous les volumes et nœuds indexés.',
	'search.remote': 'distant',
	'search.copies': { one: '{n} copie', many: '{n} copies', other: '{n} copies' },
	'search.none': 'Aucun résultat.',
	'search.limit': {
		one: 'Premier résultat.',
		many: '{n} premiers résultats.',
		other: '{n} premiers résultats.'
	},
	'search.searching': 'Recherche…',

	'empty.title': 'Dossiers vides',
	'empty.intro':
		'Des dossiers sans aucun fichier en dessous, souvent laissés par d’anciennes réorganisations. Seul le plus haut de chaque branche est listé.',
	'empty.total': {
		one: '<strong>{n}</strong> dossier vide',
		many: '<strong>{n}</strong> dossiers vides',
		other: '<strong>{n}</strong> dossiers vides'
	},
	'empty.none': 'Aucun dossier vide.',

	'nav.folders': 'Dossiers',
	'folders.title': 'Dossiers',
	'folders.intro':
		'Gemello tient ces dossiers à jour tout seul : les modifications sont indexées au fil de l’eau, et les doublons sont réanalysés peu après.',
	'folders.add': 'Ajouter un dossier',
	'folders.adding': 'Ajout…',
	'folders.no_subfolders': 'Aucun sous-dossier',
	'folders.none':
		'Aucun dossier pour l’instant. Ajoutez-en un pour commencer à chercher les doublons.',
	'folders.rescan_all': 'Tout réanalyser',
	'folders.rescan_started': 'Tous les dossiers sont en cours de réanalyse.',
	'folders.remove': 'Retirer',
	'folders.remove_confirm': 'Ne plus tenir {path} à jour ?',
	'folders.forget_confirm':
		'Retirer aussi ses fichiers de l’index ? OK les retire ; Annuler les conserve tels qu’ils sont.',
	'folders.badge.pending': 'En attente',
	'folders.badge.scanning': 'Analyse',
	'folders.badge.watching': 'En direct',
	'folders.badge.polling': 'Périodique',
	'folders.badge.offline': 'Hors ligne',
	'folders.mode.pending': 'En attente de sa première analyse.',
	'folders.mode.watching': 'Surveillé : les modifications sont indexées au fil de l’eau.',
	'folders.mode.polling': 'Réanalysé périodiquement : {reason}.',
	'folders.mode.offline':
		'Injoignable (disque débranché ou partage démonté) : il sera réanalysé dès son retour.',
	'folders.reason.disabled': 'la surveillance est désactivée',
	'folders.reason.network_fs':
		'partage réseau, les modifications faites ailleurs ne sont pas signalées',
	'folders.reason.too_many_dirs': 'trop de sous-dossiers à surveiller',
	'folders.reason.watch_limit':
		'la limite de surveillance du système est atteinte (fs.inotify.max_user_watches)',
	'folders.reason.watch_failed': 'la surveillance n’est pas disponible ici',
	'folders.scanning': '{files} fichiers, {size} pour l’instant',
	'folders.pending': {
		one: '{n} dossier modifié bientôt indexé',
		many: '{n} dossiers modifiés bientôt indexés',
		other: '{n} dossiers modifiés bientôt indexés'
	},
	'folders.last_scan': 'Dernière analyse {when}',
	'folders.next_scan': 'prochaine {when}',
	'folders.analysing': 'Recherche des doublons…',
	'folders.last_analysis': 'Doublons recherchés {when}',
	'folders.err.not_a_folder': 'Ce n’est pas un dossier.',
	'folders.err.inside': 'Déjà tenu à jour via {path}.',
	'folders.err.unreachable': 'Ce dossier est inaccessible.',
	'folders.busy': 'Ce dossier est en cours d’analyse : réessayez une fois l’analyse terminée.',
	'overview.empty_cta': 'Ajouter un dossier',
	'folders.disks': 'Disques',
	'folders.disks_intro':
		'Analysez un disque entier, ou ouvrez-le pour cocher les dossiers à analyser. Chaque disque est indépendant : analyser / n’inclut pas les disques montés à l’intérieur.',
	'folders.disk.system': 'Disque système',
	'folders.disk.whole': 'Analysé',
	'folders.disk.partial': 'Analysé en partie',
	'folders.disk.none': 'Non analysé',
	'folders.disk.space': '{used} utilisés sur {total}',
	'folders.disk.add_whole': 'Analyser tout le disque',
	'folders.disk.choose': 'Choisir des dossiers…',
	'folders.disk.hide_tree': 'Masquer les dossiers',
	'folders.tree.open': 'Afficher les sous-dossiers',
	'folders.tree.close': 'Masquer les sous-dossiers',
	'folders.tree.mount': 'autre disque',
	'folders.tree.mount_title': 'Un autre disque est monté ici : il est analysé séparément.',
	'folders.tree.followed': 'suivi',
	'folders.tree.unreadable': 'Illisible',
	'folders.other': 'Autre emplacement (chemin)…',
	'folders.followed': 'Dossiers suivis',
	'folders.activity.scanning': 'Analyse de {path} : {files} fichiers, {size}',
	'folders.activity.watching': 'Mise en place de la surveillance de {path} : {n} dossiers',
	'folders.activity.hashing':
		'Calcul des empreintes des doublons possibles : {done} fichiers sur {total}, {size} sur {size_total}',
	'folders.activity.analysing': 'Recherche des doublons et des dossiers jumeaux…',
	'folders.dirs': { one: '{n} dossier', many: '{n} dossiers', other: '{n} dossiers' },
	'folders.watched': { one: '{n} surveillé', many: '{n} surveillés', other: '{n} surveillés' },
	'folders.budget': 'limite de surveillance {n}'
};
export default messages;
