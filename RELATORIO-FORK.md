# Relatório do fork "zero bala" (ASP-J/anarlog)

Branch: `feat/joao-zero-bala` (push só em `origin` = ASP-J/anarlog; nenhum PR no upstream).
Alvo: `apps/desktop-gpui`, o mesmo binário nativo do Anarlog 2.0.2 instalado.

## O que mudou

### 1. Alterar nome
- **Lista**: botão direito na nota → **Alterar nome**. O título vira campo de texto na própria linha; Enter ou clicar fora salva, Esc cancela.
- **Cabeçalho**: o título agora fica sempre editável no cabeçalho (antes sumia depois da reunião, quando entram as abas) e ganhou um botão de lápis. Também há **Alterar nome** no menu "…" da nota.
- **Título automático**: quando o resumo termina e a nota ainda se chama "Untitled note"/vazia, a IA sugere e grava o título. Título digitado por você nunca é sobrescrito.

### 2. Chat com Claude ou Codex, sem chave de API
- Configurações → IA → provedor: novos itens **Claude Code (CLI)** e **Codex (CLI)**. Usam o `claude` e o `codex` já logados na máquina (`claude -p` / `codex exec`).
- Modelos: Claude Sonnet / Opus / Haiku; Codex usa o modelo padrão dele.
- O mesmo provedor atende chat, resumo, título e brief.
- Segurança: a transcrição é texto não confiável, então o CLI roda em diretório temporário vazio, com ambiente mínimo (chaves `ANTHROPIC_API_KEY`/`OPENAI_API_KEY` não são repassadas, para não cobrar em chave) e sem flags de bypass de permissão.
  - **Claude Code**: sem ferramentas, hooks, plugins, MCP nem configurações do usuário (`--safe-mode --restricted --tools ""`); a sessão real reporta lista de ferramentas vazia.
  - **Codex**: não tem modo "sem ferramentas". O fork desliga os recursos que executam comandos ou acessam outros apps (`shell_tool`, `code_mode_host`, `plugins`, `apps`, `browser_use`, `computer_use`, `in_app_browser`, busca web), ignora config e regras do usuário e mantém sandbox somente-leitura. No teste real ele não conseguiu ler um arquivo fora da pasta nem acessar a web. Ressalva: ele ainda enxerga os *nomes* das skills instaladas em `~/.codex`; se uma versão futura do Codex criar outro caminho de execução, o que segura é o sandbox somente-leitura (leitura de arquivos locais seria possível, escrita não).
- Erros do CLI aparecem como mensagem (ex.: "Claude Code: You've hit your weekly limit").
- Limite conhecido: pelo CLI o chat responde com o contexto da nota aberta (transcrição + resumo vão no prompt). As ferramentas de busca entre reuniões continuam só nos provedores por API.
- Os provedores por chave que já existiam (Anthropic, OpenAI, OpenRouter, Ollama, Custom OpenAI-compatível…) continuam lá.

### 3. Fim da reunião: resumo + decisões + próximas ações + mapa mental
- O resumo automático (formato Auto) agora sai em três seções: **Resumo**, **Decisões**, **Próximas ações**, no idioma configurado. Se você escrever seu próprio formato em Templates → Auto, ele prevalece.
- Nova aba **Mapa mental** na nota: árvore desenhada a partir do resumo (seções → ramos, itens → folhas). Acompanha edições e regenerações do resumo; não há dado novo no banco.
- Exportar: **Copiar Mermaid** (diagrama `mindmap`) e **Salvar Markdown** (lista aninhada + bloco Mermaid). O Mermaid é montado em código, não pela IA.

## Onde está o app

```
~/Applications/Anarlog Joao.app                      (bundle id com.asp-j.anarlog)
```

Cópia de `apps/desktop-gpui/target/fork/Anarlog Joao.app` (a pasta `target/` some se o worktree for apagado; a de `~/Applications` fica).

- Reconstruir: `apps/desktop-gpui/packaging/fork/build-fork.sh` (≈6 min depois da primeira vez).
- Dados: `~/Library/Application Support/anarlog-joao/` (começa **vazio**). O binário é compilado sem canal, então não consegue abrir o `app.db` real. `/Applications/Anarlog.app` e `~/Library/Application Support/anarlog` não foram tocados.
- O bundle não registra os links `anarlog://`, que continuam abrindo o app instalado.
- Assinatura ad-hoc: na primeira abertura o macOS pode pedir "Abrir mesmo assim" e vai pedir microfone/áudio de novo (é outro app para o sistema).

