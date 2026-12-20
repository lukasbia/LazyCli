use crate::{centered_rect, App, Message, PROVIDERS};
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use ratatui::{
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span, Text},
    widgets::{Block, Borders, Clear, Paragraph, Wrap},
    Frame,
};

const ACCENT: Color = Color::Rgb(123, 181, 255);

pub(crate) fn draw(frame: &mut Frame, app: &mut App) {
    let area = frame.area();
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(3),
            Constraint::Length(3),
        ])
        .split(area);
    draw_header(frame, rows[0], app);
    if app.setup {
        draw_setup(frame, rows[1], app);
    } else {
        draw_conversation(frame, rows[1], app);
    }
    draw_input(frame, rows[2], app);
    if app.automation_open {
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
    let project = app
        .project_path
        .as_ref()
        .map(|path| path.display().to_string())
        .or_else(|| {
            std::env::current_dir()
                .ok()
                .map(|path| path.display().to_string())
        })
        .unwrap_or_else(|| "Current directory".into());
    let title_width = area.width.saturating_sub(10) as usize;
    let title = if project.chars().count() > title_width {
        let tail = project
            .chars()
            .rev()
            .take(title_width.saturating_sub(1))
            .collect::<String>()
            .chars()
            .rev()
            .collect::<String>();
        if title_width == 0 {
            String::new()
        } else {
            format!("…{tail}")
        }
    } else {
        project
    };

    let title_line = Line::from(vec![
        Span::styled(
            "FreeCli",
            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
        ),
        Span::styled(format!(" · {title}"), Style::default().fg(Color::Gray)),
    ]);
    frame.render_widget(
        Paragraph::new(title_line).wrap(Wrap { trim: false }),
        Rect {
            x: area.x,
            y: area.y,
            width: area.width,
            height: 1,
        },
    );

    let provider = if app.config.provider.is_empty() {
        "No provider".to_string()
    } else {
        app.config.provider.clone()
    };
    let model = if app.config.model.is_empty() {
        "Choose a model".to_string()
    } else {
        app.config.model.clone()
    };
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            format!("{provider}  ·  {model}"),
            Style::default().fg(Color::DarkGray),
        ))),
        Rect {
            x: area.x,
            y: area.y + 1,
            width: area.width,
            height: 1,
        },
    );
    frame.render_widget(
        Paragraph::new("─".repeat(area.width as usize)).style(Style::default().fg(Color::DarkGray)),
        Rect {
            x: area.x,
            y: area.y + 2,
            width: area.width,
            height: 1,
        },
    );
}

pub(crate) fn draw_setup(frame: &mut Frame, area: Rect, app: &App) {
    let fields = ["Provider", "API endpoint", "Model", "API key"];
    let block = Block::default().borders(Borders::NONE);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let mut lines = vec![
        Line::from(Span::styled(
            "Connect a provider",
            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            "Add your endpoint, model, and API key.",
            Style::default().fg(Color::Gray),
        )),
        Line::from(""),
    ];
    for (index, label) in fields.iter().enumerate() {
        let marker = if index == app.setup_field {
            "› "
        } else {
            "  "
        };
        let value = if index == 3 && !app.setup_values[index].is_empty() {
            "•".repeat(app.setup_values[index].chars().count().min(24))
        } else {
            app.setup_values[index].clone()
        };
        lines.push(Line::from(vec![
            Span::styled(
                marker,
                Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
            ),
            Span::styled(format!("{label}  "), Style::default().fg(Color::Gray)),
            Span::styled(value, Style::default().fg(Color::White)),
        ]));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "Tab next field  ·  Enter save  ·  Esc close",
        Style::default().fg(Color::DarkGray),
    )));
    frame.render_widget(
        Paragraph::new(Text::from(lines)).wrap(Wrap { trim: false }),
        inner,
    );
}

