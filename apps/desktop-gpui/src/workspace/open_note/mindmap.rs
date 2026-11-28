//! The note's mind map: a tree drawn from the structure of its summary (headings become
//! branches, list items leaves), so it follows every edit and regeneration of the summary.
//! It is also exported as Mermaid and as Markdown; both are built here, not by the model.

use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement, IntoElement, ParentElement, PathBuilder,
    StatefulInteractiveElement, Styled, canvas, div, point, prelude::FluentBuilder, px, rgb,
};

use super::{NoteView, stored_markdown, summary_has_content};
use crate::{application::toasts, ui::a11y::Accessible, ui::theme::Theme};

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Node {
    pub(super) text: String,
    pub(super) children: Vec<Node>,
}

impl Node {
    fn at(&mut self, path: &[usize]) -> &mut Node {
        path.iter()
            .fold(self, |node, index| &mut node.children[*index])
    }

    fn push(&mut self, path: &[usize], text: String) -> usize {
        let parent = self.at(path);
        parent.children.push(Node {
            text,
            children: Vec::new(),
        });
        parent.children.len() - 1
    }
}

/// Inline Markdown marks removed, links reduced to their text.
fn plain(text: &str) -> String {
    let mut result = String::new();
    let mut rest = text.trim();
    for marker in ["[ ] ", "[x] ", "[X] "] {
        if let Some(stripped) = rest.strip_prefix(marker) {
            rest = stripped;
        }
    }
    let mut characters = rest.chars().peekable();
    while let Some(character) = characters.next() {
        match character {
            '*' | '`' | '~' => {}
            // A Markdown escape keeps only the character it protects.
            '\\' if characters.peek().is_some_and(char::is_ascii_punctuation) => {}
            '_' if characters.peek() == Some(&'_') => {
                characters.next();
            }
            '[' => {
                let label: String = characters.by_ref().take_while(|c| *c != ']').collect();
                result.push_str(&label);
                if characters.peek() == Some(&'(') {
                    for c in characters.by_ref() {
                        if c == ')' {
                            break;
                        }
                    }
                }
            }
            character => result.push(character),
        }
    }
    result.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A list item's text, for `- `, `* `, `+ ` and `1. ` markers.
fn list_item(line: &str) -> Option<&str> {
    for prefix in ["- ", "* ", "+ "] {
        if let Some(rest) = line.strip_prefix(prefix) {
            return Some(rest);
        }
    }
    let digits = line.chars().take_while(char::is_ascii_digit).count();
    (digits > 0)
        .then(|| line[digits..].strip_prefix(". "))
        .flatten()
}

/// The tree of `markdown` under `title`. The structure alone decides it: a heading nests
/// under the nearest shallower heading, a list item under the nearest less indented item of
/// its section, and a paragraph is a leaf of its section.
pub(super) fn outline(markdown: &str, title: &str) -> Node {
    let mut root = Node {
        text: plain(title),
        children: Vec::new(),
    };
    let mut headings: Vec<(usize, usize)> = Vec::new();
    let mut items: Vec<(usize, usize)> = Vec::new();
    let mut fenced = false;
    for line in markdown.lines() {
        let indent = line.len() - line.trim_start().len();
        let line = line.trim();
        if line.starts_with("```") {
            fenced = !fenced;
            continue;
        }
        if fenced || line.is_empty() || line.chars().all(|c| matches!(c, '-' | '*' | '_' | ' ')) {
            continue;
        }
        let level = line.chars().take_while(|c| *c == '#').count();
        let path = |headings: &[(usize, usize)], items: &[(usize, usize)]| {
            headings
                .iter()
                .chain(items)
                .map(|(_, index)| *index)
                .collect::<Vec<_>>()
        };
        if (1..=6).contains(&level) && line[level..].starts_with(' ') {
            let text = plain(&line[level..]);
            items.clear();
            while headings.last().is_some_and(|(last, _)| *last >= level) {
                headings.pop();
            }
            // A leading heading that repeats the note's title is the root itself.
            if text.is_empty()
                || (headings.is_empty()
                    && root.children.is_empty()
                    && text.eq_ignore_ascii_case(&root.text))
            {
                continue;
            }
            let index = root.push(&path(&headings, &[]), text);
            headings.push((level, index));
        } else if let Some(item) = list_item(line) {
            let text = plain(item);
            if text.is_empty() {
                continue;
            }
            while items.last().is_some_and(|(last, _)| *last >= indent) {
                items.pop();
            }
            let index = root.push(&path(&headings, &items), text);
            items.push((indent, index));
        } else {
            items.clear();
            let text = plain(line);
            if !text.is_empty() {
                root.push(&path(&headings, &[]), text);
            }
        }
    }
    root
}

/// Mermaid reads `#name;` as an entity and a bare `"` as the end of the label.
fn mermaid_text(text: &str) -> String {
    text.replace('#', "#35;")
        .replace('"', "#quot;")
        .replace('`', "'")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// A Mermaid `mindmap` diagram of the tree.
pub(super) fn mermaid(root: &Node) -> String {
    fn walk(node: &Node, depth: usize, counter: &mut usize, output: &mut String) {
        for child in &node.children {
            *counter += 1;
            output.push_str(&format!(
                "{}n{}[\"{}\"]\n",
                "  ".repeat(depth + 1),
                counter,
                mermaid_text(&child.text)
            ));
            walk(child, depth + 1, counter, output);
        }
    }
    let mut output = format!("mindmap\n  root((\"{}\"))\n", mermaid_text(&root.text));
    walk(root, 1, &mut 0, &mut output);
    output
}

/// The tree as a nested Markdown list followed by its Mermaid diagram.
pub(super) fn markdown(root: &Node) -> String {
    fn walk(node: &Node, depth: usize, output: &mut String) {
        for child in &node.children {
            output.push_str(&format!("{}- {}\n", "  ".repeat(depth), child.text));
            walk(child, depth + 1, output);
        }
    }
    let mut output = format!("# {}\n\n", root.text);
    walk(root, 0, &mut output);
    output.push_str(&format!("\n```mermaid\n{}```\n", mermaid(root)));
    output
}

const ROW: f32 = 36.;
const NODE_HEIGHT: f32 = 28.;
const GAP: f32 = 32.;
const PADDING: f32 = 24.;
/// Node widths by depth; deeper levels reuse the last.
const WIDTHS: [f32; 3] = [180., 160., 460.];
/// Tailwind 500s, one per top-level branch.
const BRANCH_COLORS: [u32; 6] = [0x3b82f6, 0x10b981, 0xf59e0b, 0xef4444, 0x8b5cf6, 0x14b8a6];

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Placed {
    pub(super) text: String,
    pub(super) depth: usize,
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) width: f32,
    pub(super) parent: Option<usize>,
    /// The top-level branch this node belongs to, which colors it.
    pub(super) branch: usize,
}

/// A left-to-right tree: leaves take one row each and a parent sits at the middle of its
/// children. Returns the nodes and the canvas size.
pub(super) fn layout(root: &Node) -> (Vec<Placed>, (f32, f32)) {
    fn place(
        node: &Node,
        depth: usize,
        parent: Option<usize>,
        branch: usize,
        row: &mut f32,
        placed: &mut Vec<Placed>,
    ) -> f32 {
        let width = WIDTHS[depth.min(WIDTHS.len() - 1)];
        let x = PADDING
            + (0..depth)
                .map(|d| WIDTHS[d.min(WIDTHS.len() - 1)] + GAP)
                .sum::<f32>();
        let index = placed.len();
        placed.push(Placed {
            text: node.text.clone(),
            depth,
            x,
            y: 0.,
            width,
            parent,
            branch,
        });
        let y = if node.children.is_empty() {
            *row += ROW;
            *row - ROW
        } else {
            let ys: Vec<f32> = node
                .children
                .iter()
                .enumerate()
                .map(|(position, child)| {
                    let branch = if depth == 0 { position } else { branch };
                    place(child, depth + 1, Some(index), branch, row, placed)
                })
                .collect();
            (ys[0] + ys[ys.len() - 1]) / 2.
        };
        placed[index].y = y;
        y
    }
    let mut placed = Vec::new();
    let mut row = PADDING;
    place(root, 0, None, 0, &mut row, &mut placed);
    let width = placed
        .iter()
        .map(|node| node.x + node.width)
        .fold(0., f32::max)
        + PADDING;
    (placed, (width, row + PADDING))
}

impl NoteView {
    /// Whether a summary has content to draw, checked each frame without building the tree.
    pub(super) fn has_mindmap(&self) -> bool {
        self.current.as_ref().is_some_and(|session| {
            self.details
                .summaries
                .iter()
                .any(|summary| summary_has_content(&summary.body, &session.summary.title))
        })
    }

    /// The tree of the first summary that has content, if any.
    pub(super) fn mindmap_outline(&self) -> Option<Node> {
        let session = self.current.as_ref()?;
        let title = session.summary.title.as_ref();
        let summary = self
            .details
            .summaries
            .iter()
            .find(|summary| summary_has_content(&summary.body, title))?;
        let title = if title.trim().is_empty() {
            "Untitled note"
        } else {
            title
        };
        let root = outline(&stored_markdown(&summary.body, &summary.body_format), title);
        (!root.children.is_empty()).then_some(root)
    }

    /// The Markdown of the summary the map is drawn from.
    pub(super) fn mindmap_summary(&self) -> Option<String> {
        let session = self.current.as_ref()?;
        self.details
            .summaries
            .iter()
            .find(|summary| summary_has_content(&summary.body, &session.summary.title))
            .map(|summary| stored_markdown(&summary.body, &summary.body_format))
    }

    pub(super) fn mindmap_view(&mut self, colors: Theme, cx: &mut Context<Self>) -> AnyElement {
        let Some(root) = self.mindmap_outline() else {
            return div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .text_sm()
                .text_color(colors.muted_foreground)
                .child("Gere um resumo para ver o mapa mental.")
                .into_any_element();
        };
        let (nodes, (width, height)) = layout(&root);
        let edges: Vec<(f32, f32, f32, f32, usize)> = nodes
            .iter()
            .filter_map(|node| {
                let parent = &nodes[node.parent?];
                Some((
                    parent.x + parent.width,
                    parent.y + NODE_HEIGHT / 2.,
                    node.x,
                    node.y + NODE_HEIGHT / 2.,
                    node.branch,
                ))
            })
            .collect();
        let lines = canvas(
            |_, _, _| (),
            move |bounds, (), window, _| {
                for (x1, y1, x2, y2, branch) in &edges {
                    let at =
                        |x: f32, y: f32| point(bounds.origin.x + px(x), bounds.origin.y + px(y));
                    let middle = (x1 + x2) / 2.;
                    let mut path = PathBuilder::stroke(px(1.5));
                    path.move_to(at(*x1, *y1));
                    path.cubic_bezier_to(at(*x2, *y2), at(middle, *y1), at(middle, *y2));
                    if let Ok(path) = path.build() {
                        window.paint_path(
                            path,
                            gpui::Hsla::from(rgb(BRANCH_COLORS[branch % BRANCH_COLORS.len()]))
                                .opacity(0.55),
                        );
                    }
                }
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        let obsidian_summary = self.mindmap_summary().unwrap_or_default();
        let mermaid_text = mermaid(&root);
        let markdown_text = markdown(&root);
        let file_name = format!("{} - mapa mental.md", file_stem(&root.text));
        let action = |id: &'static str, label: &'static str| {
            div()
                .id(id)
                .a11y_button(label)
                .h_7()
                .px_2()
                .flex()
                .items_center()
                .border_1()
                .border_color(colors.input)
                .bg(colors.background)
                .text_xs()
                .font_weight(crate::ui::theme::MEDIUM)
                .text_color(colors.foreground)
                .cursor_pointer()
                .hover(move |style| style.bg(colors.accent))
                .child(label)
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .gap_2()
                    .px_4()
                    .py_2()
                    .child(
                        div()
                            .flex_1()
                            .text_xs()
                            .text_color(colors.muted_foreground)
                            .child("Gerado a partir do resumo; edite ou regenere o resumo para atualizar o mapa."),
                    )
                    .child(action("mindmap-copy-mermaid", "Copiar Mermaid").on_click(
                        cx.listener(move |_, _, _, cx| {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                mermaid_text.clone(),
                            ));
                            toasts::success("Mapa mental copiado como Mermaid", cx);
                        }),
                    ))
                    .child(action("mindmap-save-markdown", "Salvar Markdown").on_click(
                        cx.listener(move |_, _, _, cx| {
                            save(file_name.clone(), markdown_text.clone(), cx);
                        }),
                    )),
            )
            .child(
                div()
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .gap_2()
                    .px_4()
                    .pb_2()
                    .child(
                        action(
                            "mindmap-obsidian-toggle",
                            if self.obsidian_enabled {
                                "Obsidian: ligado"
                            } else {
                                "Obsidian: desligado"
                            },
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_obsidian(cx))),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_7()
                            .px_2()
                            .flex()
                            .items_center()
                            .border_1()
                            .border_color(colors.input)
                            .text_xs()
                            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation()
                            })
                            .child(self.obsidian_vault.clone()),
                    )
                    .child(action("mindmap-save-obsidian", "Salvar no Obsidian").on_click(
                        cx.listener(move |this, _, _, cx| {
                            let Some(session) = this.current.clone() else {
                                return;
                            };
                            this.save_to_obsidian(
                                session.summary.title.to_string(),
                                &session.summary.created_at,
                                obsidian_summary.clone(),
                                true,
                                cx,
                            );
                        }),
                    )),
            )
            .child(
                div()
                    .id("mindmap-canvas")
                    .flex_1()
                    .min_h_0()
                    .overflow_scroll()
                    .child(
                        div()
                            .relative()
                            .flex_shrink_0()
                            .w(px(width))
                            .h(px(height))
                            .child(lines)
                            .children(nodes.into_iter().enumerate().map(|(index, node)| {
                                let color: gpui::Hsla =
                                    rgb(BRANCH_COLORS[node.branch % BRANCH_COLORS.len()]).into();
                                div()
                                    .id(("mindmap-node", index))
                                    .absolute()
                                    .left(px(node.x))
                                    .top(px(node.y))
                                    .w(px(node.width))
                                    .h(px(NODE_HEIGHT))
                                    .px_2()
                                    .flex()
                                    .items_center()
                                    .text_xs()
                                    .map(|view| match node.depth {
                                        0 => view
                                            .justify_center()
                                            .bg(colors.primary)
                                            .text_color(colors.primary_foreground)
                                            .font_weight(FontWeight::SEMIBOLD),
                                        1 => view
                                            .bg(color.opacity(0.14))
                                            .border_1()
                                            .border_color(color.opacity(0.6))
                                            .text_color(colors.foreground)
                                            .font_weight(FontWeight::SEMIBOLD),
                                        _ => view
                                            .border_b_1()
                                            .border_color(color.opacity(0.45))
                                            .text_color(colors.foreground),
                                    })
                                    .child(div().min_w_0().truncate().child(node.text))
                            })),
                    ),
            )
            .into_any_element()
    }
}

