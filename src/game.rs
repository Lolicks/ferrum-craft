//! Game state, input handling, physics glue and 3D rendering.

use std::time::Instant;

use ferrum_app::Frame;
use ferrum_core::math::{Mat4, Vec3, Vec4};
use ferrum_input::{KeyCode, MouseButton};
use ferrum_render::{
    BitmapFont, Blend, Camera3D, DrawState, Mesh, MeshDraw, MeshVertex, Sampler, Shading,
    SoftwareRenderer, SoftwareSprite, Texture,
};

use crate::atlas;
use crate::font;
use crate::hud;
use crate::player::{self, Player};
use crate::world::{self, RayHit, World, AIR, GRASS, SEA_LEVEL, WATER, WORLD_HEIGHT};

pub const DEFAULT_RENDER_DIST: i32 = 3;
pub const WORLD_CHUNKS: usize = 8;
pub const FOV_Y: f32 = 1.221_730_5; // 70 degrees
const NEAR: f32 = 0.08;
const FAR: f32 = 180.0;
const SKY_CLEAR: [u8; 4] = [133, 189, 242, 255];
const FOG_COLOR: [f32; 3] = [133.0 / 255.0, 189.0 / 255.0, 242.0 / 255.0];
const UNDERWATER_CLEAR: [u8; 4] = [22, 72, 140, 255];
const UNDERWATER_FOG: [f32; 3] = [22.0 / 255.0, 72.0 / 255.0, 140.0 / 255.0];

fn ndc_depth(near: f32, far: f32, view_dist: f32) -> f32 {
    (far / (far - near)) * (1.0 - near / view_dist.max(near * 2.0))
}

fn push_quad(
    verts: &mut Vec<MeshVertex>,
    idx: &mut Vec<u32>,
    corners: [[f32; 3]; 4],
    normal: [f32; 3],
    color: [f32; 4],
) {
    let base = verts.len() as u32;
    for c in corners {
        let mut v = MeshVertex::new(c, normal, [0.0, 0.0]);
        v.color = color;
        verts.push(v);
    }
    idx.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
}

fn push_box(
    verts: &mut Vec<MeshVertex>,
    idx: &mut Vec<u32>,
    min: [f32; 3],
    max: [f32; 3],
    color: [f32; 4],
) {
    let [x0, y0, z0] = min;
    let [x1, y1, z1] = max;
    push_quad(verts, idx, [[x1, y0, z1], [x1, y0, z0], [x1, y1, z0], [x1, y1, z1]], [1.0, 0.0, 0.0], color);
    push_quad(verts, idx, [[x0, y0, z0], [x0, y0, z1], [x0, y1, z1], [x0, y1, z0]], [-1.0, 0.0, 0.0], color);
    push_quad(verts, idx, [[x0, y1, z1], [x1, y1, z1], [x1, y1, z0], [x0, y1, z0]], [0.0, 1.0, 0.0], color);
    push_quad(verts, idx, [[x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]], [0.0, -1.0, 0.0], color);
    push_quad(verts, idx, [[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]], [0.0, 0.0, 1.0], color);
    push_quad(verts, idx, [[x1, y0, z0], [x0, y0, z0], [x0, y1, z0], [x1, y1, z0]], [0.0, 0.0, -1.0], color);
}

/// 12 thin boxes forming the wireframe of the targeted block.
fn build_outline_mesh() -> Mesh {
    let mut verts = Vec::new();
    let mut idx = Vec::new();
    let lo = -0.006_f32;
    let hi = 1.006_f32;
    let h = 0.012_f32;
    let color = [0.03, 0.03, 0.04, 1.0];
    for yc in [lo, hi] {
        for zc in [lo, hi] {
            push_box(&mut verts, &mut idx, [lo - h, yc - h, zc - h], [hi + h, yc + h, zc + h], color);
        }
    }
    for xc in [lo, hi] {
        for zc in [lo, hi] {
            push_box(&mut verts, &mut idx, [xc - h, lo - h, zc - h], [xc + h, hi + h, zc + h], color);
        }
    }
    for xc in [lo, hi] {
        for yc in [lo, hi] {
            push_box(&mut verts, &mut idx, [xc - h, yc - h, lo - h], [xc + h, yc + h, hi + h], color);
        }
    }
    Mesh::new(verts, idx)
}

