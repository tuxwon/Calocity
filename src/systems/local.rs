use std::sync::{Mutex, OnceLock};

use crate::memory;
use crate::schema;

#[derive(Clone, Copy, Default)]
pub struct Snapshot {
    pub controller: usize,
    pub pawn: usize,
    pub observer_pawn: usize,
    pub observer_controller: usize,
    pub team: i32,
    pub view_team: i32,
    pub is_alive: bool,
    pub is_team_mode: bool,
}

impl Snapshot {
    pub fn view_controller(&self) -> usize {
        if self.is_alive {
            self.controller
        } else {
            self.observer_controller
        }
    }
    pub fn view_pawn(&self) -> usize {
        if self.is_alive {
            self.pawn
        } else {
            self.observer_pawn
        }
    }
    pub fn is_valid(&self) -> bool {
        self.pawn != 0 || self.observer_pawn != 0
    }
    pub fn is_this_other_team(&self, other_team: i32) -> bool {
        !self.is_team_mode || self.view_team != other_team
    }
}

#[derive(Clone, Copy, Default)]
pub struct Flags {
    pub deathmatch: bool,
    pub in_cinematic: bool,
    pub in_time_freeze: bool,
}

struct State {
    snapshot: Snapshot,
    flags: Flags,
}

fn state() -> &'static Mutex<State> {
    static STATE: OnceLock<Mutex<State>> = OnceLock::new();
    STATE.get_or_init(|| {
        Mutex::new(State {
            snapshot: Snapshot::default(),
            flags: Flags::default(),
        })
    })
}

pub fn get() -> Snapshot {
    state().lock().unwrap_or_else(|e| e.into_inner()).snapshot
}

pub fn flags() -> Flags {
    state().lock().unwrap_or_else(|e| e.into_inner()).flags
}

pub fn is_in_cinematic() -> bool {
    flags().in_cinematic
}

pub fn is_in_time_freeze() -> bool {
    flags().in_time_freeze
}

pub fn is_in_deathmatch() -> bool {
    flags().deathmatch
}

pub fn reset() {
    let mut state = state().lock().unwrap_or_else(|e| e.into_inner());
    state.snapshot = Snapshot::default();
    state.flags = Flags::default();
}

fn read_u32(controller: usize, class: &str, field: &str) -> u32 {
    memory::safe_read::<u32>(controller + schema!(class, field)).unwrap_or(0)
}

pub fn update() {
    let local_player_controller = {
        let base = crate::addresses::globals::get().local_player_controller;
        if base == 0 {
            0
        } else {
            memory::safe_read::<usize>(base).unwrap_or(0)
        }
    };
    if local_player_controller == 0 {
        reset();
        return;
    }
    let pawn_handle = read_u32(local_player_controller, "CBasePlayerController", "m_hPawn");
    if pawn_handle == 0 {
        reset();
        return;
    }
    let pawn = super::entities::lookup(pawn_handle);
    if pawn == 0 {
        reset();
        return;
    }
    let mut snapshot = Snapshot {
        controller: local_player_controller,
        pawn,
        ..Snapshot::default()
    };
    snapshot.team = memory::safe_read::<i32>(pawn + schema!("C_BaseEntity", "m_iTeamNum"))
        .unwrap_or(0);
    let health = memory::safe_read::<i32>(pawn + schema!("C_BaseEntity", "m_iHealth")).unwrap_or(0);
    let life_state =
        memory::safe_read::<u8>(pawn + schema!("C_BaseEntity", "m_lifeState")).unwrap_or(1);
    snapshot.is_alive = health > 0 && life_state == 0;
    if snapshot.is_alive {
        snapshot.view_team = snapshot.team;
    } else {
        let observer_handle = read_u32(
            local_player_controller,
            "CCSPlayerController",
            "m_hObserverPawn",
        );
        if observer_handle != 0 {
            if let Some(observer_pawn) = non_zero(super::entities::lookup(observer_handle)) {
                let observer_services = memory::safe_read::<usize>(
                    observer_pawn + schema!("C_BasePlayerPawn", "m_pObserverServices"),
                )
                .unwrap_or(0);
                if observer_services != 0 {
                    let target_handle = memory::safe_read::<u32>(
                        observer_services
                            + schema!("CPlayer_ObserverServices", "m_hObserverTarget"),
                    )
                    .unwrap_or(0);
                    if target_handle != 0 {
                        if let Some(target) = non_zero(super::entities::lookup(target_handle)) {
                            snapshot.observer_pawn = target;
                            snapshot.view_team =
                                memory::safe_read::<i32>(target + schema!("C_BaseEntity", "m_iTeamNum"))
                                    .unwrap_or(0);
                            let controller_handle = memory::safe_read::<u32>(
                                target + schema!("C_BasePlayerPawn", "m_hController"),
                            )
                            .unwrap_or(0);
                            if controller_handle != 0 {
                                if let Some(controller) =
                                    non_zero(super::entities::lookup(controller_handle))
                                {
                                    snapshot.observer_controller = controller;
                                }
                            }
                        }
                    }
                }
            }
        }
        if snapshot.observer_pawn == 0 {
            snapshot.view_team = snapshot.team;
        }
    }

    let game_type = super::cvar_i32("game_type").unwrap_or(0);
    let game_mode = super::cvar_i32("game_mode").unwrap_or(0);
    let is_ffa = (game_type == 1 && game_mode == 2) || (game_type == 2 && game_mode == 0);
    snapshot.is_team_mode = !is_ffa;

    let mut flags = Flags {
        deathmatch: game_type == 1 && game_mode == 2,
        ..Flags::default()
    };
    let game_rules = {
        let base = crate::addresses::globals::get().game_rules;
        if base == 0 {
            0
        } else {
            memory::safe_read::<usize>(base).unwrap_or(0)
        }
    };
    let global_vars = super::global_vars();
    if game_rules != 0 && global_vars != 0 {
        let team_intro = memory::safe_read::<bool>(
            game_rules + schema!("C_CSGameRules", "m_bTeamIntroPeriod"),
        )
        .unwrap_or(false);
        let phase = memory::safe_read::<i32>(game_rules + schema!("C_CSGameRules", "m_gamePhase"))
            .unwrap_or(0);
        flags.in_cinematic = team_intro || phase >= 4;
        let freeze = memory::safe_read::<bool>(
            game_rules + schema!("C_CSGameRules", "m_bFreezePeriod"),
        )
        .unwrap_or(false);
        flags.in_time_freeze = if freeze {
            true
        } else {
            let round_start = memory::safe_read::<f32>(
                game_rules + schema!("C_CSGameRules", "m_fRoundStartTime"),
            )
            .unwrap_or(0.0);
            let current = memory::safe_read::<f32>(global_vars + 0x30).unwrap_or(0.0);
            round_start > current
        };
    }

    let mut state = state().lock().unwrap_or_else(|e| e.into_inner());
    state.snapshot = snapshot;
    state.flags = flags;
}

fn non_zero(value: usize) -> Option<usize> {
    if value == 0 {
        None
    } else {
        Some(value)
    }
}
