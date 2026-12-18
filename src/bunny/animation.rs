#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BunnyState { Idle, Sitting, Walking, Working }

/// Animation advances on the app's 100 ms UI tick.
pub fn frame(state: BunnyState, tick: usize) -> &'static [&'static str] {
    match state {
        BunnyState::Idle => match (tick / 4) % 10 {
            8 => super::sprite::BLINK,
            2 | 6 => super::sprite::IDLE_C,
            4 => super::sprite::IDLE_D,
            1 | 3 | 5 | 7 | 9 => super::sprite::IDLE_B,
            _ => super::sprite::IDLE_A,
        },
        BunnyState::Sitting => super::sprite::SIT,
        BunnyState::Walking => if (tick / 3) % 2 == 0 { super::sprite::WALK_A } else { super::sprite::WALK_B },
        BunnyState::Working => if (tick / 3) % 2 == 0 { super::sprite::TYPE_A } else { super::sprite::TYPE_B },
    }
}

pub fn horizontal_offset(state: BunnyState, tick: usize, max: u16) -> u16 {
    match state {
        BunnyState::Walking if max > 0 => ((tick / 2) as u16) % (max + 1),
        BunnyState::Idle if max > 0 => (max / 2).saturating_add(if (tick / 8) % 2 == 0 { 0 } else { 1 }).min(max),
        _ => max / 2,
    }
}

/// One-cell breathing motion while resting and a smaller movement while typing.
pub fn vertical_offset(state: BunnyState, tick: usize) -> u16 {
    match state {
        BunnyState::Idle if (tick / 8) % 2 == 1 => 1,
        BunnyState::Working if (tick / 6) % 2 == 1 => 1,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_animation_changes_sprite_frames() {
        let frames: Vec<_> = (0..40).map(|tick| frame(BunnyState::Idle, tick)).collect();
        assert!(frames.windows(2).any(|pair| pair[0] != pair[1]));
    }

    #[test]
    fn idle_bunny_breathes_and_sways() {
        assert_ne!(vertical_offset(BunnyState::Idle, 0), vertical_offset(BunnyState::Idle, 8));
        assert_ne!(horizontal_offset(BunnyState::Idle, 0, 20), horizontal_offset(BunnyState::Idle, 8, 20));
    }

    #[test]
    fn every_animation_frame_has_a_consistent_pixel_grid() {
        for state in [BunnyState::Idle, BunnyState::Sitting, BunnyState::Walking, BunnyState::Working] {
            for tick in 0..80 {
                let sprite = frame(state, tick);
                let width = sprite[0].len();
                assert!(sprite.iter().all(|row| row.len() == width), "inconsistent row width in {state:?}");
                assert_eq!(sprite.len() % 2, 0);
            }
        }
    }

    #[test]
    fn walking_bunny_moves_within_room_bounds() {
        for tick in 0..200 {
            assert!(horizontal_offset(BunnyState::Walking, tick, 20) <= 20);
        }
    }
}
