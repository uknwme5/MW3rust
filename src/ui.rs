//! Unified tactical menu & HUD editor layout definitions shared by renderer and input.
//! Every visible button maps to a real action — zero dead buttons.

use crate::app::{Game, Rect, Screen, SettingsTab};
use crate::audio::SoundEvent;
use crate::ballistics::WeaponKind;
use crate::config::HudElementId;
use crate::input::HudRects;
use crate::math::clamp;

pub struct MenuRects {
    pub w: f32,
    pub h: f32,
    pub u: f32,
    // Main menu (2x4 tactical grid / column)
    pub main_campaign: Rect,
    pub main_continue: Rect,
    pub main_select: Rect,
    pub main_loadout: Rect,
    pub main_settings: Rect,
    pub main_hud: Rect,
    pub main_credits: Rect,
    pub main_exit: Rect,
    // Pause menu
    pub pause_resume: Rect,
    pub pause_settings: Rect,
    pub pause_hud: Rect,
    pub pause_checkpoint: Rect,
    pub pause_restart: Rect,
    pub pause_menu: Rect,
    // Back / common
    pub back_btn: Rect,
    // Mission select (4 zones)
    pub zone_cards: [Rect; 4],
    // Loadout (4 weapons)
    pub weapon_cards: [Rect; 4],
    // Complete / GameOver
    pub end_primary: Rect,
    pub end_secondary: Rect,
    pub end_menu: Rect,
    // Settings tabs + rows
    pub settings_tabs: [Rect; 4],
    pub settings_rows: [Rect; 6],
    pub settings_hud_btn: Rect,
    // HUD Editor toolbar
    pub ed_save: Rect,
    pub ed_load: Rect,
    pub ed_reset: Rect,
    pub ed_done: Rect,
    pub ed_vis: Rect,
    pub ed_scale_bar: Rect,
    pub ed_opacity_bar: Rect,
}