pub(crate) fn draw_input(frame: &mut Frame, area: Rect, app: &App) {
    frame.render_widget(
        Paragraph::new("─".repeat(area.width as usize)).style(Style::default().fg(Color::DarkGray)),
        Rect {
            x: area.x,
            y: area.y,
            width: area.width,
            height: 1,
        },
    );
    let prompt = if app.busy { "· " } else { "› " };
    let input_line = Line::from(vec![
        Span::styled(
            prompt,
            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
        ),
        Span::styled(app.input.as_str(), Style::default().fg(Color::White)),
        if app.busy {
            Span::styled("  Working…", Style::default().fg(Color::DarkGray))
        } else {
            Span::raw("")
        },
    ]);
    frame.render_widget(
        Paragraph::new(input_line).wrap(Wrap { trim: false }),
        Rect {
            x: area.x,
            y: area.y + 1,
            width: area.width,
            height: 1,
        },
    );
    let thinking = if app.config.thinking_level.is_empty() {
        "Reasoning off".to_string()
    } else {
        format!("Reasoning {}", app.config.thinking_level)
    };
    let hint = "Type / for actions  ·  Ctrl+C quit";
    let gap = area
        .width
        .saturating_sub(hint.len() as u16 + thinking.len() as u16) as usize;
    let footer = Line::from(vec![
        Span::styled(hint, Style::default().fg(Color::DarkGray)),
        Span::raw(" ".repeat(gap)),
        Span::styled(thinking, Style::default().fg(Color::DarkGray)),
    ]);
    frame.render_widget(
        Paragraph::new(footer),
        Rect {
            x: area.x,
            y: area.y + 2,
            width: area.width,
            height: 1,
        },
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

pub(crate) fn conversation_lines(
    messages: &[Message],
    busy: bool,
    _model_name: &str,
) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    let user_bg = Color::Rgb(42, 46, 52);

    for message in messages
        .iter()
        .filter(|message| message.role == "assistant" || message.role == "user")
    {
        if !lines.is_empty() {
            lines.push(Line::from(""));
        }
        if message.role == "user" {
            let content = if message.content.is_empty() {
                "(empty message)"
            } else {
                message.content.as_str()
            };
            for (index, line) in markdown_lines(content).into_iter().enumerate() {
                let label = if index == 0 { "You  " } else { "     " };
                let mut spans = vec![Span::styled(
                    label,
                    Style::default()
                        .fg(ACCENT)
                        .bg(user_bg)
                        .add_modifier(Modifier::BOLD),
                )];
                spans.extend(line.spans.into_iter().map(|span| {
                    Span::styled(
                        span.content.to_string(),
                        span.style.fg(Color::White).bg(user_bg),
                    )
                }));
                lines.push(Line::from(spans));
            }
        } else if message.content.is_empty() {
            lines.push(Line::from(Span::styled(
                "FreeCli  (empty response)",
                Style::default().fg(Color::DarkGray),
            )));
        } else {
            for (index, line) in markdown_lines(&message.content).into_iter().enumerate() {
                let mut spans = Vec::new();
                if index == 0 {
                    spans.push(Span::styled(
                        "FreeCli  ",
                        Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
                    ));
                } else {
                    spans.push(Span::raw("         "));
                }
                spans.extend(line.spans);
                lines.push(Line::from(spans));
            }
        }
    }

    if lines.is_empty() {
        lines.push(Line::from(Span::styled(
            if busy {
                "FreeCli  Waiting for the API response…"
            } else {
                " "
            },
            Style::default().fg(Color::DarkGray),
        )));
    }
    lines
}

pub(crate) fn conversation_max_scroll(
    messages: &[Message],
    busy: bool,
    model_name: &str,
    area: Rect,
) -> u16 {
    let lines = conversation_lines(messages, busy, model_name);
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
    let lines = conversation_lines(&app.messages, app.busy, &app.config.model);
    if let Some(question) = &app.pending_question {
        let panel_height = (question.options.len() as u16 + 4).clamp(5, 13);
        let qrows = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Min(3), Constraint::Length(panel_height)])
            .split(area);
        app.conversation_rect = qrows[0];
        let max_scroll =
            conversation_max_scroll(&app.messages, app.busy, &app.config.model, qrows[0]);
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
                    .borders(Borders::NONE)
                    .title(" conversation · mouse wheel / PgUp PgDn "),
            );
        frame.render_widget(chat, qrows[0]);
        let question_block = Block::default()
            .borders(Borders::NONE)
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
        let max_scroll = conversation_max_scroll(&app.messages, app.busy, &app.config.model, area);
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
                    .borders(Borders::NONE)
                    .title(" conversation · mouse wheel / PgUp PgDn "),
            );
        frame.render_widget(chat, area);
    }
}
pub(crate) fn draw_model_picker(frame: &mut Frame, app: &mut App) {
    let area = centered_rect(72, 76, frame.area());
    frame.render_widget(Clear, area);
    let block = Block::default().borders(Borders::NONE);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    app.model_row_rects.clear();

    let mut lines = vec![
        Line::from(Span::styled(
            format!("Choose a model · {}", app.config.provider),
            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            "↑/↓ select  ·  Enter choose  ·  r refresh  ·  Esc close",
            Style::default().fg(Color::DarkGray),
        )),
        Line::from(""),
    ];
    let visible = inner.height.saturating_sub(4).max(1) as usize;
    let start = app.model_selected.saturating_sub(visible.saturating_sub(1));
    for (index, model) in app.models.iter().enumerate().skip(start).take(visible) {
        let selected = index == app.model_selected;
        let mut tags = Vec::new();
        if model.reasoning {
            tags.push("reasoning");
        }
        if model.coding {
            tags.push("coding");
        }
        if model.free {
            tags.push("free");
        }
        let suffix = if tags.is_empty() {
            String::new()
        } else {
            format!("  · {}", tags.join(" · "))
        };
        lines.push(Line::from(vec![
            Span::styled(
                if selected { "› " } else { "  " },
                Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                model.name.as_str(),
                Style::default().fg(if selected { Color::White } else { Color::Gray }),
            ),
            Span::styled(suffix, Style::default().fg(Color::DarkGray)),
        ]));
        app.model_row_rects.push(Rect {
            x: inner.x,
            y: inner
                .y
                .saturating_add(3)
                .saturating_add((index - start) as u16),
            width: inner.width,
            height: 1,
        });
    }
    if app.models.is_empty() {
        lines.push(Line::from(Span::styled(
            "No models loaded yet. Press r to refresh.",
            Style::default().fg(Color::DarkGray),
        )));
    }
    frame.render_widget(
        Paragraph::new(Text::from(lines)).wrap(Wrap { trim: false }),
        inner,
    );
}

