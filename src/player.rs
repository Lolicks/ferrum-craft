//! First-person player: mouse look, walking, jumping, swimming, flying and
//! AABB voxel collision.

use ferrum_core::math::Vec3;
use ferrum_input::{InputState, KeyCode};

use crate::world::{World, WATER};

pub const HALF_WIDTH: f32 = 0.3;
pub const HEIGHT: f32 = 1.8;
pub const EYE_HEIGHT: f32 = 1.62;
pub const LOOK_SENSITIVITY: f32 = 0.0022;
pub const MAX_PITCH: f32 = 1.553;

#[derive(Debug, Clone)]
pub struct Player {
    /// Feet position (x/z center of the body, y at the soles).
    pub pos: Vec3,
    pub vel: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub on_ground: bool,
    pub flying: bool,
    pub in_water: bool,
}

impl Player {
    pub fn new(pos: Vec3, yaw: f32) -> Self {
        Self {
            pos,
            vel: Vec3::ZERO,
            yaw,
            pitch: 0.0,
            on_ground: false,
            flying: false,
            in_water: false,
        }
    }

    pub fn eye(&self) -> Vec3 {
        Vec3::new(self.pos.x, self.pos.y + EYE_HEIGHT, self.pos.z)
    }

    /// Full look direction.
    pub fn forward(&self) -> Vec3 {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        Vec3::new(sy * cp, sp, -cy * cp)
    }

    pub fn flat_forward(&self) -> Vec3 {
        let (s, c) = self.yaw.sin_cos();
        Vec3::new(s, 0.0, -c)
    }

    pub fn right(&self) -> Vec3 {
        let (s, c) = self.yaw.sin_cos();
        Vec3::new(c, 0.0, s)
    }

    /// Apply mouse motion in pixels. Moving right turns right, moving down
    /// looks down.
    pub fn apply_look(&mut self, dx: f32, dy: f32) {
        self.yaw += dx * LOOK_SENSITIVITY;
        self.pitch = (self.pitch - dy * LOOK_SENSITIVITY).clamp(-MAX_PITCH, MAX_PITCH);
    }

    pub fn update(&mut self, world: &World, input: &InputState, dt: f32) {
        if dt <= 0.0 {
            return;
        }
        let steps = ((dt / 0.016).ceil() as usize).clamp(1, 8);
        let h = dt / steps as f32;
        for _ in 0..steps {
            self.step(world, input, h);
        }
    }

    fn step(&mut self, world: &World, input: &InputState, h: f32) {
        let feet = world.get(
            self.pos.x.floor() as i32,
            (self.pos.y + 0.4).floor() as i32,
            self.pos.z.floor() as i32,
        );
        let eye = world.get(
            self.pos.x.floor() as i32,
            (self.pos.y + EYE_HEIGHT).floor() as i32,
            self.pos.z.floor() as i32,
        );
        self.in_water = feet == WATER || eye == WATER;

        let fwd = (u8::from(input.key_down(KeyCode::KeyW)) as i32
            - u8::from(input.key_down(KeyCode::KeyS)) as i32) as f32;
        let strafe = (u8::from(input.key_down(KeyCode::KeyD)) as i32
            - u8::from(input.key_down(KeyCode::KeyA)) as i32) as f32;
        let jump = input.key_down(KeyCode::Space);
        let shift = input.key_down(KeyCode::ShiftLeft);

        let mut wish = self.flat_forward() * fwd + self.right() * strafe;
        let wlen = (wish.x * wish.x + wish.z * wish.z).sqrt();
        if wlen > 1e-4 {
            wish = Vec3::new(wish.x / wlen, 0.0, wish.z / wlen);
        } else {
            wish = Vec3::ZERO;
        }

        if self.flying {
            let speed = 9.0;
            self.vel.x = wish.x * speed;
            self.vel.z = wish.z * speed;
            self.vel.y = ((jump as i32 - shift as i32) as f32) * 7.0;
            self.on_ground = false;
        } else {
            let speed = if self.in_water {
                2.8
            } else if shift {
                5.8
            } else {
                4.3
            };
            let accel = if self.in_water {
                8.0
            } else if self.on_ground {
                16.0
            } else {
                5.0
            };
            let k = (accel * h).min(1.0);
            self.vel.x += (wish.x * speed - self.vel.x) * k;
            self.vel.z += (wish.z * speed - self.vel.z) * k;
            if self.in_water {
                self.vel.y -= 8.0 * h;
                if jump {
                    self.vel.y = 3.6;
                } else {
                    self.vel.y = self.vel.y.max(-3.0);
                }
            } else {
                self.vel.y = (self.vel.y - 26.0 * h).max(-45.0);
                if jump && self.on_ground {
                    self.vel.y = 8.6;
                    self.on_ground = false;
                }
            }
        }

        self.move_x(world, self.vel.x * h);
        self.move_z(world, self.vel.z * h);
        let dy = self.vel.y * h;
        let hit_y = self.move_y(world, dy);
        if hit_y {
            if self.vel.y < 0.0 {
                self.on_ground = true;
            }
            self.vel.y = 0.0;
        } else {
            self.on_ground = false;
        }
    }

    fn collides_at(world: &World, x: f32, y: f32, z: f32) -> bool {
        let x0 = (x - HALF_WIDTH).floor() as i32;
        let x1 = (x + HALF_WIDTH - 1e-5).floor() as i32;
        let y0 = y.floor() as i32;
        let y1 = (y + HEIGHT - 1e-5).floor() as i32;
        let z0 = (z - HALF_WIDTH).floor() as i32;
        let z1 = (z + HALF_WIDTH - 1e-5).floor() as i32;
        for yy in y0..=y1 {
            for zz in z0..=z1 {
                for xx in x0..=x1 {
                    if world.is_solid_at(xx, yy, zz) {
                        return true;
                    }
                }
            }
        }
        false
    }

    fn move_x(&mut self, world: &World, dx: f32) {
        if dx == 0.0 {
            return;
        }
        let nx = self.pos.x + dx;
        if Self::collides_at(world, nx, self.pos.y, self.pos.z) {
            if dx > 0.0 {
                self.pos.x = (nx + HALF_WIDTH).floor() - HALF_WIDTH - 1e-4;
            } else {
                self.pos.x = ((nx - HALF_WIDTH).floor() + 1.0) + HALF_WIDTH + 1e-4;
            }
            self.vel.x = 0.0;
        } else {
            self.pos.x = nx;
        }
    }

    fn move_z(&mut self, world: &World, dz: f32) {
        if dz == 0.0 {
            return;
        }
        let nz = self.pos.z + dz;
        if Self::collides_at(world, self.pos.x, self.pos.y, nz) {
            if dz > 0.0 {
                self.pos.z = (nz + HALF_WIDTH).floor() - HALF_WIDTH - 1e-4;
            } else {
                self.pos.z = ((nz - HALF_WIDTH).floor() + 1.0) + HALF_WIDTH + 1e-4;
            }
            self.vel.z = 0.0;
        } else {
            self.pos.z = nz;
        }
    }

    fn move_y(&mut self, world: &World, dy: f32) -> bool {
        if dy == 0.0 {
            return false;
        }
        let ny = self.pos.y + dy;
        if Self::collides_at(world, self.pos.x, ny, self.pos.z) {
            if dy > 0.0 {
                self.pos.y = (ny + HEIGHT).floor() - HEIGHT - 1e-4;
            } else {
                self.pos.y = ny.floor() + 1.0 + 1e-4;
            }
            true
        } else {
            self.pos.y = ny;
            false
        }
    }
}
