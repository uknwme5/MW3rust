//! P0 Independent Multi-Touch Input System (tracked strictly by Android `pointerId`).
//!
//! Guarantees:
//! - Never assumes `pointerIndex` is a stable finger identity.
//! - Zero global touch lock: every finger owns its own independent role.
//! - CRITICAL FIRE + AIM: touching FIRE starts firing AND dragging that same
//!   finger rotates the camera horizontally & vertically while continuing to fire.
//! - Releasing one finger NEVER cancels any other finger's action.
//! - Supports ACTION_DOWN, ACTION_POINTER_DOWN, ACTION_MOVE, ACTION_POINTER_UP,
//!   ACTION_UP, ACTION_CANCEL, plus full cleanup on pause/suspend/transitions.

use std::collections::BTreeMap;

use crate::config::{AdsMode, HudConfig, HudElementId, PeekMode};
use crate::math::{clamp, Vec2};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerRole {
    Joystick,
    FireAndAim,
    Look,
    Ads,
    LeanLeft,
    LeanRight,
    Sprint,
    Button(HudElementId),
    Interact,
    None,
}

#[derive(Clone, Copy, Debug)]
pub struct PointerState {
    pub id: i32,
    pub role: PointerRole,
    pub start: Vec2,
    pub pos: Vec2,
    pub last: Vec2,
}

#[derive(Clone, Copy, Debug)]
pub struct HudRects {
    pub w: f32,
    pub h: f32,
    pub unit: f32,
    pub joy_center: Vec2,
    pub joy_radius: f32,
    pub btn: [ButtonCircle; HudElementId::COUNT],
    pub btn_interact: ButtonCircle,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ButtonCircle {
    pub cx: f32,
    pub cy: f32,
    pub r: f32,
    pub opacity: f32,
    pub visible: bool,
}

impl ButtonCircle {
    #[inline]
    pub fn contains(&self, x: f32, y: f32) -> bool {
        if !self.visible {
            return false;
        }
        let dx = x - self.cx;
        let dy = y - self.cy;
        dx * dx + dy * dy <= (self.r * 1.12) * (self.r * 1.12)
    }

    #[inline]
    pub fn contains_exact(&self, x: f32, y: f32) -> bool {
        let dx = x - self.cx;
        let dy = y - self.cy;
        dx * dx + dy * dy <= (self.r * 1.2) * (self.r * 1.2)
    }
}

impl HudRects {
    pub fn compute(w: f32, h: f32, cfg: &HudConfig) -> Self {
        let u = (w.min(h) / 10.0).clamp(40.0, 96.0);
        let mut btn = [ButtonCircle::default(); HudElementId::COUNT];
        for id in HudElementId::ALL {
            let e = cfg.get(id);
            let base_r = match id {
                HudElementId::Joystick => u * 1.40,
                HudElementId::Fire => u * 0.86,
                HudElementId::Ads => u * 0.58,
                HudElementId::Jump | HudElementId::Reload | HudElementId::Crouch => u * 0.50,
                HudElementId::Pause => u * 0.44,
                _ => u * 0.46,
            };
            btn[id.index()] = ButtonCircle {
                cx: e.nx * w,
                cy: e.ny * h,
                r: base_r * e.scale,
                opacity: e.opacity,
                visible: e.visible,
            };
        }
        let jc = btn[HudElementId::Joystick.index()];
        let btn_interact = ButtonCircle {
            cx: w * 0.50,
            cy: h * 0.66,
            r: u * 0.68,
            opacity: 0.94,
            visible: true,
        };
        Self {
            w,
            h,
            unit: u,
            joy_center: Vec2::new(jc.cx, jc.cy),
            joy_radius: jc.r,
            btn,
            btn_interact,
        }
    }

