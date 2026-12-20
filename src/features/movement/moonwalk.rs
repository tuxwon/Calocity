//! Moonwalk.
//!
//! Roll is pinned at 45 degrees and the movement buttons are forced on while
//! the createMove arguments are split across a 64-command cycle: the byte
//! argument goes high for the second half of the cycle, the integer argument
//! goes high only for the last two commands. The engine treats each command as
//! a fresh input frame, so the roll is never unwound and the player slides
//! backwards with the view held forward.

use crate::cstypes::command_buttons;

#[derive(Clone, Copy, Debug)]
pub struct Settings {
    pub enabled: bool,
    pub roll: f32,
    /// Command counter wrap. The reference uses 64.
    pub cycle: u32,
    /// First command of the cycle where the byte argument goes high.
    pub byte_split: u32,
    /// First command of the cycle where the integer argument goes high.
    pub integer_split: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: false,
            roll: 45.0,
            cycle: 64,
            byte_split: 32,
            integer_split: 62,
        }
    }
}

/// Subset of `CCSGOInput::CreateMove` arguments that the technique touches.
#[derive(Clone, Copy, Debug, Default)]
pub struct CreateMoveArgs {
    pub a2: u32,
    pub a3: u8,
}

/// Subset of the base usercmd that the technique writes.
#[derive(Clone, Copy, Debug, Default)]
pub struct BaseCommand {
    pub roll: f32,
    pub buttons: u64,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Moonwalk {
    counter: u32,
}

impl Moonwalk {
    pub const fn new() -> Self {
        Self { counter: 0 }
    }

    pub fn counter(&self) -> u32 {
        self.counter
    }

    pub fn reset(&mut self) {
        self.counter = 0;
    }

    /// Advances the cycle and writes the command. Returns true when the
    /// technique drove this command.
    pub fn on_create_move(
        &mut self,
        command: &mut BaseCommand,
        args: &mut CreateMoveArgs,
        settings: &Settings,
    ) -> bool {
        if !settings.enabled {
            return false;
        }
        let cycle = settings.cycle.max(1);
        self.counter = (self.counter + 1) % cycle;
        command.buttons |= command_buttons::IN_SPRINT | command_buttons::IN_JOYAUTOSPRINT;
        command.roll = settings.roll;
        args.a3 = u8::from(self.counter >= settings.byte_split);
        args.a2 = u32::from(self.counter >= settings.integer_split);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drive(ticks: u32) -> Vec<(u32, u8, u32, f32, u64)> {
        let settings = Settings {
            enabled: true,
            ..Settings::default()
        };
        let mut moonwalk = Moonwalk::new();
        let mut out = Vec::new();
        for _ in 0..ticks {
            let mut command = BaseCommand::default();
            let mut args = CreateMoveArgs::default();
            assert!(moonwalk.on_create_move(&mut command, &mut args, &settings));
            out.push((moonwalk.counter(), args.a3, args.a2, command.roll, command.buttons));
        }
        out
    }

    #[test]
    fn disabled_writes_nothing() {
        let mut moonwalk = Moonwalk::new();
        let mut command = BaseCommand::default();
        let mut args = CreateMoveArgs::default();
        assert!(!moonwalk.on_create_move(&mut command, &mut args, &Settings::default()));
        assert_eq!(command.roll, 0.0);
        assert_eq!(command.buttons, 0);
        assert_eq!(args.a3, 0);
        assert_eq!(moonwalk.counter(), 0);
    }

    #[test]
    fn roll_and_buttons_are_forced() {
        for (_, _, _, roll, buttons) in drive(8) {
            assert_eq!(roll, 45.0);
            assert_ne!(buttons & command_buttons::IN_SPRINT, 0);
            assert_ne!(buttons & command_buttons::IN_JOYAUTOSPRINT, 0);
        }
    }

    #[test]
    fn arguments_split_across_the_cycle() {
        let frames = drive(128);
        for &(counter, byte_arg, integer_arg, _, _) in &frames {
            assert_eq!(byte_arg, u8::from(counter >= 32), "byte arg at {counter}");
            assert_eq!(integer_arg, u32::from(counter >= 62), "int arg at {counter}");
        }
        // The counter wraps at 64: the 64th command of the cycle lands on 0,
        // and both arguments fall back with it.
        assert_eq!(frames[60].0, 61);
        assert_eq!(frames[60].1, 1);
        assert_eq!(frames[60].2, 0);
        assert_eq!(frames[61].0, 62);
        assert_eq!(frames[61].1, 1);
        assert_eq!(frames[61].2, 1);
        assert_eq!(frames[62].0, 63);
        assert_eq!(frames[62].1, 1);
        assert_eq!(frames[62].2, 1);
        assert_eq!(frames[63].0, 0);
        assert_eq!(frames[63].1, 0);
        assert_eq!(frames[63].2, 0);
        assert_eq!(frames[64].0, 1);
        assert_eq!(frames[64].1, 0);
    }

    #[test]
    fn cycle_length_is_configurable_and_never_zero() {
        let settings = Settings {
            enabled: true,
            cycle: 0,
            byte_split: 0,
            integer_split: 0,
            ..Settings::default()
        };
        let mut moonwalk = Moonwalk::new();
        let mut command = BaseCommand::default();
        let mut args = CreateMoveArgs::default();
        assert!(moonwalk.on_create_move(&mut command, &mut args, &settings));
        assert_eq!(moonwalk.counter(), 0);
        assert_eq!(args.a3, 1);
        assert_eq!(args.a2, 1);
    }

    #[test]
    fn buttons_merge_with_existing_state() {
        let settings = Settings {
            enabled: true,
            ..Settings::default()
        };
        let mut moonwalk = Moonwalk::new();
        let mut command = BaseCommand {
            roll: -10.0,
            buttons: command_buttons::IN_FORWARD,
        };
        let mut args = CreateMoveArgs::default();
        moonwalk.on_create_move(&mut command, &mut args, &settings);
        assert_ne!(command.buttons & command_buttons::IN_FORWARD, 0);
        assert_ne!(command.buttons & command_buttons::IN_SPRINT, 0);
        assert_eq!(command.roll, 45.0);
    }
}