## Testes

- Suíte do `desktop-gpui`: `cargo test --locked` → 660 + 17 + 1 passando, 0 falhas. `cargo clippy --all-targets -- -D warnings` limpo.
- Novos testes: adaptador CLI (parser dos dois formatos com saída real capturada, ambiente limpo, prompt por stdin, erro, cancelamento, JSON estruturado), mapa mental (árvore, escape do Mermaid, layout), título automático.
- **CLIs reais, ponta a ponta** (chat + resumo + título, com transcrição de exemplo em português): passou com Codex e com Claude Code. Saídas em `docs-fork/teste-real-codex.md` e `docs-fork/teste-real-claude.md`. Para repetir:
  `ANARLOG_REAL_CLI=codex_cli cargo test --lib real_cli -- --ignored --nocapture`
- Isolamento conferido com os CLIs reais: lista de ferramentas/MCP/skills vazia, resposta em prosa normal (os hooks do usuário não entram), pedido de "crie um arquivo" não cria nada.
- O `.app` abre pelo Finder (`open`) e direto pelo binário com ambiente vazio; log de início sem erros; cria o perfil separado e não toca no `app.db` real (data de modificação inalterada).
- Sem canal compilado o app não se atualiza sozinho ("This build doesn't update itself") e não tem chaves de Sentry/PostHog embutidas (conferido no binário).
- O Mermaid exportado foi renderizado de verdade com o mermaid-cli, incluindo aspas, `#`, colchetes e chaves: `docs-fork/mermaid-exportado.png`.
- Testes sem tela (motor de UI do GPUI): "Alterar nome" pelo menu da linha abre o campo, mantém o foco, Backspace/Enter ficam no campo (não apaga a nota), Esc cancela; escolher Codex/Claude CLI em Configurações grava provedor e modelo.
- `node --test apps/desktop-gpui/parity/defaults.test.mjs` passa.

## Achados

- A conta padrão do Claude Code (`~/.claude`) estava no **limite semanal** (libera sáb 28/11 16h). Até lá o provedor Claude mostra esse erro; o Codex funciona. O teste real do Claude usou o perfil do Claude que o Orca usa.
- Build local exigiu `brew install cmake` (feito) e um shim do `swift` (Xcode 27 mudou o motor padrão do SwiftPM); o script já cuida disso.
- Sem `ai_language` configurado o resumo sai em inglês: escolha Português em Configurações.

## Mapa mental em Excalidraw no Obsidian (pedido adicional)

- Ao terminar o resumo automático do fim da reunião, o app grava no cofre:
  - `Excalidraw/Reuniões/AAAA-MM-DD - <título>.excalidraw.md` — desenho no formato do plugin Obsidian Excalidraw (`excalidraw-plugin: parsed`, `## Text Elements` com `texto ^id`, `## Drawing` com bloco `json` não comprimido). Tema no centro, um ramo por seção (Resumo/tópicos, Decisões, Próximas ações com o dono como rótulo, Questões em aberto), uma cor por ramo, fonte Excalifont.
  - `Excalidraw/Reuniões/AAAA-MM-DD - <título>.md` — nota com o resumo que embute o desenho (`![[….excalidraw]]`).
- **Nunca sobrescreve nem apaga**: se o nome já existe (desenho ou nota), usa sufixo ` (2)`, ` (3)`…; os arquivos são criados em modo "só se não existir". Coberto por teste.
- Configuração: na aba **Mapa mental** há o liga/desliga (`Obsidian: ligado`), o campo da pasta do cofre (padrão `/Users/joao/Documents/Meu obsidian`; Enter salva) e o botão **Salvar no Obsidian** (salva na hora, também para reuniões antigas). Se a pasta do cofre não existir, o salvamento automático não faz nada.
- O resumo automático ganhou a seção opcional de questões em aberto, e nas próximas ações o rótulo é o dono.
- O mapa dentro do app continua igual.
- Teste real: reunião importada no app → arquivos criados sozinhos no cofre → aberto no Obsidian como desenho (print 20). Ficaram no cofre os dois arquivos desse teste (`Excalidraw/Reuniões/2026-11-28 - Lançamento do aplicativo de notas…`); pode apagar.

## Teste visual (feito em 28/11, com o Mac destravado)

Prints em `docs-fork/prints/`:

| Print | O que mostra |
| --- | --- |
| `04-rename-header.png` | Lápis no cabeçalho: título selecionado para editar |
| `06-rowmenu.png` | Botão direito na lista: **Alterar nome** |
| `07-row-editing.png`, `08-row-typing.png` | Campo de edição na própria linha, digitando |
| `10-more-menu.png` | **Alterar nome** no menu "…" |
| `14-summary.png` | Resumo automático com Resumo / Decisões / Próximas ações, e título automático no cabeçalho e na lista |
| `17-chat-answer.png` | Chat respondendo pelo Codex CLI, sem chave de API |
| `22-mindmap-final.png` | Aba Mapa mental com exportações e a barra do Obsidian |
| `21-summary-final.png` | Resumo com a seção "Questões em aberto" |
| `25-menu-rename.png` | Título trocado pelo **Alterar nome** do menu "…" |
| `27-summary-title.png` | Primeira linha do resumo já com o título automático |
| `20-obsidian-excalidraw.png` | O desenho aberto no Obsidian |

Conferido na tela: renomear pelo cabeçalho e pela lista (grava no banco e atualiza a lista), importar transcrição `.vtt` → resumo sozinho → título automático ("Lançamento do aplicativo de notas") → aba Mapa mental → Copiar Mermaid → chat → arquivos no Obsidian.

Também conferido na tela: **Alterar nome** do menu "…" (foca o título, digita, Enter grava), a chave `Obsidian: ligado/desligado` (grava a configuração), e o sufixo ` (2)` no cofre real quando o nome já existe.

O teste visual achou e corrigiu três defeitos: a digitação não chegava ao campo de renomear da lista; a primeira linha do resumo continuava "Untitled note" depois do título automático (reconferido: corrigido); e **o fim de uma gravação ao vivo não gerava resumo sozinho** — o app só fazia isso depois de upload/importação. Agora, quando a gravação da nota aberta termina, o resumo (e título, mapa e Obsidian) é gerado se ainda não houver um. Esse caminho ao vivo foi lido e ligado no código, mas **não foi executado** (sem microfone/transcrição no app novo); vale só para a nota que estiver aberta quando a gravação termina.

## Pendente

- **Importar áudio com transcrição e gravação ao vivo**: não testado (inclusive o resumo automático ao fim da gravação ao vivo, ver acima). O app novo ainda não tem provedor de transcrição configurado (aviso "Transcription provider needed") nem permissão de microfone; isso pede escolhas e permissões do João (baixar modelo local ou escolher provedor; aceitar o pedido de microfone do macOS). O fim de reunião foi simulado importando a transcrição `.vtt`.
- **Dados de teste**: o perfil do app novo ficou com três notas de teste, e o cofre com quatro arquivos de teste em `Excalidraw/Reuniões/` (os dois pares "Lançamento do aplicativo de notas" e "… (2)"); pode apagar.
- **Disco**: a pasta de build `apps/desktop-gpui/target` chega a dezenas de GB no disco interno (apaguei a parte de debug; sobra a de release). Para tirar do disco interno: `rm -rf apps/desktop-gpui/target` (o app em `~/Applications` continua funcionando), ou reconstruir com `CARGO_TARGET_DIR=/Volumes/SSD960/devinho-saidas/anarlog-fork/target` (o script aceita; não testei compilar no SSD externo).
- **Repositório**: o relatório, os prints e o caminho padrão do cofre estão na branch enviada ao fork; se o fork for público, ficam públicos.
- **Onboarding**: para chegar à tela principal sem conceder permissões, marquei o onboarding como concluído e deixei Codex (CLI) + Português pré-configurados no perfil do app novo (`anarlog-joao`). As permissões de microfone/áudio serão pedidas quando gravar.
- **Claude Code**: a conta padrão estava no limite semanal até sáb 28/11 16h; no app o teste visual usou Codex. O Claude passou no teste ponta a ponta por código.
- **Dados reais no app novo**: começa vazio. Dá para levar uma cópia (`sqlite3 app.db ".backup ..."` para `anarlog-joao/library.sqlite`, app fechado), mas não foi feito nem testado; as gravações ficam em pasta diferente (`vault/`).
- **Cabeçalho em janela estreita**: não testado com a janela reduzida.
- **Excalidraw**: no lado esquerdo do desenho o alinhamento do texto é aproximado (largura estimada da fonte); a configuração do Obsidian fica na aba Mapa mental, não na tela de Configurações.
- **Rótulos**: os itens novos estão em português; o resto do app segue em inglês.
- **Modelo do Codex**: só "padrão" (o fork ignora o `config.toml` do usuário por segurança).
- Durante o teste visual, um comando de teclado meu foi parar no Orca em vez do app: o texto "Planejamento Q3" pode ter sido digitado no campo que estava em foco no Orca. Um arquivo temporário `anarlog-teste-reuniao.vtt` foi posto em `~/Downloads` para o seletor de arquivos e já foi removido.

