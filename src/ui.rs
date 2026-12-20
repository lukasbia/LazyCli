use crate::{centered_rect, App, Message, PROVIDERS};
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use ratatui::{
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span, Text},
    widgets::{Block, Borders, Cell, Clear, Paragraph, Row, Table, Wrap},
    Frame,
};

pub(crate) fn draw(frame: &mut Frame, app: &mut App) {
    let area = frame.area();
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(6),
            Constraint::Min(5),
            Constraint::Length(6),
        ])
        .split(area);
    draw_header(frame, rows[0], app);
    if app.setup {
        draw_setup(frame, rows[1], app);
    } else {
        draw_conversation(frame, rows[1], app);
    }
    draw_input(frame, rows[2], app);
    if app.system_prompt_editor {
        draw_system_prompt_editor(frame, app);
    } else if app.automation_open {
        draw_automation(frame, app);
    } else if app.stats_open {
        draw_stats(frame, app);
    } else if app.project_picker {
        draw_project_picker(frame, app);
    } else if app.session_picker {
        draw_session_picker(frame, app);
    } else if app.model_picker {
        draw_model_picker(frame, app);
    } else if app.provider_picker || app.provider_key_modal {
        draw_provider_overlay(frame, app);
    } else if app.input.starts_with('/') && app.pending_question.is_none() {
        draw_command_menu(frame, app);
    }
    if app.custom_answer_mode {
        draw_custom_answer(frame, app);
    }
}

pub(crate) fn draw_header(frame: &mut Frame, area: Rect, app: &mut App) {
    // Render the wordmark as individual terminal pixels, not literal hash characters.
    let glyphs = [
        ["###", "#.#", "###", "#.#", "#.#"], // A
        ["##.", "#.#", "##.", "#.#", "##."], // B
        ["###", "#..", "#..", "#..", "###"], // C
        ["##.", "#.#", "#.#", "#.#", "##."], // D
        ["###", "#..", "##.", "#..", "###"], // E
        ["###", "#..", "##.", "#..", "#.."], // F
        ["###", "#..", "#.#", "#.#", "###"], // G
        ["#.#", "#.#", "###", "#.#", "#.#"], // H
        ["###", ".#.", ".#.", ".#.", "###"], // I
        ["..#", "..#", "..#", "#.#", "###"], // J
        ["#.#", "##.", "#..", "##.", "#.#"], // K
        ["#..", "#..", "#..", "#..", "###"], // L
        ["#.#", "###", "###", "#.#", "#.#"], // N
        ["###", "#.#", "#.#", "#.#", "###"], // O
        ["##.", "#.#", "##.", "#..", "#.."], // P
        ["##.", "#.#", "##.", "#.#", "#.#"], // R
        ["###", ".#.", ".#.", ".#.", ".#."], // T
        ["#.#", "#.#", "#.#", "#.#", "###"], // U
        ["#.#", "#.#", ".#.", ".#.", ".#."], // Y
        ["###", "..#", ".#.", "#..", "###"], // Z
    ];
    let letters = [11usize, 0, 19, 18, 0, 6, 4, 12, 16]; // LAZYAGENT
    let logo: Vec<Line> = (0..5)
        .map(|row| {
            let mut pixels = Vec::new();
            for (index, glyph) in letters.iter().enumerate() {
                if index > 0 {
                    pixels.push(Span::raw(" "));
                }
                for pixel in glyphs[*glyph][row].chars() {
                    pixels.push(if pixel == '#' {
                        Span::styled("█", Style::default().fg(Color::Gray))
                    } else {
                        Span::raw(" ")
                    });
                }
            }
            Line::from(pixels)
        })
        .collect();
    let logo_area = Rect {
        x: area.x,
        y: area.y,
        width: area.width,
        height: area.height.saturating_sub(1),
    };
    app.conversation_button_rect = Rect {
        x: area.x,
        y: area.y,
        width: 11.min(area.width),
        height: 1.min(area.height),
    };
    frame.render_widget(
        Paragraph::new(" Chats ")
            .style(
                Style::default()
                    .fg(Color::White)
                    .add_modifier(Modifier::BOLD),
            )
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(Color::DarkGray)),
            ),
        app.conversation_button_rect,
    );
    frame.render_widget(
        Paragraph::new(Text::from(logo)).alignment(Alignment::Center),
        logo_area,
    );
    let version_area = Rect {
        x: area.x,
        y: area.y.saturating_add(5),
        width: area.width,
        height: 1.min(area.height.saturating_sub(5)),
    };
    frame.render_widget(
        Paragraph::new("V1.0.0")
            .style(Style::default().fg(Color::DarkGray))
            .alignment(Alignment::Center),
        version_area,
    );
}

