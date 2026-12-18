//! 2D HUD drawn with the software renderer: crosshair, hotbar, text, menus.

use ferrum_render::{BitmapFont, Sampler, SoftwareRenderer, SoftwareSprite, Texture};

pub fn fill_rect(
    sw: &mut SoftwareRenderer,
    white: &Texture,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    color: [f32; 4],
) {
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    let mut sprite = SoftwareSprite::new([x, y], [w, h]);
    sprite.color = color;
    sw.draw_sprite(white, &sprite, Sampler::default());
}

pub fn text_width(text: &str, scale: f32) -> f32 {
    text.chars().count() as f32 * 6.0 * scale
}

/// Draw text with an arbitrary tint. Lowercase letters map to uppercase.
pub fn draw_text(
    sw: &mut SoftwareRenderer,
    font: &BitmapFont,
    text: &str,
    x: f32,
    y: f32,
    scale: f32,
    color: [f32; 4],
) {
    let mut pen = x;
    for ch in text.chars() {
        let up = ch.to_ascii_uppercase();
        let glyph = font.glyphs.get(&up).or_else(|| font.glyphs.get(&' '));
        if let Some(g) = glyph {
            let w = (g.uv[2] - g.uv[0]) * font.atlas.width as f32 * scale;
            let h = (g.uv[3] - g.uv[1]) * font.atlas.height as f32 * scale;
            let mut sprite = SoftwareSprite::new([pen, y], [w, h]);
            sprite.uv = g.uv;
            sprite.color = color;
            sw.draw_sprite(&font.atlas, &sprite, Sampler::default());
            pen += g.advance * scale;
        } else {
            pen += 6.0 * scale;
        }
    }
}

pub fn draw_text_shadow(
    sw: &mut SoftwareRenderer,
    font: &BitmapFont,
    text: &str,
    x: f32,
    y: f32,
    scale: f32,
    color: [f32; 4],
) {
    let off = (scale * 0.9).max(1.0);
    draw_text(sw, font, text, x + off, y + off, scale, [0.02, 0.02, 0.05, 0.8]);
    draw_text(sw, font, text, x, y, scale, color);
}

/// HUD scale relative to the reference 330px-tall internal framebuffer, so
/// the interface keeps the same apparent size at any render scale.
pub fn hud_scale(h: u32) -> f32 {
    (h as f32 / 330.0).clamp(0.45, 1.6)
}

pub fn hotbar_metrics(h: u32) -> (f32, f32) {
    let k = hud_scale(h);
    (44.0 * k, 4.0 * k)
}

pub fn draw_crosshair(sw: &mut SoftwareRenderer, white: &Texture, w: u32, h: u32) {
    let k = hud_scale(h);
    let cx = (w as f32 * 0.5).floor();
    let cy = (h as f32 * 0.5).floor();
    let long = (9.0 * k).round().max(4.0);
    let thick = (3.0 * k).round().max(1.0);
    let thin = (2.0 * k).round().max(1.0);
    let dark = [0.0, 0.0, 0.0, 0.6];
    let light = [1.0, 1.0, 1.0, 0.9];
    fill_rect(sw, white, cx - long, cy - thick * 0.5, long * 2.0, thick, dark);
    fill_rect(sw, white, cx - thick * 0.5, cy - long, thick, long * 2.0, dark);
    let l2 = (long - 1.0).max(2.0);
    fill_rect(sw, white, cx - l2, cy - thin * 0.5, l2 * 2.0, thin, light);
    fill_rect(sw, white, cx - thin * 0.5, cy - l2, thin, l2 * 2.0, light);
}

pub fn draw_hotbar(
    sw: &mut SoftwareRenderer,
    atlas: &Texture,
    white: &Texture,
    hotbar: &[u8; 9],
    selected: usize,
    w: u32,
    h: u32,
) {
    let k = hud_scale(h);
    let (slot, gap) = hotbar_metrics(h);
    let total = 9.0 * slot + 8.0 * gap;
    let x0 = (w as f32 - total) * 0.5;
    let y0 = h as f32 - slot - 10.0 * k;
    let pad = 5.0 * k;
    fill_rect(
        sw,
        white,
        x0 - pad,
        y0 - pad,
        total + pad * 2.0,
        slot + pad * 2.0,
        [0.03, 0.04, 0.07, 0.62],
    );
    let inset = (slot * 0.16).max(3.0);
    for i in 0..9 {
        let sx = x0 + i as f32 * (slot + gap);
        let bg = if i == selected {
            [1.0, 1.0, 1.0, 0.35]
        } else {
            [0.0, 0.0, 0.0, 0.35]
        };
        fill_rect(sw, white, sx, y0, slot, slot, bg);
        let uv = crate::atlas::tile_uv(crate::atlas::block_tile(hotbar[i], 0));
        let mut icon =
            SoftwareSprite::new([sx + inset, y0 + inset], [slot - inset * 2.0, slot - inset * 2.0]);
        icon.uv = uv;
        sw.draw_sprite(atlas, &icon, Sampler::default());
    }
    let sx = x0 + selected as f32 * (slot + gap);
    let c = [1.0, 0.93, 0.55, 0.95];
    let b = (2.0 * k).round().max(1.0);
    fill_rect(sw, white, sx - b, y0 - b, slot + b * 2.0, b, c);
    fill_rect(sw, white, sx - b, y0 + slot, slot + b * 2.0, b, c);
    fill_rect(sw, white, sx - b, y0 - b, b, slot + b * 2.0, c);
    fill_rect(sw, white, sx + slot, y0 - b, b, slot + b * 2.0, c);
}

pub fn draw_pause_overlay(
    sw: &mut SoftwareRenderer,
    font: &BitmapFont,
    white: &Texture,
    w: u32,
    h: u32,
) {
    let wf = w as f32;
    let hf = h as f32;
    fill_rect(sw, white, 0.0, 0.0, wf, hf, [0.02, 0.03, 0.06, 0.58]);
    let k = hud_scale(h);
    let title = "FERRUM CRAFT";
    let ts = 4.0 * k;
    draw_text_shadow(
        sw,
        font,
        title,
        (wf - text_width(title, ts)) * 0.5,
        hf * 0.12,
        ts,
        [1.0, 0.95, 0.72, 1.0],
    );
    let sub = "CLICK TO PLAY";
    let ss = 2.0 * k;
    draw_text_shadow(
        sw,
        font,
        sub,
        (wf - text_width(sub, ss)) * 0.5,
        hf * 0.12 + 34.0 * k,
        ss,
        [0.85, 1.0, 0.85, 1.0],
    );
    let lines = [
        "WASD - MOVE    SPACE - JUMP    SHIFT - SPRINT",
        "F - FLY (SPACE UP / SHIFT DOWN)    ESC - PAUSE",
        "LMB - BREAK    RMB - PLACE    MMB - PICK BLOCK",
        "1-9 / WHEEL - SELECT BLOCK    - / = - DISTANCE",
        "F3 - DEBUG INFO    ARROWS - TURN CAMERA",
    ];
    let ls = 1.6 * k;
    let mut y = hf * 0.40;
    for line in lines {
        draw_text_shadow(
            sw,
            font,
            line,
            (wf - text_width(line, ls)) * 0.5,
            y,
            ls,
            [0.92, 0.95, 1.0, 0.95],
        );
        y += 19.0 * k;
    }
}