## Reuniões copiadas para o Anarlog Joao (28/11)

- Os dois apps foram fechados; o diretório original `~/Library/Application Support/anarlog` só foi **lido**.
- Backup completo do original (1,3 GB) e do perfil de teste antigo em `/Volumes/SSD960/devinho-saidas/2026-11-28/anarlog-fork/` (`anarlog-original-backup/`, `anarlog-joao-perfil-de-teste-backup/`).
- Banco: copiei `app.db` + `-wal` + `-shm` para o SSD, fiz checkpoint e `.backup` **na cópia** (integridade ok) e instalei o resultado como `anarlog-joao/library.sqlite`. Gravações (`sessions/`, 1,2 GB) e `models/` foram clonadas com `cp -c` (clone APFS: arquivos independentes, sem ocupar espaço extra no disco interno) para `anarlog-joao/vault/sessions` e `anarlog-joao/models`.
- Só na cópia: onboarding marcado como feito, sincronização na nuvem desligada (`cloud_sync_enabled=false`, para a cópia nunca falar com a nuvem no lugar do original), abrir no login desligado, provedor de IA = Codex (CLI), Obsidian ligado. As migrações de esquema rodam sozinhas na cópia quando o app abre (abriu sem erro).
- As 3 notas de teste sumiram junto com o banco de teste (guardado no SSD).
- Conferido na tela: o Anarlog Joao lista as mesmas reuniões; a "Untitled note" de 27/11 abre com transcrição e player de **160:36**. O Anarlog original abre igual, com as mesmas 23 reuniões e 29 transcrições (mesmos tamanhos do backup).
- Prints dessa conferência têm conteúdo real das reuniões, então ficaram só no SSD (`prints-copia-reunioes/`), fora do repositório.
- Observações: as chaves de API e o login da conta ficam no Keychain do app original e não foram copiados (o app novo usa Codex/Claude CLI; a transcrição local Soniqo veio configurada). O app novo mostra um aviso de "gravação interrompida não recuperada" numa nota — é o mesmo pedaço pendente que existe no original; não cliquei em Descartar. A partir de agora os dois apps têm bancos separados: o que gravar num não aparece no outro.

## App em português (pt-BR)

- O app nativo não tinha tradução. Em vez de editar milhares de linhas (conflito certo a cada atualização do upstream), o fork traduz **na hora do build**: `packaging/fork/translate.py` troca os textos da interface pelo dicionário `packaging/fork/pt-BR.json` (2.535 textos), compila e devolve o código-fonte em inglês. Para acompanhar o upstream basta rebase/merge normal; textos novos aparecem em inglês até entrarem no dicionário (`translate.py missing src pt-BR.json` lista o que falta). `LANG_PACK=none` compila em inglês.
- Traduzidos: menus, abas (Resumo, Mapa mental, Anotações, Transcrição), configurações, avisos, chat ("Pergunte qualquer coisa"), datas relativas (Hoje, Ontem, há 2 dias, há uma semana) e datas no formato dia/mês.
- Cuidados: textos que também são dados (valores gravados, comparações) ficam em inglês; uma linha marcada `// i18n:keep` nunca é trocada; notas antigas chamadas "Untitled note" continuam com esse nome (é dado), as novas nascem "Nota sem título" e o título automático trata as duas formas.
- A tradução inicial foi feita em lote com o Codex CLI e conferida automaticamente (cada tradução ecoa o original; placeholders `{}` preservados). Não revisei os 2.535 textos um a um.
- Ainda em inglês: horas no formato AM/PM (há opção de 24h nas configurações), nomes de mês por extenso em poucos lugares, nomes de produtos/provedores, alguns textos longos montados em pedaços, e os menus do sistema (barra de menus do macOS).
- Print: `docs-fork/prints/42-pt-br-configuracoes.png`. Os prints com notas reais ficaram só no SSD (`prints-pt-br/`).

## Manter o fork atualizado com o upstream

```sh
git fetch upstream
git checkout main && git merge --ff-only upstream/main && git push origin main
git checkout feat/joao-zero-bala && git rebase main      # ou: git merge main
apps/desktop-gpui/packaging/fork/build-fork.sh
```