/// Flat alpha-blended cloud layer seen from below.
fn build_clouds(seed: u32, world_w: f32, world_d: f32) -> Mesh {
    let mut verts = Vec::new();
    let mut idx = Vec::new();
    let cell = 20.0_f32;
    let gap = 3.0_f32;
    let y = 62.0_f32;
    let n = 14i32;
    let start_x = (world_w - n as f32 * cell) * 0.5;
    let start_z = (world_d - n as f32 * cell) * 0.5;
    let color = [1.0, 1.0, 1.0, 0.78];
    for gz in 0..n {
        for gx in 0..n {
            if world::hash2(gx + 100, gz + 100, seed ^ 0xc10d) % 100 >= 42 {
                continue;
            }
            let x0 = start_x + gx as f32 * cell + gap * 0.5;
            let x1 = x0 + cell - gap;
            let z0 = start_z + gz as f32 * cell + gap * 0.5;
            let z1 = z0 + cell - gap;
            push_quad(
                &mut verts,
                &mut idx,
                [[x0, y, z0], [x1, y, z0], [x1, y, z1], [x0, y, z1]],
                [0.0, -1.0, 0.0],
                color,
            );
        }
    }
    Mesh::new(verts, idx)
}

#[cfg(windows)]
fn recenter_cursor() -> Option<(f32, f32)> {
    use windows_sys::Win32::Foundation::{POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetClientRect, GetForegroundWindow, GetWindowThreadProcessId, SetCursorPos,
    };
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() {
            return None;
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid != std::process::id() {
            return None;
        }
        let mut rc: RECT = std::mem::zeroed();
        if GetClientRect(hwnd, &mut rc) == 0 {
            return None;
        }
        let cx = (rc.right - rc.left) / 2;
        let cy = (rc.bottom - rc.top) / 2;
        let mut pt = POINT { x: cx, y: cy };
        if ClientToScreen(hwnd, &mut pt) == 0 {
            return None;
        }
        SetCursorPos(pt.x, pt.y);
        Some((cx as f32, cy as f32))
    }
}

#[cfg(not(windows))]
fn recenter_cursor() -> Option<(f32, f32)> {
    None
}

pub struct Game {
    pub world: World,
    pub player: Player,
    pub atlas: Texture,
    pub white: Texture,
    pub font: BitmapFont,
    pub clouds: Mesh,
    pub outline: Mesh,
    pub hotbar: [u8; 9],
    pub selected: usize,
    pub paused: bool,
    pub render_dist: i32,
    pub debug: bool,
    pub fps: f32,
    pub break_cooldown: f32,
    pub place_cooldown: f32,
    pub spawn: Vec3,
    pub target: Option<RayHit>,
    pub elapsed: f32,
    /// Accumulated render stage timings (ms): opaque, clouds, water, outline, hud.
    pub stage_ms: [f64; 5],
    pub stat_tris: u64,
    pub stat_frags: u64,
    pub stat_culled: u64,
    pub stat_frames: u64,
    /// Test/demo mode: run without cursor capture (used with `--play`).
    pub auto_test: bool,
    visible: Vec<(f32, usize)>,
    pending_shift: (f32, f32),
    has_pending: bool,
    skip_look: bool,
    last_mouse_pos: (f32, f32),
}

impl Game {
    pub fn new(seed: u32) -> Self {
        let world = World::generate(seed, WORLD_CHUNKS, WORLD_CHUNKS);
        let atlas = atlas::build_atlas();
        let white = Texture::solid(2, 2, [255, 255, 255, 255]);
        let font = font::build_font();
        let clouds = build_clouds(seed, world.width() as f32, world.depth() as f32);
        let outline = build_outline_mesh();
        let spawn = find_spawn(&world);
        let player = Player::new(spawn, 0.7);
        Self {
            world,
            player,
            atlas,
            white,
            font,
            clouds,
            outline,
            hotbar: world::HOTBAR_BLOCKS,
            selected: 0,
            paused: true,
            render_dist: DEFAULT_RENDER_DIST,
            debug: false,
            fps: 0.0,
            break_cooldown: 0.0,
            place_cooldown: 0.0,
            spawn,
            target: None,
            elapsed: 0.0,
            stage_ms: [0.0; 5],
            stat_tris: 0,
            stat_frags: 0,
            stat_culled: 0,
            stat_frames: 0,
            auto_test: false,
            visible: Vec::with_capacity(WORLD_CHUNKS * WORLD_CHUNKS),
            pending_shift: (0.0, 0.0),
            has_pending: false,
            skip_look: true,
            last_mouse_pos: (0.0, 0.0),
        }
    }