pub(crate) fn draw_provider_overlay(frame: &mut Frame, app: &mut App) {
    let area = centered_rect(72, 78, frame.area());
    frame.render_widget(Clear, area);
    let title = if app.provider_key_modal {
        "Provider setup"
    } else {
        "Choose a provider"
    };
    let block = Block::default().borders(Borders::NONE).title(title);
    let inner = block.inner(area);
    frame.render_widget(block, area);

    if app.provider_key_modal {
        let provider = PROVIDERS
            .get(app.provider_selected)
            .map(|provider| provider.name)
            .unwrap_or("provider");
        let masked = "•".repeat(app.provider_key_input.chars().count().min(48));
        let lines = vec![
            Line::from(Span::styled(
                format!("Connect {provider}"),
                Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
            )),
            Line::from(Span::styled(
                "Enter the API key for this provider.",
                Style::default().fg(Color::Gray),
            )),
            Line::from(""),
            Line::from(vec![
                Span::styled("API key  ", Style::default().fg(Color::Gray)),
                Span::styled(
                    if masked.is_empty() {
                        "› "
                    } else {
                        masked.as_str()
                    },
                    Style::default().fg(Color::White),
                ),
            ]),
            Line::from(""),
            Line::from(Span::styled(
                "Enter save  ·  Esc cancel",
                Style::default().fg(Color::DarkGray),
            )),
        ];
        frame.render_widget(
            Paragraph::new(Text::from(lines)).wrap(Wrap { trim: false }),
            inner,
        );
        return;
    }

    app.provider_row_rects.clear();
    let mut lines = vec![
        Line::from(Span::styled(
            "Choose an AI provider",
            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            "Saved credentials are reused when available.",
            Style::default().fg(Color::DarkGray),
        )),
        Line::from(""),
    ];
    let visible = inner.height.saturating_sub(4).max(1) as usize;
    let start = app
        .provider_selected
        .saturating_sub(visible.saturating_sub(1));
    for (index, provider) in PROVIDERS.iter().enumerate().skip(start).take(visible) {
        let selected = index == app.provider_selected;
        let configured = app.config.providers.contains_key(provider.name);
        lines.push(Line::from(vec![
            Span::styled(
                if selected { "› " } else { "  " },
                Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                provider.name,
                Style::default().fg(if selected { Color::White } else { Color::Gray }),
            ),
            Span::styled(
                if configured { "  · configured" } else { "" },
                Style::default().fg(Color::DarkGray),
            ),
        ]));
        app.provider_row_rects.push((
            Rect {
                x: inner.x,
                y: inner
                    .y
                    .saturating_add(3)
                    .saturating_add((index - start) as u16),
                width: inner.width,
                height: 1,
            },
            index,
        ));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "↑/↓ select  ·  Enter continue  ·  Esc close",
        Style::default().fg(Color::DarkGray),
    )));
    frame.render_widget(
        Paragraph::new(Text::from(lines)).wrap(Wrap { trim: false }),
        inner,
    );
}

