use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Style},
    widgets::{Block, Borders, Widget},
};

use super::animation::{self, BunnyState};

fn pixel_color(ch: char) -> Option<Color> {
    match ch {
        '#' => Some(Color::White),
        _ => None,
    }
}

/// Draw a logical pixel sprite using terminal half-block cells.
pub fn render(area: Rect, buf: &mut Buffer, state: BunnyState, tick: usize) {
    if area.width < 12 || area.height < 5 {
        return;
    }

    let sprite = animation::frame(state, tick);
    let width = sprite.iter().map(|row| row.len()).max().unwrap_or(0);
    let sprite_width = width as u16;
    let max_x = area.width.saturating_sub(sprite_width);
    let offset = animation::horizontal_offset(state, tick, max_x);
    let x0 = area.x.saturating_add(offset);
    let y0 = area.y.saturating_add(animation::vertical_offset(state, tick));

    for y in (0..sprite.len()).step_by(2) {
        let terminal_y = y0.saturating_add((y / 2) as u16);
        if terminal_y >= area.bottom() {
            continue;
        }

        for x in 0..width {
            let x = x as u16;
            let screen_x = x0.saturating_add(x);
            if screen_x >= area.right() {
                continue;
            }

            let top = sprite.get(y)
                .and_then(|row| row.chars().nth(x as usize))
                .and_then(pixel_color);
            let bottom = sprite.get(y + 1)
                .and_then(|row| row.chars().nth(x as usize))
                .and_then(pixel_color);

            if top.is_none() && bottom.is_none() {
                continue;
            }

            let symbol = match (top, bottom) {
                (Some(_), Some(_)) => "█",
                (Some(_), None) => "▀",
                (None, Some(_)) => "▄",
                (None, None) => " ",
            };
            let cell = buf.get_mut(screen_x, terminal_y);
            cell.set_symbol(symbol);
            cell.set_style(Style::default()
                .fg(if top.is_some() { Color::White } else { Color::Reset })
                .bg(if bottom.is_some() { Color::White } else { Color::Reset }));
        }
    }

    // Face details are placed over the same logical face area in every pose.
    let eye_y = y0.saturating_add(3);
    if eye_y < area.bottom() {
        for eye_x in [x0.saturating_add(7), x0.saturating_add(14)] {
            if eye_x < area.right() {
                let eye = buf.get_mut(eye_x, eye_y);
                eye.set_symbol(if state == BunnyState::Idle && tick % 40 >= 37 { "─" } else { "•" });
                eye.set_fg(Color::Black);
            }
        }
    }
    let nose_x = x0.saturating_add(10);
    let nose_y = y0.saturating_add(4);
    if nose_x < area.right() && nose_y < area.bottom() {
        let nose = buf.get_mut(nose_x, nose_y);
        nose.set_symbol("▪");
        nose.set_fg(Color::LightMagenta);
    }
}

pub struct BunnyWidget {
    pub state: BunnyState,
    pub tick: usize,
}

impl Widget for BunnyWidget {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let block = Block::default()
            .borders(Borders::LEFT)
            .border_style(Style::default().fg(Color::DarkGray))
            .title(" bunny room ");
        let inner = block.inner(area);
        block.render(area, buf);

        if inner.width < 15 || inner.height < 5 {
            return;
        }

        let desk_y = inner.bottom().saturating_sub(2);
        let bunny_area = Rect {
            x: inner.x,
            y: inner.y,
            width: inner.width,
            height: desk_y.saturating_sub(inner.y),
        };
        render(bunny_area, buf, self.state, self.tick);

        let desk_width = inner.width.min(22);
        let desk_x = inner.x + inner.width.saturating_sub(desk_width) / 2;
        buf.set_string(
            desk_x,
            desk_y,
            "─".repeat(desk_width as usize),
            Style::default().fg(Color::DarkGray),
        );

        let laptop = match self.state {
            BunnyState::Working => "      ▰ typing ▰",
            _ => "      ▰ laptop ▰",
        };
        let laptop_x = inner.x + inner.width.saturating_sub(laptop.chars().count() as u16) / 2;
        if desk_y + 1 < inner.bottom() {
            buf.set_string(
                laptop_x,
                desk_y + 1,
                laptop,
                Style::default().fg(Color::Gray),
            );
        }
    }
}