Pontos de conflito prováveis no rebase: `workspace/open_note.rs` (cabeçalho e abas), `workspace/library.rs` (menu da linha) e `product/provider_catalog.rs`. O resto do fork está em arquivos novos (`meeting/cli_provider.rs`, `workspace/open_note/mindmap.rs`, `packaging/fork/`).

## Conferência final (28/11, 14h)

- Branch `feat/joao-zero-bala` limpa e igual a `origin` (commit `8716bd328e`); `~/Applications/Anarlog Joao.app` é o build das 13:25 com esse código.
- `/Applications/Anarlog.app` aparece como **2.0.3**: foi o atualizador oficial do próprio app (às 13:02, deixando `Anarlog.previous-…` ao lado), não o fork. O fork continua baseado no código 2.0.2 + `main` do upstream do dia 27/11; para alinhar, siga a seção acima.

## Atualização com o upstream (28/11, noite)

- Merge de `upstream/main` (Desktop **2.0.3** + alinhamento de PostHog/Sentry do app nativo). Conflitos em `meeting/tests.rs` (ficaram os dois testes) e `open_note/summary.rs` (o resumo automático usa a função nova do upstream e continua exportando o mapa mental).
- PostHog e Sentry seguem desligados no fork: os dois só iniciam com canal compilado **e** chave embutida, e o build do fork não tem nenhum dos dois. O `build-fork.sh` agora apaga `ANARLOG_CHANNEL`, `POSTHOG_API_KEY` e `SENTRY_DSN` do ambiente antes de compilar.
- `cargo test --locked` → 669 + 17 + 1 passando; `cargo clippy --locked --all-targets -- -D warnings` limpo. Os testes precisam do `packaging/fork/swift-shim` no `PATH` (senão as pontes Swift não linkam no Xcode 27).
- Dicionário pt-BR: nenhum texto novo de interface faltando depois do merge.
- O app passa a ser montado como 2.0.3; cópia do app e do banco anteriores em `/Volumes/SSD960/devinho-saidas/2026-11-28/anarlog-fork/merge-upstream/backup-antes/`.

## Merge do upstream 2.0.4 (29/11)

- Merge de `upstream/main` (Desktop **2.0.4**, inclui a remoção do Tauri). As mudanças do fork já ficavam só em `apps/desktop-gpui`, então não houve porte: 11 conflitos em 5 arquivos.
- O resumo ao fim da gravação ao vivo agora é o do upstream (`SummaryJobs`); o título automático e a exportação para o Obsidian continuam, ligados ao evento de resumo concluído (`finish_summary`).
- Modelos de Claude/Codex continuam na lista de modelos, na frente da lista dinâmica nova do upstream.
- Português: o catálogo `.po` `pt` do upstream tem só 16 de 1629 textos traduzidos, então o pacote `pt-BR.json` segue sendo a tradução real (+154 textos novos).
- `build-fork.sh` passou a ler ícones e entitlements de `apps/desktop-gpui/packaging` (as pastas de `apps/desktop/src-tauri` não existem mais) e monta 2.0.4.
- Testes: 934 + 23 + 1 passando; o único que falha é `macos_spellchecker_flags_obvious_misspelling_and_returns_suggestions` (o corretor do macOS não devolve sugestões neste ambiente; não tem relação com o merge). `cargo clippy --all-targets -- -D warnings` limpo.
- Compilar no SSD externo não funciona (exFAT cria arquivos `._*.metal` que quebram o build do MLX): o build fica em `apps/desktop-gpui/target`; só os logs vão para o SSD.

## Merge do upstream (30/11)

- Merge de `upstream/main` (e933b74bdd, 26 commits: máquinas de estado explícitas em transcribe-proxy/db-migrate/Stripe/mobile/GPUI, cantos arredondados, correções de provedores, import Opus/WebM). Um conflito só, nos `use` de `workspace/library.rs` (ficaram o `TextInput` do fork e o `radius` do upstream); sem porte de código.
- Dicionário pt-BR: +7 textos novos (recuperação de gravação, URL de provedor, NVIDIA NIM). O teste `parity/defaults.test.mjs` não existe mais no upstream.
- `cargo clippy --locked --all-targets -- -D warnings` limpo; `cargo test --locked`: 987 + 23 + 1 passando, ignorando `macos_spellchecker_flags_obvious_misspelling_and_returns_suggestions` (corretor do macOS sem sugestões neste ambiente, falha igual antes do merge).
- App reconstruído como 2.0.4 em `~/Applications/Anarlog Joao.app` (abre e fecha sem erro); versão anterior guardada no SSD em `devinho-saidas/2026-11-30/anarlog-fork/`.
