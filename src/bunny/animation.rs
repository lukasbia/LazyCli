#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BunnyState {
    Idle,
    Sitting,
    Walking,
    Working,
}

/// Select a sprite frame. Idle motion is deliberately subtle; walking and
/// typing have distinct alternating poses.
pub fn frame(state: BunnyState, tick: usize) -> &'static [&'static str] {
    match state {
        BunnyState::Idle => {
            if tick % 40 >= 37 {
                super::sprite::BLINK
            } else if (tick / 5) % 2 == 0 {
                super::sprite::IDLE_A
            } else {
                super::sprite::IDLE_B
            }
        }
        BunnyState::Sitting => super::sprite::SIT,
        BunnyState::Walking => {
            if (tick / 3) % 2 == 0 { super::sprite::WALK_A } else { super::sprite::WALK_B }
        }
        BunnyState::Working => {
            if (tick / 3) % 2 == 0 { super::sprite::TYPE_A } else { super::sprite::TYPE_B }
        }
    }
}

/// Keep resting and working poses centred. Walking travels across the room.
pub fn horizontal_offset(state: BunnyState, tick: usize, max: u16) -> u16 {
    match state {
        BunnyState::Walking if max > 0 => ((tick / 2) as u16) % (max + 1),
        _ => max / 2,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_animation_frame_has_a_consistent_pixel_grid() {
        for state in [BunnyState::Idle, BunnyState::Sitting, BunnyState::Walking, BunnyState::Working] {
            for tick in 0..80 {
                let sprite = frame(state, tick);
                let width = sprite[0].len();
                assert!(sprite.iter().all(|row| row.len() == width), "inconsistent row width in {state:?}");
                assert_eq!(sprite.len() % 2, 0, "sprite height must map cleanly to half-block cells");
            }
        }
    }

    #[test]
    fn idle_bunny_stays_centered() {
        assert_eq!(horizontal_offset(BunnyState::Idle, 10, 20), 10);
    }

    #[test]
    fn walking_bunny_moves_within_room_bounds() {
        for tick in 0..200 {
            assert!(horizontal_offset(BunnyState::Walking, tick, 20) <= 20);
        }
    }
}