    pub fn respawn(&mut self) {
        self.player.pos = self.spawn;
        self.player.vel = Vec3::ZERO;
        self.player.flying = false;
    }

    fn pause(&mut self, frame: &mut Frame<'_>) {
        self.paused = true;
        self.has_pending = false;
        self.pending_shift = (0.0, 0.0);
        self.target = None;
        frame.set_cursor_visible(true);
    }

    fn resume(&mut self, frame: &mut Frame<'_>) {
        self.paused = false;
        self.skip_look = true;
        self.has_pending = false;
        self.pending_shift = (0.0, 0.0);
        self.break_cooldown = 0.25;
        self.place_cooldown = 0.25;
        self.target = None;
        frame.set_cursor_visible(false);
    }

    fn block_intersects_player(&self, bx: i32, by: i32, bz: i32) -> bool {
        let p = self.player.pos;
        let px0 = p.x - player::HALF_WIDTH;
        let px1 = p.x + player::HALF_WIDTH;
        let py0 = p.y;
        let py1 = p.y + player::HEIGHT;
        let pz0 = p.z - player::HALF_WIDTH;
        let pz1 = p.z + player::HALF_WIDTH;
        let bx0 = bx as f32;
        let bx1 = bx0 + 1.0;
        let by0 = by as f32;
        let by1 = by0 + 1.0;
        let bz0 = bz as f32;
        let bz1 = bz0 + 1.0;
        px0 < bx1 && px1 > bx0 && py0 < by1 && py1 > by0 && pz0 < bz1 && pz1 > bz0
    }

    /// One frame: input, simulation, rendering, cursor recentering.
    pub fn frame(&mut self, frame: &mut Frame<'_>) -> Result<(), String> {
        let dt = frame.dt.clamp(0.0, 0.05);
        if dt > 0.0001 {
            let inst = 1.0 / dt;
            self.fps = if self.fps <= 0.0 {
                inst
            } else {
                self.fps * 0.92 + inst * 0.08
            };
        }
        self.elapsed = frame.elapsed;
        self.handle_input(frame, dt);
        if !self.paused {
            if dt > 0.0 {
                self.player.update(&self.world, frame.input, dt);
            }
            if self.player.pos.y < -8.0 {
                self.respawn();
            }
        }
        self.render(frame.software)?;
        if !self.paused && !self.auto_test {
            if let Some(center) = recenter_cursor() {
                let pos = self.last_mouse_pos;
                self.pending_shift = (center.0 - pos.0, center.1 - pos.1);
                self.has_pending = true;
            }
        }
        Ok(())
    }

