//! The mind map as an Excalidraw drawing saved in an Obsidian vault, next to a note with the
//! summary that embeds it. Files are written in the Obsidian Excalidraw plugin's format with
//! uncompressed JSON, and an existing file is never replaced: a taken name gets a suffix.

use std::{
    io::Write,
    path::{Path, PathBuf},
};

use desktop_runtime::RuntimeHandle;
use gpui::Context;
use serde_json::{Value, json};

use super::{NoteView, mindmap::Node};
use crate::application::toasts;

/// Settings rows of this app only (`gpui_` keeps them out of the shared preferences).
const ENABLED_KEY: &str = "gpui_obsidian_export";
const VAULT_KEY: &str = "gpui_obsidian_vault";

/// João's vault, used until another folder is typed in the mind map tab.
pub(super) fn default_vault() -> String {
    dirs::home_dir()
        .unwrap_or_default()
        .join("Documents/Meu obsidian")
        .to_string_lossy()
        .into_owned()
}

/// The local date of an RFC 3339 timestamp, as `YYYY-MM-DD`; today's when it can't be read.
fn local_date(timestamp: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(timestamp)
        .map(|time| time.with_timezone(&chrono::Local))
        .unwrap_or_else(|_| chrono::Local::now())
        .format("%Y-%m-%d")
        .to_string()
}