pub(crate) fn semantic_color(text: &str) -> Color {
    let trimmed = text.trim_start();
    let lower = trimmed.to_ascii_lowercase();
    if trimmed.starts_with('-') || lower.starts_with("deleted:") || lower.starts_with("removed:") {
        Color::Red
    } else if trimmed.starts_with('+')
        || [
            "added:",
            "created:",
            "finished",
            "completed",
            "success",
            "done",
        ]
        .iter()
        .any(|word| lower.starts_with(word))
    {
        Color::Green
    } else if [
        "error",
        "failed",
        "failure",
        "request failed",
        "could not",
        "denied",
    ]
    .iter()
    .any(|word| lower.contains(word))
    {
        Color::Red
    } else if ["warning", "deprecated", "pending"]
        .iter()
        .any(|word| lower.starts_with(word))
    {
        Color::Yellow
    } else if trimmed.starts_with("```") {
        Color::Cyan
    } else {
        Color::Gray
    }
}

/// Convert CommonMark into Ratatui spans so chat content is rendered as formatted Markdown.
fn markdown_lines(markdown: &str) -> Vec<Line<'static>> {
    let parser = Parser::new_ext(markdown, Options::all());
    let mut lines: Vec<Line<'static>> = Vec::new();
    let mut current: Vec<Span<'static>> = Vec::new();
    let mut styles = vec![Style::default().fg(Color::Gray)];
    let mut list_depth = 0usize;
    let mut ordered_items: Vec<Option<u64>> = Vec::new();
    let mut in_code_block = false;

    let flush = |current: &mut Vec<Span<'static>>, lines: &mut Vec<Line<'static>>| {
        lines.push(Line::from(std::mem::take(current)));
    };

    for event in parser {
        match event {
            Event::Start(tag) => {
                let mut style = *styles.last().unwrap_or(&Style::default().fg(Color::Gray));
                match tag {
                    Tag::Heading { .. } => {
                        style = style.fg(Color::White).add_modifier(Modifier::BOLD)
                    }
                    Tag::Strong => style = style.add_modifier(Modifier::BOLD),
                    Tag::Emphasis => style = style.add_modifier(Modifier::ITALIC),
                    Tag::Strikethrough => style = style.add_modifier(Modifier::CROSSED_OUT),
                    Tag::CodeBlock(_) => {
                        in_code_block = true;
                        style = style.fg(Color::Cyan);
                    }
                    Tag::BlockQuote(_) => {
                        if current.is_empty() {
                            current.push(Span::styled("│ ", Style::default().fg(Color::DarkGray)));
                        }
                        style = style.fg(Color::Gray).add_modifier(Modifier::ITALIC);
                    }
                    Tag::Link { .. } => {
                        style = style.fg(Color::Blue).add_modifier(Modifier::UNDERLINED)
                    }
                    Tag::List(start) => {
                        list_depth += 1;
                        ordered_items.push(start);
                    }
                    Tag::Item => {
                        let indent = "  ".repeat(list_depth.saturating_sub(1));
                        let marker = if let Some(Some(start)) = ordered_items.last_mut() {
                            let value = *start;
                            *start += 1;
                            format!("{value}. ")
                        } else {
                            "• ".to_string()
                        };
                        current.push(Span::styled(
                            format!("{indent}{marker}"),
                            Style::default().fg(Color::DarkGray),
                        ));
                    }
                    _ => {}
                }
                styles.push(style);
            }
            Event::End(tag) => {
                styles.pop();
                match tag {
                    TagEnd::Paragraph | TagEnd::Heading(_) => flush(&mut current, &mut lines),
                    TagEnd::CodeBlock => {
                        in_code_block = false;
                        flush(&mut current, &mut lines);
                    }
                    TagEnd::Item => flush(&mut current, &mut lines),
                    TagEnd::List(_) => {
                        list_depth = list_depth.saturating_sub(1);
                        ordered_items.pop();
                    }
                    TagEnd::BlockQuote(_) => flush(&mut current, &mut lines),
                    _ => {}
                }
            }
            Event::Text(text) => {
                let style = *styles.last().unwrap_or(&Style::default().fg(Color::Gray));
                for (index, part) in text.split('\n').enumerate() {
                    if index > 0 {
                        flush(&mut current, &mut lines);
                    }
                    if !part.is_empty() {
                        let trimmed = part.trim_start();
                        let diff_kind = if in_code_block
                            && trimmed.starts_with('+')
                            && !trimmed.starts_with("+++")
                        {
                            Some(Color::Green)
                        } else if in_code_block
                            && trimmed.starts_with('-')
                            && !trimmed.starts_with("---")
                        {
                            Some(Color::Red)
                        } else {
                            None
                        };
                        if let Some(color) = diff_kind {
                            let indent_len = part.len() - trimmed.len();
                            if indent_len > 0 {
                                current.push(Span::raw(part[..indent_len].to_string()));
                            }
                            current.push(Span::styled(
                                trimmed[..1].to_string(),
                                Style::default().fg(color).add_modifier(Modifier::BOLD),
                            ));
                            current.push(Span::styled(
                                trimmed[1..].to_string(),
                                Style::default().fg(color),
                            ));
                        } else {
                            let semantic = semantic_color(part);
                            let part_style = if semantic == Color::Gray {
                                style
                            } else {
                                style.fg(semantic)
                            };
                            current.push(Span::styled(part.to_string(), part_style));
                        }
                    }
                }
            }
            Event::Code(code) => current.push(Span::styled(
                code.to_string(),
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            )),
            Event::SoftBreak => current.push(Span::raw(" ")),
            Event::HardBreak => flush(&mut current, &mut lines),
            Event::Rule => {
                flush(&mut current, &mut lines);
                lines.push(Line::from(Span::styled(
                    "────────────────────────",
                    Style::default().fg(Color::DarkGray),
                )));
            }
            Event::TaskListMarker(checked) => current.push(Span::styled(
                if checked { "[x] " } else { "[ ] " },
                Style::default().fg(Color::Green),
            )),
            _ => {}
        }
    }
    if !current.is_empty() {
        flush(&mut current, &mut lines);
    }
    while lines.last().is_some_and(|line| line.spans.is_empty()) {
        lines.pop();
    }
    lines
}

