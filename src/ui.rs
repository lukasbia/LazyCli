use crate::{App, Message, ModelInfo, PROVIDERS, centered_rect};
use crate::bunny::{animation::BunnyState, renderer::BunnyWidget};
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use ratatui::{layout::{Constraint, Direction, Layout, Rect}, style::{Color, Modifier, Style}, text::{Line, Span, Text}, widgets::{Block, Borders, Clear, Paragraph, Row, Table, Wrap, Cell}, Frame};

pub(crate) fn draw(frame: &mut Frame, app: &mut App) {
    let area = frame.area();
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(14), Constraint::Min(5), Constraint::Length(4)])
        .split(area);
    draw_header(frame, rows[0], app);
    if app.setup { draw_setup(frame, rows[1], app); }
    else { draw_conversation(frame, rows[1], app); }
    draw_input(frame, rows[2], app);
    if app.stats_open { draw_stats(frame, app); }
    else if app.project_picker { draw_project_picker(frame, app); }
    else if app.session_picker { draw_session_picker(frame, app); }
    else if app.model_picker { draw_model_picker(frame, app); }
    else if app.provider_picker || app.provider_key_modal { draw_provider_overlay(frame, app); }
    else if app.input.starts_with('/') && app.pending_question.is_none() { draw_command_menu(frame, app); }
    if app.custom_answer_mode { draw_custom_answer(frame, app); }
}

pub(crate) fn draw_header(frame: &mut Frame, area: Rect, app: &App) {
    let outer = Block::default().borders(Borders::ALL).border_style(Style::default().fg(Color::DarkGray)).title(" lazy cli ");
    let inner = outer.inner(area);
    frame.render_widget(outer, area);
    let columns = Layout::default().direction(Direction::Horizontal).constraints([Constraint::Percentage(56), Constraint::Percentage(44)]).split(inner);
    let brand = Layout::default().direction(Direction::Vertical).constraints([Constraint::Length(2), Constraint::Length(1), Constraint::Min(1)]).split(columns[0]);
    frame.render_widget(Paragraph::new(Line::from(vec![
        Span::styled("lazy", Style::default().fg(Color::White).add_modifier(Modifier::BOLD)),
        Span::styled(" cli", Style::default().fg(Color::Gray)),
    ])), brand[0]);
    frame.render_widget(Paragraph::new("a little space for big ideas.").style(Style::default().fg(Color::DarkGray)), brand[1]);
    let bunny_state = if app.busy { BunnyState::Working } else { BunnyState::Idle };
    let log_lines: Vec<Line> = app.logs.iter().rev().take(5).rev().map(|entry| log_line(entry)).collect();
    frame.render_widget(Paragraph::new(Text::from(log_lines))
        .block(Block::default().borders(Borders::TOP).border_style(Style::default().fg(Color::DarkGray)).title(" logs "))
        .wrap(Wrap { trim: true }), brand[2]);
    let room = Layout::default().direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Length(1), Constraint::Length(1), Constraint::Min(1)]).split(columns[1]);
    frame.render_widget(Paragraph::new(format!("{} · Shift+Tab to switch", app.mode.label()))
        .style(Style::default().fg(Color::White).add_modifier(Modifier::BOLD)), room[0]);
    let progress_title = if app.busy { "thinking · progress not provided by model" }
        else if app.pending_question.is_some() { "waiting for your answer" }
        else { "all quiet · waiting for you" };
    frame.render_widget(Paragraph::new(progress_title).style(Style::default().fg(Color::DarkGray)), room[1]);
    let bar = if app.busy {
        let phase = app.tick % 12;
        let start = phase.min(8);
        let mut cells = vec!['─'; 12];
        for cell in cells.iter_mut().skip(start).take(4) { *cell = '━'; }
        format!("[{}]", cells.into_iter().collect::<String>())
    } else { "[────────────]".to_string() };
    frame.render_widget(Paragraph::new(bar).style(Style::default().fg(if app.busy { Color::White } else { Color::DarkGray })), room[2]);
    frame.render_widget(BunnyWidget { state: bunny_state, tick: app.tick }, room[3]);
}