impl MenuRects {
    pub fn compute(w: f32, h: f32) -> Self {
        let u = (w.min(h) / 10.0).clamp(40.0, 92.0);
        let gap = u * 0.22;

        // Main menu: sleek left-aligned MW2019-style stacked panel + right column
        let col_w = (w * 0.27).clamp(210.0, 340.0);
        let bh = u * 0.78;
        let lx = w * 0.14;
        let rx = lx + col_w + gap * 1.4;
        let y0 = h * 0.34;
        let main_campaign = Rect::new(lx, y0, col_w, bh * 1.08);
        let main_continue = Rect::new(lx, y0 + bh * 1.08 + gap, col_w, bh);
        let main_select = Rect::new(lx, y0 + bh * 2.08 + gap * 2.0, col_w, bh);
        let main_loadout = Rect::new(lx, y0 + bh * 3.08 + gap * 3.0, col_w, bh);

        let main_settings = Rect::new(rx, y0, col_w, bh * 1.08);
        let main_hud = Rect::new(rx, y0 + bh * 1.08 + gap, col_w, bh);
        let main_credits = Rect::new(rx, y0 + bh * 2.08 + gap * 2.0, col_w, bh);
        let main_exit = Rect::new(rx, y0 + bh * 3.08 + gap * 3.0, col_w, bh);

        // Pause menu
        let pw = (w * 0.32).clamp(220.0, 360.0);
        let px = w * 0.5 - pw * 0.5;
        let pbh = u * 0.72;
        let py0 = h * 0.26;
        let pause_resume = Rect::new(px, py0, pw, pbh);
        let pause_settings = Rect::new(px, py0 + (pbh + gap * 0.7) * 1.0, pw, pbh);
        let pause_hud = Rect::new(px, py0 + (pbh + gap * 0.7) * 2.0, pw, pbh);
        let pause_checkpoint = Rect::new(px, py0 + (pbh + gap * 0.7) * 3.0, pw, pbh);
        let pause_restart = Rect::new(px, py0 + (pbh + gap * 0.7) * 4.0, pw, pbh);
        let pause_menu = Rect::new(px, py0 + (pbh + gap * 0.7) * 5.0, pw, pbh);

        let back_btn = Rect::new(w * 0.05, h * 0.85, (w * 0.18).clamp(140.0, 220.0), u * 0.78);

        // 4-card grid for Mission Select & Loadout
        let cw = (w * 0.20).clamp(150.0, 270.0);
        let ch = (h * 0.38).clamp(180.0, 320.0);
        let total_w = cw * 4.0 + gap * 3.0;
        let sx = (w - total_w) * 0.5;
        let sy = h * 0.30;
        let zone_cards = std::array::from_fn(|i| Rect::new(sx + i as f32 * (cw + gap), sy, cw, ch));
        let weapon_cards = std::array::from_fn(|i| Rect::new(sx + i as f32 * (cw + gap), sy, cw, ch));

        // End screens
        let end_primary = Rect::new(px, h * 0.62, pw, u * 0.82);
        let end_secondary = Rect::new(px, h * 0.62 + u * 0.96, pw, u * 0.74);
        let end_menu = Rect::new(px, h * 0.62 + u * 1.84, pw, u * 0.74);

        // Settings tabs & rows
        let tab_w = (w * 0.15).clamp(110.0, 190.0);
        let tab_tot = tab_w * 4.0 + gap * 3.0;
        let tx0 = (w - tab_tot) * 0.5;
        let ty = h * 0.15;
        let settings_tabs = std::array::from_fn(|i| Rect::new(tx0 + i as f32 * (tab_w + gap), ty, tab_w, u * 0.68));
        let rw = (w * 0.64).clamp(360.0, 760.0);
        let rx0 = (w - rw) * 0.5;
        let rh = u * 0.66;
        let rgap = u * 0.16;
        let ry0 = h * 0.27;
        let settings_rows = std::array::from_fn(|i| Rect::new(rx0, ry0 + i as f32 * (rh + rgap), rw, rh));
        let settings_hud_btn = Rect::new(w * 0.72, h * 0.85, (w * 0.23).clamp(180.0, 290.0), u * 0.78);

        // HUD Editor top bar
        let eb_w = (w * 0.13).clamp(90.0, 150.0);
        let eb_h = u * 0.62;
        let eb_y = u * 0.18;
        let ed_save = Rect::new(w * 0.04, eb_y, eb_w, eb_h);
        let ed_load = Rect::new(ed_save.x + eb_w + 10.0, eb_y, eb_w, eb_h);
        let ed_reset = Rect::new(ed_load.x + eb_w + 10.0, eb_y, eb_w, eb_h);
        let ed_vis = Rect::new(ed_reset.x + eb_w + 10.0, eb_y, eb_w, eb_h);
        let ed_done = Rect::new(w - eb_w - w * 0.04, eb_y, eb_w, eb_h);
        let bar_w = (w * 0.24).clamp(160.0, 320.0);
        let ed_scale_bar = Rect::new(w * 0.20, eb_y + eb_h + 10.0, bar_w, eb_h * 0.72);
        let ed_opacity_bar = Rect::new(w * 0.56, eb_y + eb_h + 10.0, bar_w, eb_h * 0.72);

        Self {
            w,
            h,
            u,
            main_campaign,
            main_continue,
            main_select,
            main_loadout,
            main_settings,
            main_hud,
            main_credits,
            main_exit,
            pause_resume,
            pause_settings,
            pause_hud,
            pause_checkpoint,
            pause_restart,
            pause_menu,
            back_btn,
            zone_cards,
            weapon_cards,
            end_primary,
            end_secondary,
            end_menu,
            settings_tabs,
            settings_rows,
            settings_hud_btn,
            ed_save,
            ed_load,
            ed_reset,
            ed_done,
            ed_vis,
            ed_scale_bar,
            ed_opacity_bar,
        }
    }
}

