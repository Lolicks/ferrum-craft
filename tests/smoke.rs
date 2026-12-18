use ferrum_core::math::Vec3;
use ferrum_craft::atlas;
use ferrum_craft::font;
use ferrum_craft::game::Game;
use ferrum_craft::world::World;

#[test]
fn font_builds_full_ascii_subset() {
    let f = font::build_font();
    for ch in "AZ09 .-+/:?!".chars() {
        assert!(f.glyphs.contains_key(&ch), "missing glyph {ch:?}");
    }
}

#[test]
fn atlas_and_tiles_are_valid() {
    let tex = atlas::build_atlas();
    assert_eq!(tex.width, 64);
    assert_eq!(tex.height, 64);
    assert_eq!(tex.rgba.len(), 64 * 64 * 4);
    for tile in 0..=atlas::T_BRICK {
        let uv = atlas::tile_uv(tile);
        assert!(uv[0] < uv[2] && uv[1] < uv[3]);
        assert!(uv[0] >= 0.0 && uv[2] <= 1.0 && uv[1] >= 0.0 && uv[3] <= 1.0);
    }
}

#[test]
fn world_generates_and_raycast_targets_surface() {
    let world = World::generate(1337, 3, 3);
    assert!(world.total_triangles() > 1000);
    let (x, z) = (24, 24);
    let h = world.column_height(x, z);
    assert!(h > 0);
    let origin = Vec3::new(x as f32 + 0.5, h as f32 + 6.0, z as f32 + 0.5);
    let hit = world.raycast(origin, Vec3::new(0.0, -1.0, 0.0), 20.0).expect("hit");
    assert_eq!(hit.block, [x, h, z]);
}

#[test]
fn game_starts_paused_with_full_world() {
    let game = Game::new(1337);
    assert!(game.paused);
    assert_eq!(game.hotbar.len(), 9);
    assert!(game.world.total_triangles() > 5000);
    let p = game.player.pos;
    let below = game.world.get(p.x.floor() as i32, (p.y - 0.2).floor() as i32, p.z.floor() as i32);
    assert!(ferrum_craft::world::is_solid(below));
}