    fn handle_input(&mut self, frame: &mut Frame<'_>, dt: f32) {
        if self.paused {
            if frame.input.mouse_just_pressed(MouseButton::Left)
                || frame.input.key_just_pressed(KeyCode::Enter)
                || frame.input.key_just_pressed(KeyCode::Escape)
            {
                self.resume(frame);
            } else if !self.auto_test {
                frame.set_cursor_visible(true);
            }
            return;
        }
        if frame.input.key_just_pressed(KeyCode::Escape) {
            self.pause(frame);
            return;
        }
        if !self.auto_test {
            frame.set_cursor_visible(false);
        }
        let input = frame.input;

        // --- mouse look with synthetic recentering compensation ---
        let (raw_dx, raw_dy) = input.mouse_delta();
        let pos = input.mouse_position();
        self.last_mouse_pos = pos;
        let mut dx = raw_dx;
        let mut dy = raw_dy;
        if self.has_pending {
            dx -= self.pending_shift.0;
            dy -= self.pending_shift.1;
            self.has_pending = false;
            self.pending_shift = (0.0, 0.0);
        }
        if self.skip_look {
            self.skip_look = false;
            dx = 0.0;
            dy = 0.0;
        }
        dx = dx.clamp(-300.0, 300.0);
        dy = dy.clamp(-300.0, 300.0);
        self.player.apply_look(dx, dy);

        let turn = 1.9 * dt;
        if input.key_down(KeyCode::ArrowLeft) {
            self.player.yaw -= turn;
        }
        if input.key_down(KeyCode::ArrowRight) {
            self.player.yaw += turn;
        }
        if input.key_down(KeyCode::ArrowUp) {
            self.player.pitch = (self.player.pitch + turn).clamp(-player::MAX_PITCH, player::MAX_PITCH);
        }
        if input.key_down(KeyCode::ArrowDown) {
            self.player.pitch = (self.player.pitch - turn).clamp(-player::MAX_PITCH, player::MAX_PITCH);
        }

        if input.key_just_pressed(KeyCode::KeyF) {
            self.player.flying = !self.player.flying;
            self.player.vel.y = 0.0;
        }

        let digits = [
            KeyCode::Digit1,
            KeyCode::Digit2,
            KeyCode::Digit3,
            KeyCode::Digit4,
            KeyCode::Digit5,
            KeyCode::Digit6,
            KeyCode::Digit7,
            KeyCode::Digit8,
            KeyCode::Digit9,
        ];
        for (i, key) in digits.iter().enumerate() {
            if input.key_just_pressed(*key) {
                self.selected = i;
            }
        }
        let (_scroll_x, scroll_y) = input.mouse_wheel();
        if scroll_y > 0.5 {
            self.selected = (self.selected + 8) % 9;
        } else if scroll_y < -0.5 {
            self.selected = (self.selected + 1) % 9;
        }
        if input.key_just_pressed(KeyCode::Minus) {
            self.render_dist = (self.render_dist - 1).clamp(2, 8);
        }
        if input.key_just_pressed(KeyCode::Equal) {
            self.render_dist = (self.render_dist + 1).clamp(2, 8);
        }
        if input.key_just_pressed(KeyCode::F3) {
            self.debug = !self.debug;
        }

        // --- targeting and block editing ---
        let eye = self.player.eye();
        let dir = self.player.forward();
        self.target = self.world.raycast(eye, dir, 6.0);
        self.break_cooldown -= dt;
        self.place_cooldown -= dt;

        if input.mouse_down(MouseButton::Left) && self.break_cooldown <= 0.0 {
            if let Some(hit) = self.target {
                if hit.block[1] > 0 {
                    self.world.set_block(hit.block[0], hit.block[1], hit.block[2], AIR);
                    self.break_cooldown = 0.18;
                    self.target = self.world.raycast(eye, dir, 6.0);
                }
            }
        }
        if input.mouse_down(MouseButton::Right) && self.place_cooldown <= 0.0 {
            if let Some(hit) = self.target {
                let bx = hit.block[0] + hit.normal[0];
                let by = hit.block[1] + hit.normal[1];
                let bz = hit.block[2] + hit.normal[2];
                let cur = self.world.get(bx, by, bz);
                if (cur == AIR || cur == WATER)
                    && by >= 1
                    && by < WORLD_HEIGHT as i32
                    && !self.block_intersects_player(bx, by, bz)
                {
                    self.world.set_block(bx, by, bz, self.hotbar[self.selected]);
                    self.place_cooldown = 0.2;
                    self.target = self.world.raycast(eye, dir, 6.0);
                }
            }
        }
        if input.mouse_just_pressed(MouseButton::Middle) {
            if let Some(hit) = self.target {
                if let Some(slot) = self.hotbar.iter().position(|&b| b == hit.block_id) {
                    self.selected = slot;
                } else {
                    self.hotbar[self.selected] = hit.block_id;
                }
            }
        }
    }

