use ratatui::{
    buffer::Buffer,
    widgets::{Block, Borders, Widget},
    layout::Rect,
    style::{Color, Style},
};

use super::animation::{self, BunnyState};

fn pixel_color(ch: char) -> Option<Color> {
    match ch {
        '#' => Some(Color::White),
        _ => None,
    }
}

/// Render a pixel sprite with half-block cells, giving two vertical pixels per terminal cell.
pub fn render(area: Rect, buf: &mut Buffer, working: bool, tick: usize) {
    if area.width < 12 || area.height < 5 { return; }
    let state = animation::state(working);
    let sprite = animation::frame(state, tick);
    let width = sprite.iter().map(|r| r.len()).max().unwrap_or(0);
    let max_x = area.width.saturating_sub(width as u16);
    let offset = animation::horizontal_offset(state, tick, max_x);
    let x0 = area.x + offset;
    let y0 = area.y;

    for y in (0..sprite.len()).step_by(2) {
        for x in 0..width {
            let top = sprite.get(y).and_then(|row| row.chars().nth(x)).and_then(pixel_color);
            let bottom = sprite.get(y + 1).and_then(|row| row.chars().nth(x)).and_then(pixel_color);
            let terminal_y = y0 + (y / 2) as u16;
            if terminal_y >= area.bottom() { continue; }
            if x0 + x as u16 >= area.right() { continue; }
            if top.is_none() && bottom.is_none() { continue; }
            let fg = top.unwrap_or(Color::Reset);
            let bg = bottom.unwrap_or(Color::Reset);
            let symbol = match (top, bottom) {
                (Some(_), Some(_)) => "█",
                (Some(_), None) => "▀",
                (None, Some(_)) => "▄",
                _ => " ",
            };
            let cell = buf.get_mut(x0 + x as u16, y0 + (y / 2) as u16);
            cell.set_symbol(symbol);
            cell.set_style(Style::default().fg(fg).bg(bg));
        }
    }

    // Small dark facial pixels are drawn over the white sprite.
    let eye_y = y0 + 5;
    for eye_x in [x0 + 6, x0 + 13] {
        if eye_x < area.right() && eye_y < area.bottom() {
            buf.get_mut(eye_x, eye_y).set_symbol("•");
            buf.get_mut(eye_x, eye_y).set_fg(Color::Black);
        }
    }
    if x0 + 10 < area.right() && y0 + 6 < area.bottom() {
        buf.get_mut(x0 + 10, y0 + 6).set_symbol("▪");
        buf.get_mut(x0 + 10, y0 + 6).set_fg(Color::Magenta);
    }
}

pub struct BunnyWidget {
    pub working: bool,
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

        if inner.width < 15 || inner.height < 5 { return; }

        // Keep the desk fixed while the bunny moves around the room.
        let desk_y = inner.bottom().saturating_sub(2);
        let bunny_area = Rect {
            x: inner.x,
            y: inner.y,
            width: inner.width,
            height: desk_y.saturating_sub(inner.y),
        };
        render(bunny_area, buf, self.working, self.tick);

        let desk_width = inner.width.min(22);
        let desk_x = inner.x + inner.width.saturating_sub(desk_width) / 2;
        let desk = "────────────────────";
        buf.set_string(
            desk_x,
            desk_y,
            &desk[..desk_width as usize],
            Style::default().fg(Color::DarkGray),
        );
        let laptop = if self.working { "      ▰ typing ▰" } else { "      ▰ laptop ▰" };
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
