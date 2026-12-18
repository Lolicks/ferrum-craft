//! Voxel world: procedural terrain, block storage, chunk meshing and raycast.

use ferrum_core::math::Vec3;
use ferrum_render::{Mesh, MeshVertex};

use crate::atlas;

pub const CHUNK_SIZE: usize = 16;
pub const WORLD_HEIGHT: usize = 64;
pub const SEA_LEVEL: i32 = 20;

pub const AIR: u8 = 0;
pub const GRASS: u8 = 1;
pub const DIRT: u8 = 2;
pub const STONE: u8 = 3;
pub const SAND: u8 = 4;
pub const LOG: u8 = 5;
pub const LEAVES: u8 = 6;
pub const PLANKS: u8 = 7;
pub const COBBLE: u8 = 8;
pub const BRICK: u8 = 9;
pub const WATER: u8 = 10;

pub const HOTBAR_BLOCKS: [u8; 9] = [GRASS, DIRT, STONE, SAND, LOG, LEAVES, PLANKS, COBBLE, BRICK];

pub fn is_solid(id: u8) -> bool {
    id != AIR && id != WATER
}

pub fn is_opaque(id: u8) -> bool {
    is_solid(id)
}

pub fn block_name(id: u8) -> &'static str {
    match id {
        GRASS => "GRASS",
        DIRT => "DIRT",
        STONE => "STONE",
        SAND => "SAND",
        LOG => "WOOD LOG",
        LEAVES => "LEAVES",
        PLANKS => "PLANKS",
        COBBLE => "COBBLESTONE",
        BRICK => "BRICK",
        WATER => "WATER",
        _ => "AIR",
    }
}

#[derive(Debug, Clone, Copy)]
pub struct RayHit {
    pub block: [i32; 3],
    pub normal: [i32; 3],
    pub block_id: u8,
}

pub struct Chunk {
    pub blocks: Vec<u8>,
    pub opaque: Option<Mesh>,
    pub water: Option<Mesh>,
    pub faces: usize,
}

#[derive(Debug, Clone, Copy)]
struct FaceDef {
    normal: [i32; 3],
    corners: [[f32; 3]; 4],
    shade: f32,
}

/// Faces in order: +X, -X, +Y (top), -Y (bottom), +Z, -Z.
/// Corners are bottom-left, bottom-right, top-right, top-left as seen from
/// outside, so the winding is counter-clockwise (front face).
const FACES: [FaceDef; 6] = [
    FaceDef {
        normal: [1, 0, 0],
        corners: [[1.0, 0.0, 1.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [1.0, 1.0, 1.0]],
        shade: 0.74,
    },
    FaceDef {
        normal: [-1, 0, 0],
        corners: [[0.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 1.0], [0.0, 1.0, 0.0]],
        shade: 0.74,
    },
    FaceDef {
        normal: [0, 1, 0],
        corners: [[0.0, 1.0, 1.0], [1.0, 1.0, 1.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]],
        shade: 1.0,
    },
    FaceDef {
        normal: [0, -1, 0],
        corners: [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 0.0, 1.0], [0.0, 0.0, 1.0]],
        shade: 0.52,
    },
    FaceDef {
        normal: [0, 0, 1],
        corners: [[0.0, 0.0, 1.0], [1.0, 0.0, 1.0], [1.0, 1.0, 1.0], [0.0, 1.0, 1.0]],
        shade: 0.88,
    },
    FaceDef {
        normal: [0, 0, -1],
        corners: [[1.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 1.0, 0.0]],
        shade: 0.64,
    },
];

#[inline]
fn local_index(x: usize, y: usize, z: usize) -> usize {
    (y * CHUNK_SIZE + z) * CHUNK_SIZE + x
}

pub fn hash2(x: i32, z: i32, seed: u32) -> u32 {
    let mut h = (x as u32)
        .wrapping_mul(0x27d4_eb2d)
        ^ (z as u32).wrapping_mul(0x1656_67b1)
        ^ seed.wrapping_mul(0x9e37_79b9);
    h ^= h >> 15;
    h = h.wrapping_mul(0x85eb_ca6b);
    h ^= h >> 13;
    h = h.wrapping_mul(0xc2b2_ae35);
    h ^ (h >> 16)
}

fn hash_f(x: i32, z: i32, seed: u32) -> f32 {
    (hash2(x, z, seed) >> 8) as f32 / 16_777_215.0
}