pub(crate) fn draw_custom_answer(frame: &mut Frame, app: &App) {
    let area = centered_rect(72, 34, frame.area());
    frame.render_widget(Clear, area);
    let block = Block::default().borders(Borders::NONE).title("Your answer");
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let prompt = app
        .pending_question
        .as_ref()
        .map(|question| question.prompt.as_str())
        .unwrap_or("Enter your answer");
    let lines = vec![
        Line::from(Span::styled(
            "Your response",
            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(prompt, Style::default().fg(Color::Gray))),
        Line::from(""),
        Line::from(vec![
            Span::styled(
                "› ",
                Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
            ),
            Span::styled(app.input.as_str(), Style::default().fg(Color::White)),
        ]),
        Line::from(""),
        Line::from(Span::styled(
            "Enter submit  ·  Esc cancel",
            Style::default().fg(Color::DarkGray),
        )),
    ];
    frame.render_widget(
        Paragraph::new(Text::from(lines)).wrap(Wrap { trim: false }),
        inner,
    );
}

pub(crate) fn draw_command_menu(frame: &mut Frame, app: &App) {
    let commands = [
        ("/new", "Start a fresh conversation", "CONVERSATION"),
        ("/history", "Browse previous conversations", "CONVERSATION"),
        ("/clear", "Clear the current conversation", "CONVERSATION"),
        ("/project", "Switch or open a project", "WORKSPACE"),
        ("/automations", "Manage automated tasks", "WORKSPACE"),
        ("/provider", "Choose or configure an AI provider", "AI"),
        ("/connect", "Open provider setup", "AI"),
        ("/model", "Choose an AI model", "AI"),
        ("/thinking", "Adjust reasoning level", "AI"),
        ("/usage", "View usage statistics", "SETTINGS"),
        ("/help", "Show available commands", "SETTINGS"),
        ("/quit", "Exit Free CLI", "SETTINGS"),
    ];
    let query = app.input.to_lowercase();
    let matches: Vec<_> = commands
        .iter()
        .filter(|(command, _, _)| command.starts_with(&query))
        .collect();
    if matches.is_empty() {
        return;
    }
    let area = centered_rect(76, 70, frame.area());
    frame.render_widget(Clear, area);
    let visible = area.height.saturating_sub(3).max(1) as usize;
    let start = app
        .overlay_scroll
        .min(matches.len().saturating_sub(1) as u16) as usize;
    let mut lines = vec![
        Line::from(Span::styled(
            "Actions",
            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            "Type to filter  ·  Enter to open",
            Style::default().fg(Color::DarkGray),
        )),
    ];
    let mut previous_group = "";
    for (command, description, group) in matches.iter().skip(start).take(visible) {
        if *group != previous_group {
            lines.push(Line::from(Span::styled(
                *group,
                Style::default()
                    .fg(Color::DarkGray)
                    .add_modifier(Modifier::BOLD),
            )));
            previous_group = *group;
        }
        lines.push(Line::from(vec![
            Span::styled(
                *command,
                Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
            ),
            Span::raw("   "),
            Span::styled(*description, Style::default().fg(Color::Gray)),
        ]));
    }
    let menu = Paragraph::new(Text::from(lines))
        .block(
            Block::default()
                .borders(Borders::NONE)
                .title("Commands · PgUp/PgDn to scroll"),
        )
        .wrap(Wrap { trim: false });
    frame.render_widget(menu, area);
}

fn draw_glyph(frame: &mut Frame, x: u16, y: u16, glyph: &str, style: Style) {
    frame.render_widget(
        Paragraph::new(Span::styled(glyph, style)),
        Rect {
            x,
            y,
            width: 1,
            height: 1,
        },
    );
}

fn draw_connector(frame: &mut Frame, from: Rect, to: Rect, lane_x: u16, style: Style) {
    let source_y = from.y;
    let target_y = to.y;

    if source_y < target_y {
        for x in lane_x.saturating_add(1)..from.x {
            draw_glyph(frame, x, source_y, "─", style);
        }
        draw_glyph(frame, lane_x, source_y, "┌", style);
        for y in source_y.saturating_add(1)..target_y {
            draw_glyph(frame, lane_x, y, "│", style);
        }
        draw_glyph(frame, lane_x, target_y, "└", style);
    } else if source_y > target_y {
        for x in lane_x.saturating_add(1)..from.x {
            draw_glyph(frame, x, source_y, "─", style);
        }
        draw_glyph(frame, lane_x, source_y, "└", style);
        for y in target_y.saturating_add(1)..source_y {
            draw_glyph(frame, lane_x, y, "│", style);
        }
        draw_glyph(frame, lane_x, target_y, "┌", style);
    }
    for x in lane_x.saturating_add(1)..to.x {
        draw_glyph(frame, x, target_y, "─", style);
    }
}

pub(crate) fn draw_automation(frame: &mut Frame, app: &mut App) {
    let area = centered_rect(88, 88, frame.area());
    frame.render_widget(Clear, area);
    let block = Block::default().borders(Borders::NONE);
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let footer_y = inner.bottom().saturating_sub(2);
    let list_top = inner.y.saturating_add(1);
    let list_height = footer_y.saturating_sub(list_top);
    let visible_blocks = (list_height / 3).max(1) as usize;
    let start = app
        .automation_selected
        .saturating_sub(visible_blocks.saturating_sub(1));
    let end = (start + visible_blocks).min(app.automation.blocks.len());
    let port_x = inner
        .x
        .saturating_add(9)
        .min(inner.right().saturating_sub(1));
    let card_x = port_x.saturating_add(2).min(inner.right());
    let card_width = inner.right().saturating_sub(card_x);

    app.automation_plug_rects.clear();
    app.automation_block_rects.clear();

    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(
                "Automation",
                Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!(
                    "  ·  {} blocks  ·  {} loops",
                    app.automation.blocks.len(),
                    app.automation.loops
                ),
                Style::default().fg(Color::DarkGray),
            ),
        ])),
        Rect {
            x: inner.x,
            y: inner.y,
            width: inner.width,
            height: 1,
        },
    );

    for source in start..end {
        let Some(target) = app.automation.blocks.get(source).and_then(|node| node.next) else {
            continue;
        };
        if target < start || target >= end || target == source {
            continue;
        }
        let source_y = list_top + ((source - start) as u16 * 3) + 1;
        let target_y = list_top + ((target - start) as u16 * 3);
        let lane_count = port_x.saturating_sub(inner.x.saturating_add(2)).max(1);
        let lane_x = inner.x.saturating_add(2) + (source as u16 % lane_count);
        let style = Style::default().fg(if app.automation_connect_from == Some(source) {
            ACCENT
        } else {
            Color::DarkGray
        });
        draw_connector(
            frame,
            Rect {
                x: port_x,
                y: source_y,
                width: 1,
                height: 1,
            },
            Rect {
                x: port_x,
                y: target_y,
                width: 1,
                height: 1,
            },
            lane_x,
            style,
        );
    }

    for index in start..end {
        let y = list_top + ((index - start) as u16 * 3);
        if y.saturating_add(1) >= footer_y {
            break;
        }
        let node = &app.automation.blocks[index];
        let selected = index == app.automation_selected;
        let has_input = app
            .automation
            .blocks
            .iter()
            .any(|candidate| candidate.next == Some(index));
        let input_rect = Rect {
            x: port_x,
            y,
            width: 1,
            height: 1,
        };
        let output_rect = Rect {
            x: port_x,
            y: y.saturating_add(1),
            width: 1,
            height: 1,
        };
        app.automation_plug_rects.push((input_rect, index, false));
        app.automation_plug_rects.push((output_rect, index, true));
        let input_mark = if has_input { "●" } else { "○" };
        let output_mark = if app.automation_connect_from == Some(index) {
            "●"
        } else if node.next.is_some() {
            "○"
        } else {
            "○"
        };
        frame.render_widget(
            Paragraph::new(Span::styled(
                input_mark,
                Style::default().fg(if has_input { ACCENT } else { Color::DarkGray }),
            )),
            input_rect,
        );
        frame.render_widget(
            Paragraph::new(Span::styled(
                output_mark,
                Style::default().fg(if app.automation_connect_from == Some(index) {
                    ACCENT
                } else {
                    Color::DarkGray
                }),
            )),
            output_rect,
        );

        let next = node
            .next
            .map(|target| format!("Next → Block {:02}", target + 1))
            .unwrap_or_else(|| "No next step".into());
        let heading = Line::from(vec![
            Span::styled(
                if selected { "› " } else { "  " },
                Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!("Block {:02}", index + 1),
                Style::default()
                    .fg(if selected { ACCENT } else { Color::White })
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(format!("  ·  {next}"), Style::default().fg(Color::DarkGray)),
        ]);
        let message = if node.message.is_empty() {
            "(empty message)"
        } else {
            node.message.as_str()
        };
        app.automation_block_rects.push((
            Rect {
                x: card_x,
                y,
                width: card_width,
                height: 2,
            },
            index,
        ));
        frame.render_widget(
            Paragraph::new(Text::from(vec![
                heading,
                Line::from(Span::styled(message, Style::default().fg(Color::Gray))),
            ]))
            .wrap(Wrap { trim: false }),
            Rect {
                x: card_x,
                y,
                width: card_width,
                height: 2,
            },
        );
    }

    let footer = if app.automation_editing {
        vec![
            Line::from(Span::styled(
                format!("Edit message: {}", app.automation_input),
                Style::default().fg(Color::White),
            )),
            Line::from(Span::styled(
                "Enter save  ·  Esc cancel",
                Style::default().fg(Color::DarkGray),
            )),
        ]
    } else {
        let connection_hint = app
            .automation_connect_from
            .map(|source| {
                format!(
                    "Connecting from Block {:02}  ·  click an input  ·  Esc cancel",
                    source + 1
                )
            })
            .unwrap_or_else(|| "Click an output, then an input to draw a connection.".into());
        vec![
            Line::from(Span::styled(
                "↑/↓ move  ·  a add  ·  e edit  ·  double-click delete  ·  r run  ·  s save  ·  Esc close",
                Style::default().fg(Color::DarkGray),
            )),
            Line::from(Span::styled(connection_hint, Style::default().fg(Color::Gray))),
        ]
    };
    frame.render_widget(
        Paragraph::new(Text::from(footer)).wrap(Wrap { trim: false }),
        Rect {
            x: inner.x,
            y: footer_y,
            width: inner.width,
            height: 2,
        },
    );
}

