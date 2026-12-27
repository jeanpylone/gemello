// French translation.
import type { Messages } from '../i18n.svelte.ts';

const messages: Messages = {
	'nav.overview': 'Vue d’ensemble',
	'nav.tree': 'Arborescence',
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
	'reveal.show': 'Afficher dans le gestionnaire de fichiers',
	'reveal.copy': 'Copier le chemin',
	'reveal.copied': 'Chemin copié : {path}',
	'reveal.copy_failed': 'Le chemin n’a pas pu être copié',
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

	'tree.title': 'Arborescence',
	'tree.intro':
		'Tous les disques de toutes les machines dans une seule arborescence, avec la place occupée par les fichiers en double à chaque niveau.',
	'tree.order': 'Trier par',
	'tree.order.size': 'Taille',
	'tree.order.duplicated': 'Doublons',
	'tree.order.name': 'Nom',
	'tree.col.name': 'Nom',
	'tree.col.size': 'Taille',
	'tree.col.files': 'Fichiers',
	'tree.col.dup': 'En double',
	'tree.this_machine': '{name} (cette machine)',
	'tree.open': 'Ouvrir',
	'tree.close': 'Fermer',
	'tree.twin': 'jumeau',
	'tree.twin_title': 'Un autre dossier contient exactement les mêmes fichiers : les comparer',
	'tree.all_dup': 'tout en double',
	'tree.all_dup_title': 'Chaque fichier de ce dossier existe aussi ailleurs',
	'tree.map': 'Ouvrir dans la carte des doublons',
	'tree.bar_title': '{share} du dossier parent',
	'tree.more': {
		one: '{n} autre dossier',
		many: '{n} autres dossiers',
		other: '{n} autres dossiers'
	},
	'tree.own_files': {
		one: '{n} fichier directement ici',
		many: '{n} fichiers directement ici',
		other: '{n} fichiers directement ici'
	},
	'tree.empty': 'Dossier vide.',
	'tree.not_analysed': 'Pas encore analysé : les totaux apparaîtront après la prochaine analyse.',
	'tree.nothing': 'Rien n’est encore indexé.',
	'tree.choose_folders': 'Choisir les dossiers à analyser →',
	'tree.legend_size': 'part du dossier parent',
	'tree.legend_dup': 'part en fichiers en double',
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
	'nodes.state.updating': 'envoi de la mise à jour',
	'nodes.agent_version': 'Gemello {v}',
	'nodes.update': 'Mettre à jour l’agent',
	'nodes.update_sent':
		'Mise à jour {v} envoyée : l’agent redémarre avec elle, et revient à sa version précédente en cas d’échec.',
	'nodes.update_failed': 'Mise à jour non envoyée : {msg}',
	'nodes.update_by_hand':
		'Plus ancien que ce hub ({hub}) et trop ancien pour être mis à jour d’ici : mettez-le à jour à la main une fois.',
	'nodes.update_unsupervised':
		'Plus ancien que ce hub ({hub}). Il n’est pas lancé par gemello daemon : il se met à jour à la main.',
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
	'folders.tree.excluded': 'exclu',
	'folders.tree.exclude_title': 'Décocher pour retirer ce dossier de l’index',
	'folders.err.not_followed': 'Seul un dossier situé dans un dossier suivi peut être exclu.',
	'folders.exclude_confirm':
		'Exclure {path} ? Ses fichiers sortent de l’index (quelques minutes pour un gros dossier) et il n’est plus ni scanné ni surveillé. Vous pourrez le réinclure à tout moment.',
	'folders.included': '{path} est de nouveau suivi : analyse en cours.',
	'folders.exclusions': 'Exclusions',
	'folders.exclusions_intro':
		'Dossiers retirés des dossiers suivis : ni indexés, ni surveillés. Pour en exclure un, décochez-le dans l’arborescence de son disque ci-dessus, ou choisissez une suggestion.',
	'folders.no_exclusions': 'Aucune exclusion.',
	'folders.removing': 'retrait de l’index…',
	'folders.include': 'Réinclure',
	'folders.exclude': 'Exclure',
	'folders.suggestions': 'Suggestions',
	'folders.suggestions_intro':
		'Sauvegardes, caches, corbeilles et dépendances de développement trouvés dans vos dossiers. Ils contiennent surtout des copies voulues et gonflent les doublons.',
	'folders.kind.snapshots': 'instantanés de sauvegarde',
	'folders.kind.cache': 'cache',
	'folders.kind.trash': 'corbeille',
	'folders.kind.dev': 'dépendances de développement',
	'folders.sugg_dup': '{size} en double ({pct})',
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
	'folders.budget': 'limite de surveillance {n}',
	'nav.home': 'Accueil',
	'nav.explore': 'Explorer',
	'nav.settings': 'Réglages',
	'nav.advanced': 'Vues avancées',
	'nav.advanced_hint': 'Les pages précédentes, gardées jusqu’à la fin de la refonte.',
	'nav.sources': 'Sources',
	'nav.empty': 'Dossiers vides',
	'nav.search': 'Recherche',
	'palette.open': 'Rechercher ou aller à…',
	'palette.placeholder': 'Aller à une page, lancer une action, chercher un fichier ou un dossier…',
	'palette.pages': 'Pages',
	'palette.actions': 'Actions',
	'palette.files': 'Fichiers et dossiers',
	'palette.search_all': 'Chercher partout « {q} »',
	'palette.rescan': 'Réanalyser tous les dossiers suivis',
	'palette.rescan_done': 'Nouvelle analyse lancée',
	'palette.no_match': 'Aucun résultat.',
	'palette.hint': '↑↓ pour choisir · Entrée pour ouvrir · Échap pour fermer',
	'home.title': 'Accueil',
	'home.reclaimable': 'Récupérable sans perdre aucun fichier',
	'home.explain':
		'Place libérée en gardant un exemplaire de chaque fichier en double. Les liens physiques ne comptent qu’une fois : ils n’occupent pas de place en plus. Tous les exemplaires de ces fichiers, celui qu’on garde compris, occupent {dup}.',
	'home.groups': {
		one: '{n} fichier a des copies',
		many: '{n} fichiers ont des copies',
		other: '{n} fichiers ont des copies'
	},
	'home.indexed': {
		one: '{bytes} indexés sur {n} disque',
		many: '{bytes} indexés sur {n} disques',
		other: '{bytes} indexés sur {n} disques'
	},
	'home.analysed': 'analysé {when}',
	'home.never_analysed': 'pas encore analysé',
	'home.computing': 'Calcul de ce qui peut être récupéré…',
	'home.by_kind': 'Par type de fichier',
	'home.by_size': 'Par taille de fichier',
	'home.size_at_least': '{size} et plus',
	'home.size_below': 'moins de {size}',
	'home.files': { one: '{n} fichier', many: '{n} fichiers', other: '{n} fichiers' },
	'home.kind.photos': 'Photos',
	'home.kind.videos': 'Vidéos',
	'home.kind.music': 'Musique',
	'home.kind.documents': 'Documents',
	'home.kind.archives': 'Archives et images disque',
	'home.kind.other': 'Autres fichiers',
	'home.disks': 'Disques',
	'home.disk_dup': '{size} existent aussi ailleurs',
	'home.disk_used': '{used} sur {total}',
	'home.offline': 'hors ligne',
	'home.remote': 'sur {node}',
	'home.next': 'Par où commencer',
	'home.next_twins': 'Dossiers identiques',
	'home.next_twins_hint':
		'Des dossiers entiers présents à plusieurs endroits : les plus gros gains d’abord.',
	'home.next_dupes': 'Plus gros fichiers en double',
	'home.next_dupes_hint': 'Vidéos, archives et images disque, copie par copie.',
	'home.next_similar': 'Photos similaires',
	'home.next_similar_hint': 'Rafales et prises presque identiques, à trier à l’œil.',
	'home.next_clean': 'Faire le ménage',
	'home.next_clean_hint':
		'Un plan à partir de tous les dossiers et fichiers identiques de plus de 1 Mio, relu avant que rien ne bouge.',
	'home.soon':
		'Les recommandations classées par gain, le panier et la file de tri au clavier arrivent dans les prochaines versions.',
	'cart.title': 'Panier',
	'cart.intro':
		'Tout ce que vous avez décidé de retirer, depuis n’importe quelle page. Rien ne bouge avant l’exécution du panier ; ensuite, tout peut être remis en place depuis l’historique.',
	'cart.add': 'Ajouter au panier',
	'cart.in_cart': 'Dans le panier',
	'cart.added': 'Ajouté au panier : {size} à libérer',
	'cart.not_added': 'Pas ajouté : {reason}',
	'cart.empty': 'Le panier est vide',
	'cart.empty_hint':
		'Ajoutez des dossiers identiques ou des fichiers en double depuis leurs pages avec « Ajouter au panier ». Vous relisez tout ici avant que rien ne bouge.',
	'cart.groups': { one: '{n} groupe', many: '{n} groupes', other: '{n} groupes' },
	'cart.removals': {
		one: '{n} copie à retirer',
		many: '{n} copies à retirer',
		other: '{n} copies à retirer'
	},
	'cart.mode':
		'Les copies vont dans un dossier de quarantaine sur leur propre disque, gardé {days} jours : jusque-là, tout peut être remis en place.',
	'cart.mode_forever':
		'Les copies vont dans un dossier de quarantaine sur leur propre disque, gardé jusqu’à ce que vous le vidiez : jusque-là, tout peut être remis en place.',
	'cart.actions_off':
		'Les actions sont désactivées sur ce hub : démarrez-le avec --allow-actions (le service le fait).',
	'cart.execute': 'Mettre {size} en quarantaine',
	'cart.confirm': {
		one: 'Mettre {n} copie ({size}) en quarantaine, sur {disks} disque(s) ? Chacune est comparée octet par octet avec la copie gardée juste avant.',
		many: 'Mettre {n} copies ({size}) en quarantaine, sur {disks} disque(s) ? Chacune est comparée octet par octet avec la copie gardée juste avant.',
		other:
			'Mettre {n} copies ({size}) en quarantaine, sur {disks} disque(s) ? Chacune est comparée octet par octet avec la copie gardée juste avant.'
	},
	'cart.confirm_go': 'Oui, les déplacer',
	'cart.clear': 'Vider le panier',
	'cart.checks': 'Vérifications',
	'cart.check_keep': 'Chaque groupe garde une copie, jamais dans un dossier retiré',
	'cart.check_bytes':
		'Chaque copie est comparée octet par octet avec la copie gardée juste avant d’être déplacée',
	'cart.check_offline': {
		one: '{n} copie est sur un disque injoignable en ce moment : elle sera ignorée',
		many: '{n} copies sont sur des disques injoignables en ce moment : elles seront ignorées',
		other: '{n} copies sont sur des disques injoignables en ce moment : elles seront ignorées'
	},
	'cart.check_removable': {
		one: '{n} copie gardée est sur un disque amovible : elle risque de devenir la seule copie',
		many: '{n} copies gardées sont sur des disques amovibles : elles risquent de devenir les seules copies',
		other:
			'{n} copies gardées sont sur des disques amovibles : elles risquent de devenir les seules copies'
	},
	'cart.by_disk': 'Libéré sur chaque disque',
	'cart.contents': 'Contenu',
	'cart.kind.twin': 'Dossiers identiques',
	'cart.kind.included': 'Dossier contenu dans un autre',
	'cart.kind.dupe': 'Fichiers identiques',
	'cart.kept': 'Gardé',
	'cart.removed': 'Retiré',
	'cart.keep_this': 'Garder celle-ci',
	'cart.remove': 'Retirer du panier',
	'cart.more': {
		one: 'Afficher {n} groupe de plus',
		many: 'Afficher {n} groupes de plus',
		other: 'Afficher {n} groupes de plus'
	},
	'cart.history': 'Historique',
	'cart.no_history': 'Rien n’a encore été exécuté.',
	'cart.purged_on': 'quarantaine vidée le {date}',
	'cart.undo': 'Remettre en place',
	'cart.purge': 'Vider la quarantaine maintenant',
	'cart.undo_q': 'Remettre chaque copie à sa place ?',
	'cart.purge_q': 'Supprimer définitivement les copies en quarantaine ?',
	'cart.yes': 'Oui',
	'cart.keep_for': 'Garder les quarantaines',
	'cart.days_hint': 'jours (0 : jusqu’à ce qu’on les vide à la main)',
	'cart.saved': 'Enregistré',
	'cart.details': 'Détails',
	'cart.job.execute': 'Mise en quarantaine',
	'cart.job.undo': 'Remise en place',
	'cart.job.purge': 'Vidage de la quarantaine',
	'cart.job.result': 'Terminé : {done} déplacés, {skipped} ignorés, {failed} en échec.',
	'nav.rules': 'Règles',
	'role.sync': 'Synchro',
	'role.backup': 'Sauvegarde',
	'role.reference': 'Référence',
	'role.important': 'Important',
	'role.transit': 'Transit',
	'role.archive': 'Archive',
	'role.sync_hint':
		'Tenu identique à un autre dossier par un outil de synchro (Qsync, Syncthing, Nextcloud…). Ses doublons sont attendus ; Gemello prévient quand les deux côtés divergent.',
	'role.backup_hint':
		'Une copie d’un autre dossier. Jamais proposée au retrait ; Gemello prévient quand des fichiers de l’original y manquent.',
	'role.reference_hint':
		'La source de vérité : toujours gardée, jamais retirée. Les copies ailleurs partent en premier.',
	'role.important_hint':
		'Doit exister en deux endroits, dont un sur une autre machine. Gemello signale les fichiers en un seul exemplaire.',
	'role.transit_hint':
		'Téléchargements, Bureau, imports de cartes : les copies ici partent en premier. Gemello signale les fichiers laissés là plus de 30 jours.',
	'role.archive_hint':
		'Un disque ou un dossier d’archive : compte comme copie de sécurité, jamais retiré. Gemello prévient quand il détient la seule copie d’un fichier.',
	'role.peer_sync': 'Autre côté',
	'role.peer_backup': 'Original',
	'rules.title': 'Règles',
	'rules.intro':
		'Dites à Gemello à quoi servent vos dossiers. Les doublons voulus (synchros, sauvegardes) sortent du récupérable, et Gemello veille sur eux.',
	'rules.roles': 'Rôles des dossiers',
	'rules.none': 'Aucun dossier n’a encore de rôle.',
	'rules.add': 'Donner un rôle à un dossier',
	'rules.folder': 'Dossier',
	'rules.role': 'Rôle',
	'rules.pick': 'Tapez une partie du nom d’un dossier…',
	'rules.no_match': 'Aucun dossier ne correspond.',
	'rules.save': 'Enregistrer',
	'rules.remove': 'Retirer',
	'rules.need_peer': 'Choisissez l’autre dossier.',
	'rules.saved': 'Règle enregistrée',
	'rules.offline': 'hors ligne',
	'keep.title': 'Quelle copie garder',
	'keep.intro':
		'Dans chaque groupe, Gemello garde une copie et retire les autres. Les critères s’appliquent dans cet ordre ; le panier montre lequel a décidé.',
	'keep.order_reference':
		'Une copie dans un dossier de référence (et jamais une copie dans un dossier de transit)',
	'keep.prefer': 'Une copie sous ces dossiers, dans cet ordre',
	'keep.avoid': 'Pas une copie sous ces dossiers',
	'keep.copy_names': 'Pas une copie nommée comme une copie (« x (1).jpg », « Copie de x »)',
	'keep.tie': 'Ensuite',
	'keep.tie.oldest': 'la plus ancienne',
	'keep.tie.newest': 'la plus récente',
	'keep.tie.shortest': 'le chemin le plus court',
	'keep.paths_hint': 'Un chemin par ligne.',
	'keep.quarantine': 'Quarantaine',
	'reason.reference': 'dans un dossier de référence ou protégé',
	'reason.others_in_transit': 'les autres copies sont dans un dossier de transit',
	'reason.preferred': 'dans un dossier préféré',
	'reason.others_avoided': 'les autres copies sont dans des dossiers à éviter',
	'reason.in_kept_folder': 'dans un dossier déjà gardé',
	'reason.not_a_copy_name': 'les autres sont nommées comme des copies',
	'reason.oldest': 'la plus ancienne',
	'reason.newest': 'la plus récente',
	'reason.shortest': 'le chemin le plus court',
	'reason.first': 'première par ordre alphabétique',
	'reason.container': 'le dossier qui contient l’autre',
	'reason.chosen': 'choisie par vous',
	'reason.why': 'Gardée : {why}',
	'alert.title': 'À surveiller',
	'alert.sync_one_sided': {
		one: '{path} et {peer} ne sont plus synchronisés : {n} fichier d’un seul côté',
		many: '{path} et {peer} ne sont plus synchronisés : {n} fichiers d’un seul côté',
		other: '{path} et {peer} ne sont plus synchronisés : {n} fichiers d’un seul côté'
	},
	'alert.sync_diverged': {
		one: '{n} fichier diffère entre {path} et {peer}',
		many: '{n} fichiers diffèrent entre {path} et {peer}',
		other: '{n} fichiers diffèrent entre {path} et {peer}'
	},
	'alert.backup_missing': {
		one: '{n} fichier de {peer} manque dans sa sauvegarde {path}',
		many: '{n} fichiers de {peer} manquent dans leur sauvegarde {path}',
		other: '{n} fichiers de {peer} manquent dans leur sauvegarde {path}'
	},
	'alert.single_copy': {
		one: '{n} fichier important n’existe qu’en un exemplaire, dans {path}',
		many: '{n} fichiers importants n’existent qu’en un exemplaire, dans {path}',
		other: '{n} fichiers importants n’existent qu’en un exemplaire, dans {path}'
	},
	'alert.transit_old': {
		one: '{n} fichier attend dans {path} depuis plus de 30 jours, sans copie ailleurs',
		many: '{n} fichiers attendent dans {path} depuis plus de 30 jours, sans copie ailleurs',
		other: '{n} fichiers attendent dans {path} depuis plus de 30 jours, sans copie ailleurs'
	},
	'alert.archive_only_copy': {
		one: 'L’archive {path} détient la seule copie de {n} fichier',
		many: 'L’archive {path} détient la seule copie de {n} fichiers',
		other: 'L’archive {path} détient la seule copie de {n} fichiers'
	},
	'alert.this_machine_only': {
		one: '{n} autre n’a de copies que sur cette machine',
		many: '{n} autres n’ont de copies que sur cette machine',
		other: '{n} autres n’ont de copies que sur cette machine'
	},
	'alert.sides': 'seulement ici : {here} · seulement là-bas : {there}',
	'alert.last_backup': 'dernier changement dans la sauvegarde {when}',
	'alert.examples': 'Par exemple :',
	'suggest.title': 'Gemello a remarqué',
	'suggest.sync': '{path} semble être un dossier synchronisé par {tool}',
	'suggest.backup': '{path} semble être une sauvegarde',
	'suggest.transit': '{path} semble être un dossier de transit',
	'suggest.card_import': '{path} semble être une carte d’appareil photo',
	'suggest.twin': 'Même contenu que {peer}.',
	'suggest.declare': 'Déclarer « {role} »',
	'suggest.choose_peer': 'Choisir l’autre côté',
	'suggest.dismiss': 'Pas cette fois',
	'suggest.more': {
		one: 'Afficher {n} suggestion de plus',
		many: 'Afficher {n} suggestions de plus',
		other: 'Afficher {n} suggestions de plus'
	},
	'suggest.tool.syncthing': 'Syncthing',
	'suggest.tool.resilio': 'Resilio Sync',
	'suggest.tool.nextcloud': 'Nextcloud ou ownCloud',
	'suggest.tool.dropbox': 'Dropbox',
	'suggest.tool.qsync': 'QNAP Qsync',
	'rec.title': 'Recommandé',
	'rec.twins': {
		one: '{n} dossier identique sur {disks}',
		many: '{n} dossiers identiques sur {disks}',
		other: '{n} dossiers identiques sur {disks}'
	},
	'rec.twins_hint':
		'Chaque dossier existe en entier ailleurs : une copie est gardée, choisie par vos règles.',
	'rec.big_files': {
		one: '{n} fichier copié de 1 Gio ou plus',
		many: '{n} fichiers copiés de 1 Gio ou plus',
		other: '{n} fichiers copiés de 1 Gio ou plus'
	},
	'rec.big_files_hint': 'Vidéos, images disque, archives : peu de fichiers, beaucoup de place.',
	'rec.copy_names': {
		one: '{n} fichier nommé comme une copie',
		many: '{n} fichiers nommés comme des copies',
		other: '{n} fichiers nommés comme des copies'
	},
	'rec.copy_names_hint': '« x (1).jpg », « Copie de x » : l’original est gardé.',
	'rec.transit': {
		one: '{n} fichier d’un dossier de transit déjà rangé ailleurs',
		many: '{n} fichiers de dossiers de transit déjà rangés ailleurs',
		other: '{n} fichiers de dossiers de transit déjà rangés ailleurs'
	},
	'rec.transit_hint':
		'Les copies dans Téléchargements et sur le Bureau de fichiers que vous gardez déjà ailleurs.',
	'rec.add': 'Ajouter {size} au panier',
	'rec.more': {
		one: 'Afficher {n} recommandation de plus',
		many: 'Afficher {n} recommandations de plus',
		other: 'Afficher {n} recommandations de plus'
	},
	'rec.review': 'Revoir',
	'rec.added': {
		one: '{n} groupe ajouté au panier ({size})',
		many: '{n} groupes ajoutés au panier ({size})',
		other: '{n} groupes ajoutés au panier ({size})'
	},
	'rec.none':
		'Rien à recommander pour l’instant : ce qui reste demande un coup d’œil, groupe par groupe.',
	'rec.safe':
		'Les copies à l’intérieur des applications et des dossiers cachés ne sont jamais retirées d’ici.',
	'home.expected':
		'{size} de copies voulues (synchros, sauvegardes, archives) ne sont pas comptés.',
	'local.title': 'Réglages par endroit',
	'local.intro':
		'Réglez-les pour tout, puis ajustez-les là où il faut : Global › Machine › Disque › Dossier. La valeur la plus proche l’emporte ; les motifs ignorés s’additionnent. Les fichiers écartés restent indexés, mais ne comptent jamais comme doublons.',
	'local.where': 'Où',
	'local.global': 'Partout',
	'local.node': 'Machine',
	'local.volume': 'Disque',
	'local.dir': 'Dossier',
	'local.min': 'Plus petit fichier',
	'local.min_hint': 'Vide : hérité.',
	'local.ignore': 'Noms ignorés',
	'local.ignore_hint':
		'Un par ligne : un nom (node_modules) ou un motif (*.tmp). Les dossiers sont écartés avec tout leur contenu.',
	'local.none': 'Rien de réglé pour l’instant : tous les fichiers comptent.',
	'local.edit': 'Modifier',
	'local.reset': 'Revenir à l’héritage',
	'local.save': 'Enregistrer',
	'local.applying': 'Application en cours : les doublons sont réanalysés…',
	'local.saved': 'Enregistré : les doublons sont réanalysés.',
	'local.summary_min': 'fichiers de moins de {size} écartés',
	'local.summary_ignore': 'ignorés : {names}',
	'local.unit': 'Unité',
	'nav.triage': 'Trier',
	'triage.title': 'Trier',
	'triage.intro':
		'Une décision à la fois, le plus gros gain d’abord : les dossiers, puis les fichiers. Gemello propose la copie à garder et dit pourquoi ; une touche décide, le groupe suivant arrive.',
	'triage.all': 'Tout',
	'triage.folders': 'Dossiers',
	'triage.files': 'Fichiers',
	'triage.min': 'Au moins {size}',
	'triage.any_size': 'Toutes tailles',
	'triage.system': 'Dossiers d’applications et cachés',
	'triage.planned': '{done} décidés · {size} prévus',
	'triage.left': {
		one: 'environ {n} groupe restant',
		many: 'environ {n} de groupes restants',
		other: 'environ {n} groupes restants'
	},
	'triage.copies': {
		one: '{n} copie',
		many: '{n} de copies',
		other: '{n} copies'
	},
	'triage.files_in': {
		one: '{n} fichier',
		many: '{n} de fichiers',
		other: '{n} fichiers'
	},
	'triage.each': '{size} chacune',
	'triage.identical': 'identiques',
	'triage.reorganised': 'mêmes fichiers, rangés autrement',
	'triage.gain': '{size} à libérer',
	'triage.keep': 'Gardée',
	'triage.remove': 'À retirer',
	'triage.left_alone': 'Laissée telle quelle',
	'triage.modified': 'Modifiée',
	'triage.disk': 'Disque',
	'triage.rules': 'Modifier les règles',
	'triage.pick_hint': 'Cliquez sur une copie, ou tapez son numéro, pour la garder à la place.',
	'triage.accept': 'Accepter',
	'triage.keep_this': 'garder celle-ci',
	'triage.later': 'Plus tard',
	'triage.not_dup': 'Pas un doublon',
	'triage.undo': 'Annuler',
	'triage.loading': 'Recherche des groupes suivants…',
	'triage.empty': 'Plus rien à trier avec ces filtres.',
	'triage.empty_hint':
		'Les groupes remis à plus tard reviendront la prochaine fois. Le panier contient ce que vous avez accepté.',
	'triage.dismissed': {
		one: '{n} groupe marqué comme n’étant pas un doublon',
		many: '{n} de groupes marqués comme n’étant pas des doublons',
		other: '{n} groupes marqués comme n’étant pas des doublons'
	},
	'triage.restore': 'Les remettre dans la file',
	'triage.marked': 'Marqué comme n’étant pas un doublon : il sort de la file et du récupérable.',
	'triage.undone': 'Annulé.',
	'triage.open_cart': 'Ouvrir le panier',
	'explore.pct_title': '{share} du dossier parent',
	'explore.legend_actions': 'actions sur un dossier',
	'explore.actions': 'Actions',
	'explore.clean': 'Nettoyer ce qui existe ailleurs',
	'explore.clean_hint':
		'Met au panier les copies de ce dossier qui existent aussi en dehors ; les copies extérieures sont gardées.',
	'explore.clean_none': 'Rien dans ce dossier n’existe ailleurs.',
	'explore.compare': 'Comparer avec son jumeau',
	'explore.role': 'Lui donner un rôle…',
	'explore.settings_dir': 'Réglages de ce dossier',
	'explore.settings_disk': 'Réglages de ce disque',
	'explore.exclude': 'Exclure de l’analyse',
	'explore.exclude_confirm':
		'Exclure {path} ? Ses fichiers sortent de l’index ; il pourra être réintégré depuis Réglages › Sources.',
	'explore.excluded': 'Exclu : {path}',
	'reason.outside_cleaned': 'hors du dossier nettoyé',
	'triage.photos': 'Photos',
	'triage.pictures': {
		one: '{n} photo semblable',
		many: '{n} photos semblables',
		other: '{n} photos semblables'
	},
	'triage.photos_hint':
		'Semblables, pas identiques : regardez avant d’accepter. ← → ou un chiffre change la photo gardée.',
	'triage.resolution': 'Résolution',
	'triage.size': 'Taille',
	'triage.no_photos': 'Aucune photo semblable à trier. Leurs empreintes se calculent depuis',
	'reason.best_picture': 'la meilleure photo (plus haute résolution, puis plus gros fichier)',
	'triage.zoom': 'Comparer les détails',
	'triage.preview': 'Afficher le fichier',
	'triage.preview_hide': 'Masquer le fichier',
	'triage.zoom_hint':
		'Pointez un détail : toutes les photos sont agrandies au même endroit. Un chiffre garde cette photo ; Espace ou Échap ferme.',
	'triage.zoom_close': 'Fermer',
	'sources.intro':
		'Ce que Gemello indexe, machine par machine : les disques déjà connus, les dossiers suivis sur cet ordinateur et ce qui est laissé de côté.',
	'sources.indexed': 'Disques indexés',
	'sources.indexed_intro':
		'Tous les disques connus de Gemello, sur cet ordinateur et sur les autres machines (agents). Un disque hors ligne garde ses fichiers dans l’index.',
	'sources.manage_node': 'Gérer cette machine',
	'sources.online': 'en ligne',
	'sources.offline': 'hors ligne',
	'sources.dup': '{size} en double ({pct})',
	'sources.seen': 'vu {when}',
	'sources.explore': 'Explorer',
	'sources.settings': 'Réglages de ce disque',
	'sources.none':
		'Aucun disque indexé pour l’instant : ajoutez un disque ou un dossier ci-dessous.',
	'sources.add': 'Ajouter un disque ou un dossier de cet ordinateur',
	'local.ignored': {
		one: '{n} fichier écarté ({size})',
		many: '{n} de fichiers écartés ({size})',
		other: '{n} fichiers écartés ({size})'
	},
	'local.ignored_none': 'aucun fichier écarté',
	'local.ignored_detail': 'trop petits : {small} ({small_size}) · par nom : {named} ({named_size})',
	'local.ignored_total': 'En tout :',
	'local.moved': 'La taille minimale des fichiers et les noms ignorés se règlent maintenant dans',
	'sources.min': 'taille minimale {size}',
	'compare.status.unverified': 'Même taille, contenu non vérifié',
	'compare.diff_only': 'Différences seulement',
	'compare.expand_all': 'Tout déplier',
	'compare.collapse_all': 'Tout replier',
	'compare.differences': {
		one: '{n} différence',
		many: '{n} de différences',
		other: '{n} différences'
	},
	'compare.next': 'Différence suivante (N)',
	'compare.prev': 'Différence précédente (P)',
	'compare.moved_to': 'Déplacé ou renommé : à droite sous {path}',
	'compare.moved_from': 'Déplacé ou renommé : à gauche sous {path}',
	'compare.keep_left': 'Garder celui de gauche, mettre celui de droite au panier',
	'compare.keep_right': 'Garder celui de droite, mettre celui de gauche au panier',
	'compare.too_many':
		'Seules les {n} premières lignes sont affichées : repliez des dossiers ou n’affichez que les différences.',
	'triage.compare': 'Comparer côte à côte',
	'sources.forget': 'Oublier ce disque',
	'sources.forget_confirm':
		'Oublier {name} ? Ses {n} fichiers sortent de l’index. Si vous le rebranchez, ajoutez-le de nouveau pour l’indexer.',
	'sources.forgetting': 'Oubli en cours…',
	'search.unplugged': 'disque débranché',
	'search.unplugged_seen': 'disque débranché, vu {when}',
	'explore.where': 'Où sont les doublons ?',
	'compare.thumbs': 'Miniatures',
	'compare.preview_hint':
		'Cliquez un fichier pour voir les deux côtés ; ← → d’un fichier à l’autre, Échap pour fermer.',
	'compare.preview': 'Aperçu',
	'compare.prev_file': 'Fichier précédent (←)',
	'compare.next_file': 'Fichier suivant (→)',
	'compare.close': 'Fermer (Échap)',
	'compare.absent': 'Absent de ce côté',
	'preview.none': 'Pas d’aperçu pour ce type de fichier.',
	'preview.remote': 'Sur une autre machine : seules les images ont un aperçu.',
	'preview.failed': 'Ce fichier ne peut pas être affiché ici.',
	'preview.truncated': 'Seul le début du fichier est affiché.',
	'preview.open': 'Ouvrir dans un nouvel onglet',
	'preview.unplayable':
		'Le navigateur ne lit pas le format de cette vidéo : une de ses images à la place.',
	'preview.binary': 'Pas du texte : ses premiers octets.',
	'preview.archive': '{n} fichiers, {size} une fois extraits :',
	'preview.more': '… et {n} de plus.',
	'elsewhere.title': 'Où sont les doublons de {name} ?',
	'elsewhere.summary': {
		one: '<strong>{n}</strong> fichier de ce dossier ({size}) a une copie.',
		other: '<strong>{n}</strong> fichiers de ce dossier ({size}) ont une copie.'
	},
	'elsewhere.inside': 'Dont {size} à l’intérieur même du dossier.',
	'elsewhere.share': '{pct} de ce dossier',
	'elsewhere.found': { one: '{n} fichier · {size}', other: '{n} fichiers · {size}' },
	'elsewhere.compare': 'Comparer',
	'elsewhere.none': 'Aucune copie hors de ce dossier.',
	'elsewhere.more': { one: 'et {n} autre dossier', other: 'et {n} autres dossiers' },
	'elsewhere.hint':
		'Chaque copie compte pour le dossier situé au même niveau que celui-ci : une arborescence copiée apparaît comme un seul dossier.',
	'nav.tags': 'Étiquettes',
	'tag.protected': 'Protégé',
	'tag.keep': 'À garder',
	'tag.protected_hint':
		'Jamais perdu : au moins une copie reste toujours. Sur un dossier : rien de ce qu’il contient n’est retiré.',
	'tag.keep_hint': 'Voulu : n’est pas proposé parmi les gros fichiers.',
	'tags.button': 'Étiquettes',
	'tags.new': 'Nouvelle étiquette',
	'tags.create': 'Créer',
	'tags.color': 'Couleur',
	'tags.inherited': 'par un dossier au-dessus',
	'tags.unreadable': {
		one: '{n} fichier n’a pas pu être lu (hors d’atteinte) : pas étiqueté.',
		many: '{n} fichiers n’ont pas pu être lus (hors d’atteinte) : pas étiquetés.',
		other: '{n} fichiers n’ont pas pu être lus (hors d’atteinte) : pas étiquetés.'
	},
	'tags.manage': 'Gérer les étiquettes…',
	'tags.title': 'Étiquettes',
	'tags.intro':
		'L’étiquette d’un fichier porte sur son contenu : toutes ses copies, sur tous les disques, et celles trouvées plus tard. L’étiquette d’un dossier vaut pour tout ce qu’il contient.',
	'tags.contents': { one: '{n} fichier', many: '{n} fichiers', other: '{n} fichiers' },
	'tags.folders': { one: '{n} dossier', many: '{n} dossiers', other: '{n} dossiers' },
	'tags.rename': 'Renommer',
	'tags.recolor': 'Changer la couleur',
	'tags.save': 'Enregistrer',
	'tags.cancel': 'Annuler',
	'tags.delete': 'Supprimer',
	'tags.delete_confirm':
		'Supprimer l’étiquette « {name} » ? Elle est retirée de tous les fichiers et dossiers.',
	'tags.empty': 'Rien ne porte encore cette étiquette.',
	'tags.copies': { one: '{n} copie', many: '{n} copies', other: '{n} copies' },
	'tags.gone': 'Plus aucune copie indexée',
	'tags.untag': 'Retirer l’étiquette',
	'tags.more': {
		one: '… et {n} autre fichier.',
		many: '… et {n} autres fichiers.',
		other: '… et {n} autres fichiers.'
	},
	'tags.where':
		'Les étiquettes se posent depuis Trier, Explorer (menu ⋯ d’un dossier) et la recherche.',
	'explore.tags': 'Étiquettes…',
	'cart.kind.purge': 'Toutes les copies supprimées',
	'cart.check_purges': {
		one: '{n} fichier perd toutes ses copies : aucune n’est gardée',
		many: '{n} fichiers perdent toutes leurs copies : aucune n’est gardée',
		other: '{n} fichiers perdent toutes leurs copies : aucune n’est gardée'
	},
	'cart.no_copy_kept': 'Aucune copie n’est gardée : toutes partent en quarantaine.',
	'purge.button': 'Tout supprimer',
	'purge.key': 'Suppr',
	'purge.title': 'Supprimer toutes les copies de {name} ?',
	'purge.intro': {
		one: 'La seule copie part ({size}) :',
		many: 'Les {n} copies partent, {size} en tout :',
		other: 'Les {n} copies partent, {size} en tout :'
	},
	'purge.safety':
		'Elles partent en quarantaine quand le panier est exécuté, et peuvent être remises en place tant qu’elle n’est pas vidée. Les copies dans des dossiers protégés restent.',
	'purge.sure': 'Je comprends qu’il ne restera aucune copie de ce fichier.',
	'purge.sure_n': 'Je comprends qu’il ne restera aucune copie de ces fichiers.',
	'purge.title_n': {
		one: 'Supprimer toutes les copies de {n} fichier ?',
		many: 'Supprimer toutes les copies de {n} fichiers ?',
		other: 'Supprimer toutes les copies de {n} fichiers ?'
	},
	'purge.confirm': {
		one: 'Supprimer la copie',
		many: 'Supprimer les {n} copies',
		other: 'Supprimer les {n} copies'
	},
	'purge.cancel': 'Annuler',
	'purge.added': {
		one: '{n} copie au panier ({size} à libérer).',
		many: '{n} copies au panier ({size} à libérer).',
		other: '{n} copies au panier ({size} à libérer).'
	},
	'purge.some_stay': {
		one: '{n} copie reste (protégée, hors d’atteinte ou déjà au panier).',
		many: '{n} copies restent (protégées, hors d’atteinte ou déjà au panier).',
		other: '{n} copies restent (protégées, hors d’atteinte ou déjà au panier).'
	},
	'purge.protected': 'Ce fichier est protégé : ses copies ne peuvent pas toutes être supprimées.',
	'nav.deleted': 'Contenus supprimés',
	'triage.deleted': 'Déjà supprimés',
	'deleted.title': 'Contenus supprimés',
	'deleted.intro':
		'Quand vous supprimez toutes les copies d’un fichier, Gemello retient son empreinte. Une copie retrouvée plus tard (une vieille sauvegarde, un disque rebranché) est signalée ici et dans Trier › Déjà supprimés.',
	'deleted.back': {
		one: '{n} copie retrouvée',
		many: '{n} copies retrouvées',
		other: '{n} copies retrouvées'
	},
	'deleted.back_hint': 'Elles occupent {size}.',
	'deleted.review': 'Les trier',
	'deleted.none_back': 'Aucune copie d’un contenu supprimé n’a été retrouvée.',
	'deleted.remembered': {
		one: '{n} contenu retenu',
		many: '{n} contenus retenus',
		other: '{n} contenus retenus'
	},
	'deleted.empty':
		'Rien pour l’instant : un contenu est retenu quand toutes les copies d’un fichier sont supprimées (Trier › Fichiers › Tout supprimer) et le panier exécuté.',
	'deleted.name': 'Nom',
	'deleted.size': 'Taille',
	'deleted.date': 'Supprimé le',
	'deleted.copies': 'Copies actuelles',
	'deleted.forget': 'Oublier',
	'deleted.forgotten': 'Oublié : il ne sera plus signalé.',
	'deleted.when': 'supprimé le {date}',
	'deleted.hint':
		'Vous aviez supprimé toutes les copies de ce contenu. Ces copies sont apparues depuis : supprimez-les à nouveau, ou gardez-les cette fois.',
	'deleted.again': 'Supprimer à nouveau',
	'deleted.keep': 'Garder cette fois',
	'triage.big': 'Gros fichiers',
	'big.intro':
		'Les fichiers qui prennent le plus de place, en double ou non, du plus gros au plus petit. Cochez ceux dont vous n’avez plus besoin : rien n’est coché d’office.',
	'big.keep': 'Garder',
	'big.kept': {
		one: 'Gardé : étiqueté À garder, il ne sera plus proposé.',
		many: '{n} gardés : étiquetés À garder, ils ne seront plus proposés.',
		other: '{n} gardés : étiquetés À garder, ils ne seront plus proposés.'
	},
	'big.kind.all': 'Tous types',
	'big.kind.video': 'Vidéos',
	'big.kind.archive': 'Archives',
	'big.kind.image': 'Images disque',
	'big.kind.audio': 'Son',
	'big.kind.other': 'Autres',
	'big.kind1.video': 'Vidéo',
	'big.kind1.archive': 'Archive',
	'big.kind1.image': 'Image disque',
	'big.kind1.audio': 'Son',
	'big.kind1.other': 'Fichier',
	'big.any_age': 'Toutes dates',
	'big.older': {
		one: 'Intouché depuis {n} an',
		many: 'Intouché depuis {n} ans',
		other: 'Intouché depuis {n} ans'
	},
	'big.f.size': 'Taille',
	'big.f.kind': 'Type',
	'big.f.age': 'Date',
	'big.f.sort': 'Ordre',
	'big.sort.size': 'Les plus gros d’abord',
	'big.sort.oldest': 'Les plus anciens d’abord',
	'big.summary': {
		one: '{n} fichier · {size}',
		many: '{n} fichiers · {size} en tout',
		other: '{n} fichiers · {size} en tout'
	},
	'big.hidden_system': {
		one: '{n} fichier dans une application est masqué (le supprimer peut la casser)',
		many: '{n} fichiers dans des applications sont masqués (les supprimer peut les casser)',
		other: '{n} fichiers dans des applications sont masqués (les supprimer peut les casser)'
	},
	'big.show': 'Afficher',
	'big.empty': 'Aucun gros fichier ne correspond à ces filtres.',
	'big.select_all': 'Cocher tous les fichiers affichés',
	'big.col.file': 'Fichier',
	'big.col.copies': 'Copies',
	'big.col.size': 'Place occupée',
	'big.col.modified': 'Modifié',
	'big.copies': {
		one: '{n} copie',
		many: '{n} copies',
		other: '{n} copies'
	},
	'big.years': {
		one: 'il y a {n} an',
		many: 'il y a {n} ans',
		other: 'il y a {n} ans'
	},
	'big.app_warning': 'dans une application : le supprimer peut la casser',
	'big.in_cart': 'Au panier',
	'big.take_out': 'retirer',
	'big.offline': 'disque non branché',
	'big.more': {
		one: 'Afficher {n} de plus',
		many: 'Afficher {n} de plus',
		other: 'Afficher {n} de plus'
	},
	'big.key_tick': 'cocher',
	'big.key_open': 'copies et aperçu',
	'big.selected': {
		one: '{n} fichier coché · {size}',
		many: '{n} fichiers cochés · {size}',
		other: '{n} fichiers cochés · {size}'
	},
	'big.delete': 'Supprimer toutes les copies…',
	'big.clear': 'Tout décocher',
	'big.added': {
		one: '{n} fichier au panier ({size} à libérer).',
		many: '{n} fichiers au panier ({size} à libérer).',
		other: '{n} fichiers au panier ({size} à libérer).'
	},
	'big.refused': {
		one: '{n} fichier n’a pas pu être ajouté (protégé, hors d’atteinte ou déjà au panier).',
		many: '{n} fichiers n’ont pas pu être ajoutés (protégés, hors d’atteinte ou déjà au panier).',
		other: '{n} fichiers n’ont pas pu être ajoutés (protégés, hors d’atteinte ou déjà au panier).'
	}
};
export default messages;
