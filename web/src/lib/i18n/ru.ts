// Russian translation.
import type { Messages } from '../i18n.svelte.ts';

const messages: Messages = {
	'nav.overview': 'Обзор',
	'nav.map': 'Карта дубликатов',
	'nav.twins': 'Папки-близнецы',
	'nav.dupes': 'Дубликаты файлов',
	'nav.similar': 'Похожие фото',
	'nav.plans': 'Планы',
	'nav.nodes': 'Узлы',
	'nav.system': 'Система',
	'nav.update_available': 'Доступно обновление',
	'search.placeholder': 'Поиск файлов и папок…',
	'search.label': 'Поиск',
	'lang.label': 'Язык',
	'login.intro':
		'Этот хаб доступен из сети: введите его ключ доступа. Он выводится при запуске хаба (на QNAP: <em>QTS › Системные журналы</em>).',
	'login.key': 'Ключ доступа',
	'login.open': 'Открыть',
	'login.qts': 'Войти в QTS',
	'login.qts_intro':
		'Вы вошли в QTS как администратор этого NAS? Gemello откроется без ключа: войдите в QTS, затем вернитесь сюда.',
	'login.qts_retry': 'Вход выполнен',
	'login.or_key': 'Или введите ключ доступа:',
	'common.never': 'никогда',
	'common.loading': 'Загрузка…',
	'common.cancel': 'Отмена',
	'common.close': 'Закрыть',
	'common.save': 'Сохранить',
	'common.retry': 'Повторить',
	'common.files': { one: '{n} файл', few: '{n} файла', many: '{n} файлов', other: '{n} файла' },
	'common.folders': {
		one: '{n} папка',
		few: '{n} папки',
		many: '{n} папок',
		other: '{n} папки'
	},

	'overview.title': 'Обзор',
	'overview.last_analysis': 'Последний анализ: {when}',
	'overview.unreachable': 'Хаб недоступен: {error}',
	'overview.empty_title': 'Пока ничего не проиндексировано',
	'overview.empty_body':
		'Выполните <code class="mono">gemello scan /path/to/folder</code>, затем перезагрузите эту страницу.',
	'overview.indexed': 'Проиндексировано',
	'overview.indexed_hint': {
		one: 'файлов: {files} на {n} томе',
		few: 'файлов: {files} на {n} томах',
		many: 'файлов: {files} на {n} томах',
		other: 'файлов: {files} на {n} тома'
	},
	'overview.tile_twins': 'Папки-близнецы',
	'overview.twins_hint': {
		one: '{n} группа папок ≥ 1 MiB',
		few: '{n} группы папок ≥ 1 MiB',
		many: '{n} групп папок ≥ 1 MiB',
		other: '{n} группы папок ≥ 1 MiB'
	},
	'overview.tile_dupes': 'Дубликаты файлов',
	'overview.dupes_hint': {
		one: '{n} группа · {pct} проиндексированного',
		few: '{n} группы · {pct} проиндексированного',
		many: '{n} групп · {pct} проиндексированного',
		other: '{n} группы · {pct} проиндексированного'
	},
	'overview.cta_title': 'Готовы освободить место?',
	'overview.cta_text':
		'Составьте план из папок-близнецов, вложенных папок и дубликатов файлов больше 1 MiB. Вы проверяете каждую группу; ничего не перемещается, пока вы не примените план, и всё можно отменить.',
	'overview.building': 'Составление…',
	'overview.clean_up': 'Навести порядок',
	'overview.included_link': 'Папки, содержащиеся в других →',
	'overview.empty_link': {
		one: '{n} пустая папка →',
		few: '{n} пустые папки →',
		many: '{n} пустых папок →',
		other: '{n} пустой папки →'
	},
	'overview.volumes': 'Тома',
	'overview.col_volume': 'Том',
	'overview.col_status': 'Состояние',
	'overview.col_files': 'Файлы',
	'overview.col_size': 'Размер',
	'overview.col_identity': 'Идентификатор',
	'overview.removable': 'съёмный',
	'overview.on_node': 'на {node}',
	'overview.online': 'в сети',
	'overview.largest_twins': 'Самые большие папки-близнецы',
	'overview.largest_dupes': 'Самые большие дубликаты файлов',
	'overview.see_all': 'Показать все →',
	'overview.no_twins': 'Папок-близнецов нет.',
	'overview.no_dupes': 'Дубликатов файлов нет.',

	'map.title': 'Карта дубликатов',
	'map.intro':
		'Площадь — это размер, цвет — доля содержимого, которое есть и в других местах. Нажмите на папку, чтобы приблизить её.',
	'map.volume': 'Том',
	'map.not_found': 'Папка не найдена — выполните `gemello analyze`.',
	'map.path': 'Путь',
	'map.dup_stats': '{size} в дублирующихся файлах ({pct})',
	'map.tile_label': '{name}, {size}, дубликаты: {pct}',
	'map.no_files': 'В этой папке нет файлов.',
	'map.legend_max': 'дубликаты: {pct}',
	'map.tip_dup': 'дубликаты: {size} ({pct})',

	'twins.title': 'Папки-близнецы',
	'twins.intro':
		'Папки с одинаковыми файлами. У <em>идентичных</em> копий совпадают также имена и структура; <em>одинаковое содержимое</em> означает, что файлы были переименованы или переупорядочены (буквы обозначают каждую структуру). <em>Вложенные</em> папки целиком содержатся в более крупной.',
	'twins.tab_twins': 'Близнецы',
	'twins.tab_included': 'Вложенные',
	'twins.note':
		'Группы могут пересекаться (папка и её подпапка могут оказаться в разных группах): точную экономию рассчитывают планы.',
	'twins.included_note':
		'Разрозненная папка может содержать подпапки, целиком содержащиеся в другом месте: в списке есть обе.',

	'dupes.title': 'Дубликаты файлов',
	'dupes.intro':
		'Файлы с одинаковым содержимым (BLAKE3), где бы они ни находились. Жёсткие ссылки учитываются один раз.',

	'groups.count_folders': {
		one: '<strong>{n}</strong> группа папок',
		few: '<strong>{n}</strong> группы папок',
		many: '<strong>{n}</strong> групп папок',
		other: '<strong>{n}</strong> группы папок'
	},
	'groups.count_included': {
		one: '<strong>{n}</strong> группа вложенных папок',
		few: '<strong>{n}</strong> группы вложенных папок',
		many: '<strong>{n}</strong> групп вложенных папок',
		other: '<strong>{n}</strong> группы вложенных папок'
	},
	'groups.count_files': {
		one: '<strong>{n}</strong> группа файлов',
		few: '<strong>{n}</strong> группы файлов',
		many: '<strong>{n}</strong> групп файлов',
		other: '<strong>{n}</strong> группы файлов'
	},
	'groups.reclaimable': 'можно освободить <strong>{size}</strong>',
	'groups.size': 'Размер',
	'groups.any_size': 'любой размер',
	'groups.at_least': '≥ {size}',
	'groups.nothing': 'Ничего не найдено.',
	'groups.hidden': {
		one: '{n} группа поменьше скрыта фильтром по размеру.',
		few: '{n} группы поменьше скрыты фильтром по размеру.',
		many: '{n} групп поменьше скрыто фильтром по размеру.',
		other: '{n} группы поменьше скрыто фильтром по размеру.'
	},
	'groups.show_all': 'Показать все размеры',
	'groups.show_more': {
		one: 'Показать ещё {n}',
		few: 'Показать ещё {n}',
		many: 'Показать ещё {n}',
		other: 'Показать ещё {n}'
	},

	'card.reclaimable': 'можно освободить {size}',
	'card.identical': 'Идентичные копии',
	'card.same_content': {
		one: 'Одинаковое содержимое · {n} структура',
		few: 'Одинаковое содержимое · {n} структуры',
		many: 'Одинаковое содержимое · {n} структур',
		other: 'Одинаковое содержимое · {n} структуры'
	},
	'card.remote': 'удалённый',
	'card.offline': 'не в сети',
	'card.compare': 'Сравнить рядом →',
	'card.copies': { one: '{n} копия', few: '{n} копии', many: '{n} копий', other: '{n} копии' },
	'card.hardlink': 'жёсткая ссылка',
	'card.hardlink_title': 'Использует общие данные с другой копией',
	'card.contained': 'Содержится в другой папке',
	'card.scattered': 'Скопирована в другие места вразброс',
	'card.folder': 'папка',
	'card.inside': '⊂ внутри',
	'card.share_of_it': '{pct} от неё',
	'card.scattered_note':
		'Каждый файл этой папки уже есть в другом месте, но не собран в одной папке.',

	'plans.title': 'Планы',
	'plans.intro':
		'План выбирает в каждой группе одну копию, которую нужно сохранить, и решает, что делать с остальными. Ничего не происходит, пока вы не примените план, а карантин можно отменить, пока он не очищен.',
	'plans.new': 'Новый план',
	'plans.action': 'Действие',
	'plans.action.quarantine': 'Карантин',
	'plans.action.quarantine_desc':
		'Переместить копии в <code class="mono">.gemello-quarantine</code> на том же томе. Обратимо; место освобождается при очистке карантина.',
	'plans.action.hardlink': 'Жёсткие ссылки',
	'plans.action.hardlink_desc':
		'Заменить дубликаты файлов ссылками на сохраняемую копию (только в пределах одного тома). Место освобождается сразу; все пути продолжают работать.',
	'plans.include': 'Включить',
	'plans.include.twins': 'Папки-близнецы',
	'plans.include.included': 'Папки, содержащиеся в более крупной (тот же порог размера)',
	'plans.include.dupes': 'Дубликаты файлов',
	'plans.include.hint':
		'Сначала обрабатываются папки-близнецы; файлы внутри них не учитываются дважды.',
	'plans.size.any': 'любой размер',
	'plans.size.min': '≥ {size}',
	'plans.keep': 'Какую копию сохранить',
	'plans.prefer': 'Предпочитать копии в (по одному пути на строку, по порядку)',
	'plans.avoid': 'В первую очередь удалять копии в',
	'plans.tie': 'Иначе сохранить',
	'plans.tie.oldest': 'самую старую копию',
	'plans.tie.newest': 'самую новую копию',
	'plans.tie.shortest': 'самый короткий путь',
	'plans.avoid_copy_names': 'Не сохранять имена вида «photo (1).jpg» или «Копия …»',
	'plans.building': 'Составление…',
	'plans.build': 'Составить план',
	'plans.build.hint': 'Вы проверите каждую группу, прежде чем что-либо изменится.',
	'plans.yours': 'Ваши планы',
	'plans.col.plan': 'План',
	'plans.col.created': 'Создан',
	'plans.col.action': 'Действие',
	'plans.col.status': 'Состояние',
	'plans.col.groups': 'Группы',
	'plans.col.items': 'Элементы',
	'plans.col.space': 'Место',
	'plans.empty': 'Планов пока нет.',
	'plans.status.draft': 'черновик',
	'plans.status.executing': 'выполняется…',
	'plans.status.done': 'применён',
	'plans.status.partial': 'применён частично',
	'plans.status.undoing': 'отменяется…',
	'plans.status.undone': 'отменён',
	'plans.status.undo-partial': 'отменён частично',
	'plans.status.purged': 'очищен',

	'plan.title': 'План {id}',
	'plan.back': '← Планы',
	'plan.sub': '{action} · создан {ago} · <strong>{status}</strong>',
	'plan.to_reclaim': 'к освобождению',
	'plan.items_in_groups': {
		one: 'элементов в {n} группе',
		few: 'элементов в {n} группах',
		many: 'элементов в {n} группах',
		other: 'элементов в {n} группы'
	},
	'plan.readonly':
		'Хаб только для чтения: проверьте план здесь, затем выполните <code class="mono">gemello plan apply {id}</code> или перезапустите хаб с <code class="mono">--allow-actions</code>, чтобы применить его с этой страницы.',
	'plan.confirm': 'Подтвердить',
	'plan.retry': 'Повторить для оставшихся элементов',
	'plan.apply.quarantine': {
		one: 'Применить: в карантин {n} элемент',
		few: 'Применить: в карантин {n} элемента',
		many: 'Применить: в карантин {n} элементов',
		other: 'Применить: в карантин {n} элемента'
	},
	'plan.apply.hardlink': {
		one: 'Применить: жёсткая ссылка для {n} элемента',
		few: 'Применить: жёсткие ссылки для {n} элементов',
		many: 'Применить: жёсткие ссылки для {n} элементов',
		other: 'Применить: жёсткие ссылки для {n} элемента'
	},
	'plan.undo': 'Отменить',
	'plan.purge': 'Очистить карантин ({size})',
	'plan.delete': 'Удалить план',
	'plan.report': '{kind}: выполнено {done}, пропущено {skipped}, с ошибкой {failed} — {size}',
	'plan.kind.twin': 'Папки-близнецы',
	'plan.kind.included': 'Вложенная папка',
	'plan.kind.dupe': 'Дубликат файла',
	'plan.include': 'включить',
	'plan.keep_this': 'Сохранить эту копию',
	'plan.nothing': 'В этом плане нечего выполнять.',
	'plan.more': 'Показать больше групп',
	'plan.status.draft': 'Черновик — проверьте и примените',
	'plan.status.executing': 'Применяется…',
	'plan.status.done': 'Применён',
	'plan.status.partial': 'Применён частично',
	'plan.status.undoing': 'Отменяется…',
	'plan.status.undone': 'Отменён',
	'plan.status.undo-partial': 'Отменён частично',
	'plan.status.purged': 'Очищен — окончательно',
	'plan.op.keep': 'сохранить',
	'plan.op.quarantine': 'карантин',
	'plan.op.hardlink': 'жёсткая ссылка',
	'plan.item.planned': 'запланировано',
	'plan.item.done': 'выполнено',
	'plan.item.skipped': 'пропущено',
	'plan.item.failed': 'ошибка',
	'plan.item.undone': 'отменено',
	'plan.item.purged': 'очищено',
	'plan.job.execute': 'применение',
	'plan.job.undo': 'отмена',
	'plan.job.purge': 'очистка',
	'plan.confirm.execute': 'Применить план?',
	'plan.confirm.undo': 'Восстановить все элементы?',
	'plan.confirm.purge': 'Удалить карантин навсегда? Это действие нельзя отменить.',

	'similar.title': 'Похожие фото',
	'similar.intro':
		'Одна и та же фотография с изменённым размером, пересжатая, повёрнутая или слегка отредактированная: Gemello сравнивает, как выглядят фото, а не их байты. Точные копии перечислены в разделе «Дубликаты файлов».',
	'similar.analyse': 'Проанализировать фото',
	'similar.analyse_new': 'Проанализировать новые фото',
	'similar.running': 'Анализ фото… {done} / {total}',
	'similar.stats': {
		one: 'Проанализировано фото: <strong>{n}</strong>',
		few: 'Проанализировано фото: <strong>{n}</strong>',
		many: 'Проанализировано фото: <strong>{n}</strong>',
		other: 'Проанализировано фото: <strong>{n}</strong>'
	},
	'similar.undecodable': {
		one: '{n} нечитаемое',
		few: '{n} нечитаемых',
		many: '{n} нечитаемых',
		other: '{n} нечитаемых'
	},
	'similar.tolerance': 'Допуск',
	'similar.strict': 'Строго',
	'similar.loose': 'Свободно',
	'similar.groups': {
		one: '<strong>{n}</strong> группа похожих фото',
		few: '<strong>{n}</strong> группы похожих фото',
		many: '<strong>{n}</strong> групп похожих фото',
		other: '<strong>{n}</strong> группы похожих фото'
	},
	'similar.reclaimable': '{size} можно освободить, оставив только лучшую версию каждого',
	'similar.best': 'Лучшее качество',
	'similar.best_title': 'Наибольшее разрешение, затем наибольший размер файла',
	'similar.difference': 'Δ {n}',
	'similar.difference_title': 'Визуальное отличие от лучшей версии (0 = выглядит идентично)',
	'similar.copies': {
		one: '+{n} точная копия',
		few: '+{n} точные копии',
		many: '+{n} точных копий',
		other: '+{n} точной копии'
	},
	'similar.open': 'Открыть изображение целиком',
	'similar.none': 'При этом допуске похожих фото не найдено.',
	'similar.never':
		'Фото ещё не анализировались. Анализ читает каждое изображение один раз (JPEG, PNG, WebP, GIF, BMP, TIFF); последующие запуски проверяют только новые или изменённые.',
	'similar.remote_note': 'Фото на других узлах пока не анализируются.',

	'nodes.title': 'Узлы',
	'nodes.intro':
		'Другие устройства (NAS, другой компьютер) запускают <code class="mono">{cmd}</code>: они индексируют свои диски и отправляют сюда только метаданные и хеши, но никогда не содержимое файлов.',
	'nodes.add': 'Добавить узел',
	'nodes.found': 'Найдено в вашей сети',
	'nodes.found_intro':
		'Эти агенты сообщают о себе в локальной сети. Чтобы связать агента, введите код связывания, который он показывает (на QNAP: <em>QTS › Системные журналы</em>).',
	'nodes.code': 'Код связывания',
	'nodes.code_placeholder': 'ABCD-EFGH-IJKL-MNOP',
	'nodes.step_run':
		'На другом устройстве выполните <code class="mono">{cmd}</code> (или запустите Docker-образ <em>agent</em> на NAS).',
	'nodes.step_paste':
		'Скопируйте выведенную строку <code class="mono">{prefix}</code> и вставьте её сюда.',
	'nodes.pair': 'Связать',
	'nodes.pairing': 'Связывание…',
	'nodes.encrypted':
		'Соединение зашифровано, а оба устройства проходят проверку подлинности по идентификатору устройства.',
	'nodes.hub': 'Этот хаб',
	'nodes.device_id': 'ID устройства',
	'nodes.hub_hint':
		'Агенты отвечают только хабам, связанным с их токеном. Узлы синхронизируются каждые 15 минут.',
	'nodes.paired': 'Связано с {name}. Его индекс синхронизируется.',
	'nodes.confirm_remove':
		'Забыть {name} и всё, что с него проиндексировано? Его файлы не будут затронуты.',
	'nodes.sync': 'Синхронизировать',
	'nodes.rescan': 'Пересканировать',
	'nodes.remove': 'Удалить',
	'nodes.volumes': {
		one: '<strong>{n}</strong> том',
		few: '<strong>{n}</strong> тома',
		many: '<strong>{n}</strong> томов',
		other: '<strong>{n}</strong> тома'
	},
	'nodes.files': {
		one: '<strong>{n}</strong> файл',
		few: '<strong>{n}</strong> файла',
		many: '<strong>{n}</strong> файлов',
		other: '<strong>{n}</strong> файла'
	},
	'nodes.state.syncing': 'синхронизация',
	'nodes.state.scanning': 'сканирование',
	'nodes.last_sync': 'последняя синхронизация {ago}',
	'nodes.none': 'Узлов пока нет.',

	'system.title': 'Система',
	'system.intro': 'Состояние службы Gemello и её обновлений.',
	'system.not_supervised': 'Без контроля',
	'system.not_supervised_text':
		'Этот хаб (v{version}) работает без <code class="mono">{cmd}</code>: нет автоматического перезапуска, контроля работоспособности и обновлений.',
	'system.start_with':
		'Запускайте его через <code class="mono">{daemon}</code> вместо <code class="mono">{serve}</code>.',
	'system.service': 'Служба',
	'system.state.starting': 'Запуск',
	'system.state.running': 'Работает',
	'system.state.probation': 'Проверка новой версии',
	'system.state.restarting': 'Перезапуск',
	'system.state.degraded': 'Работает с ошибками',
	'system.state.updating': 'Обновление',
	'system.state.stopping': 'Остановка',
	'system.worker': 'v{version} · работает {uptime} · pid {pid}',
	'system.worker_down': 'рабочий процесс не запущен',
	'system.worker_down_exit': 'рабочий процесс не запущен — {exit}',
	'system.health': 'Работоспособность',
	'system.healthy': 'В норме',
	'system.not_responding': 'Не отвечает',
	'system.last_health': 'последняя проверка {ago}',
	'system.no_answer': 'ответа пока нет',
	'system.restarts': {
		one: '{n} перезапуск',
		few: '{n} перезапуска',
		many: '{n} перезапусков',
		other: '{n} перезапуска'
	},
	'system.ram': '{size} ОЗУ',
	'system.index': 'Индекс',
	'system.free': 'свободно {size}',
	'system.integrity.ok': 'целостность в порядке {ago}',
	'system.integrity.failed': 'целостность: {message}',
	'system.integrity.none': 'целостность ещё не проверялась',
	'system.updates': 'Обновления',
	'system.disabled': 'Отключены (<code class="mono">{flag}</code>).',
	'system.available': 'Доступна <strong>версия {version}</strong> {details}.',
	'system.released': '(выпущена {ago}, {source})',
	'system.schema_change':
		'Она обновляет формат индекса: перед этим создаётся резервная копия индекса, которая восстанавливается, если новая версия не заработает.',
	'system.up_to_date': 'Установлена последняя версия (v{version}).',
	'system.last_check': 'Последняя проверка {ago}.',
	'system.mode':
		'Режим: <strong>{mode}</strong>. Выпуски проверяются (подпись Ed25519, SHA-256), тестируются 60 с и автоматически откатываются при сбоях.',
	'system.policy.auto': 'автоматически',
	'system.policy.notify': 'спрашивать перед установкой',
	'system.policy.off': 'выключено',
	'system.no_source': 'Источник обновлений не настроен (<code class="mono">{flag}</code>).',
	'system.install': 'Установить {version}',
	'system.installing': 'Установка…',
	'system.check_now': 'Проверить сейчас',
	'system.checking': 'Проверка…',
	'system.versions': 'Версии',
	'system.current': 'текущая',
	'system.previous': 'предыдущая',
	'system.bootstrap': 'начальная',
	'system.blocked': 'сбой, заблокирована',
	'system.restart': 'Перезапустить службу',
	'system.rollback': 'Откатить до {version}',
	'system.events': 'События',

	'compare.head_title': 'Сравнение',
	'compare.title': 'Сравнение папок',
	'compare.intro':
		'Файлы сопоставляются по содержимому: переименованный или перемещённый файл всё равно считается присутствующим с обеих сторон.',
	'compare.left': 'Слева',
	'compare.right': 'Справа',
	'compare.swap': 'Поменять стороны',
	'compare.coverage': '<strong>{pct}</strong> левой папки уже есть справа',
	'compare.coverage_label': 'Покрытие левой папки правой',
	'compare.filter.diff': 'Различия',
	'compare.filter.same': 'Идентичные',
	'compare.filter.moved': 'Перемещённые / переименованные',
	'compare.filter.changed': 'Изменённые',
	'compare.filter.only_a': 'Только слева',
	'compare.filter.only_b': 'Только справа',
	'compare.filter.all': 'Все',
	'compare.status.same': 'Идентичен',
	'compare.status.moved': 'Перемещён или переименован',
	'compare.status.changed': 'Изменён',
	'compare.status.only_a': 'Только слева',
	'compare.status.only_b': 'Только справа',
	'compare.nothing': 'В этой категории ничего нет.',
	'compare.truncated': 'Показаны только первые строки.',
	'compare.comparing': 'Сравнение…',

	'search.title': 'Поиск',
	'search.intro': 'Имена, содержащие «{q}», на всех проиндексированных томах и узлах.',
	'search.remote': 'удалённый',
	'search.copies': { one: '{n} копия', few: '{n} копии', many: '{n} копий', other: '{n} копии' },
	'search.none': 'Ничего не найдено.',
	'search.limit': {
		one: 'Показаны первые результаты: {n}.',
		few: 'Показаны первые результаты: {n}.',
		many: 'Показаны первые результаты: {n}.',
		other: 'Показаны первые результаты: {n}.'
	},
	'search.searching': 'Поиск…',

	'empty.title': 'Пустые папки',
	'empty.intro':
		'Папки, в которых нет ни одного файла, — часто остатки прошлых реорганизаций. В списке только самая верхняя папка каждой ветки.',
	'empty.total': {
		one: '<strong>{n}</strong> пустая папка',
		few: '<strong>{n}</strong> пустые папки',
		many: '<strong>{n}</strong> пустых папок',
		other: '<strong>{n}</strong> пустой папки'
	},
	'empty.none': 'Пустых папок нет.'
};
export default messages;
