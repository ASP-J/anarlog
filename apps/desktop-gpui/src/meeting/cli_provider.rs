//! Language models reached through a coding CLI already signed in on this machine
//! (`claude -p`, `codex exec`), so no API key is stored or asked for.
//!
//! Meeting text is untrusted input, so the CLI runs with its tools, hooks, plugins, MCP
//! servers and user settings off, in an empty temporary directory, with a minimal environment.

use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{Arc, Mutex},
    time::Duration,
};

use desktop_runtime::{CancellationToken, Result, ServiceError};
use futures::{
    StreamExt,
    future::BoxFuture,
    stream::{self, BoxStream},
};
use serde_json::Value;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader, Lines},
    process::{Child, ChildStdout, Command},
    time::Instant,
};

use super::{
    ai::{Message, Part, ProviderAdapter, ProviderEvent, Request, Role},
    model::{MAX_TEXT, failure},
};

/// A whole answer may take this long; summaries of long meetings are slow.
const TOTAL_TIMEOUT: Duration = Duration::from_secs(600);
/// The CLI may stay silent this long (Codex prints nothing while it thinks).
const IDLE_TIMEOUT: Duration = Duration::from_secs(300);
const STDERR_TAIL: usize = 2_000;

const CLAUDE_SYSTEM: &str = "You are the AI assistant built into a meeting notes app. Follow the instructions in the user message exactly. You have no tools; answer with text only.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cli {
    Claude,
    Codex,
}

impl Cli {
    pub fn from_provider(provider: &str) -> Option<Self> {
        match provider {
            "claude_cli" => Some(Self::Claude),
            "codex_cli" => Some(Self::Codex),
            _ => None,
        }
    }

    fn binary(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Claude => "Claude Code",
            Self::Codex => "Codex",
        }
    }

    /// The variable that selects which login the CLI uses, passed through when set.
    fn home_variable(self) -> &'static str {
        match self {
            Self::Claude => "CLAUDE_CONFIG_DIR",
            Self::Codex => "CODEX_HOME",
        }
    }
}

/// Whether `provider` is one of the CLI providers, which need no connection settings.
pub fn is_cli(provider: &str) -> bool {
    Cli::from_provider(provider).is_some()
}

/// The fixed models offered for a CLI provider, as `(id, label)`.
pub fn models(provider: &str) -> &'static [(&'static str, &'static str)] {
    match Cli::from_provider(provider) {
        Some(Cli::Claude) => &[
            ("sonnet", "Claude Sonnet"),
            ("opus", "Claude Opus"),
            ("haiku", "Claude Haiku"),
        ],
        Some(Cli::Codex) => &[("default", "Codex default")],
        None => &[],
    }
}

/// Why a CLI provider can't be picked, if its binary is missing.
pub fn unavailable_reason(provider: &str) -> Option<String> {
    let cli = Cli::from_provider(provider)?;
    locate(cli).is_none().then(|| not_found(cli))
}

fn not_found(cli: Cli) -> String {
    format!(
        "{} CLI not found. Install it and sign in by running `{}` in a terminal.",
        cli.label(),
        cli.binary()
    )
}

/// An app opened from Finder does not inherit the shell's PATH, so the usual install
/// locations are checked before it.
fn search_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(home) = dirs::home_dir() {
        for relative in [
            ".local/bin",
            ".claude/local",
            ".npm-global/bin",
            ".bun/bin",
            ".volta/bin",
            ".cargo/bin",
        ] {
            dirs.push(home.join(relative));
        }
    }
    dirs.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
    if let Some(path) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path));
    }
    dirs
}

pub fn locate(cli: Cli) -> Option<PathBuf> {
    search_dirs()
        .into_iter()
        .map(|dir| dir.join(cli.binary()))
        .find(|path| path.is_file())
}

pub struct CliProvider {
    cli: Cli,
    model: String,
    /// The executable to run; found on this machine when `None`.
    binary: Option<PathBuf>,
}