impl NoteView {
    pub(super) fn load_obsidian_settings(runtime: &RuntimeHandle, cx: &mut Context<Self>) {
        let runtime = runtime.clone();
        cx.spawn(async move |this, cx| {
            let read = |key: &'static str| {
                crate::product::local::data::setting_value(&runtime, key.into())
            };
            let enabled = read(ENABLED_KEY).await.ok().flatten();
            let vault = read(VAULT_KEY).await.ok().flatten();
            let _ = this.update(cx, |this, cx| {
                if let Some(enabled) = enabled.and_then(|value| value.as_bool()) {
                    this.obsidian_enabled = enabled;
                }
                if let Some(vault) = vault.as_ref().and_then(Value::as_str)
                    && !vault.trim().is_empty()
                {
                    this.obsidian_vault
                        .update(cx, |input, cx| input.set_text(vault.to_owned(), cx));
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn store_obsidian_settings(&mut self, cx: &mut Context<Self>) {
        let enabled = self.obsidian_enabled;
        let vault = self.obsidian_vault.read(cx).buffer.text.trim().to_owned();
        let reply = self.runtime.submit(move |services| async move {
            services
                .executor
                .execute_transaction(vec![
                    crate::product::local::data::setting(ENABLED_KEY, json!(enabled)),
                    crate::product::local::data::setting(VAULT_KEY, json!(vault)),
                ])
                .await
                .map_err(crate::meeting::model::failure)?;
            Ok(())
        });
        cx.spawn(async move |_, cx| {
            let saved = match reply {
                Ok(reply) => reply.receive().await,
                Err(error) => Err(error),
            };
            cx.update(|cx| match saved {
                Ok(()) => toasts::success("Configuração do Obsidian salva", cx),
                Err(error) => toasts::show(
                    toasts::Toast::warning("Configuração do Obsidian não foi salva")
                        .description(error.to_string()),
                    cx,
                ),
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn toggle_obsidian(&mut self, cx: &mut Context<Self>) {
        self.obsidian_enabled = !self.obsidian_enabled;
        self.store_obsidian_settings(cx);
    }

    /// Saves the mind map of `summary` as an Excalidraw drawing with its note. The automatic
    /// save after a meeting respects the switch and stays quiet when the vault is missing;
    /// the button (`manual`) always tries and reports.
    pub(super) fn save_to_obsidian(
        &mut self,
        title: String,
        created_at: &str,
        summary: String,
        manual: bool,
        cx: &mut Context<Self>,
    ) {
        if !manual && !self.obsidian_enabled {
            return;
        }
        let vault = PathBuf::from(self.obsidian_vault.read(cx).buffer.text.trim());
        if !manual && !vault.is_dir() {
            return;
        }
        let title = if super::summary::untitled(&title) {
            "Reunião".to_owned()
        } else {
            title
        };
        let date = local_date(created_at);
        let root = super::mindmap::outline(&summary, &title);
        cx.spawn(async move |_, cx| {
            let written = cx
                .background_executor()
                .spawn(async move { save(&vault, &date, &title, &root, &summary) })
                .await;
            cx.update(|cx| match written {
                Ok((drawing, _)) => toasts::show(
                    toasts::Toast::success("Mapa mental salvo no Obsidian").description(
                        drawing
                            .file_name()
                            .map(|name| name.to_string_lossy().into_owned())
                            .unwrap_or_default(),
                    ),
                    cx,
                ),
                Err(error) => toasts::show(
                    toasts::Toast::warning("Mapa mental não foi salvo no Obsidian")
                        .description(error.to_string()),
                    cx,
                ),
            });
        })
        .detach();
    }
}

/// Where meeting drawings go inside the vault.
const FOLDER: &str = "Excalidraw/Reuniões";
/// `(stroke, background)` per branch, from Excalidraw's own palette.
const COLORS: [(&str, &str); 6] = [
    ("#1971c2", "#a5d8ff"),
    ("#2f9e44", "#b2f2bb"),
    ("#e8590c", "#ffd8a8"),
    ("#9c36b5", "#eebefa"),
    ("#e03131", "#ffc9c9"),
    ("#0c8599", "#99e9f2"),
];
/// Excalifont.
const FONT: u8 = 5;
const LINE_HEIGHT: f64 = 1.25;
const LEAF_COLUMNS: usize = 44;

/// Element ids are derived from their order, so the same summary gives the same file.
struct Ids(u64);

impl Ids {
    fn next(&mut self) -> String {
        const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
        self.0 += 1;
        // SplitMix64, only to spread the counter over the alphabet.
        let mut value = self.0.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        value = (value ^ (value >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        value ^= value >> 31;
        (0..8)
            .map(|index| {
                ALPHABET[((value >> (index * 8)) & 0xff) as usize % ALPHABET.len()] as char
            })
            .collect()
    }
}

/// Breaks `text` into lines of at most `columns` characters at spaces.
fn wrap(text: &str, columns: usize) -> String {
    let mut lines: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        match lines.last_mut() {
            Some(line) if line.chars().count() + 1 + word.chars().count() <= columns => {
                line.push(' ');
                line.push_str(word);
            }
            _ => lines.push(word.to_owned()),
        }
    }
    lines.join("\n")
}

/// A leaf's text with its nested items as indented lines.
fn leaf_text(node: &Node) -> String {
    let mut text = wrap(&node.text, LEAF_COLUMNS);
    for child in &node.children {
        for (index, line) in wrap(&child.text, LEAF_COLUMNS - 4).lines().enumerate() {
            text.push_str(if index == 0 { "\n  - " } else { "\n    " });
            text.push_str(line);
        }
    }
    text
}

/// The size Excalidraw gives `text` at `size`, estimated from Excalifont's average advance.
fn measure(text: &str, size: f64) -> (f64, f64) {
    let columns = text
        .lines()
        .map(|line| line.chars().count())
        .max()
        .unwrap_or(0);
    let lines = text.lines().count().max(1);
    (
        (columns as f64 * size * 0.56).ceil(),
        (lines as f64 * size * LINE_HEIGHT).ceil(),
    )
}

fn base(ids: &mut Ids, kind: &str, x: f64, y: f64, width: f64, height: f64, stroke: &str) -> Value {
    let id = ids.next();
    json!({
        "id": id, "type": kind, "x": x, "y": y, "width": width, "height": height,
        "angle": 0, "strokeColor": stroke, "backgroundColor": "transparent",
        "fillStyle": "solid", "strokeWidth": 2, "strokeStyle": "solid", "roughness": 1,
        "opacity": 100, "groupIds": [], "frameId": null, "roundness": null,
        "seed": ids.0 * 7919 + 1, "version": 1, "versionNonce": ids.0 * 104_729 + 1,
        "isDeleted": false, "boundElements": [], "updated": 1, "link": null, "locked": false,
    })
}

fn text_element(ids: &mut Ids, text: &str, x: f64, y: f64, size: f64, stroke: &str) -> Value {
    let (width, height) = measure(text, size);
    let mut element = base(ids, "text", x, y, width, height, stroke);
    for (key, value) in [
        ("text", json!(text)),
        ("rawText", json!(text)),
        ("originalText", json!(text)),
        ("fontSize", json!(size)),
        ("fontFamily", json!(FONT)),
        ("textAlign", json!("left")),
        ("verticalAlign", json!("top")),
        ("containerId", Value::Null),
        ("autoResize", json!(true)),
        ("lineHeight", json!(LINE_HEIGHT)),
        ("strokeWidth", json!(1)),
    ] {
        element[key] = value;
    }
    element
}

/// A filled rounded box with `text` centred in it, as one group. Returns its elements.
#[allow(clippy::too_many_arguments)]
fn boxed(
    ids: &mut Ids,
    text: &str,
    center: (f64, f64),
    size: f64,
    padding: (f64, f64),
    stroke: &str,
    fill: &str,
    ellipse: bool,
) -> (Vec<Value>, (f64, f64)) {
    let (text_width, text_height) = measure(text, size);
    let (width, height) = (text_width + padding.0 * 2., text_height + padding.1 * 2.);
    let group = ids.next();
    let mut shape = base(
        ids,
        if ellipse { "ellipse" } else { "rectangle" },
        center.0 - width / 2.,
        center.1 - height / 2.,
        width,
        height,
        stroke,
    );
    shape["backgroundColor"] = json!(fill);
    if !ellipse {
        shape["roundness"] = json!({"type": 3});
    }
    let mut label = text_element(
        ids,
        text,
        center.0 - text_width / 2.,
        center.1 - text_height / 2.,
        size,
        "#1e1e1e",
    );
    label["textAlign"] = json!("center");
    shape["groupIds"] = json!([group]);
    label["groupIds"] = json!([group]);
    (vec![shape, label], (width, height))
}

fn connector(ids: &mut Ids, from: (f64, f64), to: (f64, f64), stroke: &str) -> Value {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let mut line = base(ids, "line", from.0, from.1, dx.abs(), dy.abs(), stroke);
    for (key, value) in [
        ("points", json!([[0, 0], [dx / 2., dy], [dx, dy]])),
        ("lastCommittedPoint", Value::Null),
        ("startBinding", Value::Null),
        ("endBinding", Value::Null),
        ("startArrowhead", Value::Null),
        ("endArrowhead", Value::Null),
        ("roundness", json!({"type": 2})),
    ] {
        line[key] = value;
    }
    line
}

/// The drawing's elements: the theme in the middle, branches alternating right and left, each
/// in its own color with its items beside it.
pub(super) fn elements(root: &Node) -> Vec<Value> {
    const BRANCH_X: f64 = 330.;
    const LEAF_GAP: f64 = 60.;
    const LEAF_SPACING: f64 = 18.;
    const BRANCH_SPACING: f64 = 48.;
    let mut ids = Ids(0);
    let (mut all, center_size) = boxed(
        &mut ids,
        &wrap(&root.text, 24),
        (0., 0.),
        24.,
        (36., 28.),
        "#1e1e1e",
        "#ffec99",
        true,
    );
    // Each side stacks its branches; a branch is as tall as its items.
    let sides: [Vec<usize>; 2] = [
        (0..root.children.len()).step_by(2).collect(),
        (1..root.children.len()).step_by(2).collect(),
    ];
    for (side, branches) in sides.iter().enumerate() {
        let direction = if side == 0 { 1. } else { -1. };
        let blocks: Vec<(Vec<String>, f64)> = branches
            .iter()
            .map(|index| {
                let leaves: Vec<String> = root.children[*index]
                    .children
                    .iter()
                    .map(leaf_text)
                    .collect();
                let height = leaves
                    .iter()
                    .map(|leaf| measure(leaf, 16.).1 + LEAF_SPACING)
                    .sum::<f64>()
                    .max(64.);
                (leaves, height)
            })
            .collect();
        let total = blocks
            .iter()
            .map(|(_, height)| height + BRANCH_SPACING)
            .sum::<f64>();
        let mut top = -total / 2.;
        for (index, (leaves, height)) in branches.iter().zip(blocks) {
            let (stroke, fill) = COLORS[index % COLORS.len()];
            let branch = &root.children[*index];
            let label = wrap(&branch.text, 20);
            let (label_width, _) = measure(&label, 20.);
            let width = label_width + 40.;
            let middle = top + height / 2.;
            let center_x = direction * (BRANCH_X + width / 2.);
            let (shapes, _) = boxed(
                &mut ids,
                &label,
                (center_x, middle),
                20.,
                (20., 12.),
                stroke,
                fill,
                false,
            );
            all.push(connector(
                &mut ids,
                (direction * center_size.0 / 2., 0.),
                (direction * BRANCH_X, middle),
                stroke,
            ));
            all.extend(shapes);
            let outer = direction * (BRANCH_X + width);
            let mut y = top + LEAF_SPACING / 2.;
            for leaf in leaves {
                let (leaf_width, leaf_height) = measure(&leaf, 16.);
                let x = if side == 0 {
                    outer + LEAF_GAP
                } else {
                    outer - LEAF_GAP - leaf_width
                };
                all.push(connector(
                    &mut ids,
                    (outer, middle),
                    (outer + direction * (LEAF_GAP - 8.), y + leaf_height / 2.),
                    stroke,
                ));
                all.push(text_element(&mut ids, &leaf, x, y, 16., "#1e1e1e"));
                y += leaf_height + LEAF_SPACING;
            }
            top += height + BRANCH_SPACING;
        }
    }
    all
}

/// The `.excalidraw.md` file the Obsidian Excalidraw plugin opens as a drawing.
pub(super) fn drawing_file(root: &Node) -> String {
    let elements = elements(root);
    let mut texts = String::new();
    for element in elements.iter().filter(|element| element["type"] == "text") {
        texts.push_str(&format!(
            "{} ^{}\n\n",
            element["text"].as_str().unwrap_or_default(),
            element["id"].as_str().unwrap_or_default()
        ));
    }
    let scene = json!({
        "type": "excalidraw",
        "version": 2,
        "source": "https://github.com/zsviczian/obsidian-excalidraw-plugin",
        "elements": elements,
        "appState": {"gridSize": null, "viewBackgroundColor": "#ffffff"},
        "files": {},
    });
    format!(
        "---\n\nexcalidraw-plugin: parsed\ntags: [excalidraw]\n\n---\n==⚠  Switch to EXCALIDRAW VIEW in the MORE OPTIONS menu of this document. ⚠==\n\n\n# Excalidraw Data\n\n## Text Elements\n{texts}%%\n## Drawing\n```json\n{}\n```\n%%\n",
        serde_json::to_string_pretty(&scene).unwrap_or_default()
    )
}

/// The note beside the drawing: the embedded map, then the summary.
pub(super) fn note_file(title: &str, date: &str, drawing: &str, summary: &str) -> String {
    format!(
        "# {title}\n\nReunião de {date}. Mapa mental e resumo gerados pelo Anarlog.\n\n![[{drawing}]]\n\n{}\n",
        summary.trim()
    )
}

/// A file name Obsidian accepts: no path or link characters, at most 100 characters.
pub(super) fn file_stem(date: &str, title: &str) -> String {
    let title: String = title
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '#' | '^' | '[' | ']' => '-',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    let title: String = title.split_whitespace().collect::<Vec<_>>().join(" ");
    let title: String = title
        .trim_matches(|c| c == '.' || c == ' ')
        .chars()
        .take(100)
        .collect();
    format!(
        "{date} - {}",
        if title.is_empty() {
            "Reunião"
        } else {
            title.trim()
        }
    )
}

/// Creates `path` with `contents`, failing if anything is already there.
fn create_new(path: &Path, contents: &str) -> std::io::Result<()> {
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    file.write_all(contents.as_bytes())
}

/// Writes the drawing and its note under `vault`, and returns their paths. The vault must
/// already exist; names already taken get " (2)", " (3)"… so nothing is overwritten.
pub(super) fn save(
    vault: &Path,
    date: &str,
    title: &str,
    root: &Node,
    summary: &str,
) -> std::io::Result<(PathBuf, PathBuf)> {
    if !vault.is_dir() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("Obsidian vault not found: {}", vault.display()),
        ));
    }
    let directory = vault.join(FOLDER);
    std::fs::create_dir_all(&directory)?;
    let stem = file_stem(date, title);
    for attempt in 1..1000 {
        let name = if attempt == 1 {
            stem.clone()
        } else {
            format!("{stem} ({attempt})")
        };
        let drawing = directory.join(format!("{name}.excalidraw.md"));
        let note = directory.join(format!("{name}.md"));
        if drawing.exists() || note.exists() {
            continue;
        }
        match create_new(&drawing, &drawing_file(root)) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
        create_new(
            &note,
            &note_file(title, date, &format!("{name}.excalidraw"), summary),
        )?;
        return Ok((drawing, note));
    }
    Err(std::io::Error::other("No free file name in the vault."))
}

#[cfg(test)]
mod tests {
    use super::super::mindmap::outline;
    use super::*;

    const SUMMARY: &str = "# Resumo\n\n- **Lançamento:** dia 15 de setembro, sem a exportação em PDF que fica para outubro\n\n# Decisões\n\n- **Orçamento:** 60% em busca paga\n\n# Próximas ações\n\n- **Rafael:** enviar o build até dia 5\n  - avisar a Carla\n\n# Dúvidas\n\n- **Revisão da Apple:** quanto tempo leva?\n";

    #[test]
    fn drawing_file_follows_the_plugin_format_with_plain_json() {
        let root = outline(SUMMARY, "Plano de lançamento");
        let file = drawing_file(&root);
        assert!(file.starts_with("---\n\nexcalidraw-plugin: parsed\ntags: [excalidraw]\n\n---\n"));
        let (head, rest) = file.split_once("\n%%\n## Drawing\n```json\n").unwrap();
        assert!(head.contains("# Excalidraw Data\n\n## Text Elements\n"));
        let json = rest.strip_suffix("\n```\n%%\n").unwrap();
        let scene: Value = serde_json::from_str(json).unwrap();
        assert_eq!(scene["type"], "excalidraw");
        let elements = scene["elements"].as_array().unwrap();
        let texts: Vec<&Value> = elements.iter().filter(|e| e["type"] == "text").collect();
        // Theme, four branches and four items (the nested one is a line of its parent).
        assert_eq!(texts.len(), 1 + 4 + 4);
        let mut ids = std::collections::HashSet::new();
        for element in elements {
            let id = element["id"].as_str().unwrap();
            assert_eq!(id.len(), 8);
            assert!(ids.insert(id), "ids are unique");
        }
        for text in &texts {
            assert_eq!(text["fontFamily"], 5);
            let line = format!(
                "{} ^{}\n",
                text["text"].as_str().unwrap(),
                text["id"].as_str().unwrap()
            );
            assert!(head.contains(&line), "{line}");
        }
        assert!(
            texts
                .iter()
                .any(|t| t["text"].as_str().unwrap().contains("  - avisar a Carla"))
        );
        // Branches take different colors and sit on both sides of the theme.
        let boxes: Vec<&Value> = elements
            .iter()
            .filter(|e| e["type"] == "rectangle")
            .collect();
        assert_eq!(boxes.len(), 4);
        assert_ne!(boxes[0]["strokeColor"], boxes[1]["strokeColor"]);
        // Branches 1 and 3 go left, after the two on the right.
        assert!(boxes[0]["x"].as_f64().unwrap() > 0. && boxes[2]["x"].as_f64().unwrap() < 0.);
    }

    #[test]
    fn saving_never_replaces_a_file_and_needs_an_existing_vault() {
        let vault = tempfile::tempdir().unwrap();
        let root = outline(SUMMARY, "Plano: Q3/2026");
        assert!(
            save(
                &vault.path().join("missing"),
                "2026-11-28",
                "x",
                &root,
                SUMMARY
            )
            .is_err()
        );
        let (drawing, note) =
            save(vault.path(), "2026-11-28", "Plano: Q3/2026", &root, SUMMARY).unwrap();
        assert_eq!(
            drawing
                .strip_prefix(vault.path())
                .unwrap()
                .to_str()
                .unwrap(),
            "Excalidraw/Reuniões/2026-11-28 - Plano- Q3-2026.excalidraw.md"
        );
        let embedded = std::fs::read_to_string(&note).unwrap();
        assert!(embedded.contains("![[2026-11-28 - Plano- Q3-2026.excalidraw]]"));
        assert!(embedded.contains("# Decisões"));
        // The user edits the first drawing; a second save leaves it alone.
        std::fs::write(&drawing, "edited by hand").unwrap();
        let (second, second_note) =
            save(vault.path(), "2026-11-28", "Plano: Q3/2026", &root, SUMMARY).unwrap();
        assert!(second.ends_with("2026-11-28 - Plano- Q3-2026 (2).excalidraw.md"));
        assert!(
            std::fs::read_to_string(&second_note)
                .unwrap()
                .contains("(2).excalidraw]]")
        );
        assert_eq!(std::fs::read_to_string(&drawing).unwrap(), "edited by hand");
        // A note alone with that name also moves the pair to the next suffix.
        std::fs::write(
            vault.path().join(FOLDER).join("2026-11-28 - Solo.md"),
            "mine",
        )
        .unwrap();
        let (third, _) = save(vault.path(), "2026-11-28", "Solo", &root, SUMMARY).unwrap();
        assert!(third.ends_with("2026-11-28 - Solo (2).excalidraw.md"));
    }
}