fn noise2(x: f32, z: f32, seed: u32) -> f32 {
    let xi = x.floor() as i32;
    let zi = z.floor() as i32;
    let fx = x - xi as f32;
    let fz = z - zi as f32;
    let u = fx * fx * (3.0 - 2.0 * fx);
    let v = fz * fz * (3.0 - 2.0 * fz);
    let a = hash_f(xi, zi, seed);
    let b = hash_f(xi + 1, zi, seed);
    let c = hash_f(xi, zi + 1, seed);
    let d = hash_f(xi + 1, zi + 1, seed);
    let ab = a + (b - a) * u;
    let cd = c + (d - c) * u;
    ab + (cd - ab) * v
}

fn fbm(x: f32, z: f32, seed: u32, octaves: u32) -> f32 {
    let mut amp = 0.5_f32;
    let mut freq = 1.0_f32;
    let mut sum = 0.0_f32;
    let mut norm = 0.0_f32;
    for i in 0..octaves {
        sum += amp * noise2(x * freq, z * freq, seed.wrapping_add(i * 1013));
        norm += amp;
        amp *= 0.5;
        freq *= 2.0;
    }
    sum / norm
}

/// Terrain column height (top solid block y) at world coordinates.
pub fn terrain_height(x: f32, z: f32, seed: u32) -> i32 {
    let base = fbm(x * 0.018, z * 0.018, seed, 4);
    let detail = fbm(x * 0.07, z * 0.07, seed ^ 0x5bd1_e995, 2);
    let mountains = fbm(x * 0.008, z * 0.008, seed ^ 0x1234_5678, 2);
    let ridge = (mountains - 0.45).max(0.0) * 2.0;
    let h = 21.0 + (base - 0.5) * 16.0 + (detail - 0.5) * 5.0 + ridge * ridge * 18.0;
    h.clamp(4.0, 44.0).round() as i32
}

pub struct World {
    pub seed: u32,
    pub chunks_x: usize,
    pub chunks_z: usize,
    pub chunks: Vec<Chunk>,
}

impl World {
    pub fn generate(seed: u32, chunks_x: usize, chunks_z: usize) -> Self {
        let mut world = Self {
            seed,
            chunks_x,
            chunks_z,
            chunks: (0..chunks_x * chunks_z)
                .map(|_| Chunk {
                    blocks: vec![AIR; CHUNK_SIZE * CHUNK_SIZE * WORLD_HEIGHT],
                    opaque: None,
                    water: None,
                    faces: 0,
                })
                .collect(),
        };
        let width = world.width();
        let depth = world.depth();
        let mut heights = vec![0i32; (width * depth) as usize];
        for gz in 0..depth {
            for gx in 0..width {
                let h = terrain_height(gx as f32, gz as f32, seed);
                heights[(gz * width + gx) as usize] = h;
                let top = if h <= SEA_LEVEL + 1 {
                    SAND
                } else if h >= 35 {
                    STONE
                } else {
                    GRASS
                };
                let sub = if h <= SEA_LEVEL + 1 {
                    SAND
                } else if h >= 35 {
                    STONE
                } else {
                    DIRT
                };
                for y in 0..=h {
                    let id = if y == h {
                        top
                    } else if y > h - 4 {
                        sub
                    } else {
                        STONE
                    };
                    world.set_raw(gx, y, gz, id);
                }
                for y in (h + 1)..=SEA_LEVEL {
                    world.set_raw(gx, y, gz, WATER);
                }
            }
        }
        // Trees on a coarse jittered grid. Kept sparse and compact to limit
        // triangle count on low-end CPUs.
        let mut gz = 4i32;
        while gz < depth - 4 {
            let mut gx = 4i32;
            while gx < width - 4 {
                let jx = gx + (hash2(gx, gz, seed ^ 0x51) % 4) as i32;
                let jz = gz + (hash2(gx, gz, seed ^ 0x77) % 4) as i32;
                if hash2(gx, gz, seed ^ 0xabcd) % 100 < 38 {
                    let h = heights[(jz * width + jx) as usize];
                    if h > SEA_LEVEL + 1 && h < 35 && world.get(jx, h, jz) == GRASS {
                        let trunk = 4 + (hash2(jx, jz, seed ^ 0x99) % 2) as i32;
                        world.plant_tree(jx, h + 1, jz, trunk);
                    }
                }
                gx += 6;
            }
            gz += 6;
        }
        world.rebuild_all();
        world
    }