impl CliProvider {
    pub fn new(cli: Cli, model: String) -> Self {
        Self {
            cli,
            model,
            binary: None,
        }
    }

    #[cfg(test)]
    fn with_binary(cli: Cli, binary: PathBuf) -> Self {
        Self {
            cli,
            model: "default".into(),
            binary: Some(binary),
        }
    }

    fn command(&self, binary: &Path, directory: &Path) -> Command {
        let mut command = Command::new(binary);
        match self.cli {
            Cli::Claude => {
                command.args([
                    "-p",
                    "--safe-mode",
                    "--restricted",
                    "--strict-mcp-config",
                    "--tools",
                    "",
                    "--disable-slash-commands",
                    "--no-session-persistence",
                    "--system-prompt",
                    CLAUDE_SYSTEM,
                    "--output-format",
                    "stream-json",
                    "--verbose",
                    "--include-partial-messages",
                ]);
                if !self.model.is_empty() && self.model != "default" {
                    command.args(["--model", &self.model]);
                }
            }
            Cli::Codex => {
                command.args([
                    "exec",
                    "--json",
                    "--ephemeral",
                    "--skip-git-repo-check",
                    "--ignore-user-config",
                    "--ignore-rules",
                    "--sandbox",
                    "read-only",
                    "--color",
                    "never",
                ]);
                // Codex has no "no tools" switch, so every feature that runs commands or
                // reaches other apps is turned off; the read-only sandbox stays as a backstop.
                for feature in [
                    "shell_tool",
                    "code_mode_host",
                    "plugins",
                    "apps",
                    "browser_use",
                    "computer_use",
                    "in_app_browser",
                ] {
                    command.args(["--disable", feature]);
                }
                command.args(["-c", "web_search=\"disabled\""]);
                command.arg("-C").arg(directory);
                if !self.model.is_empty() && self.model != "default" {
                    command.args(["-m", &self.model]);
                }
                // The prompt is read from stdin.
                command.arg("-");
            }
        }
        // Provider API keys in the environment would bill a key instead of the signed-in
        // subscription, so only what the CLI needs to find its login is kept.
        command.env_clear();
        for name in ["HOME", "USER", "LOGNAME", "LANG", "TMPDIR"] {
            if let Some(value) = std::env::var_os(name) {
                command.env(name, value);
            }
        }
        if let Some(value) = std::env::var_os(self.cli.home_variable()) {
            command.env(self.cli.home_variable(), value);
        }
        let mut path: Vec<PathBuf> = binary.parent().map(Path::to_path_buf).into_iter().collect();
        path.extend(["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin"].map(PathBuf::from));
        if let Ok(path) = std::env::join_paths(path) {
            command.env("PATH", path);
        }
        command
            .current_dir(directory)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        command
    }
}