pub(crate) fn semantic_color(text: &str) -> Color {
    let trimmed = text.trim_start();
    let lower = trimmed.to_ascii_lowercase();
    if trimmed.starts_with('-') || lower.starts_with("deleted:") || lower.starts_with("removed:") { Color::Red }
    else if trimmed.starts_with('+') || ["added:", "created:", "finished", "completed", "success", "done"].iter().any(|word| lower.starts_with(word)) { Color::Green }
    else if ["error", "failed", "failure", "request failed", "could not", "denied"].iter().any(|word| lower.contains(word)) { Color::Red }
    else if ["warning", "deprecated", "pending"].iter().any(|word| lower.starts_with(word)) { Color::Yellow }
    else if trimmed.starts_with("```") { Color::Cyan }
    else { Color::Gray }
}

/// Convert CommonMark into Ratatui spans so chat content is rendered as formatted Markdown.
fn markdown_lines(markdown: &str) -> Vec<Line<'static>> {
    let parser = Parser::new_ext(markdown, Options::all());
    let mut lines: Vec<Line<'static>> = Vec::new();
    let mut current: Vec<Span<'static>> = Vec::new();
    let mut styles = vec![Style::default().fg(Color::Gray)];
    let mut list_depth = 0usize;
    let mut ordered_items: Vec<Option<u64>> = Vec::new();

    let flush = |current: &mut Vec<Span<'static>>, lines: &mut Vec<Line<'static>>| {
        lines.push(Line::from(std::mem::take(current)));
    };

    for event in parser {
        match event {
            Event::Start(tag) => {
                let mut style = *styles.last().unwrap_or(&Style::default().fg(Color::Gray));
                match tag {
                    Tag::Heading { .. } => style = style.fg(Color::White).add_modifier(Modifier::BOLD),
                    Tag::Strong => style = style.add_modifier(Modifier::BOLD),
                    Tag::Emphasis => style = style.add_modifier(Modifier::ITALIC),
                    Tag::Strikethrough => style = style.add_modifier(Modifier::CROSSED_OUT),
                    Tag::CodeBlock(_) => style = style.fg(Color::Cyan),
                    Tag::BlockQuote(_) => {
                        if current.is_empty() { current.push(Span::styled("│ ", Style::default().fg(Color::DarkGray))); }
                        style = style.fg(Color::Gray).add_modifier(Modifier::ITALIC);
                    }
                    Tag::Link { .. } => style = style.fg(Color::Blue).add_modifier(Modifier::UNDERLINED),
                    Tag::List(start) => { list_depth += 1; ordered_items.push(start); }
                    Tag::Item => {
                        let indent = "  ".repeat(list_depth.saturating_sub(1));
                        let marker = if let Some(Some(start)) = ordered_items.last_mut() {
                            let value = *start;
                            *start += 1;
                            format!("{value}. ")
                        } else { "• ".to_string() };
                        current.push(Span::styled(format!("{indent}{marker}"), Style::default().fg(Color::DarkGray)));
                    }
                    _ => {}
                }
                styles.push(style);
            }
            Event::End(tag) => {
                styles.pop();
                match tag {
                    TagEnd::Paragraph | TagEnd::Heading(_) | TagEnd::CodeBlock => flush(&mut current, &mut lines),
                    TagEnd::Item => flush(&mut current, &mut lines),
                    TagEnd::List(_) => { list_depth = list_depth.saturating_sub(1); ordered_items.pop(); }
                    TagEnd::BlockQuote(_) => flush(&mut current, &mut lines),
                    _ => {}
                }
            }
            Event::Text(text) => {
                let style = *styles.last().unwrap_or(&Style::default().fg(Color::Gray));
                for (index, part) in text.split('\n').enumerate() {
                    if index > 0 { flush(&mut current, &mut lines); }
                    if !part.is_empty() { current.push(Span::styled(part.to_string(), style)); }
                }
            }
            Event::Code(code) => current.push(Span::styled(code.to_string(), Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD))),
            Event::SoftBreak => current.push(Span::raw(" ")),
            Event::HardBreak => flush(&mut current, &mut lines),
            Event::Rule => {
                flush(&mut current, &mut lines);
                lines.push(Line::from(Span::styled("────────────────────────", Style::default().fg(Color::DarkGray))));
            }
            Event::TaskListMarker(checked) => current.push(Span::styled(if checked { "[x] " } else { "[ ] " }, Style::default().fg(Color::Green))),
            Event::Html(_) | Event::InlineHtml(_) | Event::FootnoteReference(_) | Event::InlineMath(_) | Event::DisplayMath(_) => {}
        }
    }
    if !current.is_empty() { flush(&mut current, &mut lines); }
    while lines.last().is_some_and(|line| line.spans.is_empty()) { lines.pop(); }
    lines
}