fn file_stem(title: &str) -> String {
    let stem: String = title
        .chars()
        .map(|c| {
            if matches!(c, '/' | ':' | '\\') {
                '-'
            } else {
                c
            }
        })
        .take(80)
        .collect();
    if stem.trim().is_empty() {
        "note".into()
    } else {
        stem.trim().to_owned()
    }
}

fn save(name: String, contents: String, cx: &mut gpui::App) {
    let directory = dirs::download_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_default();
    let target = cx.prompt_for_new_path(&directory, Some(&name));
    cx.spawn(async move |cx| {
        let Ok(Ok(Some(path))) = target.await else {
            return;
        };
        let written = cx
            .background_executor()
            .spawn(async move { std::fs::write(&path, contents) })
            .await;
        cx.update(|cx| match written {
            Ok(()) => toasts::success("Mapa mental salvo", cx),
            Err(error) => toasts::show(
                toasts::Toast::warning("Mapa mental não foi salvo").description(error.to_string()),
                cx,
            ),
        });
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    const SUMMARY: &str = "# Resumo\n\n- **Orçamento:** aprovado para o [Q3](https://x.y/z)\n  - Detalhe do corte\n- Prazo `v2` em março\n\n# Decisões\n\n1. Contratar \"Ana\" (#42) por R\\$ 5 mil\n\n# Próximas ações\n\nNenhuma registrada.\n";

    #[test]
    fn outline_follows_headings_lists_and_paragraphs() {
        let root = outline(SUMMARY, "Planejamento");
        assert_eq!(root.text, "Planejamento");
        let branches: Vec<&str> = root
            .children
            .iter()
            .map(|node| node.text.as_str())
            .collect();
        assert_eq!(branches, ["Resumo", "Decisões", "Próximas ações"]);
        let resumo = &root.children[0];
        assert_eq!(resumo.children[0].text, "Orçamento: aprovado para o Q3");
        assert_eq!(resumo.children[0].children[0].text, "Detalhe do corte");
        assert_eq!(resumo.children[1].text, "Prazo v2 em março");
        assert_eq!(
            root.children[1].children[0].text,
            "Contratar \"Ana\" (#42) por R$ 5 mil"
        );
        assert_eq!(root.children[2].children[0].text, "Nenhuma registrada.");
    }

    #[test]
    fn outline_nests_deeper_headings_and_skips_a_repeated_title() {
        let root = outline(
            "# Planejamento\n## Tema\n### Sub\n- item\n## Outro\n```\n# not a heading\n```\n",
            "planejamento",
        );
        assert_eq!(root.children.len(), 2);
        assert_eq!(root.children[0].children[0].text, "Sub");
        assert_eq!(root.children[0].children[0].children[0].text, "item");
        assert!(root.children[1].children.is_empty());
    }

    #[test]
    fn mermaid_escapes_quotes_and_entities() {
        let diagram = mermaid(&outline(SUMMARY, "Plano \"A\""));
        assert!(
            diagram.starts_with("mindmap\n  root((\"Plano #quot;A#quot;\"))\n    n1[\"Resumo\"]\n")
        );
        assert!(
            diagram.contains("      n6[\"Contratar #quot;Ana#quot; (#35;42) por R$ 5 mil\"]\n")
        );
        assert!(!diagram.contains("\"Ana\""));
        let exported = markdown(&outline(SUMMARY, "Plano"));
        assert!(exported.starts_with(
            "# Plano\n\n- Resumo\n  - Orçamento: aprovado para o Q3\n    - Detalhe do corte\n"
        ));
        assert!(exported.contains("```mermaid\nmindmap\n"));
    }

    #[test]
    fn layout_centers_parents_and_keeps_rows_apart() {
        let (nodes, (width, height)) = layout(&outline(SUMMARY, "Plano"));
        let leaves: Vec<&Placed> = nodes
            .iter()
            .enumerate()
            .filter(|(index, _)| !nodes.iter().any(|node| node.parent == Some(*index)))
            .map(|(_, node)| node)
            .collect();
        for pair in leaves.windows(2) {
            assert!(pair[1].y - pair[0].y >= ROW);
        }
        let root = &nodes[0];
        let branches: Vec<&Placed> = nodes.iter().filter(|node| node.depth == 1).collect();
        assert_eq!(root.y, (branches[0].y + branches[2].y) / 2.);
        assert_eq!(branches[1].branch, 1);
        assert!(
            nodes
                .iter()
                .all(|node| node.x + node.width <= width && node.y + NODE_HEIGHT <= height)
        );
    }
}
