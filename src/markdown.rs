use std::collections::HashMap;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align, Color32, CornerRadius, Frame, Layout, Margin, RichText, Stroke, TextFormat, Ui,
    text::LayoutJob,
};
use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};

use crate::theme::{Palette, TEXT_BASE, TEXT_SM, TEXT_XS, font_mono, font_sans, font_semibold};
use crate::widgets::{Icon, ghost_icon_label_button, h_divider};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InlineSpan {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub strikethrough: bool,
    pub code: bool,
    pub link: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListItem {
    pub indent: u8,
    pub ordered: bool,
    pub number: usize,
    pub task_checked: Option<bool>,
    pub spans: Vec<InlineSpan>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    Code {
        lang: String,
        code: String,
    },
    Table {
        headers: Vec<Vec<InlineSpan>>,
        rows: Vec<Vec<Vec<InlineSpan>>>,
    },
    Heading {
        level: u8,
        spans: Vec<InlineSpan>,
    },
    List {
        items: Vec<ListItem>,
    },
    Blockquote(Vec<Block>),
    HorizontalRule,
    Paragraph(Vec<InlineSpan>),
}

struct CachedEntry {
    content_hash: u64,
    content_len: usize,
    last_tick: u64,
    blocks: Vec<Block>,
}

pub struct MarkdownCache {
    tick: u64,
    entries: HashMap<String, CachedEntry>,
    code_jobs: HashMap<(String, usize, u64, bool), LayoutJob>,
}

impl MarkdownCache {
    pub fn new() -> Self {
        Self {
            tick: 0,
            entries: HashMap::new(),
            code_jobs: HashMap::new(),
        }
    }

    pub fn get_or_parse(&mut self, msg_id: &str, content: &str) -> &[Block] {
        self.tick = self.tick.wrapping_add(1);
        let hash = fnv1a_hash(content.as_bytes());
        let len = content.len();

        let hit = self.entries.get_mut(msg_id).is_some_and(|e| {
            if e.content_hash == hash && e.content_len == len {
                e.last_tick = self.tick;
                true
            } else {
                false
            }
        });

        if !hit {
            if self.entries.len() >= 256 {
                self.evict_oldest();
            }
            self.entries.insert(
                msg_id.to_owned(),
                CachedEntry {
                    content_hash: hash,
                    content_len: len,
                    last_tick: self.tick,
                    blocks: parse_markdown(content),
                },
            );
        }
        &self.entries[msg_id].blocks
    }

    fn get_or_highlight_code(
        &mut self,
        msg_id: &str,
        block_idx: usize,
        lang: &str,
        code: &str,
        p: Palette,
    ) -> LayoutJob {
        let is_dark = p.bg_code.r() < 128;
        let code_hash = fnv1a_hash(code.as_bytes());
        let key = (msg_id.to_owned(), block_idx, code_hash, is_dark);
        if let Some(job) = self.code_jobs.get(&key) {
            return job.clone();
        }
        if self.code_jobs.len() >= 512 {
            self.code_jobs.clear();
        }
        let job = highlight_code_job(lang, code, p, is_dark);
        self.code_jobs.insert(key, job.clone());
        job
    }

    fn evict_oldest(&mut self) {
        let mut ticks: Vec<u64> = self.entries.values().map(|e| e.last_tick).collect();
        ticks.sort_unstable();
        if let Some(&cutoff) = ticks.get(ticks.len() / 2) {
            self.entries.retain(|_, v| v.last_tick > cutoff);
        }
    }

    pub fn invalidate(&mut self, msg_id: &str) {
        self.entries.remove(msg_id);
        self.code_jobs.retain(|(id, _, _, _), _| id != msg_id);
    }
}

fn fnv1a_hash(bytes: &[u8]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

#[derive(Default)]
struct InlineStyle {
    bold: u8,
    italic: u8,
    strikethrough: u8,
    link_stack: Vec<String>,
}

impl InlineStyle {
    fn push_text(&self, out: &mut Vec<InlineSpan>, text: &str, is_code: bool) {
        if text.is_empty() {
            return;
        }
        let link = self.link_stack.last().cloned();
        let bold = self.bold > 0;
        let italic = self.italic > 0;
        let strikethrough = self.strikethrough > 0;
        if let Some(last) = out.last_mut()
            && !is_code
            && !last.code
            && last.bold == bold
            && last.italic == italic
            && last.strikethrough == strikethrough
            && last.link == link
        {
            last.text.push_str(text);
            return;
        }
        out.push(InlineSpan {
            text: text.to_owned(),
            bold,
            italic,
            strikethrough,
            code: is_code,
            link,
        });
    }
}

struct ListLevel {
    ordered: bool,
    next_number: usize,
}

pub fn parse_markdown(source: &str) -> Vec<Block> {
    let mut opts = Options::empty();
    opts.insert(Options::ENABLE_TABLES);
    opts.insert(Options::ENABLE_STRIKETHROUGH);
    opts.insert(Options::ENABLE_TASKLISTS);

    let parser = Parser::new_ext(source, opts);

    let mut root_blocks: Vec<Block> = Vec::new();
    let mut quote_depth = 0usize;
    let mut quote_blocks: Vec<Block> = Vec::new();

    let mut style = InlineStyle::default();
    let mut active_spans: Vec<InlineSpan> = Vec::new();
    let mut active_heading: Option<u8> = None;

    let mut in_code_block = false;
    let mut code_lang = String::new();
    let mut code_buf = String::new();

    let mut list_stack: Vec<ListLevel> = Vec::new();
    let mut list_items: Vec<ListItem> = Vec::new();
    let mut active_item_task: Option<bool> = None;
    let mut in_list_item = false;

    let mut in_table = false;
    let mut in_table_head = false;
    let mut table_headers: Vec<Vec<InlineSpan>> = Vec::new();
    let mut table_rows: Vec<Vec<Vec<InlineSpan>>> = Vec::new();
    let mut current_row: Vec<Vec<InlineSpan>> = Vec::new();

    let push_block = |block: Block,
                      quote_depth: usize,
                      quote_blocks: &mut Vec<Block>,
                      root_blocks: &mut Vec<Block>| {
        if quote_depth > 0 {
            quote_blocks.push(block);
        } else {
            root_blocks.push(block);
        }
    };

    let flush_list_item = |in_list_item: &mut bool,
                           active_spans: &mut Vec<InlineSpan>,
                           active_item_task: &mut Option<bool>,
                           list_stack: &mut [ListLevel],
                           list_items: &mut Vec<ListItem>| {
        if !*in_list_item {
            return;
        }
        let spans = std::mem::take(active_spans);
        let task = active_item_task.take();
        if !spans.is_empty() || task.is_some() {
            let indent = list_stack.len().saturating_sub(1).min(4) as u8;
            let (ordered, number) = if let Some(top) = list_stack.last_mut() {
                if top.ordered {
                    let n = top.next_number;
                    top.next_number += 1;
                    (true, n)
                } else {
                    (false, 0)
                }
            } else {
                (false, 0)
            };
            list_items.push(ListItem {
                indent,
                ordered,
                number,
                task_checked: task,
                spans,
            });
        }
        *in_list_item = false;
    };

    for event in parser {
        match event {
            Event::Start(Tag::Paragraph) => {
                if !in_list_item {
                    active_spans.clear();
                } else if !active_spans.is_empty() {
                    style.push_text(&mut active_spans, "\n", false);
                }
            }
            Event::End(TagEnd::Paragraph) => {
                if !in_list_item {
                    let spans = std::mem::take(&mut active_spans);
                    if !spans.is_empty() {
                        push_block(
                            Block::Paragraph(spans),
                            quote_depth,
                            &mut quote_blocks,
                            &mut root_blocks,
                        );
                    }
                }
            }
            Event::Start(Tag::Heading { level, .. }) => {
                active_heading = Some(match level {
                    HeadingLevel::H1 => 1,
                    HeadingLevel::H2 => 2,
                    HeadingLevel::H3 => 3,
                    HeadingLevel::H4 => 4,
                    HeadingLevel::H5 => 5,
                    HeadingLevel::H6 => 6,
                });
                active_spans.clear();
            }
            Event::End(TagEnd::Heading(_)) => {
                let lvl = active_heading.take().unwrap_or(2);
                let spans = std::mem::take(&mut active_spans);
                if !spans.is_empty() {
                    push_block(
                        Block::Heading { level: lvl, spans },
                        quote_depth,
                        &mut quote_blocks,
                        &mut root_blocks,
                    );
                }
            }
            Event::Start(Tag::CodeBlock(kind)) => {
                if in_list_item {
                    flush_list_item(
                        &mut in_list_item,
                        &mut active_spans,
                        &mut active_item_task,
                        &mut list_stack,
                        &mut list_items,
                    );
                    if !list_items.is_empty() {
                        let items = std::mem::take(&mut list_items);
                        push_block(
                            Block::List { items },
                            quote_depth,
                            &mut quote_blocks,
                            &mut root_blocks,
                        );
                    }
                }
                in_code_block = true;
                code_buf.clear();
                code_lang = match kind {
                    CodeBlockKind::Fenced(info) => {
                        let first = info.split_whitespace().next().unwrap_or("").trim();
                        if first.is_empty() {
                            "text".to_owned()
                        } else {
                            first.to_owned()
                        }
                    }
                    CodeBlockKind::Indented => "text".to_owned(),
                };
            }
            Event::End(TagEnd::CodeBlock) => {
                in_code_block = false;
                let code = std::mem::take(&mut code_buf);
                let trimmed_code = code.strip_suffix('\n').unwrap_or(&code).to_owned();
                push_block(
                    Block::Code {
                        lang: std::mem::take(&mut code_lang),
                        code: trimmed_code,
                    },
                    quote_depth,
                    &mut quote_blocks,
                    &mut root_blocks,
                );
            }
            Event::Start(Tag::BlockQuote(_)) => {
                quote_depth += 1;
            }
            Event::End(TagEnd::BlockQuote(_)) => {
                quote_depth = quote_depth.saturating_sub(1);
                if quote_depth == 0 {
                    let inner = std::mem::take(&mut quote_blocks);
                    if !inner.is_empty() {
                        root_blocks.push(Block::Blockquote(inner));
                    }
                }
            }
            Event::Start(Tag::List(start_num)) => {
                if in_list_item {
                    flush_list_item(
                        &mut in_list_item,
                        &mut active_spans,
                        &mut active_item_task,
                        &mut list_stack,
                        &mut list_items,
                    );
                }
                list_stack.push(ListLevel {
                    ordered: start_num.is_some(),
                    next_number: start_num.unwrap_or(1) as usize,
                });
            }
            Event::End(TagEnd::List(_)) => {
                list_stack.pop();
                if list_stack.is_empty() && !list_items.is_empty() {
                    let items = std::mem::take(&mut list_items);
                    push_block(
                        Block::List { items },
                        quote_depth,
                        &mut quote_blocks,
                        &mut root_blocks,
                    );
                }
            }
            Event::Start(Tag::Item) => {
                in_list_item = true;
                active_spans.clear();
                active_item_task = None;
            }
            Event::End(TagEnd::Item) => {
                flush_list_item(
                    &mut in_list_item,
                    &mut active_spans,
                    &mut active_item_task,
                    &mut list_stack,
                    &mut list_items,
                );
            }
            Event::TaskListMarker(checked) => {
                active_item_task = Some(checked);
            }
            Event::Start(Tag::Table(_)) => {
                in_table = true;
                table_headers.clear();
                table_rows.clear();
            }
            Event::End(TagEnd::Table) => {
                in_table = false;
                let headers = std::mem::take(&mut table_headers);
                let rows = std::mem::take(&mut table_rows);
                push_block(
                    Block::Table { headers, rows },
                    quote_depth,
                    &mut quote_blocks,
                    &mut root_blocks,
                );
            }
            Event::Start(Tag::TableHead) => {
                in_table_head = true;
                current_row.clear();
            }
            Event::End(TagEnd::TableHead) => {
                in_table_head = false;
                table_headers = std::mem::take(&mut current_row);
            }
            Event::Start(Tag::TableRow) => {
                current_row.clear();
            }
            Event::End(TagEnd::TableRow) => {
                if !in_table_head {
                    table_rows.push(std::mem::take(&mut current_row));
                }
            }
            Event::Start(Tag::TableCell) => {
                active_spans.clear();
            }
            Event::End(TagEnd::TableCell) => {
                if in_table {
                    current_row.push(std::mem::take(&mut active_spans));
                }
            }
            Event::Start(Tag::Strong) => style.bold = style.bold.saturating_add(1),
            Event::End(TagEnd::Strong) => style.bold = style.bold.saturating_sub(1),
            Event::Start(Tag::Emphasis) => style.italic = style.italic.saturating_add(1),
            Event::End(TagEnd::Emphasis) => style.italic = style.italic.saturating_sub(1),
            Event::Start(Tag::Strikethrough) => {
                style.strikethrough = style.strikethrough.saturating_add(1);
            }
            Event::End(TagEnd::Strikethrough) => {
                style.strikethrough = style.strikethrough.saturating_sub(1);
            }
            Event::Start(Tag::Link { dest_url, .. }) => {
                style.link_stack.push(dest_url.into_string());
            }
            Event::End(TagEnd::Link) => {
                style.link_stack.pop();
            }
            Event::Text(t) => {
                if in_code_block {
                    code_buf.push_str(&t);
                } else {
                    style.push_text(&mut active_spans, &t, false);
                }
            }
            Event::Code(c) => {
                if in_code_block {
                    code_buf.push_str(&c);
                } else {
                    style.push_text(&mut active_spans, &c, true);
                }
            }
            Event::SoftBreak => {
                if in_code_block {
                    code_buf.push('\n');
                } else {
                    style.push_text(&mut active_spans, "\n", false);
                }
            }
            Event::HardBreak => {
                if in_code_block {
                    code_buf.push('\n');
                } else {
                    style.push_text(&mut active_spans, "\n", false);
                }
            }
            Event::Rule => {
                push_block(
                    Block::HorizontalRule,
                    quote_depth,
                    &mut quote_blocks,
                    &mut root_blocks,
                );
            }
            Event::Html(h) | Event::InlineHtml(h) => {
                if in_code_block {
                    code_buf.push_str(&h);
                } else {
                    style.push_text(&mut active_spans, &h, false);
                }
            }
            _ => {}
        }
    }

    if in_code_block && !code_buf.is_empty() {
        let code = code_buf.strip_suffix('\n').unwrap_or(&code_buf).to_owned();
        push_block(
            Block::Code {
                lang: if code_lang.is_empty() {
                    "text".to_owned()
                } else {
                    code_lang
                },
                code,
            },
            quote_depth,
            &mut quote_blocks,
            &mut root_blocks,
        );
    }
    if !list_items.is_empty() {
        push_block(
            Block::List { items: list_items },
            quote_depth,
            &mut quote_blocks,
            &mut root_blocks,
        );
    }
    if !quote_blocks.is_empty() {
        root_blocks.push(Block::Blockquote(quote_blocks));
    }

    root_blocks
}

fn spans_to_layout_job(
    spans: &[InlineSpan],
    font_size: f32,
    line_height: f32,
    base_color: Color32,
    default_bold: bool,
    p: Palette,
) -> LayoutJob {
    let mut job = LayoutJob::default();
    for span in spans {
        let is_bold = default_bold || span.bold;
        let mut fmt = if span.code {
            TextFormat {
                font_id: font_mono((font_size - 1.5).max(TEXT_XS)),
                color: p.text_code_inline,
                background: p.bg_code_inline,
                line_height: Some(line_height),
                ..Default::default()
            }
        } else {
            TextFormat {
                font_id: if is_bold {
                    font_semibold(font_size)
                } else {
                    font_sans(font_size)
                },
                color: if span.link.is_some() {
                    p.accent
                } else if is_bold {
                    p.text_primary
                } else if span.italic {
                    p.text_secondary
                } else {
                    base_color
                },
                italics: span.italic,
                line_height: Some(line_height),
                ..Default::default()
            }
        };
        if span.strikethrough {
            fmt.strikethrough = Stroke::new(1.0_f32, p.text_muted);
        }
        if span.link.is_some() {
            fmt.underline = Stroke::new(1.0_f32, p.accent);
        }
        if span.code {
            job.append(" ", 0.0, fmt.clone());
            job.append(&span.text, 0.0, fmt.clone());
            job.append(" ", 0.0, fmt);
        } else {
            job.append(&span.text, 0.0, fmt);
        }
    }
    job
}

fn render_inline_spans(
    ui: &mut Ui,
    spans: &[InlineSpan],
    font_size: f32,
    line_height: f32,
    base_color: Color32,
    default_bold: bool,
    p: Palette,
) {
    let links: Vec<(&str, &str)> = spans
        .iter()
        .filter_map(|s| s.link.as_deref().map(|url| (s.text.as_str(), url)))
        .collect();

    let job = spans_to_layout_job(spans, font_size, line_height, base_color, default_bold, p);
    ui.add(egui::Label::new(job).wrap().selectable(true));

    if !links.is_empty() {
        ui.add_space(2.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            for (label, url) in links {
                let display = if label.trim().is_empty() { url } else { label };
                ui.hyperlink_to(
                    RichText::new(format!("↗ {display}"))
                        .font(font_mono(TEXT_XS))
                        .color(p.accent),
                    url,
                )
                .on_hover_text(url);
            }
        });
    }
}

pub fn render_markdown(
    ui: &mut Ui,
    msg_id: &str,
    content: &str,
    p: Palette,
    cache: &mut MarkdownCache,
    copied_key: &mut Option<(String, Instant)>,
) {
    let blocks = cache.get_or_parse(msg_id, content).to_vec();
    let max_prose_w = ui.available_width().min(680.0);
    render_block_list(ui, msg_id, &blocks, max_prose_w, p, cache, copied_key, 0);
}

#[allow(clippy::too_many_arguments)]
fn render_block_list(
    ui: &mut Ui,
    msg_id: &str,
    blocks: &[Block],
    max_prose_w: f32,
    p: Palette,
    cache: &mut MarkdownCache,
    copied_key: &mut Option<(String, Instant)>,
    id_offset: usize,
) {
    for (idx, block) in blocks.iter().enumerate() {
        let salt_idx = id_offset * 100 + idx;
        if idx > 0 {
            ui.add_space(10.0);
        }
        match block {
            Block::Code { lang, code } => {
                let copy_id = format!("code:{msg_id}:{salt_idx}");
                let is_copied = copied_key.as_ref().is_some_and(|(k, t)| {
                    k == &copy_id && t.elapsed() < Duration::from_millis(1500)
                });
                let code_job = cache.get_or_highlight_code(msg_id, salt_idx, lang, code, p);

                Frame::new()
                    .fill(p.bg_code)
                    .stroke(Stroke::new(1.0_f32, p.border))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::same(0))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width().min(700.0));
                        Frame::new()
                            .fill(p.bg_surface)
                            .corner_radius(CornerRadius {
                                nw: 10,
                                ne: 10,
                                sw: 0,
                                se: 0,
                            })
                            .inner_margin(Margin::symmetric(14, 6))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(lang)
                                            .font(font_mono(TEXT_XS))
                                            .color(p.text_muted),
                                    );
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        let (ic, lbl, col) = if is_copied {
                                            (Icon::Check, "Copied", p.status_ok)
                                        } else {
                                            (Icon::Copy, "Copy", p.text_secondary)
                                        };
                                        if ghost_icon_label_button(ui, ic, lbl, col, p).clicked() {
                                            ui.ctx().copy_text(code.clone());
                                            *copied_key = Some((copy_id, Instant::now()));
                                        }
                                    });
                                });
                            });

                        h_divider(ui, p.border);

                        Frame::new()
                            .inner_margin(Margin::symmetric(16, 12))
                            .show(ui, |ui| {
                                egui::ScrollArea::horizontal()
                                    .id_salt(("code_scroll", msg_id, salt_idx))
                                    .show(ui, |ui| {
                                        ui.add(
                                            egui::Label::new(code_job).selectable(true).extend(),
                                        );
                                    });
                            });
                    });
            }
            Block::Table { headers, rows } => {
                let col_count = headers
                    .len()
                    .max(rows.iter().map(Vec::len).max().unwrap_or(0));
                Frame::new()
                    .fill(p.bg_surface)
                    .stroke(Stroke::new(1.0_f32, p.border))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::same(12))
                    .show(ui, |ui| {
                        ui.set_max_width(ui.available_width().min(700.0));
                        egui::ScrollArea::horizontal()
                            .id_salt(("md_table", msg_id, salt_idx))
                            .show(ui, |ui| {
                                egui::Grid::new(("md_table_grid", msg_id, salt_idx))
                                    .striped(true)
                                    .spacing([18.0, 8.0])
                                    .show(ui, |ui| {
                                        for c in 0..col_count {
                                            if let Some(h) = headers.get(c) {
                                                let job = spans_to_layout_job(
                                                    h,
                                                    TEXT_SM,
                                                    20.0,
                                                    p.text_secondary,
                                                    true,
                                                    p,
                                                );
                                                ui.add(egui::Label::new(job).selectable(true));
                                            } else {
                                                ui.label("");
                                            }
                                        }
                                        ui.end_row();
                                        for row in rows {
                                            for c in 0..col_count {
                                                if let Some(cell) = row.get(c) {
                                                    let job = spans_to_layout_job(
                                                        cell,
                                                        TEXT_SM,
                                                        20.0,
                                                        p.text_primary,
                                                        false,
                                                        p,
                                                    );
                                                    ui.add(egui::Label::new(job).selectable(true));
                                                } else {
                                                    ui.label("");
                                                }
                                            }
                                            ui.end_row();
                                        }
                                    });
                            });
                    });
            }
            Block::Heading { level, spans } => {
                let (size, lh, top_pad) = match *level {
                    1 => (TEXT_BASE + 4.5, 27.0, 6.0),
                    2 => (TEXT_BASE + 2.5, 25.0, 4.0),
                    _ => (TEXT_BASE + 0.8, 23.0, 2.0),
                };
                ui.add_space(top_pad);
                ui.vertical(|ui| {
                    ui.set_max_width(max_prose_w);
                    render_inline_spans(ui, spans, size, lh, p.text_primary, true, p);
                });
            }
            Block::HorizontalRule => {
                ui.add_space(4.0);
                h_divider(ui, p.border);
                ui.add_space(4.0);
            }
            Block::Blockquote(inner_blocks) => {
                ui.horizontal(|ui| {
                    let start_y = ui.cursor().top();
                    ui.add_space(12.0);
                    ui.vertical(|ui| {
                        let inner_w = (max_prose_w - 16.0).max(120.0);
                        ui.set_max_width(inner_w);
                        render_block_list(
                            ui,
                            msg_id,
                            inner_blocks,
                            inner_w,
                            p,
                            cache,
                            copied_key,
                            salt_idx + 1,
                        );
                    });
                    let end_y = ui.min_rect().bottom();
                    let bar = egui::Rect::from_min_max(
                        egui::pos2(ui.min_rect().left(), start_y),
                        egui::pos2(ui.min_rect().left() + 2.0, end_y),
                    );
                    ui.painter().rect_filled(bar, 1.0, p.accent);
                });
            }
            Block::List { items } => {
                for item in items {
                    let indent_px = 4.0 + f32::from(item.indent) * 16.0;
                    ui.horizontal_top(|ui| {
                        let (bullet, bullet_col) = if let Some(checked) = item.task_checked {
                            if checked {
                                ("[x]".to_owned(), p.status_ok)
                            } else {
                                ("[ ]".to_owned(), p.text_muted)
                            }
                        } else if item.ordered {
                            (format!("{}.", item.number), p.accent)
                        } else if item.indent == 0 {
                            ("–".to_owned(), p.accent)
                        } else {
                            ("◦".to_owned(), p.text_muted)
                        };
                        ui.add_space(indent_px);
                        ui.label(
                            RichText::new(bullet)
                                .font(font_mono(TEXT_SM))
                                .color(bullet_col),
                        );
                        ui.vertical(|ui| {
                            ui.set_max_width((max_prose_w - indent_px - 22.0).max(120.0));
                            render_inline_spans(
                                ui,
                                &item.spans,
                                TEXT_BASE,
                                23.0,
                                p.text_primary,
                                false,
                                p,
                            );
                        });
                    });
                }
            }
            Block::Paragraph(spans) => {
                ui.vertical(|ui| {
                    ui.set_max_width(max_prose_w);
                    render_inline_spans(ui, spans, TEXT_BASE, 23.0, p.text_primary, false, p);
                });
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Lightweight multi-language syntax highlighter (zero external grammar deps)
// ---------------------------------------------------------------------------

struct SyntaxColors {
    plain: Color32,
    keyword: Color32,
    string: Color32,
    comment: Color32,
    number: Color32,
    type_name: Color32,
}

impl SyntaxColors {
    fn for_palette(p: Palette, is_dark: bool) -> Self {
        if is_dark {
            Self {
                plain: p.text_primary,
                keyword: Color32::from_rgb(0xE8, 0xA8, 0x4A), // Pyrometer Gold
                string: Color32::from_rgb(0x6E, 0xD2, 0xA0),  // Sage Emerald
                comment: Color32::from_rgb(0x6E, 0x76, 0x85), // Basalt Muted
                number: Color32::from_rgb(0x7C, 0xB7, 0xF5),  // Instrument Blue
                type_name: Color32::from_rgb(0xD2, 0x9F, 0xF5), // Lavender
            }
        } else {
            Self {
                plain: p.text_primary,
                keyword: Color32::from_rgb(0x9E, 0x56, 0x05),
                string: Color32::from_rgb(0x16, 0x73, 0x47),
                comment: Color32::from_rgb(0x74, 0x7C, 0x8B),
                number: Color32::from_rgb(0x1B, 0x5E, 0xA8),
                type_name: Color32::from_rgb(0x6E, 0x39, 0x9E),
            }
        }
    }
}

fn keywords_for_lang(lang: &str) -> &'static [&'static str] {
    match lang.to_ascii_lowercase().as_str() {
        "rs" | "rust" => &[
            "fn", "let", "mut", "pub", "struct", "enum", "impl", "trait", "for", "while", "loop",
            "if", "else", "match", "return", "break", "continue", "use", "mod", "crate", "super",
            "self", "Self", "const", "static", "async", "await", "move", "ref", "where", "type",
            "unsafe", "extern", "as", "in", "true", "false",
        ],
        "py" | "python" => &[
            "def", "class", "if", "elif", "else", "for", "while", "return", "yield", "import",
            "from", "as", "with", "try", "except", "finally", "raise", "pass", "break", "continue",
            "lambda", "async", "await", "and", "or", "not", "in", "is", "True", "False", "None",
        ],
        "js" | "jsx" | "ts" | "tsx" | "javascript" | "typescript" => &[
            "function",
            "const",
            "let",
            "var",
            "return",
            "if",
            "else",
            "for",
            "while",
            "switch",
            "case",
            "break",
            "continue",
            "class",
            "extends",
            "new",
            "this",
            "import",
            "export",
            "from",
            "default",
            "async",
            "await",
            "try",
            "catch",
            "finally",
            "throw",
            "type",
            "interface",
            "enum",
            "true",
            "false",
            "null",
            "undefined",
        ],
        "c" | "cpp" | "cc" | "cxx" | "h" | "hpp" | "cuda" | "cu" => &[
            "int",
            "void",
            "char",
            "float",
            "double",
            "bool",
            "auto",
            "const",
            "static",
            "struct",
            "class",
            "enum",
            "namespace",
            "using",
            "template",
            "typename",
            "if",
            "else",
            "for",
            "while",
            "switch",
            "case",
            "return",
            "break",
            "continue",
            "sizeof",
            "typedef",
            "true",
            "false",
            "nullptr",
            "NULL",
            "public",
            "private",
            "protected",
            "virtual",
            "override",
        ],
        "go" | "golang" => &[
            "func",
            "package",
            "import",
            "var",
            "const",
            "type",
            "struct",
            "interface",
            "map",
            "chan",
            "go",
            "defer",
            "if",
            "else",
            "for",
            "range",
            "switch",
            "case",
            "select",
            "return",
            "break",
            "continue",
            "true",
            "false",
            "nil",
        ],
        "sh" | "bash" | "zsh" | "shell" => &[
            "if", "then", "else", "elif", "fi", "for", "in", "do", "done", "while", "case", "esac",
            "function", "local", "export", "return", "exit", "echo", "cd", "sudo", "true", "false",
        ],
        "sql" => &[
            "SELECT", "FROM", "WHERE", "JOIN", "LEFT", "RIGHT", "INNER", "ON", "GROUP", "BY",
            "ORDER", "LIMIT", "INSERT", "INTO", "VALUES", "UPDATE", "SET", "DELETE", "CREATE",
            "TABLE", "DROP", "ALTER", "AS", "AND", "OR", "NOT", "NULL", "select", "from", "where",
            "join", "order", "group", "by", "limit", "insert", "update", "delete", "as", "and",
            "or", "not", "null",
        ],
        "json" | "toml" | "yaml" | "yml" => &["true", "false", "null"],
        _ => &[],
    }
}