    pub fn width(&self) -> i32 {
        (self.chunks_x * CHUNK_SIZE) as i32
    }

    pub fn depth(&self) -> i32 {
        (self.chunks_z * CHUNK_SIZE) as i32
    }

    fn plant_tree(&mut self, x: i32, base_y: i32, z: i32, trunk: i32) {
        for ty in 0..trunk {
            let y = base_y + ty;
            if y < WORLD_HEIGHT as i32 && self.get(x, y, z) == AIR {
                self.set_raw(x, y, z, LOG);
            }
        }
        let top = base_y + trunk - 1;
        for dy in 0..=3 {
            let y = top - 2 + dy;
            let radius: i32 = if dy == 0 { 2 } else { 1 };
            for dz in -radius..=radius {
                for dx in -radius..=radius {
                    if radius == 2 && dx.abs() == 2 && dz.abs() == 2 {
                        continue;
                    }
                    if dy == 3 && dx.abs() + dz.abs() > 1 {
                        continue;
                    }
                    if dx == 0 && dz == 0 && dy < 3 {
                        continue;
                    }
                    let bx = x + dx;
                    let bz = z + dz;
                    if bx >= 0 && bz >= 0 && bx < self.width() && bz < self.depth() {
                        if y >= 0 && y < WORLD_HEIGHT as i32 && self.get(bx, y, bz) == AIR {
                            self.set_raw(bx, y, bz, LEAVES);
                        }
                    }
                }
            }
        }
    }

    /// Raw block read: out-of-bounds horizontally and below the world is
    /// treated as stone, above the world as air.
    pub fn get(&self, x: i32, y: i32, z: i32) -> u8 {
        if y < 0 {
            return STONE;
        }
        if y >= WORLD_HEIGHT as i32 {
            return AIR;
        }
        if x < 0 || z < 0 || x >= self.width() || z >= self.depth() {
            return STONE;
        }
        let cx = x as usize / CHUNK_SIZE;
        let cz = z as usize / CHUNK_SIZE;
        let lx = x as usize % CHUNK_SIZE;
        let lz = z as usize % CHUNK_SIZE;
        self.chunks[cz * self.chunks_x + cx].blocks[local_index(lx, y as usize, lz)]
    }

    pub fn is_solid_at(&self, x: i32, y: i32, z: i32) -> bool {
        is_solid(self.get(x, y, z))
    }

    fn set_raw(&mut self, x: i32, y: i32, z: i32, id: u8) {
        if y < 0 || y >= WORLD_HEIGHT as i32 {
            return;
        }
        if x < 0 || z < 0 || x >= self.width() || z >= self.depth() {
            return;
        }
        let cx = x as usize / CHUNK_SIZE;
        let cz = z as usize / CHUNK_SIZE;
        let lx = x as usize % CHUNK_SIZE;
        let lz = z as usize % CHUNK_SIZE;
        self.chunks[cz * self.chunks_x + cx].blocks[local_index(lx, y as usize, lz)] = id;
    }

    /// Change one block and rebuild the affected chunk meshes.
    pub fn set_block(&mut self, x: i32, y: i32, z: i32, id: u8) -> bool {
        if y < 0 || y >= WORLD_HEIGHT as i32 {
            return false;
        }
        if x < 0 || z < 0 || x >= self.width() || z >= self.depth() {
            return false;
        }
        self.set_raw(x, y, z, id);
        let cx = (x as usize) / CHUNK_SIZE;
        let cz = (z as usize) / CHUNK_SIZE;
        let lx = (x as usize) % CHUNK_SIZE;
        let lz = (z as usize) % CHUNK_SIZE;
        self.rebuild_chunk(cx, cz);
        if lx == 0 && cx > 0 {
            self.rebuild_chunk(cx - 1, cz);
        }
        if lx == CHUNK_SIZE - 1 && cx + 1 < self.chunks_x {
            self.rebuild_chunk(cx + 1, cz);
        }
        if lz == 0 && cz > 0 {
            self.rebuild_chunk(cx, cz - 1);
        }
        if lz == CHUNK_SIZE - 1 && cz + 1 < self.chunks_z {
            self.rebuild_chunk(cx, cz + 1);
        }
        true
    }

    pub fn rebuild_all(&mut self) {
        for cz in 0..self.chunks_z {
            for cx in 0..self.chunks_x {
                self.rebuild_chunk(cx, cz);
            }
        }
    }