    pub fn get(&self, id: HudElementId) -> ButtonCircle {
        self.btn[id.index()]
    }
}

/// Unified frame input snapshot consumed by `Game::step`.
#[derive(Clone, Copy, Debug, Default)]
pub struct FrameInput {
    pub move_axis: Vec2,
    pub look_delta: Vec2,
    pub fire: bool,
    pub ads: bool,
    pub sprint: bool,
    pub jump_pressed: bool,
    pub crouch_toggle: bool,
    pub slide_pressed: bool,
    pub lean_dir: f32, // -1 left, 0 center, +1 right
    pub reload_pressed: bool,
    pub switch_pressed: bool,
    pub frag_pressed: bool,
    pub tactical_pressed: bool,
    pub uav_pressed: bool,
    pub interact_pressed: bool,
    pub pause_pressed: bool,
}

#[derive(Default)]
pub struct MultiTouchInput {
    /// Active pointers keyed strictly by Android `pointerId`.
    pointers: BTreeMap<i32, PointerState>,
    joy_axis: Vec2,
    look_delta: Vec2,
    ads_latched: bool,
    lean_latched: i8, // -1, 0, +1
    sprint_latched: bool,
    // One-shot queued triggers
    jump_q: bool,
    crouch_q: bool,
    slide_q: bool,
    reload_q: bool,
    switch_q: bool,
    frag_q: bool,
    tactical_q: bool,
    uav_q: bool,
    interact_q: bool,
    pause_q: bool,
    // Optional keyboard fallback
    pub k_w: bool,
    pub k_a: bool,
    pub k_s: bool,
    pub k_d: bool,
    pub k_sprint: bool,
}

impl MultiTouchInput {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn active_pointer_count(&self) -> usize {
        self.pointers.len()
    }

    pub fn is_firing(&self) -> bool {
        self.pointers
            .values()
            .any(|p| p.role == PointerRole::FireAndAim)
    }

    pub fn is_joystick_active(&self) -> bool {
        self.pointers
            .values()
            .any(|p| p.role == PointerRole::Joystick)
    }

    pub fn joy_axis(&self) -> Vec2 {
        self.joy_axis
    }

    pub fn pointer_role(&self, id: i32) -> Option<PointerRole> {
        self.pointers.get(&id).map(|p| p.role)
    }

    /// Clear all active fingers (on pause, suspend, ACTION_CANCEL, or mission transitions).
    pub fn cancel_all(&mut self) {
        self.pointers.clear();
        self.joy_axis = Vec2::new(0.0, 0.0);
        self.look_delta = Vec2::new(0.0, 0.0);
        self.ads_latched = false;
        self.lean_latched = 0;
        self.sprint_latched = false;
    }

    /// Handle ACTION_DOWN / ACTION_POINTER_DOWN for a single `pointerId`.
    pub fn pointer_down(
        &mut self,
        id: i32,
        x: f32,
        y: f32,
        rects: &HudRects,
        ads_mode: AdsMode,
        peek_enabled: bool,
        peek_mode: PeekMode,
        interact_visible: bool,
    ) {
        let pos = Vec2::new(x, y);
        let role = self.hit_test_role(
            pos,
            rects,
            ads_mode,
            peek_enabled,
            peek_mode,
            interact_visible,
        );
        self.pointers.insert(
            id,
            PointerState {
                id,
                role,
                start: pos,
                pos,
                last: pos,
            },
        );
        if role == PointerRole::Joystick {
            self.update_joystick(pos, rects);
        }
    }