pub(crate) fn conversation_lines(messages: &[Message], busy: bool) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    let card_bg = Color::Rgb(38, 38, 38);
    let card_style = Style::default().bg(card_bg);
    for message in messages
        .iter()
        .filter(|message| message.role == "assistant" || message.role == "user")
    {
        if !lines.is_empty() {
            lines.push(Line::from(" "));
        }
        let is_user = message.role == "user";
        let (marker, speaker) = if is_user {
            (":", "You")
        } else {
            ("●", "Lazy Agent")
        };
        lines.push(Line::from(vec![
            Span::styled("  ", card_style),
            Span::styled(
                format!("{marker} "),
                Style::default()
                    .fg(Color::White)
                    .bg(card_bg)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                speaker.to_string(),
                Style::default()
                    .fg(Color::White)
                    .bg(card_bg)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled("  ", card_style),
        ]));
        if message.content.is_empty() {
            lines.push(Line::from(vec![Span::styled(
                "  (empty response)  ",
                Style::default().fg(Color::DarkGray).bg(card_bg),
            )]));
        } else {
            for content_line in markdown_lines(&message.content) {
                let mut spans = vec![Span::styled("  ", card_style)];
                spans.extend(
                    content_line
                        .spans
                        .into_iter()
                        .map(|span| Span::styled(span.content.to_string(), span.style.bg(card_bg))),
                );
                spans.push(Span::styled("  ", card_style));
                lines.push(Line::from(spans));
            }
        }
        if !is_user && (message.tokens > 0 || !message.completed_at.is_empty()) {
            let duration = if message.duration_ms >= 1000 {
                format!("{:.1}s", message.duration_ms as f64 / 1000.0)
            } else {
                format!("{}ms", message.duration_ms)
            };
            let footer = format!(
                "  {duration}  ·  {} tokens  ·  {}",
                message.tokens,
                if message.completed_at.is_empty() {
                    "time unavailable"
                } else {
                    &message.completed_at
                }
            );
            lines.push(Line::from(Span::styled(
                footer,
                Style::default().fg(Color::Gray).bg(card_bg),
            )));
        }
    }
    if lines.is_empty() {
        let placeholder = if busy {
            "Waiting for the API response…"
        } else {
            "AI responses will appear here."
        };
        lines.push(Line::from(Span::styled(
            placeholder.to_string(),
            Style::default().fg(Color::DarkGray),
        )));
    }
    lines
}

pub(crate) fn conversation_max_scroll(messages: &[Message], busy: bool, area: Rect) -> u16 {
    let lines = conversation_lines(messages, busy);
    let inner_width = area.width.saturating_sub(2).max(1) as usize;
    let inner_height = area.height.saturating_sub(2) as usize;
    let visual_height: usize = lines
        .iter()
        .map(|line| {
            let width = line.width().max(1);
            width.div_ceil(inner_width).max(1)
        })
        .sum();
    visual_height
        .saturating_sub(inner_height)
        .min(u16::MAX as usize) as u16
}