    fn render(&mut self, sw: &mut SoftwareRenderer) -> Result<(), String> {
        let t0 = Instant::now();
        sw.reset_stats();
        let w = sw.width();
        let h = sw.height();
        let hf = h as f32;
        let wf = w as f32;

        let eye = self.player.eye();
        let forward = self.player.forward();
        let eye_block = self.world.get(
            eye.x.floor() as i32,
            eye.y.floor() as i32,
            eye.z.floor() as i32,
        );
        let underwater = eye_block == WATER;
        let clear = if underwater { UNDERWATER_CLEAR } else { SKY_CLEAR };
        let fog_color = if underwater { UNDERWATER_FOG } else { FOG_COLOR };
        sw.clear(clear);

        let target = eye + forward;
        let aspect = wf / hf.max(1.0);
        let camera = Camera3D::perspective(
            [eye.x, eye.y, eye.z],
            [target.x, target.y, target.z],
            [0.0, 1.0, 0.0],
            FOV_Y,
            aspect,
            NEAR,
            FAR,
        );
        let fog_start = ndc_depth(NEAR, FAR, self.render_dist as f32 * 16.0 - 8.0);
        let fog_end = ndc_depth(NEAR, FAR, self.render_dist as f32 * 16.0 + 4.0);
        let fog_start = fog_start.min(fog_end - 1e-5);

        let draw_opaque = MeshDraw {
            model: Mat4::IDENTITY,
            texture: Some(&self.atlas),
            state: DrawState {
                shading: Shading::Unlit,
                blend: Blend::Opaque,
                cull: true,
                fog_color,
                fog_density: 0.0,
                fog_start,
                fog_end,
                write_depth: true,
            },
            ..MeshDraw::default()
        };

        let chunks_x = self.world.chunks_x;
        let chunks_z = self.world.chunks_z;
        let max_d = self.render_dist as f32 * 16.0 + 14.0;
        let max_d2 = max_d * max_d;
        let vp = camera.view_projection;

        // Distance + frustum cull, then sort near-to-far so the depth test
        // rejects hidden far fragments before they are shaded.
        self.visible.clear();
        for cz in 0..chunks_z {
            for cx in 0..chunks_x {
                let ccx = cx as f32 * 16.0 + 8.0 - eye.x;
                let ccz = cz as f32 * 16.0 + 8.0 - eye.z;
                let d2 = ccx * ccx + ccz * ccz;
                if d2 > max_d2 {
                    continue;
                }
                let x0 = cx as f32 * 16.0;
                let z0 = cz as f32 * 16.0;
                if !chunk_in_frustum(&vp, x0, 0.0, z0, x0 + 16.0, WORLD_HEIGHT as f32, z0 + 16.0) {
                    continue;
                }
                let idx = cz * chunks_x + cx;
                let ch = &self.world.chunks[idx];
                if ch.opaque.is_some() || ch.water.is_some() {
                    self.visible.push((d2, idx));
                }
            }
        }
        self.visible.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));

        // Opaque chunk geometry, front to back.
        for &(_, idx) in &self.visible {
            if let Some(mesh) = &self.world.chunks[idx].opaque {
                sw.draw_mesh(mesh, &camera, &draw_opaque);
            }
        }
        let t1 = Instant::now();

        // Clouds.
        let drift = (self.elapsed * 0.6).sin() * 5.0;
        let draw_clouds = MeshDraw {
            model: Mat4::from_translation(Vec3::new(drift, 0.0, 0.0)),
            texture: Some(&self.white),
            state: DrawState {
                shading: Shading::Unlit,
                blend: Blend::Alpha,
                cull: true,
                fog_color,
                fog_density: 0.0,
                fog_start,
                fog_end,
                write_depth: false,
            },
            ..MeshDraw::default()
        };
        sw.draw_mesh(&self.clouds, &camera, &draw_clouds);
        let t2 = Instant::now();

        // Translucent water surfaces.
        let draw_water = MeshDraw {
            model: Mat4::IDENTITY,
            texture: Some(&self.white),
            state: DrawState {
                shading: Shading::Unlit,
                blend: Blend::Alpha,
                cull: true,
                fog_color,
                fog_density: 0.0,
                fog_start,
                fog_end,
                write_depth: false,
            },
            ..MeshDraw::default()
        };
        // Far to near, so overlapping transparent surfaces blend correctly.
        for &(_, idx) in self.visible.iter().rev() {
            if let Some(mesh) = &self.world.chunks[idx].water {
                sw.draw_mesh(mesh, &camera, &draw_water);
            }
        }
        let t3 = Instant::now();

        // Targeted block outline.
        if !self.paused {
            if let Some(hit) = self.target {
                let draw_outline = MeshDraw {
                    model: Mat4::from_translation(Vec3::new(
                        hit.block[0] as f32,
                        hit.block[1] as f32,
                        hit.block[2] as f32,
                    )),
                    texture: Some(&self.white),
                    state: DrawState {
                        shading: Shading::Unlit,
                        blend: Blend::Opaque,
                        cull: true,
                        fog_color: [0.0; 3],
                        fog_density: 0.0,
                        fog_start: 0.0,
                        fog_end: f32::MAX,
                        write_depth: true,
                    },
                    ..MeshDraw::default()
                };
                sw.draw_mesh(&self.outline, &camera, &draw_outline);
            }
        }

        let stats = sw.stats();
        let t4 = Instant::now();

        // --- HUD ---
        if !self.paused {
            hud::draw_crosshair(sw, &self.white, w, h);
            hud::draw_hotbar(
                sw,
                &self.atlas,
                &self.white,
                &self.hotbar,
                self.selected,
                w,
                h,
            );
            let k = hud::hud_scale(h);
            let ts = 1.6 * k;
            let (slot, _gap) = hud::hotbar_metrics(h);
            let name = world::block_name(self.hotbar[self.selected]);
            let ns = 2.0 * k;
            let nx = (wf - hud::text_width(name, ns)) * 0.5;
            let name_y = hf - slot - 10.0 * k - 5.0 * k - 19.0 * k - 8.0 * k;
            hud::draw_text_shadow(
                sw,
                &self.font,
                name,
                nx,
                name_y,
                ns,
                [1.0, 0.97, 0.85, 1.0],
            );
            let p = self.player.pos;
            let info = format!(
                "FPS {}  XYZ {} {} {}  DIST {}",
                self.fps.round() as i32,
                p.x.floor() as i32,
                p.y.floor() as i32,
                p.z.floor() as i32,
                self.render_dist
            );
            hud::draw_text_shadow(
                sw,
                &self.font,
                &info,
                9.0 * k,
                7.0 * k,
                ts,
                [1.0, 1.0, 1.0, 0.95],
            );
            if self.debug {
                let dbg = format!(
                    "TRIS {}  FRAG {}  CULLED {}  DRAW {}",
                    stats.triangles, stats.fragments, stats.culled, stats.draw_calls
                );
                hud::draw_text_shadow(
                    sw,
                    &self.font,
                    &dbg,
                    9.0 * k,
                    7.0 * k + 17.0 * k,
                    ts,
                    [0.85, 1.0, 0.85, 0.95],
                );
                let mode = if self.player.flying {
                    "MODE FLY"
                } else if self.player.in_water {
                    "MODE SWIM"
                } else {
                    "MODE WALK"
                };
                let dbg2 = format!(
                    "YAW {:.0}  PITCH {:.0}  {}  SEED {}",
                    self.player.yaw.to_degrees(),
                    self.player.pitch.to_degrees(),
                    mode,
                    self.world.seed
                );
                hud::draw_text_shadow(
                    sw,
                    &self.font,
                    &dbg2,
                    9.0 * k,
                    7.0 * k + 34.0 * k,
                    ts,
                    [0.85, 1.0, 0.85, 0.95],
                );
            }
        } else {
            hud::draw_pause_overlay(sw, &self.font, &self.white, w, h);
        }
        let t_end = Instant::now();
        self.stage_ms[0] += (t1 - t0).as_secs_f64() * 1000.0;
        self.stage_ms[1] += (t2 - t1).as_secs_f64() * 1000.0;
        self.stage_ms[2] += (t3 - t2).as_secs_f64() * 1000.0;
        self.stage_ms[3] += (t4 - t3).as_secs_f64() * 1000.0;
        self.stage_ms[4] += (t_end - t4).as_secs_f64() * 1000.0;
        self.stat_tris += stats.triangles;
        self.stat_frags += stats.fragments;
        self.stat_culled += stats.culled;
        self.stat_frames += 1;
        Ok(())
    }
}