pub(crate) fn draw_project_picker(frame: &mut Frame, app: &App) {
    let area = centered_rect(72, 64, frame.area());
    frame.render_widget(Clear, area);
    let block = Block::default().borders(Borders::NONE).title("Projects");
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let visible = inner.height.saturating_sub(6).max(1) as usize;
    let start = app
        .project_selected
        .saturating_sub(visible.saturating_sub(1));
    let mut lines = vec![Line::from(Span::styled(
        "Recent projects",
        Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
    ))];
    if app.project_list.is_empty() {
        lines.push(Line::from(Span::styled(
            "No saved projects yet.",
            Style::default().fg(Color::DarkGray),
        )));
    }
    for (index, path) in app
        .project_list
        .iter()
        .enumerate()
        .skip(start)
        .take(visible)
    {
        let marker = if index == app.project_selected {
            "› "
        } else {
            "  "
        };
        lines.push(Line::from(vec![
            Span::styled(
                marker,
                Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
            ),
            Span::styled(path.display().to_string(), Style::default().fg(Color::Gray)),
        ]));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "Folder path (type to create or enter):",
        Style::default().fg(Color::DarkGray),
    )));
    lines.push(Line::from(Span::styled(
        app.project_input.as_str(),
        Style::default().fg(Color::White),
    )));
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "↑/↓ scroll  ·  type path  ·  Enter open  ·  Esc close",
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
    let block = Block::default()
        .borders(Borders::NONE)
        .title("Conversations");
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let visible = inner.height.saturating_sub(2).max(1) as usize;
    let start = app
        .session_selected
        .saturating_sub(visible.saturating_sub(1));
    let mut lines = vec![Line::from(Span::styled(
        "Saved conversations",
        Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
    ))];
    if app.session_list.is_empty() {
        lines.push(Line::from(Span::styled(
            "No saved conversations yet.",
            Style::default().fg(Color::DarkGray),
        )));
    } else {
        for (index, session) in app
            .session_list
            .iter()
            .enumerate()
            .skip(start)
            .take(visible)
        {
            let marker = if index == app.session_selected {
                "› "
            } else {
                "  "
            };
            lines.push(Line::from(vec![
                Span::styled(
                    marker,
                    Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
                ),
                Span::styled(session.title.as_str(), Style::default().fg(Color::Gray)),
            ]));
        }
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "↑/↓ scroll  ·  Enter load  ·  Esc close",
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
        .borders(Borders::NONE)
        .title(" statistics ");
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let months = crate::usage::last_twelve_months(&app.usage_stats);
    let max_tokens = months.iter().map(|(_, tokens)| *tokens).max().unwrap_or(0);
    let mut lines = vec![
        Line::from(Span::styled(
            "Free CLI",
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
            // Use the same filled TUI glyph as the FreeCli wordmark instead of literal '#'.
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
        "FreeCli has no built-in usage cap. AI providers may still enforce plan limits, quotas, rate limits, or billing.",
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