pub(crate) fn draw_conversation(frame: &mut Frame, area: Rect, app: &mut App) {
    app.conversation_rect = area;
    app.question_row_rects.clear();
    let lines = conversation_lines(&app.messages, app.busy);
    if let Some(question) = &app.pending_question {
        let panel_height = (question.options.len() as u16 + 4).clamp(5, 13);
        let qrows = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Min(3), Constraint::Length(panel_height)])
            .split(area);
        app.conversation_rect = qrows[0];
        let max_scroll = conversation_max_scroll(&app.messages, app.busy, qrows[0]);
        let scroll = app
            .conversation_scroll
            .unwrap_or(max_scroll)
            .min(max_scroll);
        if let Some(offset) = app.conversation_scroll.as_mut() {
            *offset = (*offset).min(max_scroll);
        }
        let chat = Paragraph::new(Text::from(lines))
            .wrap(Wrap { trim: false })
            .scroll((scroll, 0))
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(Color::DarkGray))
                    .title(" conversation · mouse wheel / PgUp PgDn "),
            );
        frame.render_widget(chat, qrows[0]);
        let question_block = Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(Color::White))
            .title(format!(" Question: {} ", question.prompt));
        let question_inner = question_block.inner(qrows[1]);
        frame.render_widget(question_block, qrows[1]);
        let mut choices: Vec<Line> = question
            .options
            .iter()
            .enumerate()
            .map(|(index, option)| {
                Line::from(vec![
                    Span::styled(
                        format!("{}. ", index + 1),
                        Style::default()
                            .fg(Color::White)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::raw(option.as_str()),
                ])
            })
            .collect();
        choices.push(Line::from(vec![
            Span::styled(
                format!("{}. ", question.options.len() + 1),
                Style::default()
                    .fg(Color::White)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled("Type your own answer", Style::default().fg(Color::Gray)),
        ]));
        for index in 0..choices.len() {
            app.question_row_rects.push(Rect {
                x: question_inner.x,
                y: question_inner.y + index as u16,
                width: question_inner.width,
                height: 1,
            });
        }
        frame.render_widget(
            Paragraph::new(Text::from(choices)).wrap(Wrap { trim: false }),
            question_inner,
        );
    } else {
        let max_scroll = conversation_max_scroll(&app.messages, app.busy, area);
        let scroll = app
            .conversation_scroll
            .unwrap_or(max_scroll)
            .min(max_scroll);
        if let Some(offset) = app.conversation_scroll.as_mut() {
            *offset = (*offset).min(max_scroll);
        }
        let chat = Paragraph::new(Text::from(lines))
            .wrap(Wrap { trim: false })
            .scroll((scroll, 0))
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(Color::DarkGray))
                    .title(" conversation · mouse wheel / PgUp PgDn "),
            );
        frame.render_widget(chat, area);
    }
}
pub(crate) fn draw_command_menu(frame: &mut Frame, app: &App) {
    let commands = [
        ("/automation", "Build and run connected message automations"),
        ("/project", "Open or create a project folder"),
        ("/pastsession", "Browse saved conversations"),
        ("/newsession", "Save this conversation and start another"),
        ("/stat", "Show yearly AI token usage"),
        ("/provider", "Choose a provider and enter its API key"),
        ("/model", "Show this provider’s available models"),
        ("/thinking", "Set reasoning effort when supported"),
        ("/systempromt", "Edit the main system prompt"),
        ("/system", "Show the main system prompt status"),
        ("/clear", "Clear the conversation"),
        ("/help", "Show available commands"),
        ("/quit", "Exit Lazy Agent"),
    ];
    let query = app.input.to_lowercase();
    let matches: Vec<_> = commands
        .iter()
        .filter(|(command, _)| command.starts_with(&query))
        .collect();
    if matches.is_empty() {
        return;
    }
    let area = centered_rect(58, 36, frame.area());
    frame.render_widget(Clear, area);
    let visible = area.height.saturating_sub(2).max(1) as usize;
    let start = app
        .overlay_scroll
        .min(matches.len().saturating_sub(1) as u16) as usize;
    let mut lines = vec![Line::from(vec![
        Span::styled("Command", Style::default().add_modifier(Modifier::BOLD)),
        Span::raw("   "),
        Span::styled("Action", Style::default().add_modifier(Modifier::BOLD)),
    ])];
    for (command, description) in matches.iter().skip(start).take(visible) {
        lines.push(Line::from(vec![
            Span::styled(*command, Style::default().fg(Color::White)),
            Span::raw("   "),
            Span::styled(*description, Style::default().fg(Color::Gray)),
        ]));
    }
    let menu = Paragraph::new(Text::from(lines))
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(" commands · wheel / PgUp / PgDn ")
                .border_style(Style::default().fg(Color::DarkGray)),
        )
        .wrap(Wrap { trim: false });
    frame.render_widget(menu, area);
}

pub(crate) fn draw_automation(frame: &mut Frame, app: &mut App) {
    let area = centered_rect(86, 84, frame.area());
    frame.render_widget(Clear, area);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::White))
        .title(" automation · message flow ");
    let inner = block.inner(area);
    frame.render_widget(block, area);
    app.automation_plug_rects.clear();
    app.automation_block_rects.clear();
    let mut y = inner.y;
    let visible_blocks = inner.height.saturating_sub(2).saturating_div(3).max(1) as usize;
    let start = app
        .automation_selected
        .saturating_sub(visible_blocks.saturating_sub(1));
    for (index, node) in app.automation.blocks.iter().enumerate().skip(start) {
        if y + 2 >= inner.bottom().saturating_sub(2) {
            break;
        }
        let selected = index == app.automation_selected;
        let left = Rect {
            x: inner.x,
            y,
            width: 2.min(inner.width),
            height: 1,
        };
        let right = Rect {
            x: inner.right().saturating_sub(2),
            y,
            width: 2.min(inner.width),
            height: 1,
        };
        app.automation_plug_rects.push((left, index, false));
        app.automation_plug_rects.push((right, index, true));
        let connection = node
            .next
            .map(|n| format!("→ block {}", n + 1))
            .unwrap_or_else(|| "not connected".into());
        let label = format!(
            "{}  {}  {}",
            if selected { "›" } else { " " },
            if node.message.is_empty() {
                "(empty message)"
            } else {
                node.message.as_str()
            },
            connection
        );
        let card = Rect {
            x: inner.x + 2,
            y,
            width: inner.width.saturating_sub(4),
            height: 2,
        };
        app.automation_block_rects.push((card, index));
        frame.render_widget(
            Paragraph::new(label)
                .style(Style::default().fg(if selected { Color::White } else { Color::Gray }))
                .block(
                    Block::default()
                        .borders(Borders::ALL)
                        .border_style(Style::default().fg(if selected {
                            Color::White
                        } else {
                            Color::DarkGray
                        }))
                        .title(format!(" block {} ", index + 1)),
                ),
            card,
        );
        frame.render_widget(Paragraph::new("○"), left);
        frame.render_widget(Paragraph::new("○"), right);
        y = y.saturating_add(3);
    }
    let footer = if app.automation_editing {
        format!(
            "Edit message: {}  ·  Enter save  ·  Esc cancel",
            app.automation_input
        )
    } else {
        format!("{} blocks  ·  loop {}x  ·  ↑/↓ or wheel scroll  ·  PgUp/PgDn page  ·  a add  ·  e edit  ·  double-click block to delete  ·  click output ○ then input ○ to connect  ·  ←/→ loop count (0 stops)  ·  r run  ·  s save  ·  Esc close", app.automation.blocks.len(), app.automation.loops)
    };
    let footer_area = Rect {
        x: inner.x,
        y: inner.bottom().saturating_sub(2),
        width: inner.width,
        height: 2,
    };
    frame.render_widget(
        Paragraph::new(footer)
            .style(Style::default().fg(Color::DarkGray))
            .wrap(Wrap { trim: false }),
        footer_area,
    );
}