/// Conservative AABB-vs-frustum test in clip space: the box is rejected only
/// when all 8 corners lie outside the same clip plane.
fn chunk_in_frustum(vp: &Mat4, x0: f32, y0: f32, z0: f32, x1: f32, y1: f32, z1: f32) -> bool {
    let mut out_left = true;
    let mut out_right = true;
    let mut out_bottom = true;
    let mut out_top = true;
    let mut out_near = true;
    let mut out_far = true;
    for &x in &[x0, x1] {
        for &y in &[y0, y1] {
            for &z in &[z0, z1] {
                let p = *vp * Vec4::new(x, y, z, 1.0);
                if p.x + p.w >= 0.0 {
                    out_left = false;
                }
                if p.w - p.x >= 0.0 {
                    out_right = false;
                }
                if p.y + p.w >= 0.0 {
                    out_bottom = false;
                }
                if p.w - p.y >= 0.0 {
                    out_top = false;
                }
                if p.z >= 0.0 {
                    out_near = false;
                }
                if p.w - p.z >= 0.0 {
                    out_far = false;
                }
            }
        }
    }
    !(out_left || out_right || out_bottom || out_top || out_near || out_far)
}

/// Offscreen render benchmark: `ferrum-craft.exe --bench --frames=N`.
pub fn bench(frames: u32) {
    let mut game = Game::new(1337);
    game.paused = false;
    let mut sw = SoftwareRenderer::new(528, 330);
    let frames = frames.max(1);
    let start = Instant::now();
    for i in 0..frames {
        game.elapsed = i as f32 / 30.0;
        game.player.yaw = 0.7 + i as f32 * 0.01;
        game.target = game
            .world
            .raycast(game.player.eye(), game.player.forward(), 6.0);
        game.render(&mut sw).expect("render");
    }
    let total_ms = start.elapsed().as_secs_f64() * 1000.0;
    let n = frames as f64;
    println!(
        "bench: frames={} total_ms={:.1} ms_per_frame={:.2} (fps {:.1})",
        frames,
        total_ms,
        total_ms / n,
        1000.0 * n / total_ms
    );
    println!(
        "  stages ms/frame: opaque={:.2} clouds={:.2} water={:.2} outline={:.2} hud={:.2}",
        game.stage_ms[0] / n,
        game.stage_ms[1] / n,
        game.stage_ms[2] / n,
        game.stage_ms[3] / n,
        game.stage_ms[4] / n
    );
    let f = frames as u64;
    println!(
        "  per frame: triangles={} fragments={} culled={} frames={}",
        game.stat_tris / f,
        game.stat_frags / f,
        game.stat_culled / f,
        game.stat_frames
    );

    // --- micro benchmarks: isolate per-triangle vs per-fragment cost ---
    let eye = game.player.eye();
    let fwd = game.player.forward();
    let camera = Camera3D::perspective(
        [eye.x, eye.y, eye.z],
        [eye.x + fwd.x, eye.y + fwd.y, eye.z + fwd.z],
        [0.0, 1.0, 0.0],
        FOV_Y,
        528.0 / 330.0,
        NEAR,
        FAR,
    );
    let fog_start = ndc_depth(NEAR, FAR, DEFAULT_RENDER_DIST as f32 * 16.0 - 8.0);
    let fog_end = ndc_depth(NEAR, FAR, DEFAULT_RENDER_DIST as f32 * 16.0 + 4.0);
    let px = eye.x + fwd.x * 12.0;
    let pz = eye.z + fwd.z * 12.0;
    let tx = ((px / 16.0).floor() as i64).clamp(0, game.world.chunks_x as i64 - 1) as usize;
    let tz = ((pz / 16.0).floor() as i64).clamp(0, game.world.chunks_z as i64 - 1) as usize;
    let mut ci = tz * game.world.chunks_x + tx;
    if game.world.chunks[ci].opaque.is_none() {
        ci = game
            .world
            .chunks
            .iter()
            .position(|c| c.opaque.is_some())
            .expect("some chunk has geometry");
    }
    let state_fog = DrawState {
        shading: Shading::Unlit,
        blend: Blend::Opaque,
        cull: true,
        fog_color: FOG_COLOR,
        fog_density: 0.0,
        fog_start,
        fog_end,
        write_depth: true,
    };
    let state_nofog = DrawState {
        fog_start: 0.0,
        fog_end: f32::MAX,
        ..state_fog
    };
    {
        let mesh = game.world.chunks[ci].opaque.as_ref().expect("mesh");
        let d1 = MeshDraw {
            model: Mat4::IDENTITY,
            texture: Some(&game.atlas),
            state: state_fog,
            ..MeshDraw::default()
        };
        micro_bench(&mut sw, "near chunk atlas+unlit+fog", &camera, &d1, mesh, 20);
        let d2 = MeshDraw {
            model: Mat4::IDENTITY,
            texture: Some(&game.white),
            state: state_nofog,
            ..MeshDraw::default()
        };
        micro_bench(&mut sw, "near chunk white+unlit nofog", &camera, &d2, mesh, 20);
        let d3 = MeshDraw {
            model: Mat4::IDENTITY,
            texture: Some(&game.white),
            state: DrawState {
                shading: Shading::Flat,
                ..state_nofog
            },
            ..MeshDraw::default()
        };
        micro_bench(&mut sw, "near chunk white+flat nofog", &camera, &d3, mesh, 20);
        let d4 = MeshDraw {
            model: Mat4::IDENTITY,
            texture: Some(&game.white),
            state: DrawState {
                blend: Blend::Alpha,
                write_depth: false,
                ..state_nofog
            },
            ..MeshDraw::default()
        };
        micro_bench(&mut sw, "near chunk white+alpha nofog", &camera, &d4, mesh, 20);
    }
    // Sprite cost.
    let sp_start = Instant::now();
    let sp_iters = 20u32;
    for _ in 0..sp_iters {
        sw.clear([0, 0, 0, 255]);
        sw.reset_stats();
        for k in 0..100 {
            let mut sp = SoftwareSprite::new(
                [20.0 + (k % 10) as f32 * 45.0, 20.0 + (k / 10) as f32 * 28.0],
                [40.0, 20.0],
            );
            sp.color = [1.0, 0.9, 0.8, 0.9];
            sw.draw_sprite(&game.white, &sp, Sampler::default());
        }
    }
    println!(
        "  micro 100 white sprites 40x20: {:.3} ms",
        sp_start.elapsed().as_secs_f64() * 1000.0 / sp_iters as f64
    );

    // Whole scene at different resolutions and render distances.
    for (bw, bh) in [(528u32, 330u32), (336, 210)] {
        let mut sw = SoftwareRenderer::new(bw, bh);
        for dist in [2, 3, 4] {
            game.render_dist = dist;
            game.stage_ms = [0.0; 5];
            game.stat_tris = 0;
            game.stat_frags = 0;
            game.stat_culled = 0;
            game.stat_frames = 0;
            let iters = 6u32;
            // one warmup frame
            game.render(&mut sw).expect("render");
            game.stage_ms = [0.0; 5];
            game.stat_tris = 0;
            game.stat_frags = 0;
            game.stat_culled = 0;
            game.stat_frames = 0;
            let t = Instant::now();
            for i in 0..iters {
                game.elapsed = i as f32 / 30.0;
                game.target = game
                    .world
                    .raycast(game.player.eye(), game.player.forward(), 6.0);
                game.render(&mut sw).expect("render");
            }
            let ms = t.elapsed().as_secs_f64() * 1000.0 / iters as f64;
            let stages = game.stage_ms.map(|v| (v / iters as f64 * 10.0).round() / 10.0);
            println!(
                "  scene {}x{} dist={}: {:.1} ms/frame tris={} frags={} culled={} stages={:?}",
                bw,
                bh,
                dist,
                ms,
                game.stat_tris / iters as u64,
                game.stat_frags / iters as u64,
                game.stat_culled / iters as u64,
                stages
            );
        }
    }
}