pub(crate) fn conversation_lines(messages: &[Message], busy: bool) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    for message in messages.iter().filter(|message| message.role == "assistant" || message.role == "user") {
        if !lines.is_empty() { lines.push(Line::from("")); }
        let (label, color) = if message.role == "user" { ("You", Color::Cyan) } else { ("Lazy CLI", Color::White) };
        lines.push(Line::from(Span::styled(label, Style::default().fg(color).add_modifier(Modifier::BOLD))));
        if message.content.is_empty() {
            lines.push(Line::from(Span::styled("(empty response)", Style::default().fg(Color::DarkGray)));
        } else {
            lines.extend(markdown_lines(&message.content));
        }
    }
    if lines.is_empty() {
        let placeholder = if busy { "Waiting for the API response…" } else { "AI responses will appear here." };
        lines.push(Line::from(Span::styled(placeholder.to_string(), Style::default().fg(Color::DarkGray))));
    }
    lines
}

pub(crate) fn log_line(entry: &str) -> Line<'static> {
    Line::from(Span::styled(entry.to_string(), Style::default().fg(semantic_color(entry))))
}

pub(crate) fn draw_conversation(frame: &mut Frame, area: Rect, app: &mut App) {
    app.question_row_rects.clear();
    let cols = Layout::default().direction(Direction::Horizontal).constraints([Constraint::Percentage(78), Constraint::Percentage(22)]).split(area);
    let lines = conversation_lines(&app.messages, app.busy);
    if let Some(question) = &app.pending_question {
        let panel_height = (question.options.len() as u16 + 4).clamp(5, 13);
        let qrows = Layout::default().direction(Direction::Vertical).constraints([Constraint::Min(3), Constraint::Length(panel_height)]).split(cols[0]);
        let visible_height = qrows[0].height.saturating_sub(2) as usize;
        let scroll = lines.len().saturating_sub(visible_height) as u16;
        let chat = Paragraph::new(Text::from(lines)).wrap(Wrap { trim: false }).scroll((scroll, 0))
            .block(Block::default().borders(Borders::ALL).border_style(Style::default().fg(Color::DarkGray)).title(" conversation "));
        frame.render_widget(chat, qrows[0]);
        let question_block = Block::default().borders(Borders::ALL).border_style(Style::default().fg(Color::White)).title(format!(" Question: {} ", question.prompt));
        let question_inner = question_block.inner(qrows[1]);
        frame.render_widget(question_block, qrows[1]);
        let mut choices: Vec<Line> = question.options.iter().enumerate().map(|(index, option)| Line::from(vec![
            Span::styled(format!("{}. ", index + 1), Style::default().fg(Color::White).add_modifier(Modifier::BOLD)),
            Span::raw(option.as_str()),
        ])).collect();
        choices.push(Line::from(vec![
            Span::styled(format!("{}. ", question.options.len() + 1), Style::default().fg(Color::White).add_modifier(Modifier::BOLD)),
            Span::styled("Type your own answer", Style::default().fg(Color::Gray)),
        ]));
        for index in 0..choices.len() {
            app.question_row_rects.push(Rect { x: question_inner.x, y: question_inner.y + index as u16, width: question_inner.width, height: 1 });
        }
        frame.render_widget(Paragraph::new(Text::from(choices)).wrap(Wrap { trim: false }), question_inner);
    } else {
        let visible_height = cols[0].height.saturating_sub(2) as usize;
        let scroll = lines.len().saturating_sub(visible_height) as u16;
        let chat = Paragraph::new(Text::from(lines)).wrap(Wrap { trim: false }).scroll((scroll, 0))
            .block(Block::default().borders(Borders::ALL).border_style(Style::default().fg(Color::DarkGray)).title(" conversation "));
        frame.render_widget(chat, cols[0]);
    }
    let stats = vec![
        Line::from(Span::styled("TOKENS", Style::default().fg(Color::DarkGray))),
        Line::from(Span::styled(app.tokens.to_string(), Style::default().add_modifier(Modifier::BOLD))),
        Line::from(""),
        Line::from(Span::styled("CACHED CONTEXT", Style::default().fg(Color::DarkGray))),
        Line::from(Span::styled(app.cached.to_string(), Style::default().add_modifier(Modifier::BOLD))),
        Line::from(""),
        Line::from(Span::styled(app.status.as_str(), Style::default().fg(Color::Gray))),
    ];
    frame.render_widget(Paragraph::new(stats).block(Block::default().borders(Borders::ALL).title(" usage ")), cols[1]);
}
