#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BunnyState {
    Idle,
    Sitting,
    Working,
}

/// The bunny stays in one spot and subtly animates while idle; it types while
/// a request is being processed.
pub fn frame(state: BunnyState, tick: usize) -> &'static [&'static str] {
    match state {
        BunnyState::Idle => {
            if (tick / 5) % 2 == 0 { super::sprite::IDLE_A } else { super::sprite::IDLE_B }
        }
        BunnyState::Sitting => super::sprite::SIT,
        BunnyState::Working => {
            if (tick / 3) % 2 == 0 { super::sprite::TYPE_A } else { super::sprite::TYPE_B }
        }
    }
}

/// Keep the bunny centred in its room instead of wandering around.
pub fn horizontal_offset(_state: BunnyState, _tick: usize, max: u16) -> u16 {
    max / 2
}