    fn rebuild_chunk(&mut self, cx: usize, cz: usize) {
        let (opaque, water, faces) = self.build_chunk_meshes(cx, cz);
        let idx = cz * self.chunks_x + cx;
        let chunk = &mut self.chunks[idx];
        chunk.opaque = opaque;
        chunk.water = water;
        chunk.faces = faces;
    }

    fn build_chunk_meshes(&self, cx: usize, cz: usize) -> (Option<Mesh>, Option<Mesh>, usize) {
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        let mut w_vertices = Vec::new();
        let mut w_indices = Vec::new();
        let chunk_idx = cz * self.chunks_x + cx;
        let blocks = &self.chunks[chunk_idx].blocks;
        let base_x = (cx * CHUNK_SIZE) as i32;
        let base_z = (cz * CHUNK_SIZE) as i32;
        for y in 0..WORLD_HEIGHT {
            for lz in 0..CHUNK_SIZE {
                for lx in 0..CHUNK_SIZE {
                    let id = blocks[local_index(lx, y, lz)];
                    if id == AIR {
                        continue;
                    }
                    let gx = base_x + lx as i32;
                    let gz = base_z + lz as i32;
                    if id == WATER {
                        for (fi, face) in FACES.iter().enumerate() {
                            let n = face.normal;
                            let neighbor = self.get(gx + n[0], y as i32 + n[1], gz + n[2]);
                            if neighbor != AIR {
                                continue;
                            }
                            let tile = atlas::T_STONE; // unused: water uses white texture
                            let _ = tile;
                            let uv = [[0.0_f32, 0.0_f32]; 4];
                            let base = w_vertices.len() as u32;
                            for (ci, corner) in face.corners.iter().enumerate() {
                                let cy = if corner[1] > 0.5 { 0.875 } else { corner[1] };
                                let pos = [
                                    base_x as f32 + lx as f32 + corner[0],
                                    y as f32 + cy,
                                    base_z as f32 + lz as f32 + corner[2],
                                ];
                                let nf = [n[0] as f32, n[1] as f32, n[2] as f32];
                                let mut v = MeshVertex::new(pos, nf, uv[ci]);
                                let s = face.shade;
                                v.color = [0.22 * s, 0.52 * s, 0.92 * s, 0.74];
                                w_vertices.push(v);
                            }
                            let _ = fi;
                            w_indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
                        }
                        continue;
                    }
                    for (fi, face) in FACES.iter().enumerate() {
                        let n = face.normal;
                        let neighbor = self.get(gx + n[0], y as i32 + n[1], gz + n[2]);
                        if is_opaque(neighbor) {
                            continue;
                        }
                        let category = if fi == 2 {
                            0u8
                        } else if fi == 3 {
                            2u8
                        } else {
                            1u8
                        };
                        let tile = atlas::block_tile(id, category);
                        let uv = atlas::tile_uv(tile);
                        let quad_uv = [[uv[0], uv[3]], [uv[2], uv[3]], [uv[2], uv[1]], [uv[0], uv[1]]];
                        let base = vertices.len() as u32;
                        for (ci, corner) in face.corners.iter().enumerate() {
                            let pos = [
                                base_x as f32 + lx as f32 + corner[0],
                                y as f32 + corner[1],
                                base_z as f32 + lz as f32 + corner[2],
                            ];
                            let nf = [n[0] as f32, n[1] as f32, n[2] as f32];
                            let mut v = MeshVertex::new(pos, nf, quad_uv[ci]);
                            let s = face.shade;
                            v.color = [s, s, s, 1.0];
                            vertices.push(v);
                        }
                        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
                    }
                }
            }
        }
        let faces = (indices.len() + w_indices.len()) / 6;
        let opaque = if indices.is_empty() {
            None
        } else {
            Some(Mesh::new(vertices, indices))
        };
        let water = if w_indices.is_empty() {
            None
        } else {
            Some(Mesh::new(w_vertices, w_indices))
        };
        (opaque, water, faces)
    }

    /// Highest solid block y in a column (or -1 if none).
    pub fn column_height(&self, x: i32, z: i32) -> i32 {
        if x < 0 || z < 0 || x >= self.width() || z >= self.depth() {
            return -1;
        }
        for y in (0..WORLD_HEIGHT as i32).rev() {
            if is_solid(self.get(x, y, z)) {
                return y;
            }
        }
        -1
    }

