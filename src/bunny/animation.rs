#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BunnyState { Idle, Working }

pub fn state(working: bool) -> BunnyState {
    if working { BunnyState::Working } else { BunnyState::Idle }
}

pub fn frame(state: BunnyState, tick: usize) -> &'static [&'static str] {
    match state {
        BunnyState::Idle => if tick % 12 < 6 { super::sprite::IDLE_A } else { super::sprite::IDLE_B },
        BunnyState::Working => if tick % 4 < 2 { super::sprite::TYPE_A } else { super::sprite::TYPE_B },
    }
}

pub fn horizontal_offset(state: BunnyState, tick: usize, max: u16) -> u16 {
    if state == BunnyState::Working || max == 0 { return max / 2; }
    let phase = tick % (max as usize * 2).max(1);
    let position = if phase <= max as usize { phase } else { max as usize * 2 - phase };
    position as u16
}