fn micro_bench(
    sw: &mut SoftwareRenderer,
    label: &str,
    camera: &Camera3D,
    draw: &MeshDraw<'_>,
    mesh: &Mesh,
    iters: u32,
) {
    let start = Instant::now();
    for _ in 0..iters {
        sw.clear([0, 0, 0, 255]);
        sw.reset_stats();
        sw.draw_mesh(mesh, camera, draw);
    }
    let ms = start.elapsed().as_secs_f64() * 1000.0 / iters as f64;
    let st = sw.stats();
    println!(
        "  micro {label}: {ms:.3} ms  tris={} frags={} culled={}",
        st.triangles, st.fragments, st.culled
    );
}

fn find_spawn(world: &World) -> Vec3 {
    let w = world.width();
    let d = world.depth();
    let cx = w / 2;
    let cz = d / 2;
    let mut found = (cx, cz);
    'outer: for r in 0..60i32 {
        for dz in -r..=r {
            for dx in -r..=r {
                if dx.abs() != r && dz.abs() != r {
                    continue;
                }
                let x = cx + dx;
                let z = cz + dz;
                if x > 2 && z > 2 && x < w - 3 && z < d - 3 {
                    let h = world.column_height(x, z);
                    if h > SEA_LEVEL + 1 && world.get(x, h, z) == GRASS {
                        found = (x, z);
                        break 'outer;
                    }
                }
            }
        }
    }
    let (sx, sz) = found;
    let h = world.column_height(sx, sz);
    Vec3::new(sx as f32 + 0.5, h as f32 + 1.001, sz as f32 + 0.5)
}