impl ProviderAdapter for CliProvider {
    fn stream(
        &self,
        request: Request,
    ) -> BoxFuture<'static, Result<BoxStream<'static, Result<ProviderEvent>>>> {
        let cli = self.cli;
        let binary = self.binary.clone().or_else(|| locate(cli));
        let structured = request.structured.is_some();
        let input = prompt(&request);
        let directory = tempfile::Builder::new().prefix("anarlog-cli-").tempdir();
        let command = match (&binary, &directory) {
            (Some(binary), Ok(directory)) => Some(self.command(binary, directory.path())),
            _ => None,
        };
        Box::pin(async move {
            if request.cancellation.is_cancelled() {
                return Err(ServiceError::Cancelled);
            }
            let directory = directory.map_err(failure)?;
            let mut command = command.ok_or_else(|| failure(not_found(cli)))?;
            if input.len() > MAX_TEXT {
                return Err(failure("Provider input exceeds context limit."));
            }
            let mut child = command
                .spawn()
                .map_err(|error| failure(format!("Could not start {}: {error}", cli.label())))?;
            let mut stdin = child.stdin.take().ok_or_else(|| failure("No CLI input."))?;
            let stdout = child
                .stdout
                .take()
                .ok_or_else(|| failure("No CLI output."))?;
            let mut stderr = child
                .stderr
                .take()
                .ok_or_else(|| failure("No CLI output."))?;
            // Written while the output is read, so a large prompt cannot block both ends.
            tokio::spawn(async move {
                let _ = stdin.write_all(input.as_bytes()).await;
                let _ = stdin.shutdown().await;
            });
            let errors = Arc::new(Mutex::new(String::new()));
            let collected = errors.clone();
            tokio::spawn(async move {
                let mut buffer = [0u8; 4096];
                while let Ok(read) = stderr.read(&mut buffer).await {
                    if read == 0 {
                        break;
                    }
                    if let Ok(mut text) = collected.lock() {
                        text.push_str(&String::from_utf8_lossy(&buffer[..read]));
                        if text.len() > STDERR_TAIL * 2 {
                            let mut cut = text.len() - STDERR_TAIL;
                            while !text.is_char_boundary(cut) {
                                cut += 1;
                            }
                            text.drain(..cut);
                        }
                    }
                }
            });
            let state = StreamState {
                child,
                lines: BufReader::new(stdout).lines(),
                parser: Parser::new(cli),
                pending: VecDeque::new(),
                cancellation: request.cancellation,
                deadline: Instant::now() + TOTAL_TIMEOUT,
                errors,
                structured: structured.then(String::new),
                ended: false,
                _directory: directory,
            };
            Ok(stream::try_unfold(state, |mut state| async move {
                loop {
                    if state.cancellation.is_cancelled() {
                        return Err(ServiceError::Cancelled);
                    }
                    if let Some(event) = state.pending.pop_front() {
                        return Ok(Some((event, state)));
                    }
                    if state.ended {
                        return Ok(None);
                    }
                    let label = state.parser.cli.label();
                    let line = tokio::select! {
                        _ = state.cancellation.cancelled() => return Err(ServiceError::Cancelled),
                        _ = tokio::time::sleep_until(state.deadline) =>
                            return Err(failure(format!("{label} took too long to answer."))),
                        result = tokio::time::timeout(IDLE_TIMEOUT, state.lines.next_line()) =>
                            result
                                .map_err(|_| failure(format!("{label} stopped responding.")))?
                                .map_err(|_| failure(format!("{label} output was interrupted.")))?,
                    };
                    match line {
                        Some(line) => {
                            if line.len() > MAX_TEXT {
                                return Err(failure("Provider event exceeds stream limit."));
                            }
                            let events = state.parser.line(&line)?;
                            match &mut state.structured {
                                Some(buffer) => {
                                    for event in events {
                                        if let ProviderEvent::Text(text) = event {
                                            buffer.push_str(&text);
                                        }
                                    }
                                }
                                None => state.pending.extend(events),
                            }
                        }
                        None => {
                            let status = state.child.wait().await.map_err(failure)?;
                            if !state.parser.done {
                                let detail = state
                                    .errors
                                    .lock()
                                    .map(|text| text.trim().to_owned())
                                    .unwrap_or_default();
                                return Err(failure(if detail.is_empty() {
                                    format!("{label} exited before answering ({status}).")
                                } else {
                                    format!("{label} failed: {}", tail(&detail, 400))
                                }));
                            }
                            if let Some(buffer) = state.structured.take() {
                                state
                                    .pending
                                    .push_back(ProviderEvent::Text(strip_fences(&buffer).into()));
                            }
                            state.ended = true;
                        }
                    }
                }
            })
            .boxed())
        })
    }
}

struct StreamState {
    child: Child,
    lines: Lines<BufReader<ChildStdout>>,
    parser: Parser,
    pending: VecDeque<ProviderEvent>,
    cancellation: CancellationToken,
    deadline: Instant,
    errors: Arc<Mutex<String>>,
    /// A structured reply is collected whole, so code fences can be removed from it.
    structured: Option<String>,
    ended: bool,
    _directory: tempfile::TempDir,
}