pub(crate) fn draw_system_prompt_editor(frame: &mut Frame, app: &App) {
    let area = centered_rect(88, 86, frame.area());
    frame.render_widget(Clear, area);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::White))
        .title(" systemprompt.md · edit system prompt ");
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let text = Paragraph::new(app.system_prompt_text.as_str())
        .style(Style::default().fg(Color::Gray))
        .wrap(Wrap { trim: false })
        .scroll((app.overlay_scroll, 0));
    frame.render_widget(
        text,
        Rect {
            x: inner.x,
            y: inner.y,
            width: inner.width,
            height: inner.height.saturating_sub(1),
        },
    );
    let footer = "Wheel / PgUp / PgDn: scroll   Ctrl+S: save   Esc: cancel   Enter: new line";
    frame.render_widget(
        Paragraph::new(footer).style(Style::default().fg(Color::DarkGray)),
        Rect {
            x: inner.x,
            y: inner.bottom().saturating_sub(1),
            width: inner.width,
            height: 1,
        },
    );
}

pub(crate) fn draw_model_picker(frame: &mut Frame, app: &mut App) {
    let area = centered_rect(72, 76, frame.area());
    frame.render_widget(Clear, area);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::White))
        .title(format!(
            " {} models · {} available ",
            app.config.provider,
            app.models.len()
        ));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let visible = inner.height.saturating_sub(2) as usize;
    let start = app.model_selected.saturating_sub(visible.saturating_sub(1));
    let rows = app
        .models
        .iter()
        .enumerate()
        .skip(start)
        .take(visible)
        .map(|(i, model)| {
            let marker = if i == app.model_selected { "›" } else { " " };
            let mut tags = Vec::new();
            if model.reasoning {
                tags.push(Span::styled(
                    "Reasoning",
                    Style::default().fg(Color::Magenta),
                ));
            }
            if model.coding {
                tags.push(Span::styled("Coding", Style::default().fg(Color::Cyan)));
            }
            if model.text_only {
                tags.push(Span::styled("Text-only", Style::default().fg(Color::Gray)));
            }
            if model.free {
                tags.push(Span::styled(
                    "(free)",
                    Style::default()
                        .fg(Color::Green)
                        .add_modifier(Modifier::BOLD),
                ));
            }
            let details = if tags.is_empty() {
                Cell::from("General")
            } else {
                Cell::from(Line::from(
                    tags.into_iter()
                        .flat_map(|tag| [tag, Span::raw(" · ")].into_iter())
                        .collect::<Vec<_>>(),
                ))
            };
            Row::new(vec![
                Cell::from(format!("{marker} {}", model.name)),
                Cell::from(format!("{}  ", model.id)).style(Style::default().fg(Color::DarkGray)),
                details,
            ])
            .style(if i == app.model_selected {
                Style::default()
                    .fg(Color::White)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(Color::Gray)
            })
        });
    let table = Table::new(
        rows,
        [
            Constraint::Percentage(34),
            Constraint::Percentage(30),
            Constraint::Percentage(36),
        ],
    )
    .column_spacing(1);
    app.model_row_rects.clear();
    for i in 0..app.models.len().min(visible) {
        app.model_row_rects.push(Rect {
            x: inner.x,
            y: inner.y + i as u16,
            width: inner.width,
            height: 1,
        });
    }
    frame.render_widget(
        table,
        Rect {
            x: inner.x,
            y: inner.y,
            width: inner.width,
            height: inner.height.saturating_sub(1),
        },
    );
    let footer = "↑/↓ or wheel: browse   PgUp/PgDn: page   Enter: use model   r: refresh   Esc: close";
    frame.render_widget(
        Paragraph::new(footer).style(Style::default().fg(Color::DarkGray)),
        Rect {
            x: inner.x,
            y: inner.bottom().saturating_sub(1),
            width: inner.width,
            height: 1,
        },
    );
}

