//! Procedural 16x16 block texture atlas (no external assets needed).

use ferrum_render::Texture;

use crate::world::{BRICK, COBBLE, DIRT, GRASS, LEAVES, LOG, PLANKS, SAND, STONE};

pub const TILE: u32 = 16;
pub const COLS: u32 = 4;
pub const SIZE: u32 = TILE * COLS;

pub const T_GRASS_TOP: u32 = 0;
pub const T_GRASS_SIDE: u32 = 1;
pub const T_DIRT: u32 = 2;
pub const T_STONE: u32 = 3;
pub const T_SAND: u32 = 4;
pub const T_LOG_SIDE: u32 = 5;
pub const T_LOG_TOP: u32 = 6;
pub const T_LEAVES: u32 = 7;
pub const T_PLANKS: u32 = 8;
pub const T_COBBLE: u32 = 9;
pub const T_BRICK: u32 = 10;

fn hash_u32(x: u32, y: u32, salt: u32) -> u32 {
    let mut h = x
        .wrapping_mul(0x27d4_eb2d)
        ^ y.wrapping_mul(0x1656_67b1)
        ^ salt.wrapping_mul(0x9e37_79b9);
    h ^= h >> 15;
    h = h.wrapping_mul(0x85eb_ca6b);
    h ^= h >> 13;
    h = h.wrapping_mul(0xc2b2_ae35);
    h ^ (h >> 16)
}

fn vary(n: u32, base: [i32; 3], amp: i32) -> [u8; 3] {
    let d = (n % (amp * 2 + 1) as u32) as i32 - amp;
    [
        (base[0] + d).clamp(0, 255) as u8,
        (base[1] + d).clamp(0, 255) as u8,
        (base[2] + d).clamp(0, 255) as u8,
    ]
}

fn tile_rgb(tile: u32, x: u32, y: u32) -> [u8; 3] {
    let n = hash_u32(x, y, tile + 11);
    match tile {
        T_GRASS_TOP => {
            if n > 243 {
                [68, 128, 38]
            } else {
                vary(n, [92, 158, 52], 14)
            }
        }
        T_GRASS_SIDE => {
            let edge = 3 + hash_u32(x, 0, 7) % 3;
            if y < edge {
                vary(n, [92, 158, 52], 12)
            } else {
                vary(n, [134, 96, 67], 16)
            }
        }
        T_DIRT => {
            if n > 232 {
                [104, 72, 48]
            } else {
                vary(n, [134, 96, 67], 16)
            }
        }
        T_STONE => {
            if hash_u32(x / 2, y / 2, 3) > 238 {
                [96, 96, 102]
            } else {
                vary(n, [128, 128, 128], 12)
            }
        }
        T_SAND => vary(n, [219, 207, 163], 10),
        T_LOG_SIDE => {
            let streak = (hash_u32(x, 0, 21) % 25) as i32 - 12;
            let mut c = [104 + streak, 78 + streak, 48 + streak];
            if y % 5 == 0 && hash_u32(x, y, 4) > 150 {
                c = [72, 52, 32];
            }
            [
                c[0].clamp(0, 255) as u8,
                c[1].clamp(0, 255) as u8,
                c[2].clamp(0, 255) as u8,
            ]
        }
        T_LOG_TOP => {
            let dx = x as i32 - 7;
            let dy = y as i32 - 7;
            let r2 = dx * dx + dy * dy;
            if r2 > 44 {
                [96, 70, 42]
            } else {
                let ring = (((r2 as f32).sqrt() as i32) / 2) % 2;
                if ring == 0 {
                    [176, 143, 92]
                } else {
                    [140, 110, 70]
                }
            }
        }
        T_LEAVES => {
            if hash_u32(x / 2, y / 2, 9) > 212 || n > 240 {
                [36, 86, 28]
            } else {
                vary(n, [56, 120, 40], 16)
            }
        }
        T_PLANKS => {
            if y % 4 == 3 {
                [120, 90, 55]
            } else if (x + (y / 4) * 3) % 8 == 0 {
                [136, 102, 62]
            } else {
                vary(n, [180, 140, 88], 10)
            }
        }
        T_COBBLE => {
            let mortar = hash_u32(x / 3, y / 3, 17) > 198;
            if mortar {
                vary(n, [82, 82, 88], 8)
            } else {
                vary(n, [126, 126, 126], 16)
            }
        }
        T_BRICK => {
            let row = y / 4;
            let off = if row % 2 == 0 { 0 } else { 4 };
            let mortar = (y % 4 == 3) || ((x + off) % 8 == 0);
            if mortar {
                vary(n, [190, 185, 175], 6)
            } else {
                vary(n, [160, 72, 58], 12)
            }
        }
        _ => [255, 0, 255],
    }
}

/// Build the complete atlas texture.
pub fn build_atlas() -> Texture {
    let mut rgba = vec![0u8; (SIZE * SIZE * 4) as usize];
    for tile in 0..=T_BRICK {
        let col = tile % COLS;
        let row = tile / COLS;
        for y in 0..TILE {
            for x in 0..TILE {
                let c = tile_rgb(tile, x, y);
                let px = col * TILE + x;
                let py = row * TILE + y;
                let i = ((py * SIZE + px) * 4) as usize;
                rgba[i] = c[0];
                rgba[i + 1] = c[1];
                rgba[i + 2] = c[2];
                rgba[i + 3] = 255;
            }
        }
    }
    Texture::new(SIZE, SIZE, rgba)
}

/// UV rectangle of a tile with a half-texel inset so nearest sampling never
/// bleeds into the neighbouring tile.
pub fn tile_uv(tile: u32) -> [f32; 4] {
    let col = tile % COLS;
    let row = tile / COLS;
    let x0 = (col * TILE) as f32 + 0.5;
    let y0 = (row * TILE) as f32 + 0.5;
    let x1 = (col * TILE + TILE) as f32 - 0.5;
    let y1 = (row * TILE + TILE) as f32 - 0.5;
    let s = SIZE as f32;
    [x0 / s, y0 / s, x1 / s, y1 / s]
}

/// Which atlas tile a block shows on a face: 0 = top, 1 = side, 2 = bottom.
pub fn block_tile(id: u8, category: u8) -> u32 {
    match id {
        GRASS => match category {
            0 => T_GRASS_TOP,
            2 => T_DIRT,
            _ => T_GRASS_SIDE,
        },
        DIRT => T_DIRT,
        STONE => T_STONE,
        SAND => T_SAND,
        LOG => match category {
            0 | 2 => T_LOG_TOP,
            _ => T_LOG_SIDE,
        },
        LEAVES => T_LEAVES,
        PLANKS => T_PLANKS,
        COBBLE => T_COBBLE,
        BRICK => T_BRICK,
        _ => T_STONE,
    }
}
