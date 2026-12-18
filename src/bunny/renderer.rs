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
        if terminal_y >= area.bottom() { continue; }

        for x in 0..width {
            let screen_x = x0.saturating_add(x as u16);
            if screen_x >= area.right() { continue; }

            let top = sprite.get(y).and_then(|row| row.chars().nth(x)).and_then(pixel_color);
            let bottom = sprite.get(y + 1).and_then(|row| row.chars().nth(x)).and_then(pixel_color);
            if top.is_none() && bottom.is_none() { continue; }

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

    let eye_y = y0.saturating_add(3);
    if eye_y < area.bottom() {
        for eye_x in [x0.saturating_add(7), x0.saturating_add(14)] {
            if eye_x < area.right() {
                let eye = buf.get_mut(eye_x, eye_y);
                eye.set_symbol(if state == BunnyState::Idle && tick % 40 >= 32 { "─" } else { "•" });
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

/// Animated thought bubble. The changing symbols are decorative indicators,
/// not generated model content.
fn render_thought_bubble(area: Rect, buf: &mut Buffer, tick: usize) {
    if area.width < 10 || area.height < 4 { return; }

    let symbols = ["* ? .", "0 / +", "? # *", "+ . =", "# ? /", ". * 0"];
    let text = symbols[(tick / 3) % symbols.len()];
    let x = area.right().saturating_sub(9);
    let y = area.y.saturating_add(1);
    if x < area.x || x + 9 > area.right() || y + 3 >= area.bottom() { return; }

    let style = Style::default().fg(Color::LightMagenta);
    buf.set_string(x, y,     "┌───────┐", style);
    buf.set_string(x, y + 1, format!("│{text: <7}│"), style);
    buf.set_string(x, y + 2, "└──╴    ", style);
    buf.set_string(x.saturating_sub(2), y + 3, "·  ", Style::default().fg(Color::DarkGray));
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

        if inner.width < 15 || inner.height < 5 { return; }

        // The bunny stays in its room; while thinking, symbols float beside its head.
        render(inner, buf, self.state, self.tick);
        if self.state == BunnyState::Working {
            render_thought_bubble(inner, buf, self.tick);
        }
    }
}
