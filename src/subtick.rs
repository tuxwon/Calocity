//! Subtick move step editing: reset, filter, sort and reserve steps.
//!
//! These edits all work on the live command, so the engine's own 1/64 timing
//! grid is preserved. Sorting is a stable insertion sort to avoid an allocation
//! per command edit.

use crate::proto::{BaseUsercmd, SubtickMoveStep};

pub const MAXIMUM: i32 = 32;

#[inline]
fn grid(value: f32) -> f32 {
    (value * 64.0).round() / 64.0
}

pub fn remove_analog(base: *mut BaseUsercmd) {
    if base.is_null() {
        return;
    }
    let base = unsafe { &mut *base };
    let steps = &mut base.subtick_moves;
    if steps.rep.is_null() {
        return;
    }
    let mut kept = 0;
    for index in 0..steps.current_size {
        let step = steps.at::<SubtickMoveStep>(index);
        if step.is_null() {
            continue;
        }
        if unsafe { (*step).button } != 0 {
            let from = steps.element(index);
            unsafe {
                let elements = (*steps.rep).elements.as_mut_ptr();
                let to = elements.add(kept as usize);
                let src = elements.add(index as usize);
                *to = *src;
            }
            let _ = from;
            kept += 1;
        } else {
            unsafe { *step = SubtickMoveStep::default() };
        }
    }
    steps.current_size = kept;
}

/// Rebuild movement from the current buttons, keeping shot events.
pub fn reset_movement(base: *mut BaseUsercmd) {
    if base.is_null() {
        return;
    }
    let base = unsafe { &mut *base };
    let steps = &mut base.subtick_moves;
    if steps.rep.is_null() {
        steps.clear();
        return;
    }
    const ATTACKS: u64 = (1 << 0) | (1 << 11);
    let count = steps.current_size;
    let mut kept = 0;
    for index in 0..count {
        let step = steps.at::<SubtickMoveStep>(index);
        if step.is_null() {
            continue;
        }
        let step_ref = unsafe { &*step };
        if step_ref.has_bits.test(0x1) && step_ref.button & ATTACKS != 0 {
            unsafe {
                let elements = (*steps.rep).elements.as_mut_ptr();
                let value = *elements.add(index as usize);
                *elements.add(kept as usize) = value;
            }
            kept += 1;
        } else {
            unsafe { *step = SubtickMoveStep::default() };
        }
    }
    steps.current_size = kept;
}

pub fn sort(base: *mut BaseUsercmd) {
    if base.is_null() {
        return;
    }
    let base = unsafe { &mut *base };
    let steps = &mut base.subtick_moves;
    if steps.rep.is_null() {
        return;
    }
    let count = steps.current_size;
    if count <= 1 {
        return;
    }
    unsafe {
        let elements = (*steps.rep).elements.as_mut_ptr();
        for index in 1..count as usize {
            let value = *elements.add(index);
            let when = (*crate::proto::impl_ptr::<SubtickMoveStep>(value)).when;
            let mut position = index;
            while position > 0 {
                let previous = *elements.add(position - 1);
                if (*crate::proto::impl_ptr::<SubtickMoveStep>(previous)).when <= when {
                    break;
                }
                *elements.add(position) = previous;
                position -= 1;
            }
            *elements.add(position) = value;
        }
    }
}

/// Makes room for `count` more steps. Analog-only neighbours away from the
/// landing boundary are merged first, as Reverie does.
pub fn reserve(base: *mut BaseUsercmd, count: i32, when: f32) -> bool {
    if base.is_null() || !(0..=32).contains(&count) {
        return false;
    }
    let base = unsafe { &mut *base };
    let steps = &mut base.subtick_moves;
    if steps.current_size + count <= MAXIMUM {
        return true;
    }
    if steps.rep.is_null() {
        return false;
    }
    let mut before = 0.0f32;
    let mut after = 1.0f32;
    for index in 0..steps.current_size {
        let step = steps.at::<SubtickMoveStep>(index);
        if step.is_null() {
            continue;
        }
        let fraction = grid(unsafe { (*step).when });
        if fraction < when {
            before = before.max(fraction);
        } else {
            after = after.min(fraction);
        }
    }
    let can_merge = |steps: &crate::proto::RepeatedPtrField, index: i32| -> bool {
        let current = steps.at::<SubtickMoveStep>(index);
        let next = steps.at::<SubtickMoveStep>(index + 1);
        if current.is_null() || next.is_null() {
            return false;
        }
        unsafe {
            if (*current).button != 0 || (*next).button != 0 {
                return false;
            }
            let fraction = grid((*current).when);
            fraction > 0.0 && (fraction < before || fraction > after)
        }
    };
    let mut available = MAXIMUM - steps.current_size;
    for index in 1..steps.current_size - 1 {
        if can_merge(steps, index) {
            available += 1;
        }
    }
    if available < count {
        return false;
    }
    while steps.current_size + count > MAXIMUM {
        let mut index = -1i32;
        for candidate in 1..steps.current_size - 1 {
            if !can_merge(steps, candidate) {
                continue;
            }
            let step = steps.at::<SubtickMoveStep>(candidate);
            let candidate_when = grid(unsafe { (*step).when });
            if index < 0 || candidate_when > after {
                index = candidate;
            }
        }
        if index < 0 {
            return false;
        }
        let step = steps.at::<SubtickMoveStep>(index);
        let next = steps.at::<SubtickMoveStep>(index + 1);
        unsafe {
            (*next).set_analog_forward_delta((*next).analog_forward_delta + (*step).analog_forward_delta);
            (*next).set_analog_left_delta((*next).analog_left_delta + (*step).analog_left_delta);
            (*next).set_pitch_delta((*next).pitch_delta + (*step).pitch_delta);
            (*next).set_yaw_delta((*next).yaw_delta + (*step).yaw_delta);
            let elements = (*steps.rep).elements.as_mut_ptr();
            let reusable = *elements.add(index as usize);
            for position in index as usize..(steps.current_size - 1) as usize {
                *elements.add(position) = *elements.add(position + 1);
            }
            steps.current_size -= 1;
            *elements.add(steps.current_size as usize) = reusable;
        }
    }
    true
}
