// Portuguese translation.
import type { Messages } from '../i18n.svelte.ts';

const messages: Messages = {
	'nav.overview': 'Visão geral',
	'nav.map': 'Mapa de duplicatas',
	'nav.twins': 'Pastas gêmeas',
	'nav.dupes': 'Arquivos duplicados',
	'nav.similar': 'Fotos semelhantes',
	'nav.plans': 'Planos',
	'nav.nodes': 'Nós',
	'nav.system': 'Sistema',
	'nav.update_available': 'Atualização disponível',
	'search.placeholder': 'Pesquisar arquivos e pastas…',
	'search.label': 'Pesquisar',
	'lang.label': 'Idioma',
	'login.intro':
		'Este hub pode ser acessado pela rede: digite a chave de acesso. Ela é exibida quando o hub inicia (em um QNAP: <em>QTS › Logs do sistema</em>).',
	'login.key': 'Chave de acesso',
	'login.open': 'Abrir',
	'login.qts': 'Entrar no QTS',
	'login.qts_intro':
		'Conectado ao QTS como administrador deste NAS? O Gemello abre sem a chave: entre no QTS e depois volte aqui.',
	'login.qts_retry': 'Já entrei',
	'login.or_key': 'Ou digite a chave de acesso:',
	'common.never': 'nunca',
	'common.loading': 'Carregando…',
	'common.cancel': 'Cancelar',
	'common.close': 'Fechar',
	'common.save': 'Salvar',
	'common.retry': 'Tentar novamente',
	'common.files': { one: '{n} arquivo', many: '{n} arquivos', other: '{n} arquivos' },
	'common.folders': { one: '{n} pasta', many: '{n} pastas', other: '{n} pastas' },

	'overview.title': 'Visão geral',
	'overview.last_analysis': 'Última análise {when}',
	'overview.unreachable': 'Hub inacessível: {error}',
	'overview.empty_title': 'Nada indexado ainda',
	'overview.empty_body':
		'Execute <code class="mono">gemello scan /path/to/folder</code> e recarregue esta página.',
	'overview.indexed': 'Indexado',
	'overview.indexed_hint': {
		one: '{files} arquivos em {n} volume',
		many: '{files} arquivos em {n} volumes',
		other: '{files} arquivos em {n} volumes'
	},
	'overview.tile_twins': 'Pastas gêmeas',
	'overview.twins_hint': {
		one: '{n} grupo de pastas ≥ 1 MiB',
		many: '{n} grupos de pastas ≥ 1 MiB',
		other: '{n} grupos de pastas ≥ 1 MiB'
	},
	'overview.tile_dupes': 'Arquivos duplicados',
	'overview.dupes_hint': {
		one: '{n} grupo · {pct} do indexado',
		many: '{n} grupos · {pct} do indexado',
		other: '{n} grupos · {pct} do indexado'
	},
	'overview.cta_title': 'Pronto para liberar espaço?',
	'overview.cta_text':
		'Crie um plano a partir das pastas gêmeas, das pastas incluídas e dos arquivos duplicados acima de 1 MiB. Você revisa cada grupo; nada é movido até você aplicá-lo, e tudo pode ser desfeito.',
	'overview.building': 'Criando…',
	'overview.clean_up': 'Limpar',
	'overview.included_link': 'Pastas incluídas em outras →',
	'overview.empty_link': {
		one: '{n} pasta vazia →',
		many: '{n} pastas vazias →',
		other: '{n} pastas vazias →'
	},
	'overview.volumes': 'Volumes',
	'overview.col_volume': 'Volume',
	'overview.col_status': 'Status',
	'overview.col_files': 'Arquivos',
	'overview.col_size': 'Tamanho',
	'overview.col_identity': 'Identidade',
	'overview.removable': 'removível',
	'overview.on_node': 'em {node}',
	'overview.online': 'online',
	'overview.largest_twins': 'Maiores pastas gêmeas',
	'overview.largest_dupes': 'Maiores arquivos duplicados',
	'overview.see_all': 'Ver tudo →',
	'overview.no_twins': 'Nenhuma pasta gêmea.',
	'overview.no_dupes': 'Nenhum arquivo duplicado.',

	'map.title': 'Mapa de duplicatas',
	'map.intro':
		'A área indica o tamanho e a cor, a parte do conteúdo que também existe em outro lugar. Clique em uma pasta para ampliar.',
	'map.volume': 'Volume',
	'map.not_found': 'Pasta não encontrada — execute `gemello analyze`.',
	'map.path': 'Caminho',
	'map.dup_stats': '{size} em arquivos duplicados ({pct})',
	'map.tile_label': '{name}, {size}, {pct} duplicado',
	'map.no_files': 'Esta pasta não contém arquivos.',
	'map.legend_max': '{pct} duplicado',
	'map.tip_dup': '{size} duplicados ({pct})',

	'twins.title': 'Pastas gêmeas',
	'twins.intro':
		'Pastas com os mesmos arquivos. Cópias <em>idênticas</em> também têm os mesmos nomes e a mesma estrutura; <em>mesmo conteúdo</em> significa que os arquivos foram renomeados ou reorganizados (as letras marcam cada estrutura). Pastas <em>incluídas</em> estão inteiramente contidas em uma maior.',
	'twins.tab_twins': 'Gêmeas',
	'twins.tab_included': 'Incluídas',
	'twins.note':
		'Os grupos podem se sobrepor (uma pasta e sua subpasta podem aparecer em grupos diferentes): os planos calculam a economia exata.',
	'twins.included_note':
		'Uma pasta dispersa pode conter subpastas que estão inteiras em outro lugar: as duas são listadas.',

	'dupes.title': 'Arquivos duplicados',
	'dupes.intro':
		'Arquivos com conteúdo idêntico (BLAKE3), onde quer que estejam. Links físicos contam uma vez só.',

	'groups.count_folders': {
		one: '<strong>{n}</strong> grupo de pastas',
		many: '<strong>{n}</strong> grupos de pastas',
		other: '<strong>{n}</strong> grupos de pastas'
	},
	'groups.count_included': {
		one: '<strong>{n}</strong> grupo de pastas incluídas',
		many: '<strong>{n}</strong> grupos de pastas incluídas',
		other: '<strong>{n}</strong> grupos de pastas incluídas'
	},
	'groups.count_files': {
		one: '<strong>{n}</strong> grupo de arquivos',
		many: '<strong>{n}</strong> grupos de arquivos',
		other: '<strong>{n}</strong> grupos de arquivos'
	},
	'groups.reclaimable': '<strong>{size}</strong> recuperáveis',
	'groups.size': 'Tamanho',
	'groups.any_size': 'qualquer tamanho',
	'groups.at_least': '≥ {size}',
	'groups.nothing': 'Nada encontrado.',
	'groups.hidden': {
		one: '{n} grupo menor está oculto pelo filtro de tamanho.',
		many: '{n} grupos menores estão ocultos pelo filtro de tamanho.',
		other: '{n} grupos menores estão ocultos pelo filtro de tamanho.'
	},
	'groups.show_all': 'Mostrar todos os tamanhos',
	'groups.show_more': {
		one: 'Mostrar mais {n}',
		many: 'Mostrar mais {n}',
		other: 'Mostrar mais {n}'
	},

	'card.reclaimable': '{size} recuperáveis',
	'card.identical': 'Cópias idênticas',
	'card.same_content': {
		one: 'Mesmo conteúdo · {n} estrutura',
		many: 'Mesmo conteúdo · {n} estruturas',
		other: 'Mesmo conteúdo · {n} estruturas'
	},
	'card.remote': 'remoto',
	'card.offline': 'offline',
	'card.compare': 'Comparar lado a lado →',
	'card.copies': { one: '{n} cópia', many: '{n} cópias', other: '{n} cópias' },
	'card.hardlink': 'link físico',
	'card.hardlink_title': 'Compartilha seus dados com outra cópia',
	'card.contained': 'Contida em outra pasta',
	'card.scattered': 'Copiada em outro lugar, dispersa',
	'card.folder': 'pasta',
	'card.inside': '⊂ dentro de',
	'card.share_of_it': '{pct} dela',
	'card.scattered_note':
		'Cada arquivo desta pasta já existe em outro lugar, mas não reunido em uma única pasta.',

	'plans.title': 'Planos',
	'plans.intro':
		'Um plano escolhe uma cópia para manter em cada grupo e decide o que fazer com as outras. Nada acontece até você aplicá-lo, e uma quarentena pode ser desfeita até ser purgada.',
	'plans.new': 'Novo plano',
	'plans.action': 'Ação',
	'plans.action.quarantine': 'Quarentena',
	'plans.action.quarantine_desc':
		'Mover as cópias para <code class="mono">.gemello-quarantine</code> no mesmo volume. Reversível; o espaço é liberado ao purgar.',
	'plans.action.hardlink': 'Links físicos',
	'plans.action.hardlink_desc':
		'Substituir arquivos duplicados por links para a cópia mantida (somente no mesmo volume). Libera espaço na hora; todos os caminhos continuam funcionando.',
	'plans.include': 'Incluir',
	'plans.include.twins': 'Pastas gêmeas',
	'plans.include.included': 'Pastas contidas em uma maior (mesmo limite de tamanho)',
	'plans.include.dupes': 'Arquivos duplicados',
	'plans.include.hint':
		'As pastas gêmeas são tratadas primeiro; os arquivos dentro delas não são contados duas vezes.',
	'plans.size.any': 'qualquer tamanho',
	'plans.size.min': '≥ {size}',
	'plans.keep': 'Qual cópia manter',
	'plans.prefer': 'Preferir cópias em (um caminho por linha, em ordem)',
	'plans.avoid': 'Remover primeiro as cópias em',
	'plans.tie': 'Caso contrário, manter',
	'plans.tie.oldest': 'a cópia mais antiga',
	'plans.tie.newest': 'a cópia mais recente',
	'plans.tie.shortest': 'o caminho mais curto',
	'plans.avoid_copy_names': 'Evitar manter nomes como “foto (1).jpg” ou “Cópia de …”',
	'plans.building': 'Criando…',
	'plans.build': 'Criar plano',
	'plans.build.hint': 'Você vai revisar cada grupo antes que qualquer coisa seja alterada.',
	'plans.yours': 'Seus planos',
	'plans.col.plan': 'Plano',
	'plans.col.created': 'Criado',
	'plans.col.action': 'Ação',
	'plans.col.status': 'Status',
	'plans.col.groups': 'Grupos',
	'plans.col.items': 'Itens',
	'plans.col.space': 'Espaço',
	'plans.empty': 'Nenhum plano ainda.',
	'plans.status.draft': 'rascunho',
	'plans.status.executing': 'em andamento…',
	'plans.status.done': 'aplicado',
	'plans.status.partial': 'aplicado em parte',
	'plans.status.undoing': 'desfazendo…',
	'plans.status.undone': 'desfeito',
	'plans.status.undo-partial': 'desfeito em parte',
	'plans.status.purged': 'purgado',

	'plan.title': 'Plano {id}',
	'plan.back': '← Planos',
	'plan.sub': '{action} · criado {ago} · <strong>{status}</strong>',
	'plan.to_reclaim': 'a recuperar',
	'plan.items_in_groups': {
		one: 'itens em {n} grupo',
		many: 'itens em {n} grupos',
		other: 'itens em {n} grupos'
	},
	'plan.readonly':
		'Hub somente leitura: revise o plano aqui e depois execute <code class="mono">gemello plan apply {id}</code>, ou reinicie o hub com <code class="mono">--allow-actions</code> para aplicá-lo nesta página.',
	'plan.confirm': 'Confirmar',
	'plan.retry': 'Tentar novamente os itens restantes',
	'plan.apply.quarantine': {
		one: 'Aplicar: colocar {n} item em quarentena',
		many: 'Aplicar: colocar {n} itens em quarentena',
		other: 'Aplicar: colocar {n} itens em quarentena'
	},
	'plan.apply.hardlink': {
		one: 'Aplicar: substituir {n} item por link físico',
		many: 'Aplicar: substituir {n} itens por links físicos',
		other: 'Aplicar: substituir {n} itens por links físicos'
	},
	'plan.undo': 'Desfazer',
	'plan.purge': 'Purgar a quarentena ({size})',
	'plan.delete': 'Excluir plano',
	'plan.report': '{kind}: {done} concluídos, {skipped} ignorados, {failed} com falha — {size}',
	'plan.kind.twin': 'Pastas gêmeas',
	'plan.kind.included': 'Pasta incluída',
	'plan.kind.dupe': 'Arquivo duplicado',
	'plan.include': 'incluir',
	'plan.keep_this': 'Manter esta cópia',
	'plan.nothing': 'Este plano não tem nada a fazer.',
	'plan.more': 'Mostrar mais grupos',
	'plan.status.draft': 'Rascunho — revise e depois aplique',
	'plan.status.executing': 'Aplicando…',
	'plan.status.done': 'Aplicado',
	'plan.status.partial': 'Aplicado em parte',
	'plan.status.undoing': 'Desfazendo…',
	'plan.status.undone': 'Desfeito',
	'plan.status.undo-partial': 'Desfeito em parte',
	'plan.status.purged': 'Purgado — definitivo',
	'plan.op.keep': 'manter',
	'plan.op.quarantine': 'quarentena',
	'plan.op.hardlink': 'link físico',
	'plan.item.planned': 'previsto',
	'plan.item.done': 'concluído',
	'plan.item.skipped': 'ignorado',
	'plan.item.failed': 'com falha',
	'plan.item.undone': 'desfeito',
	'plan.item.purged': 'purgado',
	'plan.job.execute': 'Aplicação',
	'plan.job.undo': 'Desfazer',
	'plan.job.purge': 'Purga',
	'plan.confirm.execute': 'Aplicar o plano?',
	'plan.confirm.undo': 'Restaurar todos os itens?',
	'plan.confirm.purge': 'Excluir a quarentena para sempre? Isso não pode ser desfeito.',

	'similar.title': 'Fotos semelhantes',
	'similar.intro':
		'A mesma imagem redimensionada, recomprimida, girada ou levemente editada: o Gemello compara a aparência das fotos, não os bytes. Cópias exatas aparecem em arquivos duplicados.',
	'similar.analyse': 'Analisar fotos',
	'similar.analyse_new': 'Analisar fotos novas',
	'similar.running': 'Analisando fotos… {done} / {total}',
	'similar.stats': {
		one: '<strong>{n}</strong> foto analisada',
		many: '<strong>{n}</strong> fotos analisadas',
		other: '<strong>{n}</strong> fotos analisadas'
	},
	'similar.undecodable': { one: '{n} ilegível', many: '{n} ilegíveis', other: '{n} ilegíveis' },
	'similar.tolerance': 'Tolerância',
	'similar.strict': 'Rigorosa',
	'similar.loose': 'Ampla',
	'similar.groups': {
		one: '<strong>{n}</strong> grupo de fotos semelhantes',
		many: '<strong>{n}</strong> grupos de fotos semelhantes',
		other: '<strong>{n}</strong> grupos de fotos semelhantes'
	},
	'similar.reclaimable': '{size} recuperáveis mantendo apenas a melhor versão de cada uma',
	'similar.best': 'Melhor qualidade',
	'similar.best_title': 'Maior resolução e, depois, maior arquivo',
	'similar.difference': 'Δ {n}',
	'similar.difference_title':
		'Diferença visual em relação à melhor versão (0 = visualmente idêntica)',
	'similar.copies': {
		one: '+{n} cópia exata',
		many: '+{n} cópias exatas',
		other: '+{n} cópias exatas'
	},
	'similar.open': 'Abrir a imagem completa',
	'similar.none': 'Nenhuma foto semelhante encontrada com esta tolerância.',
	'similar.never':
		'As fotos ainda não foram analisadas. A análise lê cada imagem uma vez (JPEG, PNG, WebP, GIF, BMP, TIFF); as próximas análises só verificam as novas ou modificadas.',
	'similar.remote_note': 'As fotos em outros nós ainda não são analisadas.',

	'nodes.title': 'Nós',
	'nodes.intro':
		'Outras máquinas (um NAS, outro computador) executam <code class="mono">{cmd}</code>: elas indexam os próprios discos e enviam para cá apenas metadados e impressões digitais, nunca o conteúdo dos arquivos.',
	'nodes.add': 'Adicionar um nó',
	'nodes.found': 'Encontrados na sua rede',
	'nodes.found_intro':
		'Estes agentes se anunciam na rede local. Digite o código de pareamento exibido pelo agente (em um QNAP: <em>QTS › Logs do sistema</em>) para pareá-lo.',
	'nodes.code': 'Código de pareamento',
	'nodes.code_placeholder': 'ABCD-EFGH-IJKL-MNOP',
	'nodes.step_run':
		'Na outra máquina, execute <code class="mono">{cmd}</code> (ou a imagem Docker <em>agent</em> em um NAS).',
	'nodes.step_paste': 'Copie a linha <code class="mono">{prefix}</code> que ela exibe e cole aqui.',
	'nodes.pair': 'Parear',
	'nodes.pairing': 'Pareando…',
	'nodes.encrypted':
		'A conexão é criptografada e as duas máquinas são autenticadas pelo ID do dispositivo.',
	'nodes.hub': 'Este hub',
	'nodes.device_id': 'ID do dispositivo',
	'nodes.hub_hint':
		'Os agentes só respondem a hubs pareados com o token deles. Os nós são sincronizados a cada 15 minutos.',
	'nodes.paired': 'Pareado com {name}. O índice dele está sendo sincronizado.',
	'nodes.confirm_remove':
		'Esquecer {name} e tudo o que foi indexado nele? Os arquivos não são alterados.',
	'nodes.sync': 'Sincronizar',
	'nodes.rescan': 'Reanalisar',
	'nodes.remove': 'Remover',
	'nodes.volumes': {
		one: '<strong>{n}</strong> volume',
		many: '<strong>{n}</strong> volumes',
		other: '<strong>{n}</strong> volumes'
	},
	'nodes.files': {
		one: '<strong>{n}</strong> arquivo',
		many: '<strong>{n}</strong> arquivos',
		other: '<strong>{n}</strong> arquivos'
	},
	'nodes.state.syncing': 'sincronizando',
	'nodes.state.scanning': 'analisando',
	'nodes.last_sync': 'última sincronização {ago}',
	'nodes.none': 'Nenhum nó ainda.',

	'system.title': 'Sistema',
	'system.intro': 'Saúde do serviço Gemello e suas atualizações.',
	'system.not_supervised': 'Sem supervisão',
	'system.not_supervised_text':
		'Este hub (v{version}) roda sem <code class="mono">{cmd}</code>: sem reinício automático, monitoramento de saúde nem atualizações.',
	'system.start_with':
		'Inicie-o com <code class="mono">{daemon}</code> em vez de <code class="mono">{serve}</code>.',
	'system.service': 'Serviço',
	'system.state.starting': 'Iniciando',
	'system.state.running': 'Em execução',
	'system.state.probation': 'Testando a nova versão',
	'system.state.restarting': 'Reiniciando',
	'system.state.degraded': 'Degradado',
	'system.state.updating': 'Atualizando',
	'system.state.stopping': 'Parando',
	'system.worker': 'v{version} · ativo há {uptime} · pid {pid}',
	'system.worker_down': 'processo parado',
	'system.worker_down_exit': 'processo parado — {exit}',
	'system.health': 'Saúde',
	'system.healthy': 'Saudável',
	'system.not_responding': 'Não responde',
	'system.last_health': 'última verificação {ago}',
	'system.no_answer': 'ainda sem resposta',
	'system.restarts': { one: '{n} reinício', many: '{n} reinícios', other: '{n} reinícios' },
	'system.ram': '{size} de RAM',
	'system.index': 'Índice',
	'system.free': '{size} livres',
	'system.integrity.ok': 'integridade ok {ago}',
	'system.integrity.failed': 'integridade: {message}',
	'system.integrity.none': 'integridade ainda não verificada',
	'system.updates': 'Atualizações',
	'system.disabled': 'Desativadas (<code class="mono">{flag}</code>).',
	'system.available': 'A <strong>versão {version}</strong> está disponível {details}.',
	'system.released': '(lançada {ago}, {source})',
	'system.schema_change':
		'Ela atualiza o formato do índice: o índice é copiado antes e restaurado se a nova versão falhar.',
	'system.up_to_date': 'Atualizado (v{version}).',
	'system.last_check': 'Última verificação {ago}.',
	'system.mode':
		'Modo: <strong>{mode}</strong>. As versões são verificadas (assinatura Ed25519, SHA-256), testadas por 60 s e revertidas automaticamente se houver problema.',
	'system.policy.auto': 'automático',
	'system.policy.notify': 'perguntar antes de instalar',
	'system.policy.off': 'desativado',
	'system.no_source':
		'Nenhuma fonte de atualização configurada (<code class="mono">{flag}</code>).',
	'system.install': 'Instalar a versão {version}',
	'system.installing': 'Instalando…',
	'system.check_now': 'Verificar agora',
	'system.checking': 'Verificando…',
	'system.versions': 'Versões',
	'system.current': 'atual',
	'system.previous': 'anterior',
	'system.bootstrap': 'inicial',
	'system.blocked': 'com falha, bloqueada',
	'system.restart': 'Reiniciar o serviço',
	'system.rollback': 'Voltar para a versão {version}',
	'system.events': 'Eventos',

	'compare.head_title': 'Comparar',
	'compare.title': 'Comparar pastas',
	'compare.intro':
		'Os arquivos são pareados pelo conteúdo: um arquivo renomeado ou movido conta como presente nos dois lados.',
	'compare.left': 'Esquerda',
	'compare.right': 'Direita',
	'compare.swap': 'Inverter lados',
	'compare.coverage': '<strong>{pct}</strong> da pasta da esquerda já existe na da direita',
	'compare.coverage_label': 'Cobertura da pasta da esquerda pela da direita',
	'compare.filter.diff': 'Diferenças',
	'compare.filter.same': 'Idênticos',
	'compare.filter.moved': 'Movidos / renomeados',
	'compare.filter.changed': 'Alterados',
	'compare.filter.only_a': 'Só à esquerda',
	'compare.filter.only_b': 'Só à direita',
	'compare.filter.all': 'Todos',
	'compare.status.same': 'Idêntico',
	'compare.status.moved': 'Movido ou renomeado',
	'compare.status.changed': 'Alterado',
	'compare.status.only_a': 'Só à esquerda',
	'compare.status.only_b': 'Só à direita',
	'compare.nothing': 'Nada nesta categoria.',
	'compare.truncated': 'Mostrando apenas as primeiras linhas.',
	'compare.comparing': 'Comparando…',

	'search.title': 'Pesquisa',
	'search.intro': 'Nomes que contêm “{q}”, em todos os volumes e nós indexados.',
	'search.remote': 'remoto',
	'search.copies': { one: '{n} cópia', many: '{n} cópias', other: '{n} cópias' },
	'search.none': 'Nada encontrado.',
	'search.limit': {
		one: 'Primeiro resultado.',
		many: 'Primeiros {n} resultados.',
		other: 'Primeiros {n} resultados.'
	},
	'search.searching': 'Pesquisando…',

	'empty.title': 'Pastas vazias',
	'empty.intro':
		'Pastas sem nenhum arquivo abaixo delas, muitas vezes deixadas por reorganizações antigas. Só a mais alta de cada ramo é listada.',
	'empty.total': {
		one: '<strong>{n}</strong> pasta vazia',
		many: '<strong>{n}</strong> pastas vazias',
		other: '<strong>{n}</strong> pastas vazias'
	},
	'empty.none': 'Nenhuma pasta vazia.'
};
export default messages;