pub(crate) fn draw_provider_overlay(frame: &mut Frame, app: &mut App) {
    if app.provider_key_modal {
        let area = centered_rect(58, 30, frame.area());
        frame.render_widget(Clear, area);
        let block = Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(Color::White))
            .title(format!(
                " {} API key ",
                PROVIDERS[app.provider_selected].name
            ));
        let inner = block.inner(area);
        frame.render_widget(block, area);
        let masked = "*".repeat(app.provider_key_input.chars().count());
        let lines = vec![
            Line::from("Enter your API key to activate this provider."),
            Line::from(""),
            Line::from(Span::styled(
                if masked.is_empty() {
                    "API key: "
                } else {
                    "API key: "
                },
                Style::default().fg(Color::DarkGray),
            )),
            Line::from(Span::styled(masked, Style::default().fg(Color::White))),
            Line::from(""),
            Line::from(Span::styled(
                "Enter: save and use immediately   Esc: back",
                Style::default().fg(Color::DarkGray),
            )),
        ];
        frame.render_widget(
            Paragraph::new(Text::from(lines)).wrap(Wrap { trim: false }),
            inner,
        );
    } else if app.provider_picker {
        let area = centered_rect(62, 72, frame.area());
        frame.render_widget(Clear, area);
        let block = Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(Color::White))
            .title(" choose an AI provider ");
        let inner = block.inner(area);
        frame.render_widget(block, area);
        let visible = inner.height.saturating_sub(3).max(1) as usize;
        let start = app
            .provider_selected
            .saturating_sub(visible.saturating_sub(1));
        let mut rows =
            vec![Row::new(vec!["Provider", "API"])
                .style(Style::default().add_modifier(Modifier::BOLD))];
        for (i, provider) in PROVIDERS.iter().enumerate().skip(start).take(visible) {
            let marker = if i == app.provider_selected {
                "›"
            } else {
                " "
            };
            rows.push(
                Row::new(vec![
                    Cell::from(format!("{} {}", marker, provider.name)),
                    Cell::from("OpenAI-compatible"),
                ])
                .style(if i == app.provider_selected {
                    Style::default()
                        .fg(Color::White)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(Color::Gray)
                }),
            );
        }
        let table = Table::new(
            rows,
            [Constraint::Percentage(48), Constraint::Percentage(52)],
        )
        .column_spacing(2);
        app.provider_row_rects.clear();
        for i in start..PROVIDERS.len().min(start + visible) {
            app.provider_row_rects.push((
                Rect {
                    x: inner.x,
                    y: inner.y + 1 + (i - start) as u16,
                    width: inner.width,
                    height: 1,
                },
                i,
            ));
        }
        frame.render_widget(
            table,
            Rect {
                x: inner.x,
                y: inner.y,
                width: inner.width,
                height: inner.height.saturating_sub(1),
            },
        );
        let footer = "↑/↓ or wheel: scroll   PgUp/PgDn: page   Enter: continue   Esc: close";
        let footer_area = Rect {
            x: inner.x,
            y: inner.bottom().saturating_sub(1),
            width: inner.width,
            height: 1,
        };
        frame.render_widget(
            Paragraph::new(footer).style(Style::default().fg(Color::DarkGray)),
            footer_area,
        );
    }
}

pub(crate) fn draw_custom_answer(frame: &mut Frame, app: &App) {
    let area = centered_rect(64, 34, frame.area());
    frame.render_widget(Clear, area);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::White))
        .title(" Type your own answer ");
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let lines = vec![
        Line::from(Span::styled(
            "Your answer",
            Style::default().fg(Color::Gray),
        )),
        Line::from(if app.input.is_empty() {
            "Start typing below..."
        } else {
            app.input.as_str()
        }),
        Line::from(""),
        Line::from(Span::styled(
            "Enter: submit   Esc: return to choices",
            Style::default().fg(Color::DarkGray),
        )),
    ];
    frame.render_widget(
        Paragraph::new(Text::from(lines)).wrap(Wrap { trim: false }),
        inner,
    );
}

