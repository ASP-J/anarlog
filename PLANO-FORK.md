# Plano do fork (ASP-J/anarlog) — "zero bala"

Alvo: `apps/desktop-gpui` (o app 2.0.2 instalado é o binário GPUI; `gpui-takeover.json` confirma).
Branch: `feat/joao-zero-bala`. Push só em `origin` (ASP-J). Nenhum PR no upstream.

## O que já existe (investigação)

| Pedido | Estado no código |
| --- | --- |
| Renomear | O título no cabeçalho da nota já é um campo editável (`open_note.rs`, `rename_session`), mas não parece botão. O menu de contexto da lista (`library.rs`) não tem renomear. Nota nova nasce "Untitled note". |
| Título automático | Templates `title.system/user` existem em `crates/template-app`, mas o app GPUI não chama. |
| Provedor do chat | `meeting/provider.rs` tem um `ProviderAdapter` único usado por chat, resumo e brief. Há OpenAI, Anthropic (chave de API), `custom` (OpenAI-compatível). "Claude"/"ChatGPT" por assinatura aparecem no catálogo, mas o app nativo bloqueia ("needs the browser sign-in flow"). Não há provedor via CLI. |
| Resumo ao terminar | Já existe: após a transcrição, `claim_summary` → `auto_summary` gera o resumo se houver modelo configurado. Não há seções fixas de decisões/ações nem mapa mental. |

## Mudanças

1. **Provedores CLI (base dos itens 2 e 3)**
   - `meeting/cli_provider.rs`: adaptador `ProviderAdapter` que roda `claude -p` (stream-json) ou `codex exec --json`, prompt via stdin, sem chave de API.
   - Execução isolada: sem hooks/plugins/MCP/ferramentas do usuário, diretório temporário, processo morto no cancelamento.
   - Caminho absoluto do binário resolvido (app aberto pelo Finder não herda o PATH do shell).
   - Catálogo: `claude_cli` e `codex_cli` em Configurações → IA, com lista fixa de modelos. Chat, resumo, título e brief usam o provedor escolhido.
   - Limite conhecido: via CLI o chat responde com o contexto da nota aberta (transcrição + resumo já vão no prompt); as ferramentas de busca entre reuniões ficam só nos provedores HTTP.
2. **Renomear**
   - Lista: item "Alterar nome" no menu de contexto, com edição direto na linha.
   - Cabeçalho: botão de lápis ao lado do título, que foca e seleciona o campo.
   - Bônus: depois do resumo, se o título ainda for vazio/"Untitled note", a IA sugere e grava o título.
3. **Fim da reunião: resumo + decisões + próximas ações + mapa mental**
   - Resumo automático (modo Auto) passa a pedir as seções Resumo, Decisões e Próximas ações.
   - Aba "Mapa mental" na nota: árvore desenhada a partir da estrutura do resumo (títulos → ramos, itens → folhas). Sem migração de banco: o mapa é derivado do resumo, então acompanha edições.
   - Exportar: copiar Mermaid (`mindmap`) e salvar Markdown (lista aninhada + bloco Mermaid). Mermaid é gerado em código, não pela IA.

## Build e dados

- `cargo build --release` em `apps/desktop-gpui`, **sem** `ANARLOG_CHANNEL` → o binário só abre perfil sandbox, nunca o `app.db` real.
- `.app` montado à mão: "Anarlog Joao", bundle id `com.asp-j.anarlog`, perfil em `~/Library/Application Support/anarlog-joao`. `/Applications/Anarlog.app` não é tocado.
- Teste com perfil novo; se usar dados reais, só cópia via `sqlite3 .backup`.

## Testes

- Unitários: adaptador CLI contra binário falso, outline → Mermaid, guarda do título automático, menu da lista.
- Suíte existente do `desktop-gpui` (`cargo test --locked`).
- Manual no `.app`: renomear, perguntar no chat, importar gravação/transcrição e ver resumo + mapa. Prints no relatório.

## Manter atualizado com o upstream

```sh
git fetch upstream
git checkout main && git merge --ff-only upstream/main && git push origin main
git checkout feat/joao-zero-bala && git rebase main   # ou merge
```