/// Process a tap inside any non-gameplay menu screen. Returns `true` if handled.
pub fn handle_menu_tap(game: &mut Game, x: f32, y: f32, w: f32, h: f32) -> bool {
    let m = MenuRects::compute(w, h);
    match game.screen {
        Screen::Start => {
            if m.main_campaign.contains(x, y) {
                game.push_sound(SoundEvent::UiClick);
                game.start_campaign_from_zone(1);
                return true;
            } else if m.main_continue.contains(x, y) {
                game.push_sound(SoundEvent::UiClick);
                game.continue_mission();
                return true;
            } else if m.main_select.contains(x, y) {
                game.push_sound(SoundEvent::UiClick);
                game.screen = Screen::MissionSelect;
                return true;
            } else if m.main_loadout.contains(x, y) {
                game.push_sound(SoundEvent::UiClick);
                game.screen = Screen::Loadout;
                return true;
            } else if m.main_settings.contains(x, y) {
                game.open_settings();
                return true;
            } else if m.main_hud.contains(x, y) {
                game.open_hud_editor();
                return true;
            } else if m.main_credits.contains(x, y) {
                game.push_sound(SoundEvent::UiClick);
                game.screen = Screen::Credits;
                return true;
            } else if m.main_exit.contains(x, y) {
                game.exit_requested = true;
                return true;
            }
        }
        Screen::MissionSelect => {
            if m.back_btn.contains(x, y) {
                game.push_sound(SoundEvent::UiClick);
                game.screen = Screen::Start;
                return true;
            }
            for i in 0..4 {
                if m.zone_cards[i].contains(x, y) {
                    game.push_sound(SoundEvent::UiClick);
                    game.start_campaign_from_zone((i + 1) as u8);
                    return true;
                }
            }
        }
        Screen::Loadout => {
            if m.back_btn.contains(x, y) {
                game.save_campaign();
                game.push_sound(SoundEvent::UiClick);
                game.screen = Screen::Start;
                return true;
            }
            for (i, wk) in WeaponKind::ALL.iter().enumerate() {
                if m.weapon_cards[i].contains(x, y) {
                    game.save.selected_weapon = *wk;
                    game.loadout.select(*wk);
                    game.save_campaign();
                    game.push_sound(SoundEvent::WeaponSwitch);
                    return true;
                }
            }
        }
        Screen::Credits => {
            if m.back_btn.contains(x, y) {
                game.push_sound(SoundEvent::UiClick);
                game.screen = Screen::Start;
                return true;
            }
        }
        Screen::Paused => {
            if m.pause_resume.contains(x, y) {
                game.push_sound(SoundEvent::UiClick);
                game.screen = Screen::Playing;
                return true;
            } else if m.pause_settings.contains(x, y) {
                game.open_settings();
                return true;
            } else if m.pause_hud.contains(x, y) {
                game.open_hud_editor();
                return true;
            } else if m.pause_checkpoint.contains(x, y) {
                game.push_sound(SoundEvent::UiClick);
                game.restart_from_checkpoint();
                return true;
            } else if m.pause_restart.contains(x, y) {
                game.push_sound(SoundEvent::UiClick);
                game.start_campaign_from_zone(1);
                return true;
            } else if m.pause_menu.contains(x, y) {
                game.push_sound(SoundEvent::UiClick);
                game.screen = Screen::Start;
                return true;
            }
        }
        Screen::MissionComplete => {
            if m.end_primary.contains(x, y) {
                game.push_sound(SoundEvent::UiClick);
                game.start_campaign_from_zone(1);
                return true;
            } else if m.end_secondary.contains(x, y) {
                game.push_sound(SoundEvent::UiClick);
                game.screen = Screen::MissionSelect;
                return true;
            } else if m.end_menu.contains(x, y) {
                game.push_sound(SoundEvent::UiClick);
                game.screen = Screen::Start;
                return true;
            }
        }
        Screen::GameOver => {
            if m.end_primary.contains(x, y) {
                game.push_sound(SoundEvent::UiClick);
                game.restart_from_checkpoint();
                return true;
            } else if m.end_secondary.contains(x, y) {
                game.push_sound(SoundEvent::UiClick);
                game.start_campaign_from_zone(1);
                return true;
            } else if m.end_menu.contains(x, y) {
                game.push_sound(SoundEvent::UiClick);
                game.screen = Screen::Start;
                return true;
            }
        }
        Screen::Settings => {
            if m.back_btn.contains(x, y) {
                game.close_subscreen();
                return true;
            }
            if m.settings_hud_btn.contains(x, y) {
                game.open_hud_editor();
                return true;
            }
            for (i, tab) in SettingsTab::ALL.iter().enumerate() {
                if m.settings_tabs[i].contains(x, y) {
                    game.settings_tab = *tab;
                    game.push_sound(SoundEvent::UiClick);
                    return true;
                }
            }
            return handle_settings_row(game, &m, x, y);
        }
        Screen::HudEditor => {
            if m.ed_done.contains(x, y) {
                game.save_hud();
                game.close_subscreen();
                return true;
            } else if m.ed_save.contains(x, y) {
                game.save_hud();
                game.push_sound(SoundEvent::ObjectiveUpdate);
                return true;
            } else if m.ed_load.contains(x, y) {
                game.load_hud();
                game.push_sound(SoundEvent::UiClick);
                return true;
            } else if m.ed_reset.contains(x, y) {
                game.hud_cfg.reset_default();
                game.push_sound(SoundEvent::UiClick);
                return true;
            } else if m.ed_vis.contains(x, y) {
                let id = game.hud_editor_selected;
                if id.can_hide() {
                    let e = game.hud_cfg.get_mut(id);
                    e.visible = !e.visible;
                    game.push_sound(SoundEvent::UiClick);
                }
                return true;
            } else if m.ed_scale_bar.contains(x, y) {
                let t = clamp((x - m.ed_scale_bar.x) / m.ed_scale_bar.w, 0.0, 1.0);
                game.hud_cfg.get_mut(game.hud_editor_selected).scale = 0.60 + t * 1.25;
                return true;
            } else if m.ed_opacity_bar.contains(x, y) {
                let t = clamp((x - m.ed_opacity_bar.x) / m.ed_opacity_bar.w, 0.0, 1.0);
                game.hud_cfg.get_mut(game.hud_editor_selected).opacity = 0.25 + t * 0.75;
                return true;
            }
            // Select nearest HUD element for dragging
            let rects = HudRects::compute(w, h, &game.hud_cfg);
            for id in HudElementId::ALL {
                if rects.get(id).contains_exact(x, y) {
                    game.hud_editor_selected = id;
                    game.push_sound(SoundEvent::UiClick);
                    return true;
                }
            }
        }
        Screen::Playing => {}
    }
    false
}