pub(crate) fn draw_input(frame: &mut Frame, area: Rect, app: &App) {
    let value = if app.setup {
        &app.setup_values[app.setup_field]
    } else {
        &app.input
    };
    let title = if app.setup {
        " provider setup "
    } else if app.pending_question.is_some() {
        " answer question "
    } else {
        " message "
    };
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::DarkGray))
        .title(title);
    let inner = block.inner(area);
    frame.render_widget(block, area);

    if app.setup {
        let shown = if app.setup_field == 3 {
            "*".repeat(value.len())
        } else {
            value.clone()
        };
        let lines = vec![
            Line::from(shown),
            Line::from(Span::styled(
                "Tab: next field   Enter: next/save   Esc: cancel",
                Style::default().fg(Color::DarkGray),
            )),
        ];
        frame.render_widget(
            Paragraph::new(Text::from(lines)).wrap(Wrap { trim: false }),
            inner,
        );
        return;
    }

    if app.pending_question.is_some() {
        let prompt = if value.is_empty() {
            if app.custom_answer_mode {
                "Type your custom answer..."
            } else {
                "Enter a choice number, or select the custom-answer row..."
            }
        } else {
            value.as_str()
        };
        let hint = if app.custom_answer_mode {
            "Enter: send custom answer"
        } else {
            "Enter: select choice or custom answer"
        };
        let lines = vec![
            Line::from(prompt),
            Line::from(Span::styled(hint, Style::default().fg(Color::DarkGray))),
        ];
        frame.render_widget(
            Paragraph::new(Text::from(lines)).wrap(Wrap { trim: false }),
            inner,
        );
        return;
    }

    // Keep the message editor on the left and move usage details into a
    // dedicated right-hand column. Provider/model status sits at the bottom.
    let columns = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(74), Constraint::Percentage(26)])
        .split(inner);

    let mut editor_lines = vec![
        if value.is_empty() {
            Line::from(Span::styled(
                "Type a message...",
                Style::default().fg(Color::DarkGray),
            ))
        } else {
            Line::from(value.as_str())
        },
        Line::from(""),
    ];

    if app.busy {
        let animation = "<  Lazy Agent  >";
        let spans = animation
            .chars()
            .map(|pixel| {
                let (symbol, color) = match pixel {
                    '#' => ("█", Color::Gray),
                    '%' => ("░", Color::DarkGray),
                    '<' => ("‹", Color::DarkGray),
                    '>' => ("›", Color::DarkGray),
                    _ => (" ", Color::DarkGray),
                };
                Span::styled(symbol, Style::default().fg(color))
            })
            .collect::<Vec<_>>();
        editor_lines.push(Line::from(spans));
    } else {
        editor_lines.push(Line::from(""));
    }

    let provider_label = if app.config.provider.is_empty() {
        "No provider · type / to connect".to_string()
    } else {
        if crate::chat::supports_thinking(&app.config) {
            format!(
                "{} · {} · thinking: {}",
                app.config.provider, app.config.model, app.config.thinking_level
            )
        } else {
            format!("{} · {}", app.config.provider, app.config.model)
        }
    };
    editor_lines.push(Line::from(Span::styled(
        provider_label,
        Style::default().fg(Color::DarkGray),
    )));
    frame.render_widget(
        Paragraph::new(Text::from(editor_lines)).wrap(Wrap { trim: false }),
        columns[0],
    );

    let usage_lines = vec![
        Line::from(Span::styled("tokens", Style::default().fg(Color::DarkGray))),
        Line::from(Span::styled(
            format_tokens(app.tokens),
            Style::default()
                .fg(Color::White)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            "context",
            Style::default().fg(Color::DarkGray),
        )),
        Line::from(Span::styled(
            format_tokens(app.cached),
            Style::default()
                .fg(Color::White)
                .add_modifier(Modifier::BOLD),
        )),
    ];
    frame.render_widget(
        Paragraph::new(Text::from(usage_lines)).alignment(Alignment::Right),
        columns[1],
    );
}
pub(crate) fn draw_setup(frame: &mut Frame, area: Rect, app: &App) {
    let fields = ["Provider name", "API base URL", "Model", "API key"];
    let mut lines = vec![
        Line::from(Span::styled(
            "Connect an OpenAI-compatible provider",
            Style::default().add_modifier(Modifier::BOLD),
        )),
        Line::from("Use the provider's API base URL (for example https://api.openai.com/v1)."),
        Line::from(""),
    ];
    for (i, label) in fields.iter().enumerate() {
        let value = if i == 3 {
            if app.setup_values[i].is_empty() {
                "(not set)"
            } else {
                "********"
            }
        } else if app.setup_values[i].is_empty() {
            "(empty)"
        } else {
            app.setup_values[i].as_str()
        };
        lines.push(Line::from(vec![
            Span::styled(
                format!("{}  ", label),
                if i == app.setup_field {
                    Style::default()
                        .fg(Color::White)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(Color::DarkGray)
                },
            ),
            Span::raw(value.to_string()),
        ]));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "API keys are saved in your user config with restricted file permissions.",
        Style::default().fg(Color::DarkGray),
    )));
    frame.render_widget(
        Paragraph::new(Text::from(lines))
            .block(Block::default().borders(Borders::ALL).title(" setup "))
            .wrap(Wrap { trim: false }),
        area,
    );
}

