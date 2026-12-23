//! Headless simulation smoke runner for MW3rust (desktop check without EGL).
//!
//! Run `cargo test --lib` to execute full ballistics, penetration, and wall
//! destruction tests.

use mw3rust::app::{Game, InputState};
use mw3rust::math::Vec2;

fn main() {
    let mut game = Game::new();
    game.start_new_match();
    println!(
        "MW3rust v1.0.0 simulation started | doors={} breach_panels={} wave={} hostiles={}",
        game.map.alive_doors(),
        game.map.alive_breach_panels(),
        game.wave,
        game.alive_bots_count()
    );

    let inp = InputState {
        move_axis: Vec2::new(0.0, 0.8),
        fire: true,
        ads: true,
        ..Default::default()
    };
    for _ in 0..120 {
        game.step(1.0 / 60.0, &inp);
    }
    println!(
        "Simulated 2.0s | pos=({:.2}, {:.2}, {:.2}) hp={:.0} ammo={}/{} score={}",
        game.player_pos.x,
        game.player_pos.y,
        game.player_pos.z,
        game.hp,
        game.loadout.current().mag,
        game.loadout.current().reserve,
        game.score
    );
}