/// Handle drag movement inside Settings sliders or HUD Editor repositioning.
pub fn handle_menu_drag(game: &mut Game, x: f32, y: f32, w: f32, h: f32) {
    let m = MenuRects::compute(w, h);
    match game.screen {
        Screen::Settings => {
            let _ = handle_settings_row(game, &m, x, y);
        }
        Screen::HudEditor => {
            if m.ed_scale_bar.contains(x, y) {
                let t = clamp((x - m.ed_scale_bar.x) / m.ed_scale_bar.w, 0.0, 1.0);
                game.hud_cfg.get_mut(game.hud_editor_selected).scale = 0.60 + t * 1.25;
                return;
            }
            if m.ed_opacity_bar.contains(x, y) {
                let t = clamp((x - m.ed_opacity_bar.x) / m.ed_opacity_bar.w, 0.0, 1.0);
                game.hud_cfg.get_mut(game.hud_editor_selected).opacity = 0.25 + t * 0.75;
                return;
            }
            // Don't drag buttons under the top toolbar
            if y < m.ed_scale_bar.y + m.ed_scale_bar.h + 14.0 {
                return;
            }
            let e = game.hud_cfg.get_mut(game.hud_editor_selected);
            e.nx = clamp(x / w.max(1.0), 0.05, 0.95);
            e.ny = clamp(y / h.max(1.0), 0.14, 0.94);
        }
        _ => {}
    }
}