pub(crate) fn draw_project_picker(frame: &mut Frame, app: &App) {
    let area = centered_rect(72, 64, frame.area());
    frame.render_widget(Clear, area);
    let block = Block::default()
        .borders(Borders::ALL)
        .title(" project · open or create folder ");
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let visible = inner.height.saturating_sub(6).max(1) as usize;
    let start = app
        .project_selected
        .saturating_sub(visible.saturating_sub(1));
    let mut lines = vec![Line::from(Span::styled(
        "Recent projects",
        Style::default().add_modifier(Modifier::BOLD),
    ))];
    if app.project_list.is_empty() {
        lines.push(Line::from(Span::styled(
            "No saved projects yet.",
            Style::default().fg(Color::DarkGray),
        )));
    }
    for (i, path) in app
        .project_list
        .iter()
        .enumerate()
        .skip(start)
        .take(visible)
    {
        let marker = if i == app.project_selected {
            "›"
        } else {
            " "
        };
        lines.push(Line::from(format!("{marker} {}", path.display())));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "Folder path (type to create or enter):",
        Style::default().fg(Color::DarkGray),
    )));
    lines.push(Line::from(app.project_input.as_str()));
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "↑/↓ or wheel: scroll recent   PgUp/PgDn: page   type path   Enter open/create   Esc close",
        Style::default().fg(Color::DarkGray),
    )));
    frame.render_widget(
        Paragraph::new(Text::from(lines)).wrap(Wrap { trim: false }),
        inner,
    );
}

pub(crate) fn draw_session_picker(frame: &mut Frame, app: &App) {
    let area = centered_rect(72, 64, frame.area());
    frame.render_widget(Clear, area);
    let title = " conversations · local archive ".to_string();
    let block = Block::default().borders(Borders::ALL).title(title);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let visible = inner.height.saturating_sub(2).max(1) as usize;
    let start = app
        .session_selected
        .saturating_sub(visible.saturating_sub(1));
    let mut lines = Vec::new();
    if app.session_list.is_empty() {
        lines.push(Line::from(Span::styled(
            "No saved conversations yet.",
            Style::default().fg(Color::DarkGray),
        )));
    } else {
        for (i, session) in app
            .session_list
            .iter()
            .enumerate()
            .skip(start)
            .take(visible)
        {
            let marker = if i == app.session_selected {
                "›"
            } else {
                " "
            };
            lines.push(Line::from(format!("{marker} {}", session.title)));
        }
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "↑/↓ or wheel: scroll   PgUp/PgDn: page   Enter load   Esc close",
        Style::default().fg(Color::DarkGray),
    )));
    frame.render_widget(
        Paragraph::new(Text::from(lines)).wrap(Wrap { trim: false }),
        inner,
    );
}

pub(crate) fn draw_stats(frame: &mut Frame, app: &mut App) {
    let area = centered_rect(84, 82, frame.area());
    frame.render_widget(Clear, area);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::DarkGray))
        .title(" statistics ");
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let months = crate::usage::last_twelve_months(&app.usage_stats);
    let max_tokens = months.iter().map(|(_, tokens)| *tokens).max().unwrap_or(0);
    let mut lines = vec![
        Line::from(Span::styled(
            "Lazy Agent",
            Style::default()
                .fg(Color::White)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            "Monthly token usage · last 12 months",
            Style::default().fg(Color::DarkGray),
        )),
        Line::from(""),
    ];

    let mut month_labels = vec![Span::raw("      ")];
    for (month, _) in &months {
        let number = month
            .get(5..7)
            .and_then(|value| value.parse::<usize>().ok())
            .unwrap_or(1);
        let label = [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ][number.saturating_sub(1).min(11)];
        month_labels.push(Span::styled(
            format!("{label:^3} "),
            Style::default().fg(Color::Gray),
        ));
    }
    lines.push(Line::from(month_labels));

    for row in 0..8 {
        let mut spans = vec![Span::styled(
            format!("{:>3}  ", 8 - row),
            Style::default().fg(Color::DarkGray),
        )];
        for (_, tokens) in &months {
            let level = if *tokens == 0 || max_tokens == 0 {
                0
            } else {
                (((*tokens as f64 / max_tokens as f64) * 8.0).ceil() as usize).clamp(1, 8)
            };
            let active = row >= 8usize.saturating_sub(level) && level > 0;
            let color = if active {
                Color::White
            } else {
                Color::DarkGray
            };
            // Use the same filled TUI glyph as the Lazy Agent wordmark instead of literal '#'.
            spans.push(Span::styled("█   ", Style::default().fg(color)));
        }
        lines.push(Line::from(spans));
    }

    lines.push(Line::from(""));
    lines.push(Line::from(vec![
        Span::styled(
            "Tokens used across all AI providers: ",
            Style::default().fg(Color::Gray),
        ),
        Span::styled(
            format_tokens(app.usage_stats.total_tokens),
            Style::default()
                .fg(Color::White)
                .add_modifier(Modifier::BOLD),
        ),
    ]));
    lines.push(Line::from(Span::styled(
        "Lazy Agent has no built-in usage cap. AI providers may still enforce plan limits, quotas, rate limits, or billing.",
        Style::default().fg(Color::DarkGray),
    )));
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "Wheel / ↑↓ / PgUp / PgDn: scroll   Esc: close",
        Style::default().fg(Color::DarkGray),
    )));
    let paragraph = Paragraph::new(Text::from(lines))
        .alignment(Alignment::Center)
        .wrap(Wrap { trim: false })
        .scroll((app.overlay_scroll, 0));
    frame.render_widget(paragraph, inner);
}

fn format_tokens(value: u64) -> String {
    let digits = value.to_string();
    let mut output = String::new();
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            output.push(',');
        }
        output.push(ch);
    }
    output
}
