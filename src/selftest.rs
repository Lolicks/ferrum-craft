//! Built-in smoke test of gameplay logic (no window needed):
//! `ferrum-craft.exe --selftest`.

use ferrum_core::math::Vec3;
use ferrum_input::{InputMap, InputState, KeyCode};

use crate::game::Game;
use crate::player;
use crate::world::{self, AIR, GRASS, STONE};

pub fn run_selftest() {
    let mut game = Game::new(1337);

    // 1. Terrain and chunk meshes.
    let tris = game.world.total_triangles();
    assert!(tris > 5000, "terrain should produce many triangles, got {tris}");
    let solid_blocks: usize = game
        .world
        .chunks
        .iter()
        .map(|c| c.blocks.iter().filter(|&&b| b != AIR).count())
        .sum();
    assert!(solid_blocks > 5000, "world should contain solid blocks");

    // 2. Spawn is on solid ground.
    let p = game.player.pos;
    let bx = p.x.floor() as i32;
    let by = (p.y - 0.1).floor() as i32;
    let bz = p.z.floor() as i32;
    assert!(
        world::is_solid(game.world.get(bx, by, bz)),
        "spawn must stand on solid ground"
    );

    // 3. Looking straight down hits the block under the feet.
    let origin = game.player.eye();
    let hit = game
        .world
        .raycast(origin, Vec3::new(0.0, -1.0, 0.0), 8.0)
        .expect("downward raycast");
    assert_eq!(hit.block, [bx, by, bz]);
    assert_eq!(hit.normal, [0, 1, 0]);

    // 4. Gravity and landing.
    let idle = InputState::new(InputMap::new());
    game.player.pos.y += 4.0;
    game.player.vel = Vec3::ZERO;
    let mut landed = false;
    for _ in 0..600 {
        game.player.update(&game.world, &idle, 1.0 / 60.0);
        if game.player.on_ground {
            landed = true;
            break;
        }
    }
    assert!(landed, "player must land on the ground");
    let landed_y = game.player.pos.y;
    let expected_y = by as f32 + 1.0;
    assert!(
        (landed_y - expected_y).abs() < 0.02,
        "unexpected landing height {landed_y} (expected {expected_y})"
    );

    // 5. Jumping lifts the player.
    let mut jump = InputState::new(InputMap::new());
    jump.on_key_event(KeyCode::Space, true);
    game.player.update(&game.world, &jump, 1.0 / 60.0);
    assert!(
        game.player.pos.y > landed_y + 0.01,
        "jump should lift the player"
    );

    // 6. Wall collision: walking right into a wall must not pass through it.
    game.player.pos = Vec3::new(bx as f32 + 0.5, expected_y + 0.001, bz as f32 + 0.5);
    game.player.vel = Vec3::ZERO;
    game.player.yaw = 0.0;
    game.player.pitch = 0.0;
    game.player.flying = false;
    game.player.on_ground = true;
    for dy in 0..2 {
        for dz in -1..=1 {
            game.world.set_block(bx + 1, by + 1 + dy, bz + dz, STONE);
        }
    }
    let mut strafe = InputState::new(InputMap::new());
    strafe.on_key_event(KeyCode::KeyD, true);
    for _ in 0..90 {
        game.player.update(&game.world, &strafe, 1.0 / 60.0);
    }
    assert!(
        game.player.pos.x + player::HALF_WIDTH < bx as f32 + 1.0 + 0.01,
        "player passed through a wall (x = {})",
        game.player.pos.x
    );
    assert!(
        game.player.pos.x > bx as f32 + 0.55,
        "player should walk toward the wall (x = {})",
        game.player.pos.x
    );

    // 7. Break and place through the world API.
    let top = game.world.column_height(bx, bz);
    assert!(game.world.set_block(bx, top, bz, AIR));
    assert_eq!(game.world.get(bx, top, bz), AIR);
    assert!(game.world.set_block(bx, top, bz, GRASS));
    assert_eq!(game.world.get(bx, top, bz), GRASS);

    // 8. An isolated cube adds exactly 12 triangles (6 visible faces).
    let y = 56;
    assert_eq!(game.world.get(6, y, 6), AIR);
    let before = game.world.total_triangles();
    assert!(game.world.set_block(6, y, 6, STONE));
    assert_eq!(
        game.world.total_triangles(),
        before + 12,
        "isolated cube must add 12 triangles"
    );

    // 9. Font and atlas sanity.
    assert!(game.font.glyphs.contains_key(&'A'));
    assert!(game.font.glyphs.contains_key(&'9'));
    assert_eq!(game.atlas.width, 64);
    assert_eq!(game.atlas.height, 64);

    println!(
        "selftest: chunks={} triangles={} solid_blocks={} spawn=({:.1}, {:.1}, {:.1}) landed_y={:.3}",
        game.world.chunks.len(),
        tris,
        solid_blocks,
        p.x,
        p.y,
        p.z,
        landed_y
    );
}