fn tail(text: &str, max: usize) -> &str {
    let mut start = text.len().saturating_sub(max);
    while !text.is_char_boundary(start) {
        start += 1;
    }
    &text[start..]
}

/// The JSON inside a reply that wrapped it in a Markdown code fence or prose.
fn strip_fences(text: &str) -> &str {
    let text = text.trim();
    match (text.find('{'), text.rfind('}')) {
        (Some(start), Some(end)) if start < end => &text[start..=end],
        _ => text,
    }
}

/// One prompt for stdin: the system text, then the conversation. Tool results of earlier
/// turns (from another provider) are kept as plain text.
fn prompt(request: &Request) -> String {
    let text = |message: &Message| {
        message
            .parts
            .iter()
            .filter_map(|part| match part {
                Part::Text { text } => Some(text.clone()),
                Part::Tool { name, output, .. } if !output.is_null() => {
                    Some(format!("[{name} result] {output}"))
                }
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    let system = request
        .messages
        .iter()
        .filter(|message| message.role == Role::System)
        .map(text)
        .collect::<Vec<_>>()
        .join("\n\n");
    let turns: Vec<&Message> = request
        .messages
        .iter()
        .filter(|message| message.role != Role::System)
        .collect();
    let mut prompt = String::new();
    if !system.is_empty() {
        prompt.push_str(&system);
        prompt.push_str("\n\n");
    }
    match turns.as_slice() {
        [only] => prompt.push_str(&text(only)),
        turns => {
            prompt.push_str("# Conversation so far\n\n");
            for message in turns {
                let body = text(message);
                if body.is_empty() {
                    continue;
                }
                prompt.push_str(if message.role == Role::User {
                    "User: "
                } else {
                    "Assistant: "
                });
                prompt.push_str(&body);
                prompt.push_str("\n\n");
            }
            prompt.push_str(
                "Reply to the last user message as the assistant. Output only the reply.",
            );
        }
    }
    if let Some(structured) = &request.structured {
        prompt.push_str(
            "\n\nRespond with exactly one JSON object and nothing else (no code fences, no commentary). It must match this JSON Schema:\n",
        );
        prompt.push_str(&structured.schema.to_string());
    }
    prompt
}

/// Turns the CLI's JSON lines into provider events.
struct Parser {
    cli: Cli,
    /// The CLI reported a finished answer.
    done: bool,
    emitted: bool,
}

impl Parser {
    fn new(cli: Cli) -> Self {
        Self {
            cli,
            done: false,
            emitted: false,
        }
    }

    fn line(&mut self, line: &str) -> Result<Vec<ProviderEvent>> {
        let Ok(value) = serde_json::from_str::<Value>(line.trim()) else {
            return Ok(Vec::new());
        };
        let mut events = Vec::new();
        match self.cli {
            Cli::Claude => match value["type"].as_str() {
                Some("stream_event") if value["event"]["type"] == "content_block_delta" => {
                    let delta = &value["event"]["delta"];
                    if let Some(text) = delta["text"].as_str().filter(|text| !text.is_empty()) {
                        self.emitted = true;
                        events.push(ProviderEvent::Text(text.into()));
                    }
                    if let Some(text) = delta["thinking"].as_str().filter(|text| !text.is_empty()) {
                        events.push(ProviderEvent::Reasoning(text.into()));
                    }
                }
                Some("result") => {
                    let result = value["result"].as_str().unwrap_or_default();
                    if value["is_error"] == true {
                        return Err(failure(format!(
                            "Claude Code: {}",
                            if result.is_empty() {
                                "the request failed."
                            } else {
                                result
                            }
                        )));
                    }
                    if !self.emitted && !result.is_empty() {
                        events.push(ProviderEvent::Text(result.into()));
                    }
                    self.done = true;
                }
                _ => {}
            },
            Cli::Codex => match value["type"].as_str() {
                Some("item.completed") => {
                    let item = &value["item"];
                    let text = item["text"].as_str().unwrap_or_default();
                    match item["type"].as_str() {
                        Some("agent_message") if !text.is_empty() => {
                            let separator = if self.emitted { "\n\n" } else { "" };
                            self.emitted = true;
                            events.push(ProviderEvent::Text(format!("{separator}{text}")));
                        }
                        Some("reasoning") if !text.is_empty() => {
                            events.push(ProviderEvent::Reasoning(text.into()));
                        }
                        _ => {}
                    }
                }
                Some("turn.completed") => self.done = true,
                Some("turn.failed") => {
                    return Err(failure(format!(
                        "Codex: {}",
                        value["error"]["message"]
                            .as_str()
                            .unwrap_or("the request failed.")
                    )));
                }
                Some("error") => {
                    return Err(failure(format!(
                        "Codex: {}",
                        value["message"].as_str().unwrap_or("the request failed.")
                    )));
                }
                _ => {}
            },
        }
        Ok(events)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meeting::ai::Structured;
    use desktop_runtime::SessionId;
    use serde_json::json;

    fn request(messages: Vec<(Role, &str)>, structured: Option<Structured>) -> Request {
        Request {
            session: SessionId("s".into()),
            messages: messages
                .into_iter()
                .map(|(role, text)| Message {
                    id: "m".into(),
                    role,
                    parts: vec![Part::Text { text: text.into() }],
                })
                .collect(),
            tools_allowed: true,
            structured,
            cancellation: CancellationToken::new(),
        }
    }

    fn texts(events: Vec<ProviderEvent>) -> String {
        events
            .into_iter()
            .filter_map(|event| match event {
                ProviderEvent::Text(text) => Some(text),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn claude_stream_yields_deltas_and_reports_limit_errors() {
        let mut parser = Parser::new(Cli::Claude);
        let mut text = String::new();
        for line in [
            r#"{"type":"system","subtype":"init","tools":[],"mcp_servers":[]}"#,
            r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Uma ata de reun"}}}"#,
            r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"ião."}}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Uma ata de reunião."}]}}"#,
            r#"{"type":"result","subtype":"success","is_error":false,"result":"Uma ata de reunião."}"#,
        ] {
            text.push_str(&texts(parser.line(line).unwrap()));
        }
        assert_eq!(text, "Uma ata de reunião.");
        assert!(parser.done);

        let mut parser = Parser::new(Cli::Claude);
        let error = parser
            .line(r#"{"type":"result","subtype":"success","is_error":true,"api_error_status":429,"result":"You've hit your weekly limit · resets 4pm"}"#)
            .err()
            .unwrap();
        assert!(error.to_string().contains("weekly limit"));
        assert!(!parser.done);
    }

    #[test]
    fn codex_stream_joins_messages_and_ignores_startup_noise() {
        let mut parser = Parser::new(Cli::Codex);
        let mut text = String::new();
        for line in [
            "not json",
            r#"{"type":"thread.started","thread_id":"t"}"#,
            r#"{"type":"item.completed","item":{"id":"item_0","type":"error","message":"Code Mode is unavailable"}}"#,
            r#"{"type":"turn.started"}"#,
            r#"{"type":"item.completed","item":{"id":"item_1","type":"agent_message","text":"Primeiro."}}"#,
            r#"{"type":"item.completed","item":{"id":"item_2","type":"agent_message","text":"Segundo."}}"#,
            r#"{"type":"turn.completed","usage":{}}"#,
        ] {
            text.push_str(&texts(parser.line(line).unwrap()));
        }
        assert_eq!(text, "Primeiro.\n\nSegundo.");
        assert!(parser.done);
        assert!(
            Parser::new(Cli::Codex)
                .line(r#"{"type":"turn.failed","error":{"message":"not signed in"}}"#)
                .is_err()
        );
    }

    #[test]
    fn prompt_carries_system_history_and_schema() {
        let single = prompt(&request(
            vec![(Role::System, "Regras"), (Role::User, "Resuma")],
            None,
        ));
        assert_eq!(single, "Regras\n\nResuma");
        let chat = prompt(&request(
            vec![
                (Role::System, "Contexto"),
                (Role::User, "Oi"),
                (Role::Assistant, "Olá"),
                (Role::User, "Quem falou?"),
            ],
            Some(Structured {
                schema: json!({"type": "object"}),
                max_tokens: 100,
            }),
        ));
        assert!(chat.starts_with("Contexto\n\n# Conversation so far"));
        assert!(chat.contains("User: Oi\n\nAssistant: Olá\n\nUser: Quem falou?"));
        assert!(chat.ends_with(r#"{"type":"object"}"#));
        assert_eq!(strip_fences("```json\n{\"a\":1}\n```"), "{\"a\":1}");
    }

    #[cfg(unix)]
    fn fake_cli(directory: &Path, script: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let path = directory.join("fake-cli");
        std::fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    #[cfg(unix)]
    async fn run(provider: CliProvider, request: Request) -> Result<String> {
        let mut stream = provider.stream(request).await?;
        let mut text = String::new();
        while let Some(event) = stream.next().await {
            if let ProviderEvent::Text(part) = event? {
                text.push_str(&part);
            }
        }
        Ok(text)
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn child_gets_the_prompt_on_stdin_and_a_clean_environment() {
        let directory = tempfile::tempdir().unwrap();
        // Echoes stdin, whether an API key leaked into the environment, and the working
        // directory, as one Codex message.
        let binary = fake_cli(
            directory.path(),
            r#"input=$(cat)
printf '{"type":"item.completed","item":{"type":"agent_message","text":"%s|key=%s|cwd=%s"}}\n' "$input" "${OPENAI_API_KEY:-none}" "$(basename "$PWD" | cut -c1-12)"
printf '{"type":"turn.completed"}\n'"#,
        );
        // SAFETY: tests in this module do not read this variable concurrently.
        unsafe { std::env::set_var("OPENAI_API_KEY", "sk-leak") };
        let text = run(
            CliProvider::with_binary(Cli::Codex, binary),
            request(vec![(Role::User, "pergunta")], None),
        )
        .await
        .unwrap();
        unsafe { std::env::remove_var("OPENAI_API_KEY") };
        assert_eq!(text, "pergunta|key=none|cwd=anarlog-cli-");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn failed_and_cancelled_runs_report_instead_of_hanging() {
        let directory = tempfile::tempdir().unwrap();
        let binary = fake_cli(directory.path(), "echo 'not logged in' >&2; exit 3");
        let error = run(
            CliProvider::with_binary(Cli::Claude, binary),
            request(vec![(Role::User, "oi")], None),
        )
        .await
        .err()
        .unwrap();
        assert!(error.to_string().contains("not logged in"));

        let binary = fake_cli(directory.path(), "sleep 30");
        let pending = request(vec![(Role::User, "oi")], None);
        let cancellation = pending.cancellation.clone();
        let task = tokio::spawn(run(CliProvider::with_binary(Cli::Claude, binary), pending));
        tokio::time::sleep(Duration::from_millis(200)).await;
        cancellation.cancel();
        let result = tokio::time::timeout(Duration::from_secs(5), task)
            .await
            .expect("cancellation ends the stream")
            .unwrap();
        assert!(matches!(result, Err(ServiceError::Cancelled)));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn structured_replies_lose_their_code_fence() {
        let directory = tempfile::tempdir().unwrap();
        let binary = fake_cli(
            directory.path(),
            r#"cat >/dev/null
printf '{"type":"item.completed","item":{"type":"agent_message","text":"```json\\n{\\"title\\":\\"Plano\\"}\\n```"}}\n'
printf '{"type":"turn.completed"}\n'"#,
        );
        let text = run(
            CliProvider::with_binary(Cli::Codex, binary),
            request(
                vec![(Role::User, "oi")],
                Some(Structured {
                    schema: json!({"type": "object"}),
                    max_tokens: 100,
                }),
            ),
        )
        .await
        .unwrap();
        assert_eq!(text, r#"{"title":"Plano"}"#);
    }
}
