#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BunnyState {
    Idle,
    Working,
}

pub fn state(working: bool) -> BunnyState {
    if working { BunnyState::Working } else { BunnyState::Idle }
}

/// Change the sprite pose independently from the room's movement tick.
pub fn frame(state: BunnyState, tick: usize) -> &'static [&'static str] {
    match state {
        BunnyState::Idle => {
            if (tick / 5) % 2 == 0 {
                super::sprite::IDLE_A
            } else {
                super::sprite::IDLE_B
            }
        }
        BunnyState::Working => {
            if (tick / 3) % 2 == 0 {
                super::sprite::TYPE_A
            } else {
                super::sprite::TYPE_B
            }
        }
    }
}

/// The bunny strolls across the room at a relaxed pace while idle.
/// While working it stays near the centre of the desk.
pub fn horizontal_offset(state: BunnyState, tick: usize, max: u16) -> u16 {
    if state == BunnyState::Working || max == 0 {
        return max / 2;
    }

    let travel = (tick / 3) % (max as usize * 2).max(1);
    let position = if travel <= max as usize {
        travel
    } else {
        max as usize * 2 - travel
    };
    position as u16
}
