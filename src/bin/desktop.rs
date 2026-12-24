//! Headless simulation smoke runner for MW3rust v2.0.4.

use mw3rust::app::Game;
use mw3rust::input::FrameInput;
use mw3rust::math::Vec2;

fn main() {
    let mut game = Game::new();
    game.start_campaign_from_zone(1);
    println!(
        "MW3rust v2.0.0 OPERATION BROKEN IRON started | zone={} state={:?} doors={} breach_panels={} enemies={}",
        game.mission.current_zone,
        game.mission.state,
        game.map.alive_doors(),
        game.map.alive_breach_panels(),
        game.alive_in_zone(1)
    );

    let inp = FrameInput {
        move_axis: Vec2::new(0.0, 0.9),
        fire: true,
        ads: true,
        ..Default::default()
    };
    for _ in 0..120 {
        game.step(1.0 / 60.0, &inp);
    }
    println!(
        "Simulated 2.0s | pos=({:.2}, {:.2}, {:.2}) hp={:.0} ammo={}/{} fired={}",
        game.player_pos.x,
        game.player_pos.y,
        game.player_pos.z,
        game.hp,
        game.loadout.current().mag,
        game.loadout.current().reserve,
        game.mission.stats.shots_fired
    );
}
