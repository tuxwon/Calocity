//! Subtick air-strafe math on the engine's 1/64 fraction grid.

use std::f32::consts::PI;

#[derive(Clone, Copy, Default)]
pub struct Parameters {
    pub move_speed: f32,
    pub air_accelerate: f32,
    pub air_max_wishspeed: f32,
    pub gravity: f32,
    pub stamina_recovery: f32,
    pub quantize: bool,
}

#[derive(Clone, Copy)]
pub struct State {
    pub velocity_x: f32,
    pub velocity_y: f32,
    pub velocity_z: f32,
    pub friction: f32,
    pub stamina: f32,
    pub forward: f32,
    pub left: f32,
    pub yaw_delta: f32,
    pub side_switch: bool,
}

impl Default for State {
    fn default() -> Self {
        Self {
            velocity_x: 0.0,
            velocity_y: 0.0,
            velocity_z: 0.0,
            friction: 1.0,
            stamina: 0.0,
            forward: 0.0,
            left: 0.0,
            yaw_delta: 0.0,
            side_switch: false,
        }
    }
}

#[derive(Clone, Copy, Default)]
pub struct Sample {
    pub when: f32,
    pub forward: f32,
    pub left: f32,
    pub forward_delta: f32,
    pub left_delta: f32,
    pub yaw_delta: f32,
}

#[derive(Clone, Copy, Default)]
pub struct Directions {
    pub target_x: f32,
    pub target_y: f32,
    pub command_x: f32,
    pub command_y: f32,
    pub target_yaw: f32,
    pub command_yaw: f32,
}

pub const MINIMUM_SAMPLES: i32 = 8;

#[inline]
fn nearby(value: f32) -> f32 {
    // The engine's grid is a multiple of 1/64; round half away from zero.
    value.round()
}

pub fn available_steps(existing: i32, reserve_shot: bool) -> i32 {
    (32 - existing.clamp(0, 32) - i32::from(reserve_shot)).clamp(0, 32)
}

pub fn sample_count(existing: i32, reserve_shot: bool, start: f32) -> i32 {
    if !start.is_finite() || start < 0.0 || start >= 1.0 {
        return 0;
    }
    let remaining = 64 - nearby(start * 64.0) as i32;
    MINIMUM_SAMPLES
        .min(available_steps(existing, reserve_shot))
        .min(remaining)
}

pub fn sample_fraction(start: f32, index: i32, count: i32) -> f32 {
    if index == 0 {
        return start;
    }
    let first = nearby(start * 64.0) as i32;
    (first + (64 - first) * index / count) as f32 / 64.0
}

pub fn make_directions(target_yaw: f32, command_yaw: f32) -> Directions {
    let radians = PI / 180.0;
    Directions {
        target_x: (target_yaw * radians).cos(),
        target_y: (target_yaw * radians).sin(),
        command_x: (command_yaw * radians).cos(),
        command_y: (command_yaw * radians).sin(),
        target_yaw,
        command_yaw,
    }
}

/// Reverie's `CMovement::AirStrafer` step.
pub fn advance(
    current: &mut State,
    config: &Parameters,
    direction: &Directions,
    when: f32,
    next_when: f32,
) -> Sample {
    const DEGREES: f32 = 180.0 / PI;
    let dt = (nearby(next_when * 64.0) - nearby(when * 64.0)) / 4096.0;
    let stamina_scale = (1.0 - current.stamina / 100.0).clamp(0.0, 1.0);
    let wish_speed = config.move_speed * stamina_scale * stamina_scale;
    let capped_speed = wish_speed.min(config.air_max_wishspeed);
    let acceleration = config.air_accelerate * wish_speed * current.friction * dt;
    let speed = (current.velocity_x * current.velocity_x
        + current.velocity_y * current.velocity_y)
        .sqrt();
    let mut wish_x = direction.target_x;
    let mut wish_y = direction.target_y;
    if speed > 0.1 {
        let cosine = (capped_speed - acceleration) / speed;
        if cosine < 1.0 {
            let cross = current.velocity_x * direction.target_y - current.velocity_y * direction.target_x;
            let dot = current.velocity_x * direction.target_x + current.velocity_y * direction.target_y;
            let aligned = dot > 0.0 && cross.abs() < speed * 0.001_745_328_4;
            let mut positive = if aligned { current.side_switch } else { cross > 0.0 };
            if dot < 0.0 && cross.abs() < speed * 0.000_001 {
                let velocity_yaw = current.velocity_y.atan2(current.velocity_x) * DEGREES;
                positive = (direction.target_yaw - velocity_yaw).rem_euclid(360.0) > 0.0;
            }
            let c = cosine.clamp(0.0, 1.0);
            let s = (1.0 - c * c).max(0.0).sqrt() * if positive { 1.0 } else { -1.0 };
            wish_x = (current.velocity_x * c - current.velocity_y * s) / speed;
            wish_y = (current.velocity_y * c + current.velocity_x * s) / speed;
        }
    }
    let add_speed = capped_speed - current.velocity_x * wish_x - current.velocity_y * wish_y;
    if add_speed > 0.0 {
        let gain = acceleration.min(add_speed);
        current.velocity_x += wish_x * gain;
        current.velocity_y += wish_y * gain;
    }
    let yaw_delta = if config.quantize {
        (wish_y.atan2(wish_x) * DEGREES - direction.command_yaw.rem_euclid(360.0))
            .rem_euclid(360.0)
    } else {
        0.0
    };
    let mut forward = if config.quantize {
        1.0
    } else {
        (direction.command_x * wish_x + direction.command_y * wish_y).clamp(-1.0, 1.0)
    };
    let mut left = if config.quantize {
        0.0
    } else {
        (direction.command_x * wish_y - direction.command_y * wish_x).clamp(-1.0, 1.0)
    };
    if forward.abs() < 0.001 {
        forward = 0.0;
    }
    if left.abs() < 0.001 {
        left = 0.0;
    }
    let result = Sample {
        when,
        forward,
        left,
        forward_delta: forward - current.forward,
        left_delta: left - current.left,
        yaw_delta: yaw_delta - current.yaw_delta,
    };
    current.forward = forward;
    current.left = left;
    current.yaw_delta = yaw_delta;
    current.velocity_z -= config.gravity * dt;
    current.friction = if current.velocity_z > 0.0 && current.velocity_z <= 140.0 {
        0.25
    } else {
        1.0
    };
    current.stamina = (current.stamina - config.stamina_recovery * dt).max(0.0);
    current.side_switch = !current.side_switch;
    result
}
