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

- Suíte do `desktop-gpui`: `cargo test --locked` → 658 + 17 + 1 passando, 0 falhas. `cargo clippy --all-targets -- -D warnings` limpo.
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

## Pendente

- **Teste visual no app e prints**: não foi possível. A tela do Mac estava bloqueada/dormindo durante todo o trabalho (madrugada de 28/11), então nem o controle de interface nem captura de tela funcionam (a captura sai preta). O que falta conferir com os olhos:
  1. campo de renomear na lista (foco ao abrir, salvar ao clicar fora);
  2. "Alterar nome" no menu "…" e o lápis: foco fica no título;
  3. cabeçalho com janela estreita (título + abas);
  4. desenho e rolagem do Mapa mental;
  5. importar áudio e transcrever (precisa escolher/baixar um modelo de transcrição no app novo);
  6. pedido de permissão de microfone do app novo.
  Arquivos prontos para esse teste: `reuniao.vtt` e `reuniao.wav` (fala em português gerada com `say`) em `~/Library/Application Support/orca/chat-scratch/decba40c1cacd0d8d69b1eb9e05fe40a/teste/`.
  Roteiro: abrir `~/Applications/Anarlog Joao.app` → Configurações → IA → escolher **Codex (CLI)** (ou Claude depois de sáb 16h) e idioma Português → nova nota → menu "…" → Upload transcript → `reuniao.vtt` → o resumo aparece sozinho, o título muda e surge a aba **Mapa mental**.
- **Dados reais no app novo**: começa vazio. Dá para levar uma cópia (`sqlite3 app.db ".backup ..."` para `anarlog-joao/library.sqlite`, app fechado), mas não foi feito nem testado; as gravações ficam em pasta diferente (`vault/`).
- **Rótulos**: os itens novos estão em português ("Alterar nome", "Mapa mental", "Copiar Mermaid", "Salvar Markdown"); o resto do app segue em inglês.
- **Modelo do Codex**: só "padrão" (o fork ignora o `config.toml` do usuário por segurança, então não herda o modelo escolhido lá).
- Comportamento herdado do upstream a observar: editar a primeira linha do resumo renomeia a nota.

## Manter o fork atualizado com o upstream

```sh
git fetch upstream
git checkout main && git merge --ff-only upstream/main && git push origin main
git checkout feat/joao-zero-bala && git rebase main      # ou: git merge main
apps/desktop-gpui/packaging/fork/build-fork.sh
```

Pontos de conflito prováveis no rebase: `workspace/open_note.rs` (cabeçalho e abas), `workspace/library.rs` (menu da linha) e `product/provider_catalog.rs`. O resto do fork está em arquivos novos (`meeting/cli_provider.rs`, `workspace/open_note/mindmap.rs`, `packaging/fork/`).