fn line_comment_prefix(lang: &str) -> Option<&'static str> {
    match lang.to_ascii_lowercase().as_str() {
        "py" | "python" | "sh" | "bash" | "zsh" | "shell" | "toml" | "yaml" | "yml" => Some("#"),
        "sql" => Some("--"),
        "json" | "text" | "txt" | "md" | "markdown" => None,
        _ => Some("//"),
    }
}

pub fn highlight_code_job(lang: &str, code: &str, p: Palette, is_dark: bool) -> LayoutJob {
    let mut job = LayoutJob::default();
    let colors = SyntaxColors::for_palette(p, is_dark);
    let make_fmt = |color: Color32| TextFormat {
        font_id: font_mono(TEXT_SM),
        color,
        line_height: Some(21.0),
        ..Default::default()
    };

    let keywords = keywords_for_lang(lang);
    let comment_prefix = line_comment_prefix(lang);
    let is_json = lang.eq_ignore_ascii_case("json");

    if keywords.is_empty() && comment_prefix.is_none() && !is_json {
        job.append(code, 0.0, make_fmt(colors.plain));
        return job;
    }

    let bytes = code.as_bytes();
    let len = bytes.len();
    let mut i = 0;

    while i < len {
        // Line comment
        if let Some(cp) = comment_prefix
            && code[i..].starts_with(cp)
        {
            let start = i;
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            job.append(&code[start..i], 0.0, make_fmt(colors.comment));
            continue;
        }

        // C-style block comment
        if comment_prefix == Some("//") && code[i..].starts_with("/*") {
            let start = i;
            i += 2;
            while i + 1 < len && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(len);
            job.append(&code[start..i], 0.0, make_fmt(colors.comment));
            continue;
        }

        // Quoted string literal
        if bytes[i] == b'"'
            || (bytes[i] == b'\''
                && !lang.eq_ignore_ascii_case("rust")
                && !lang.eq_ignore_ascii_case("rs"))
        {
            let quote = bytes[i];
            let start = i;
            i += 1;
            while i < len {
                if bytes[i] == b'\\' && i + 1 < len {
                    i += 2;
                    continue;
                }
                if bytes[i] == quote {
                    i += 1;
                    break;
                }
                if bytes[i] == b'\n' {
                    break;
                }
                i += 1;
            }
            let col = if is_json && code[i..].trim_start().starts_with(':') {
                colors.keyword
            } else {
                colors.string
            };
            job.append(&code[start..i], 0.0, make_fmt(col));
            continue;
        }

        // Numeric literal
        if bytes[i].is_ascii_digit()
            && (i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_'))
        {
            let start = i;
            while i < len
                && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'.' || bytes[i] == b'_')
            {
                i += 1;
            }
            job.append(&code[start..i], 0.0, make_fmt(colors.number));
            continue;
        }

        // Identifier / keyword / PascalCase type
        if bytes[i].is_ascii_alphabetic() || bytes[i] == b'_' {
            let start = i;
            while i < len && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let word = &code[start..i];
            let col = if keywords.contains(&word) {
                colors.keyword
            } else if word.len() > 1
                && word.as_bytes()[0].is_ascii_uppercase()
                && word.bytes().any(|b| b.is_ascii_lowercase())
            {
                colors.type_name
            } else {
                colors.plain
            };
            job.append(word, 0.0, make_fmt(col));
            continue;
        }

        // Plain punctuation / whitespace / UTF-8 char
        let start = i;
        let ch = code[i..].chars().next().unwrap_or(' ');
        i += ch.len_utf8();
        job.append(&code[start..i], 0.0, make_fmt(colors.plain));
    }

    job
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::ThemeMode;

    #[test]
    fn parses_headings_tables_nested_lists_strikethrough_links_and_fences() {
        let md = "## Snapshot\n\nVisit [Kiln](https://example.com) and ~~old~~ **bold `code`**.\n\n---\n\n- [x] Done task\n  - Child\n1. First\n2. Second\n\n| Col A | Col B |\n|---|---|\n| **OR** | `val` |\n\n~~~~markdown\n```rust\nfn main() {}\n```\n~~~~\n";
        let blocks = parse_markdown(md);
        assert!(matches!(&blocks[0], Block::Heading { level: 2, .. }));
        match &blocks[1] {
            Block::Paragraph(spans) => {
                assert!(
                    spans
                        .iter()
                        .any(|s| s.link.as_deref() == Some("https://example.com"))
                );
                assert!(spans.iter().any(|s| s.strikethrough && s.text == "old"));
                assert!(spans.iter().any(|s| s.bold && s.code && s.text == "code"));
            }
            other => panic!("expected paragraph, got {other:?}"),
        }
        assert!(matches!(&blocks[2], Block::HorizontalRule));
        assert!(matches!(&blocks[3], Block::List { items } if items[0].task_checked == Some(true)));
        assert!(
            matches!(&blocks[4], Block::List { items } if items.len() == 2 && items[0].ordered)
        );
        assert!(
            matches!(&blocks[5], Block::Table { headers, rows } if headers.len() == 2 && rows.len() == 1)
        );
        assert!(
            matches!(&blocks[6], Block::Code { lang, code } if lang == "markdown" && code.contains("fn main()"))
        );
    }

    #[test]
    fn cache_invalidates_on_equal_length_content_change() {
        let mut cache = MarkdownCache::new();
        let b1 = cache.get_or_parse("m1", "hello").to_vec();
        let b2 = cache.get_or_parse("m1", "world").to_vec();
        assert_ne!(b1, b2);
    }

    #[test]
    fn highlights_rust_code_tokens() {
        let p = Palette::for_mode(ThemeMode::Dark);
        let job = highlight_code_job("rust", "fn main() { let x = 42; // hi\n}", p, true);
        assert!(job.sections.len() > 5);
        assert_eq!(job.text, "fn main() { let x = 42; // hi\n}");
    }
}