    fn hit_test_role(
        &mut self,
        pos: Vec2,
        r: &HudRects,
        ads_mode: AdsMode,
        peek_enabled: bool,
        peek_mode: PeekMode,
        interact_visible: bool,
    ) -> PointerRole {
        let (x, y) = (pos.x, pos.y);

        // Contextual breach / intel prompt gets priority when visible
        if interact_visible && r.btn_interact.contains(x, y) {
            self.interact_q = true;
            return PointerRole::Interact;
        }
        if r.get(HudElementId::Pause).contains(x, y) {
            self.pause_q = true;
            return PointerRole::Button(HudElementId::Pause);
        }
        // FIRE always supports simultaneous drag-to-aim on the same finger!
        if r.get(HudElementId::Fire).contains(x, y) {
            return PointerRole::FireAndAim;
        }
        if r.get(HudElementId::Ads).contains(x, y) {
            if ads_mode == AdsMode::Tap {
                self.ads_latched = !self.ads_latched;
            }
            return PointerRole::Ads;
        }
        if r.get(HudElementId::Reload).contains(x, y) {
            self.reload_q = true;
            return PointerRole::Button(HudElementId::Reload);
        }
        if r.get(HudElementId::Jump).contains(x, y) {
            self.jump_q = true;
            return PointerRole::Button(HudElementId::Jump);
        }
        if r.get(HudElementId::Crouch).contains(x, y) {
            self.crouch_q = true;
            return PointerRole::Button(HudElementId::Crouch);
        }
        if r.get(HudElementId::Slide).contains(x, y) {
            self.slide_q = true;
            return PointerRole::Button(HudElementId::Slide);
        }
        if peek_enabled && r.get(HudElementId::LeanLeft).contains(x, y) {
            if peek_mode == PeekMode::Tap {
                self.lean_latched = if self.lean_latched == -1 { 0 } else { -1 };
            }
            return PointerRole::LeanLeft;
        }
        if peek_enabled && r.get(HudElementId::LeanRight).contains(x, y) {
            if peek_mode == PeekMode::Tap {
                self.lean_latched = if self.lean_latched == 1 { 0 } else { 1 };
            }
            return PointerRole::LeanRight;
        }
        if r.get(HudElementId::Frag).contains(x, y) {
            self.frag_q = true;
            return PointerRole::Button(HudElementId::Frag);
        }
        if r.get(HudElementId::Tactical).contains(x, y) {
            self.tactical_q = true;
            return PointerRole::Button(HudElementId::Tactical);
        }
        if r.get(HudElementId::Switch).contains(x, y) {
            self.switch_q = true;
            return PointerRole::Button(HudElementId::Switch);
        }
        if r.get(HudElementId::Sprint).contains(x, y) {
            self.sprint_latched = !self.sprint_latched;
            return PointerRole::Sprint;
        }
        if r.get(HudElementId::Killstreak).contains(x, y) {
            self.uav_q = true;
            return PointerRole::Button(HudElementId::Killstreak);
        }

        // Virtual joystick grab region: bottom-left area (when no finger already holds joystick)
        let joy_taken = self
            .pointers
            .values()
            .any(|p| p.role == PointerRole::Joystick);
        if !joy_taken && x < r.w * 0.44 && y > r.h * 0.30 {
            return PointerRole::Joystick;
        }

        // Any other open touch controls camera look independently (allow multiple? track primary look delta)
        PointerRole::Look
    }

    /// Handle ACTION_MOVE for one `pointerId` with configurable sensitivity multiplier.
    pub fn pointer_move(&mut self, id: i32, x: f32, y: f32, rects: &HudRects, sens_mult: f32) {
        let Some(p) = self.pointers.get_mut(&id) else {
            return;
        };
        let pos = Vec2::new(x, y);
        let dx = pos.x - p.last.x;
        let dy = pos.y - p.last.y;
        p.last = pos;
        p.pos = pos;
        let role = p.role;

        match role {
            PointerRole::Joystick => {
                self.update_joystick(pos, rects);
            }
            // P0 CRITICAL: FireAndAim drags the camera while firing stays active!
            PointerRole::FireAndAim | PointerRole::Look | PointerRole::Ads => {
                let base_sens =
                    0.0046 * (480.0 / rects.w.min(rects.h).max(320.0)).clamp(0.45, 1.35);
                let s = base_sens * sens_mult;
                self.look_delta.x -= dx * s;
                self.look_delta.y -= dy * s * 0.85;
            }
            _ => {}
        }
    }

    /// Handle ACTION_UP / ACTION_POINTER_UP for a specific `pointerId`.
    /// Leaves every other active finger untouched.
    pub fn pointer_up(&mut self, id: i32) {
        if let Some(removed) = self.pointers.remove(&id) {
            if removed.role == PointerRole::Joystick {
                self.joy_axis = Vec2::new(0.0, 0.0);
            }
        }
    }