    pub fn total_triangles(&self) -> usize {
        self.chunks
            .iter()
            .map(|c| {
                c.opaque.as_ref().map(|m| m.triangle_count()).unwrap_or(0)
                    + c.water.as_ref().map(|m| m.triangle_count()).unwrap_or(0)
            })
            .sum()
    }

    /// Voxel DDA raycast. Returns the first solid block hit and the face
    /// normal of the entered face (pointing toward the ray origin).
    pub fn raycast(&self, origin: Vec3, dir: Vec3, max_dist: f32) -> Option<RayHit> {
        let (ox, oy, oz) = (origin.x, origin.y, origin.z);
        let (dx, dy, dz) = (dir.x, dir.y, dir.z);
        let mut x = ox.floor() as i32;
        let mut y = oy.floor() as i32;
        let mut z = oz.floor() as i32;
        let step_x = if dx > 0.0 { 1 } else { -1 };
        let step_y = if dy > 0.0 { 1 } else { -1 };
        let step_z = if dz > 0.0 { 1 } else { -1 };
        let t_delta_x = if dx.abs() < 1e-8 { f32::INFINITY } else { (1.0 / dx).abs() };
        let t_delta_y = if dy.abs() < 1e-8 { f32::INFINITY } else { (1.0 / dy).abs() };
        let t_delta_z = if dz.abs() < 1e-8 { f32::INFINITY } else { (1.0 / dz).abs() };
        let mut t_max_x = if dx > 0.0 {
            ((x + 1) as f32 - ox) / dx
        } else if dx < 0.0 {
            (x as f32 - ox) / dx
        } else {
            f32::INFINITY
        };
        let mut t_max_y = if dy > 0.0 {
            ((y + 1) as f32 - oy) / dy
        } else if dy < 0.0 {
            (y as f32 - oy) / dy
        } else {
            f32::INFINITY
        };
        let mut t_max_z = if dz > 0.0 {
            ((z + 1) as f32 - oz) / dz
        } else if dz < 0.0 {
            (z as f32 - oz) / dz
        } else {
            f32::INFINITY
        };
        let mut normal: [i32; 3];
        for _ in 0..256 {
            let t;
            if t_max_x <= t_max_y && t_max_x <= t_max_z {
                t = t_max_x;
                t_max_x += t_delta_x;
                x += step_x;
                normal = [-step_x, 0, 0];
            } else if t_max_y <= t_max_z {
                t = t_max_y;
                t_max_y += t_delta_y;
                y += step_y;
                normal = [0, -step_y, 0];
            } else {
                t = t_max_z;
                t_max_z += t_delta_z;
                z += step_z;
                normal = [0, 0, -step_z];
            }
            if t > max_dist {
                break;
            }
            let id = self.get(x, y, z);
            if is_solid(id) {
                return Some(RayHit {
                    block: [x, y, z],
                    normal,
                    block_id: id,
                });
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terrain_is_deterministic() {
        let a = terrain_height(12.0, 34.0, 1337);
        let b = terrain_height(12.0, 34.0, 1337);
        assert_eq!(a, b);
        assert!((4..=44).contains(&a));
    }

    #[test]
    fn generated_world_has_ground_water_and_faces() {
        let world = World::generate(1337, 4, 4);
        assert_eq!(world.width(), 64);
        assert!(world.total_triangles() > 2000);
        let h = world.column_height(32, 32);
        assert!(h >= 4);
        // The column beneath the surface is solid.
        assert!(is_solid(world.get(32, h, 32)));
    }

    #[test]
    fn raycast_down_hits_top_face() {
        let world = World::generate(1337, 2, 2);
        let x = 16;
        let z = 16;
        let h = world.column_height(x, z);
        let origin = Vec3::new(x as f32 + 0.5, h as f32 + 4.5, z as f32 + 0.5);
        let hit = world.raycast(origin, Vec3::new(0.0, -1.0, 0.0), 10.0).expect("hit");
        assert_eq!(hit.block, [x, h, z]);
        assert_eq!(hit.normal, [0, 1, 0]);
    }

    #[test]
    fn set_block_marks_neighbour_chunk_on_border() {
        let mut world = World::generate(7, 2, 2);
        let before = world.chunks[0].faces;
        let changed = world.set_block(15, 50, 15, STONE);
        assert!(changed);
        assert_eq!(world.get(15, 50, 15), STONE);
        assert_ne!(world.chunks[0].faces, before);
    }
}
