#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BunnyState {
    Idle,
    Sitting,
    Working,
}

/// A new conversation starts with the bunny resting. Once the user has
/// interacted, the bunny wanders between replies and works during requests.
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

/// Wander slowly while idle; rest or work in the centre of the room.
pub fn horizontal_offset(state: BunnyState, tick: usize, max: u16) -> u16 {
    if state != BunnyState::Idle || max == 0 {
        return max / 2;
    }
    let travel = (tick / 3) % (max as usize * 2).max(1);
    let position = if travel <= max as usize { travel } else { max as usize * 2 - travel };
    position as u16
}