    fn update_joystick(&mut self, pos: Vec2, r: &HudRects) {
        let dx = (pos.x - r.joy_center.x) / r.joy_radius.max(1.0);
        let dy = (r.joy_center.y - pos.y) / r.joy_radius.max(1.0);
        let v = Vec2::new(dx, dy);
        let m = v.len();
        self.joy_axis = if m > 1.0 {
            Vec2::new(v.x / m, v.y / m)
        } else if m < 0.08 {
            Vec2::new(0.0, 0.0)
        } else {
            v
        };
    }

    pub fn inject_gyro_delta(&mut self, dyaw: f32, dpitch: f32) {
        self.look_delta.x += dyaw;
        self.look_delta.y += dpitch;
    }

    pub fn drain_frame(
        &mut self,
        ads_mode: AdsMode,
        peek_enabled: bool,
        peek_mode: PeekMode,
        auto_ads_on_peek: bool,
    ) -> FrameInput {
        let mut mv = self.joy_axis;
        if self.k_w {
            mv.y += 1.0;
        }
        if self.k_s {
            mv.y -= 1.0;
        }
        if self.k_d {
            mv.x += 1.0;
        }
        if self.k_a {
            mv.x -= 1.0;
        }
        mv.x = clamp(mv.x, -1.0, 1.0);
        mv.y = clamp(mv.y, -1.0, 1.0);

        let fire = self.is_firing();
        let ads_held = self.pointers.values().any(|p| p.role == PointerRole::Ads);
        let lean_l_held = self
            .pointers
            .values()
            .any(|p| p.role == PointerRole::LeanLeft);
        let lean_r_held = self
            .pointers
            .values()
            .any(|p| p.role == PointerRole::LeanRight);

        let lean_dir = if !peek_enabled {
            0.0
        } else if peek_mode == PeekMode::Hold {
            if lean_l_held {
                -1.0
            } else if lean_r_held {
                1.0
            } else {
                0.0
            }
        } else {
            self.lean_latched as f32
        };

        let mut ads = match ads_mode {
            AdsMode::Hold => ads_held,
            AdsMode::Tap => self.ads_latched || ads_held,
        };
        if peek_enabled && auto_ads_on_peek && lean_dir.abs() > 0.5 {
            ads = true;
        }

        let sprint = self.sprint_latched || self.k_sprint;
        // Disable sprint latch if player stops pushing forward
        if mv.y < 0.2 && self.sprint_latched && !self.k_sprint {
            self.sprint_latched = false;
        }

        let out = FrameInput {
            move_axis: mv,
            look_delta: self.look_delta,
            fire,
            ads,
            sprint: sprint && mv.y > 0.35 && !ads && !fire,
            jump_pressed: std::mem::take(&mut self.jump_q),
            crouch_toggle: std::mem::take(&mut self.crouch_q),
            slide_pressed: std::mem::take(&mut self.slide_q),
            lean_dir,
            reload_pressed: std::mem::take(&mut self.reload_q),
            switch_pressed: std::mem::take(&mut self.switch_q),
            frag_pressed: std::mem::take(&mut self.frag_q),
            tactical_pressed: std::mem::take(&mut self.tactical_q),
            uav_pressed: std::mem::take(&mut self.uav_q),
            interact_pressed: std::mem::take(&mut self.interact_q),
            pause_pressed: std::mem::take(&mut self.pause_q),
        };
        self.look_delta = Vec2::new(0.0, 0.0);
        out
    }

    pub fn queue_jump(&mut self) {
        self.jump_q = true;
    }
    pub fn queue_crouch(&mut self) {
        self.crouch_q = true;
    }
    pub fn queue_reload(&mut self) {
        self.reload_q = true;
    }
    pub fn queue_switch(&mut self) {
        self.switch_q = true;
    }
    pub fn queue_frag(&mut self) {
        self.frag_q = true;
    }
    pub fn queue_tactical(&mut self) {
        self.tactical_q = true;
    }
    pub fn queue_interact(&mut self) {
        self.interact_q = true;
    }
}
