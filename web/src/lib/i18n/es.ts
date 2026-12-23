// Spanish translation.
import type { Messages } from '../i18n.svelte.ts';

const messages: Messages = {
	'nav.overview': 'Resumen',
	'nav.map': 'Mapa de duplicados',
	'nav.twins': 'Carpetas gemelas',
	'nav.dupes': 'Archivos duplicados',
	'nav.similar': 'Fotos similares',
	'nav.plans': 'Planes',
	'nav.nodes': 'Nodos',
	'nav.system': 'Sistema',
	'nav.update_available': 'Actualización disponible',
	'search.placeholder': 'Buscar archivos y carpetas…',
	'search.label': 'Buscar',
	'lang.label': 'Idioma',
	'login.intro':
		'Este hub es accesible desde la red: introduce su clave de acceso. Se muestra al iniciar el hub (en un QNAP: <em>QTS › Registros del sistema</em>).',
	'login.key': 'Clave de acceso',
	'login.open': 'Abrir',
	'login.qts': 'Iniciar sesión en QTS',
	'login.qts_intro':
		'¿Has iniciado sesión en QTS como administrador de este NAS? Gemello se abre sin la clave: inicia sesión en QTS y vuelve aquí.',
	'login.qts_retry': 'Ya he iniciado sesión',
	'login.or_key': 'O introduce la clave de acceso:',
	'common.never': 'nunca',
	'common.loading': 'Cargando…',
	'common.cancel': 'Cancelar',
	'common.close': 'Cerrar',
	'common.save': 'Guardar',
	'common.retry': 'Reintentar',
	'common.files': { one: '{n} archivo', many: '{n} archivos', other: '{n} archivos' },
	'common.folders': { one: '{n} carpeta', many: '{n} carpetas', other: '{n} carpetas' },

	'overview.title': 'Resumen',
	'overview.last_analysis': 'Último análisis {when}',
	'overview.unreachable': 'Hub inaccesible: {error}',
	'overview.empty_title': 'Aún no hay nada indexado',
	'overview.empty_body':
		'Ejecuta <code class="mono">gemello scan /path/to/folder</code> y vuelve a cargar esta página.',
	'overview.indexed': 'Indexado',
	'overview.indexed_hint': {
		one: '{files} archivos en {n} volumen',
		many: '{files} archivos en {n} volúmenes',
		other: '{files} archivos en {n} volúmenes'
	},
	'overview.tile_twins': 'Carpetas gemelas',
	'overview.twins_hint': {
		one: '{n} grupo de carpetas ≥ 1 MiB',
		many: '{n} grupos de carpetas ≥ 1 MiB',
		other: '{n} grupos de carpetas ≥ 1 MiB'
	},
	'overview.tile_dupes': 'Archivos duplicados',
	'overview.dupes_hint': {
		one: '{n} grupo · {pct} de lo indexado',
		many: '{n} grupos · {pct} de lo indexado',
		other: '{n} grupos · {pct} de lo indexado'
	},
	'overview.cta_title': '¿Listo para recuperar espacio?',
	'overview.cta_text':
		'Crea un plan a partir de las carpetas gemelas, las carpetas incluidas y los archivos duplicados de más de 1 MiB. Revisas cada grupo; nada se mueve hasta que lo apliques, y se puede deshacer.',
	'overview.building': 'Creando…',
	'overview.clean_up': 'Limpiar',
	'overview.included_link': 'Carpetas incluidas en otras →',
	'overview.empty_link': {
		one: '{n} carpeta vacía →',
		many: '{n} carpetas vacías →',
		other: '{n} carpetas vacías →'
	},
	'overview.volumes': 'Volúmenes',
	'overview.col_volume': 'Volumen',
	'overview.col_status': 'Estado',
	'overview.col_files': 'Archivos',
	'overview.col_size': 'Tamaño',
	'overview.col_identity': 'Identidad',
	'overview.removable': 'extraíble',
	'overview.on_node': 'en {node}',
	'overview.online': 'en línea',
	'overview.largest_twins': 'Carpetas gemelas más grandes',
	'overview.largest_dupes': 'Archivos duplicados más grandes',
	'overview.see_all': 'Ver todo →',
	'overview.no_twins': 'No hay carpetas gemelas.',
	'overview.no_dupes': 'No hay archivos duplicados.',

	'map.title': 'Mapa de duplicados',
	'map.intro':
		'El área indica el tamaño y el color, la parte del contenido que también existe en otro lugar. Haz clic en una carpeta para ampliarla.',
	'map.volume': 'Volumen',
	'map.not_found': 'Carpeta no encontrada: ejecuta `gemello analyze`.',
	'map.path': 'Ruta',
	'map.dup_stats': '{size} en archivos duplicados ({pct})',
	'map.tile_label': '{name}, {size}, {pct} duplicado',
	'map.no_files': 'Esta carpeta no contiene archivos.',
	'map.legend_max': '{pct} duplicado',
	'map.tip_dup': '{size} duplicados ({pct})',

	'twins.title': 'Carpetas gemelas',
	'twins.intro':
		'Carpetas que contienen los mismos archivos. Las copias <em>idénticas</em> también comparten nombres y estructura; <em>mismo contenido</em> significa que los archivos se renombraron o reorganizaron (las letras marcan cada estructura). Las carpetas <em>incluidas</em> están contenidas por completo en otra más grande.',
	'twins.tab_twins': 'Gemelas',
	'twins.tab_included': 'Incluidas',
	'twins.note':
		'Los grupos pueden solaparse (una carpeta y su subcarpeta pueden aparecer en grupos distintos): los planes calculan el ahorro exacto.',
	'twins.included_note':
		'Una carpeta dispersa puede contener subcarpetas que están completas en otro lugar: se muestran ambas.',

	'dupes.title': 'Archivos duplicados',
	'dupes.intro':
		'Archivos con contenido idéntico (BLAKE3), estén donde estén. Los enlaces duros cuentan una sola vez.',

	'groups.count_folders': {
		one: '<strong>{n}</strong> grupo de carpetas',
		many: '<strong>{n}</strong> grupos de carpetas',
		other: '<strong>{n}</strong> grupos de carpetas'
	},
	'groups.count_included': {
		one: '<strong>{n}</strong> grupo de carpetas incluidas',
		many: '<strong>{n}</strong> grupos de carpetas incluidas',
		other: '<strong>{n}</strong> grupos de carpetas incluidas'
	},
	'groups.count_files': {
		one: '<strong>{n}</strong> grupo de archivos',
		many: '<strong>{n}</strong> grupos de archivos',
		other: '<strong>{n}</strong> grupos de archivos'
	},
	'groups.reclaimable': '<strong>{size}</strong> recuperables',
	'groups.size': 'Tamaño',
	'groups.any_size': 'cualquier tamaño',
	'groups.at_least': '≥ {size}',
	'groups.nothing': 'No se encontró nada.',
	'groups.hidden': {
		one: 'El filtro de tamaño oculta {n} grupo más pequeño.',
		many: 'El filtro de tamaño oculta {n} grupos más pequeños.',
		other: 'El filtro de tamaño oculta {n} grupos más pequeños.'
	},
	'groups.show_all': 'Mostrar todos los tamaños',
	'groups.show_more': {
		one: 'Mostrar {n} más',
		many: 'Mostrar {n} más',
		other: 'Mostrar {n} más'
	},

	'card.reclaimable': '{size} recuperables',
	'card.identical': 'Copias idénticas',
	'card.same_content': {
		one: 'Mismo contenido · {n} estructura',
		many: 'Mismo contenido · {n} estructuras',
		other: 'Mismo contenido · {n} estructuras'
	},
	'card.remote': 'remoto',
	'card.offline': 'sin conexión',
	'card.compare': 'Comparar lado a lado →',
	'card.copies': { one: '{n} copia', many: '{n} copias', other: '{n} copias' },
	'card.hardlink': 'enlace duro',
	'card.hardlink_title': 'Comparte sus datos con otra copia',
	'card.contained': 'Contenida en otra carpeta',
	'card.scattered': 'Copiada en otro lugar, dispersa',
	'card.folder': 'carpeta',
	'card.inside': '⊂ dentro de',
	'card.share_of_it': '{pct} de ella',
	'card.scattered_note':
		'Cada archivo de esta carpeta ya existe en otro lugar, pero no reunido en una sola carpeta.',

	'plans.title': 'Planes',
	'plans.intro':
		'Un plan elige una copia para conservar en cada grupo y decide qué hacer con las demás. No ocurre nada hasta que lo apliques, y una cuarentena se puede deshacer hasta que se purga.',
	'plans.new': 'Nuevo plan',
	'plans.action': 'Acción',
	'plans.action.quarantine': 'Cuarentena',
	'plans.action.quarantine_desc':
		'Mover las copias a <code class="mono">.gemello-quarantine</code> en el mismo volumen. Reversible; el espacio se libera al purgar.',
	'plans.action.hardlink': 'Enlaces duros',
	'plans.action.hardlink_desc':
		'Sustituir los archivos duplicados por enlaces a la copia conservada (solo en el mismo volumen). Libera espacio al instante; todas las rutas siguen funcionando.',
	'plans.include': 'Incluir',
	'plans.include.twins': 'Carpetas gemelas',
	'plans.include.included': 'Carpetas contenidas en otra más grande (mismo límite de tamaño)',
	'plans.include.dupes': 'Archivos duplicados',
	'plans.include.hint':
		'Las carpetas gemelas se procesan primero; sus archivos no se cuentan dos veces.',
	'plans.size.any': 'cualquier tamaño',
	'plans.size.min': '≥ {size}',
	'plans.keep': 'Qué copia conservar',
	'plans.prefer': 'Preferir copias en (una ruta por línea, por orden)',
	'plans.avoid': 'Eliminar primero las copias en',
	'plans.tie': 'Si no, conservar',
	'plans.tie.oldest': 'la copia más antigua',
	'plans.tie.newest': 'la copia más reciente',
	'plans.tie.shortest': 'la ruta más corta',
	'plans.avoid_copy_names': 'Evitar conservar nombres como «foto (1).jpg» o «Copia de …»',
	'plans.building': 'Creando…',
	'plans.build': 'Crear plan',
	'plans.build.hint': 'Revisarás cada grupo antes de que se cambie nada.',
	'plans.yours': 'Tus planes',
	'plans.col.plan': 'Plan',
	'plans.col.created': 'Creado',
	'plans.col.action': 'Acción',
	'plans.col.status': 'Estado',
	'plans.col.groups': 'Grupos',
	'plans.col.items': 'Elementos',
	'plans.col.space': 'Espacio',
	'plans.empty': 'Aún no hay planes.',
	'plans.status.draft': 'borrador',
	'plans.status.executing': 'en curso…',
	'plans.status.done': 'aplicado',
	'plans.status.partial': 'aplicado en parte',
	'plans.status.undoing': 'deshaciendo…',
	'plans.status.undone': 'deshecho',
	'plans.status.undo-partial': 'deshecho en parte',
	'plans.status.purged': 'purgado',

	'plan.title': 'Plan {id}',
	'plan.back': '← Planes',
	'plan.sub': '{action} · creado {ago} · <strong>{status}</strong>',
	'plan.to_reclaim': 'por recuperar',
	'plan.items_in_groups': {
		one: 'elementos en {n} grupo',
		many: 'elementos en {n} grupos',
		other: 'elementos en {n} grupos'
	},
	'plan.readonly':
		'Hub de solo lectura: revisa el plan aquí y luego ejecuta <code class="mono">gemello plan apply {id}</code>, o reinicia el hub con <code class="mono">--allow-actions</code> para aplicarlo desde esta página.',
	'plan.confirm': 'Confirmar',
	'plan.retry': 'Reintentar los elementos restantes',
	'plan.apply.quarantine': {
		one: 'Aplicar: poner {n} elemento en cuarentena',
		many: 'Aplicar: poner {n} elementos en cuarentena',
		other: 'Aplicar: poner {n} elementos en cuarentena'
	},
	'plan.apply.hardlink': {
		one: 'Aplicar: sustituir {n} elemento por un enlace duro',
		many: 'Aplicar: sustituir {n} elementos por enlaces duros',
		other: 'Aplicar: sustituir {n} elementos por enlaces duros'
	},
	'plan.undo': 'Deshacer',
	'plan.purge': 'Purgar la cuarentena ({size})',
	'plan.delete': 'Eliminar plan',
	'plan.report': '{kind}: {done} hechos, {skipped} omitidos, {failed} fallidos — {size}',
	'plan.kind.twin': 'Carpetas gemelas',
	'plan.kind.included': 'Carpeta incluida',
	'plan.kind.dupe': 'Archivo duplicado',
	'plan.include': 'incluir',
	'plan.keep_this': 'Conservar esta copia',
	'plan.nothing': 'Este plan no tiene nada que hacer.',
	'plan.more': 'Mostrar más grupos',
	'plan.status.draft': 'Borrador: revísalo y luego aplícalo',
	'plan.status.executing': 'Aplicando…',
	'plan.status.done': 'Aplicado',
	'plan.status.partial': 'Aplicado en parte',
	'plan.status.undoing': 'Deshaciendo…',
	'plan.status.undone': 'Deshecho',
	'plan.status.undo-partial': 'Deshecho en parte',
	'plan.status.purged': 'Purgado: definitivo',
	'plan.op.keep': 'conservar',
	'plan.op.quarantine': 'cuarentena',
	'plan.op.hardlink': 'enlace duro',
	'plan.item.planned': 'previsto',
	'plan.item.done': 'hecho',
	'plan.item.skipped': 'omitido',
	'plan.item.failed': 'fallido',
	'plan.item.undone': 'deshecho',
	'plan.item.purged': 'purgado',
	'plan.job.execute': 'Aplicación',
	'plan.job.undo': 'Deshacer',
	'plan.job.purge': 'Purga',
	'plan.confirm.execute': '¿Aplicar el plan?',
	'plan.confirm.undo': '¿Restaurar todos los elementos?',
	'plan.confirm.purge': '¿Eliminar la cuarentena para siempre? No se puede deshacer.',

	'similar.title': 'Fotos similares',
	'similar.intro':
		'La misma imagen redimensionada, recomprimida, girada o ligeramente editada: Gemello compara el aspecto de las fotos, no sus bytes. Las copias exactas aparecen en archivos duplicados.',
	'similar.analyse': 'Analizar fotos',
	'similar.analyse_new': 'Analizar fotos nuevas',
	'similar.running': 'Analizando fotos… {done} / {total}',
	'similar.stats': {
		one: '<strong>{n}</strong> foto analizada',
		many: '<strong>{n}</strong> fotos analizadas',
		other: '<strong>{n}</strong> fotos analizadas'
	},
	'similar.undecodable': { one: '{n} ilegible', many: '{n} ilegibles', other: '{n} ilegibles' },
	'similar.tolerance': 'Tolerancia',
	'similar.strict': 'Estricta',
	'similar.loose': 'Amplia',
	'similar.groups': {
		one: '<strong>{n}</strong> grupo de fotos similares',
		many: '<strong>{n}</strong> grupos de fotos similares',
		other: '<strong>{n}</strong> grupos de fotos similares'
	},
	'similar.reclaimable': '{size} recuperables conservando solo la mejor versión de cada una',
	'similar.best': 'Mejor calidad',
	'similar.best_title': 'Mayor resolución y, después, archivo más grande',
	'similar.difference': 'Δ {n}',
	'similar.difference_title': 'Diferencia visual con la mejor versión (0 = idéntica a la vista)',
	'similar.copies': {
		one: '+{n} copia exacta',
		many: '+{n} copias exactas',
		other: '+{n} copias exactas'
	},
	'similar.open': 'Abrir la imagen completa',
	'similar.none': 'No se encontraron fotos similares con esta tolerancia.',
	'similar.never':
		'Las fotos aún no se han analizado. El análisis lee cada imagen una vez (JPEG, PNG, WebP, GIF, BMP, TIFF); los siguientes análisis solo revisan las nuevas o modificadas.',
	'similar.remote_note': 'Las fotos de otros nodos aún no se analizan.',

	'nodes.title': 'Nodos',
	'nodes.intro':
		'Otras máquinas (un NAS, otro ordenador) ejecutan <code class="mono">{cmd}</code>: indexan sus propios discos y solo envían aquí metadatos y huellas, nunca el contenido de los archivos.',
	'nodes.add': 'Añadir un nodo',
	'nodes.found': 'Encontrados en tu red',
	'nodes.found_intro':
		'Estos agentes se anuncian en la red local. Introduce el código de vinculación que muestra el agente (en un QNAP: <em>QTS › Registros del sistema</em>) para vincularlo.',
	'nodes.code': 'Código de vinculación',
	'nodes.code_placeholder': 'ABCD-EFGH-IJKL-MNOP',
	'nodes.step_run':
		'En la otra máquina, ejecuta <code class="mono">{cmd}</code> (o la imagen Docker <em>agent</em> en un NAS).',
	'nodes.step_paste':
		'Copia la línea <code class="mono">{prefix}</code> que muestra y pégala aquí.',
	'nodes.pair': 'Vincular',
	'nodes.pairing': 'Vinculando…',
	'nodes.encrypted':
		'La conexión está cifrada y ambas máquinas se autentican con su ID de dispositivo.',
	'nodes.hub': 'Este hub',
	'nodes.device_id': 'ID de dispositivo',
	'nodes.hub_hint':
		'Los agentes solo responden a los hubs vinculados con su token. Los nodos se sincronizan cada 15 minutos.',
	'nodes.paired': 'Vinculado con {name}. Su índice se está sincronizando.',
	'nodes.confirm_remove': '¿Olvidar {name} y todo lo indexado desde él? Sus archivos no se tocan.',
	'nodes.sync': 'Sincronizar',
	'nodes.rescan': 'Volver a analizar',
	'nodes.remove': 'Quitar',
	'nodes.volumes': {
		one: '<strong>{n}</strong> volumen',
		many: '<strong>{n}</strong> volúmenes',
		other: '<strong>{n}</strong> volúmenes'
	},
	'nodes.files': {
		one: '<strong>{n}</strong> archivo',
		many: '<strong>{n}</strong> archivos',
		other: '<strong>{n}</strong> archivos'
	},
	'nodes.state.syncing': 'sincronizando',
	'nodes.state.scanning': 'analizando',
	'nodes.last_sync': 'última sincronización {ago}',
	'nodes.none': 'Aún no hay nodos.',

	'system.title': 'Sistema',
	'system.intro': 'Estado del servicio Gemello y sus actualizaciones.',
	'system.not_supervised': 'Sin supervisión',
	'system.not_supervised_text':
		'Este hub (v{version}) funciona sin <code class="mono">{cmd}</code>: sin reinicio automático, supervisión de estado ni actualizaciones.',
	'system.start_with':
		'Inícialo con <code class="mono">{daemon}</code> en lugar de <code class="mono">{serve}</code>.',
	'system.service': 'Servicio',
	'system.state.starting': 'Iniciando',
	'system.state.running': 'En ejecución',
	'system.state.probation': 'Probando la nueva versión',
	'system.state.restarting': 'Reiniciando',
	'system.state.degraded': 'Degradado',
	'system.state.updating': 'Actualizando',
	'system.state.stopping': 'Deteniendo',
	'system.worker': 'v{version} · activo desde hace {uptime} · pid {pid}',
	'system.worker_down': 'proceso detenido',
	'system.worker_down_exit': 'proceso detenido — {exit}',
	'system.health': 'Estado',
	'system.healthy': 'Correcto',
	'system.not_responding': 'No responde',
	'system.last_health': 'última comprobación {ago}',
	'system.no_answer': 'aún sin respuesta',
	'system.restarts': { one: '{n} reinicio', many: '{n} reinicios', other: '{n} reinicios' },
	'system.ram': '{size} de RAM',
	'system.index': 'Índice',
	'system.free': '{size} libres',
	'system.integrity.ok': 'integridad correcta {ago}',
	'system.integrity.failed': 'integridad: {message}',
	'system.integrity.none': 'integridad aún sin comprobar',
	'system.updates': 'Actualizaciones',
	'system.disabled': 'Desactivadas (<code class="mono">{flag}</code>).',
	'system.available': 'La <strong>versión {version}</strong> está disponible {details}.',
	'system.released': '(publicada {ago}, {source})',
	'system.schema_change':
		'Actualiza el formato del índice: primero se hace una copia de seguridad del índice, que se restaura si la nueva versión falla.',
	'system.up_to_date': 'Actualizado (v{version}).',
	'system.last_check': 'Última comprobación {ago}.',
	'system.mode':
		'Modo: <strong>{mode}</strong>. Las versiones se verifican (firma Ed25519, SHA-256), se prueban durante 60 s y se revierten automáticamente si fallan.',
	'system.policy.auto': 'automático',
	'system.policy.notify': 'preguntar antes de instalar',
	'system.policy.off': 'desactivado',
	'system.no_source':
		'No hay ninguna fuente de actualizaciones configurada (<code class="mono">{flag}</code>).',
	'system.install': 'Instalar la versión {version}',
	'system.installing': 'Instalando…',
	'system.check_now': 'Comprobar ahora',
	'system.checking': 'Comprobando…',
	'system.versions': 'Versiones',
	'system.current': 'actual',
	'system.previous': 'anterior',
	'system.bootstrap': 'inicial',
	'system.blocked': 'fallida, bloqueada',
	'system.restart': 'Reiniciar el servicio',
	'system.rollback': 'Volver a la versión {version}',
	'system.events': 'Eventos',

	'compare.head_title': 'Comparar',
	'compare.title': 'Comparar carpetas',
	'compare.intro':
		'Los archivos se emparejan por contenido: un archivo renombrado o movido cuenta como presente en ambos lados.',
	'compare.left': 'Izquierda',
	'compare.right': 'Derecha',
	'compare.swap': 'Intercambiar lados',
	'compare.coverage': '<strong>{pct}</strong> de la carpeta izquierda ya existe en la derecha',
	'compare.coverage_label': 'Cobertura de la carpeta izquierda por la derecha',
	'compare.filter.diff': 'Diferencias',
	'compare.filter.same': 'Idénticos',
	'compare.filter.moved': 'Movidos / renombrados',
	'compare.filter.changed': 'Modificados',
	'compare.filter.only_a': 'Solo a la izquierda',
	'compare.filter.only_b': 'Solo a la derecha',
	'compare.filter.all': 'Todos',
	'compare.status.same': 'Idéntico',
	'compare.status.moved': 'Movido o renombrado',
	'compare.status.changed': 'Modificado',
	'compare.status.only_a': 'Solo a la izquierda',
	'compare.status.only_b': 'Solo a la derecha',
	'compare.nothing': 'Nada en esta categoría.',
	'compare.truncated': 'Solo se muestran las primeras filas.',
	'compare.comparing': 'Comparando…',

	'search.title': 'Búsqueda',
	'search.intro': 'Nombres que contienen «{q}», en todos los volúmenes y nodos indexados.',
	'search.remote': 'remoto',
	'search.copies': { one: '{n} copia', many: '{n} copias', other: '{n} copias' },
	'search.none': 'No se encontró nada.',
	'search.limit': {
		one: 'Primer resultado.',
		many: 'Primeros {n} resultados.',
		other: 'Primeros {n} resultados.'
	},
	'search.searching': 'Buscando…',

	'empty.title': 'Carpetas vacías',
	'empty.intro':
		'Carpetas sin ningún archivo debajo, a menudo restos de reorganizaciones anteriores. Solo se muestra la más alta de cada rama.',
	'empty.total': {
		one: '<strong>{n}</strong> carpeta vacía',
		many: '<strong>{n}</strong> carpetas vacías',
		other: '<strong>{n}</strong> carpetas vacías'
	},
	'empty.none': 'No hay carpetas vacías.'
};
export default messages;