fn slider_val(r: Rect, x: f32) -> f32 {
    let sx = r.x + r.w * 0.42;
    let sw = r.w * 0.54;
    clamp((x - sx) / sw.max(1.0), 0.0, 1.0)
}

fn handle_settings_row(game: &mut Game, m: &MenuRects, x: f32, y: f32) -> bool {
    match game.settings_tab {
        SettingsTab::Video => {
            if m.settings_rows[0].contains(x, y) {
                game.settings.fps_limit = game.settings.fps_limit.next();
                game.settings_dirty = true;
                game.push_sound(SoundEvent::UiClick);
                return true;
            } else if m.settings_rows[1].contains(x, y) {
                game.settings.graphics = game.settings.graphics.next();
                game.settings_dirty = true;
                game.push_sound(SoundEvent::UiClick);
                return true;
            }
        }
        SettingsTab::Audio => {
            for i in 0..5 {
                if m.settings_rows[i].contains(x, y) {
                    let v = slider_val(m.settings_rows[i], x);
                    match i {
                        0 => game.settings.audio.master = v,
                        1 => game.settings.audio.sfx = v,
                        2 => game.settings.audio.hitmarker = v,
                        3 => game.settings.audio.environment = v,
                        _ => game.settings.audio.radio = v,
                    }
                    game.settings_dirty = true;
                    return true;
                }
            }
        }
        SettingsTab::Sensitivity => {
            for i in 0..6 {
                if m.settings_rows[i].contains(x, y) {
                    let v = slider_val(m.settings_rows[i], x);
                    let s = 0.2 + v * 2.0;
                    match i {
                        0 => game.settings.sensitivity.free_look = s,
                        1 => game.settings.sensitivity.hip_fire = s,
                        2 => game.settings.sensitivity.ads = s,
                        3 => game.settings.sensitivity.red_dot = s,
                        4 => game.settings.sensitivity.iron_sight = s,
                        _ => game.settings.sensitivity.tactical_scope = s,
                    }
                    game.settings_dirty = true;
                    return true;
                }
            }
        }
        SettingsTab::Controls => {
            if m.settings_rows[0].contains(x, y) {
                game.settings.ads_mode = game.settings.ads_mode.toggle();
                game.settings_dirty = true;
                game.push_sound(SoundEvent::UiClick);
                return true;
            } else if m.settings_rows[1].contains(x, y) {
                game.settings.peek_enabled = !game.settings.peek_enabled;
                game.settings_dirty = true;
                game.push_sound(SoundEvent::UiClick);
                return true;
            } else if m.settings_rows[2].contains(x, y) {
                game.settings.peek_mode = game.settings.peek_mode.toggle();
                game.settings_dirty = true;
                game.push_sound(SoundEvent::UiClick);
                return true;
            } else if m.settings_rows[3].contains(x, y) {
                game.settings.auto_ads_on_peek = !game.settings.auto_ads_on_peek;
                game.settings_dirty = true;
                game.push_sound(SoundEvent::UiClick);
                return true;
            } else if m.settings_rows[4].contains(x, y) {
                if game.gyro_available {
                    game.settings.gyroscope_enabled = !game.settings.gyroscope_enabled;
                } else {
                    game.settings.gyroscope_enabled = false;
                }
                game.settings_dirty = true;
                game.push_sound(SoundEvent::UiClick);
                return true;
            }
        }
    }
    false
}
