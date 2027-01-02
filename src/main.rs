use std::io::Cursor;

use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::input::ButtonInput;
use bevy::input::keyboard::KeyCode;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::sprite::Anchor;
use bevy::text::{Justify, LineBreak, TextBounds, TextLayout};
use bevy::window::{PresentMode, PrimaryWindow, WindowResolution};

const MASTER_W: u32 = 15360;
const MASTER_H: u32 = 8640;
const PACK: &[u8] = include_bytes!("embed.bin");
const KING: &[u8] = include_bytes!("king.ttf");

const TIERS: [(u32, u32); 9] = [
    (15360, 8640),
    (7680, 4320),
    (3840, 2160),
    (2560, 1440),
    (1920, 1080),
    (1600, 900),
    (1280, 720),
    (960, 540),
    (800, 450),
];

struct Slot {
    image: Option<u8>,
    text: Option<&'static str>,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    font: u32,
    z: f32,
    align: u8,
    face: u8,
    gap: u32,
}

const SLOTS: [Slot; 16] = [
    Slot { image: Some(0), text: None, x: 7680, y: 4320, w: 15360, h: 8640, font: 0, z: 0.0, align: 0, face: 0, gap: 0 },
    Slot { image: Some(1), text: None, x: 7680, y: 2157, w: 15360, h: 4314, font: 0, z: 1.0, align: 0, face: 0, gap: 0 },
    Slot { image: Some(2), text: None, x: 1705, y: 1604, w: 2654, h: 2558, font: 0, z: 2.0, align: 0, face: 0, gap: 0 },
    Slot { image: None, text: Some("Laboratory"), x: 3366, y: 1460, w: 12424, h: 0, font: 360, z: 5.0, align: 1, face: 0, gap: 0 },
    Slot { image: None, text: Some("Distill your ideas into projects of your own making, from raw thought to finished craft"), x: 3337, y: 2200, w: 12424, h: 0, font: 150, z: 5.0, align: 1, face: 0, gap: 110 },
    Slot { image: Some(3), text: None, x: 4828, y: 2680, w: 2801, h: 367, font: 0, z: 3.0, align: 0, face: 0, gap: 0 },
    Slot { image: Some(6), text: None, x: 3647, y: 2680, w: 228, h: 228, font: 0, z: 4.0, align: 0, face: 0, gap: 0 },
    Slot { image: None, text: Some("Operating System"), x: 4318, y: 2680, w: 2200, h: 0, font: 108, z: 5.0, align: 1, face: 0, gap: 220 },
    Slot { image: Some(4), text: None, x: 8211, y: 2680, w: 3684, h: 367, font: 0, z: 3.0, align: 0, face: 0, gap: 0 },
    Slot { image: Some(7), text: None, x: 6583, y: 2680, w: 228, h: 228, font: 0, z: 4.0, align: 0, face: 0, gap: 0 },
    Slot { image: None, text: Some("Command Line Interface"), x: 7324, y: 2680, w: 2800, h: 0, font: 108, z: 5.0, align: 1, face: 0, gap: 220 },
    Slot { image: Some(5), text: None, x: 12009, y: 2680, w: 3633, h: 367, font: 0, z: 3.0, align: 0, face: 0, gap: 0 },
    Slot { image: Some(8), text: None, x: 10409, y: 2680, w: 228, h: 228, font: 0, z: 4.0, align: 0, face: 0, gap: 0 },
    Slot { image: None, text: Some("Graphical User Interface"), x: 11166, y: 2680, w: 2800, h: 0, font: 108, z: 5.0, align: 1, face: 0, gap: 220 },
    Slot { image: Some(9), text: None, x: 13990, y: 3707, w: 2100, h: 827, font: 0, z: 4.0, align: 0, face: 0, gap: 0 },
    Slot { image: None, text: Some("Launch"), x: 13990, y: 3620, w: 1600, h: 0, font: 130, z: 6.0, align: 0, face: 0, gap: 0 },
];

#[derive(Component, Clone, Copy)]
struct Mark(u8);

#[derive(Component, Clone, Copy)]
struct Shift(u32);

#[derive(Resource)]
struct Live {
    tier: usize,
    ids: Vec<AssetId<Image>>,
}

fn main() {
    let mut shot = false;
    for arg in std::env::args() {
        if arg == "--preview" {
            shot = true;
        }
    }
    if shot {
        if preview().is_err() {
            std::process::exit(1);
        }
        return;
    }
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Laboratory".into(),
                resolution: WindowResolution::new(1920, 1080),
                present_mode: PresentMode::Fifo,
                ..default()
            }),
            ..default()
        }))
        .insert_resource(ClearColor(Color::BLACK))
        .insert_resource(Live { tier: usize::MAX, ids: Vec::new() })
        .add_systems(Startup, (boot, fit))
        .add_systems(Update, (fit, leave))
        .run();
}

fn boot(mut commands: Commands) {
    commands.spawn(Camera2d);
}

fn px(master: u32, part: u32, span: u32) -> u32 {
    ((master as u64 * part as u64 + span as u64 / 2) / span as u64) as u32
}

fn pick(width: u32, height: u32) -> usize {
    for (index, (tier_w, tier_h)) in TIERS.iter().enumerate() {
        if *tier_w <= width && *tier_h <= height {
            return index;
        }
    }
    TIERS.len() - 1
}

fn u32_at(bytes: &[u8], index: usize) -> Result<u32, ()> {
    let slice = bytes.get(index..index + 4).ok_or(())?;
    let mut raw = [0; 4];
    raw.copy_from_slice(slice);
    Ok(u32::from_le_bytes(raw))
}

fn u64_at(bytes: &[u8], index: usize) -> Result<u64, ()> {
    let slice = bytes.get(index..index + 8).ok_or(())?;
    let mut raw = [0; 8];
    raw.copy_from_slice(slice);
    Ok(u64::from_le_bytes(raw))
}

struct Table {
    #[allow(dead_code)]
    font: &'static [u8],
    index_at: usize,
    images: usize,
    tiers: usize,
}

fn table() -> Result<Table, ()> {
    if PACK.get(..4) != Some(b"SFAM") {
        return Err(());
    }
    if u32_at(PACK, 4)? != 1 {
        return Err(());
    }
    let tiers = u32_at(PACK, 8)? as usize;
    let images = u32_at(PACK, 12)? as usize;
    let font_len = u32_at(PACK, 16)? as usize;
    if tiers != TIERS.len() || images != 10 {
        return Err(());
    }
    let font = PACK.get(20..20 + font_len).ok_or(())?;
    let mut at = 20 + font_len;
    for (tier_w, tier_h) in TIERS {
        if u32_at(PACK, at)? != tier_w || u32_at(PACK, at + 4)? != tier_h {
            return Err(());
        }
        at += 8;
    }
    Ok(Table { font, index_at: at, images, tiers })
}

fn entry(table: &Table, image: usize, tier: usize) -> Result<(u32, u32, &'static [u8]), ()> {
    if image >= table.images || tier >= table.tiers {
        return Err(());
    }
    let at = table.index_at + (image * table.tiers + tier) * 20;
    let width = u32_at(PACK, at)?;
    let height = u32_at(PACK, at + 4)?;
    let len = u32_at(PACK, at + 8)? as usize;
    let offset = u64_at(PACK, at + 12)? as usize;
    let bytes = PACK.get(offset..offset + len).ok_or(())?;
    Ok((width, height, bytes))
}

fn decode_png(expect_w: u32, expect_h: u32, bytes: &[u8]) -> Result<Vec<u8>, ()> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_limits(png::Limits { bytes: 1024 * 1024 * 1024 });
    let mut reader = decoder.read_info().map_err(|_| ())?;
    let size = reader.output_buffer_size().ok_or(())?;
    let mut buffer = vec![0; size];
    let info = reader.next_frame(&mut buffer).map_err(|_| ())?;
    if info.width != expect_w || info.height != expect_h || info.color_type != png::ColorType::Rgba {
        return Err(());
    }
    let count = info.buffer_size();
    if info.line_size != expect_w as usize * 4 || count != expect_w as usize * expect_h as usize * 4 {
        return Err(());
    }
    buffer.truncate(count);
    Ok(buffer)
}

fn decode_jpeg(expect_w: u32, expect_h: u32, bytes: &[u8]) -> Result<Vec<u8>, ()> {
    let mut decoder = jpeg_decoder::Decoder::new(Cursor::new(bytes));
    let pixels = decoder.decode().map_err(|_| ())?;
    let info = decoder.info().ok_or(())?;
    if info.width as u32 != expect_w || info.height as u32 != expect_h {
        return Err(());
    }
    if info.pixel_format != jpeg_decoder::PixelFormat::RGB24 {
        return Err(());
    }
    let mut rgba = vec![255; expect_w as usize * expect_h as usize * 4];
    let mut source = 0;
    let mut dest = 0;
    while source + 2 < pixels.len() && dest + 3 < rgba.len() {
        rgba[dest] = pixels[source];
        rgba[dest + 1] = pixels[source + 1];
        rgba[dest + 2] = pixels[source + 2];
        source += 3;
        dest += 4;
    }
    Ok(rgba)
}

fn decode(table: &Table, image: usize, tier: usize) -> Result<(u32, u32, Vec<u8>), ()> {
    let (width, height, bytes) = entry(table, image, tier)?;
    if bytes.len() >= 8 && bytes[0] == 0x89 && bytes[1] == b'P' {
        Ok((width, height, decode_png(width, height, bytes)?))
    } else if bytes.len() >= 2 && bytes[0] == 0xff && bytes[1] == 0xd8 {
        Ok((width, height, decode_jpeg(width, height, bytes)?))
    } else {
        Err(())
    }
}

fn gpu_image(width: u32, height: u32, data: Vec<u8>) -> Image {
    let mut image = Image::new(
        Extent3d { width, height, depth_or_array_layers: 1 },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::nearest();
    image
}

fn anchor_at(x: u32, y: u32, tier: usize) -> Vec2 {
    let (tier_w, tier_h) = TIERS[tier];
    let px_x = px(x, tier_w, MASTER_W) as f32;
    let px_y = px(y, tier_h, MASTER_H) as f32;
    Vec2::new(px_x - tier_w as f32 * 0.5, tier_h as f32 * 0.5 - px_y)
}

fn fit(
    mut commands: Commands,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut images: ResMut<Assets<Image>>,
    mut fonts: ResMut<Assets<Font>>,
    mut live: ResMut<Live>,
    mut sprites: Query<(&Mark, &mut Sprite, &mut Transform), Without<Text2d>>,
    mut texts: Query<(&Mark, &Shift, &mut Transform, &mut TextFont, &mut TextBounds), With<Text2d>>,
    mut serif_handle: Local<Option<Handle<Font>>>,
    mut sans_handle: Local<Option<Handle<Font>>>,
) {
    let Ok(window) = windows.single() else {
        return;
    };
    let width = window.physical_width();
    let height = window.physical_height();
    if width < 1 || height < 1 {
        return;
    }
    let tier = pick(width, height);
    if live.tier == tier && !sprites.is_empty() {
        return;
    }
    let Ok(table) = table() else {
        std::process::exit(1);
    };
    let serif = if let Some(handle) = serif_handle.clone() {
        handle
    } else {
        let created = fonts.add(Font::from_bytes(KING.to_vec()));
        *serif_handle = Some(created.clone());
        created
    };
    let sans = if let Some(handle) = sans_handle.clone() {
        handle
    } else {
        let created = fonts.add(Font::from_bytes(KING.to_vec()));
        *sans_handle = Some(created.clone());
        created
    };
    let mut frames = Vec::new();
    for image in 0..table.images {
        let Ok((frame_w, frame_h, pixels)) = decode(&table, image, tier) else {
            std::process::exit(1);
        };
        frames.push((frame_w, frame_h, images.add(gpu_image(frame_w, frame_h, pixels))));
    }
    for id in live.ids.drain(..) {
        images.remove(id);
    }
    live.tier = tier;
    live.ids = frames.iter().map(|(_, _, handle)| handle.id()).collect();
    let laid_font = fontdue::Font::from_bytes(KING, fontdue::FontSettings::default()).ok();
    if sprites.is_empty() && texts.is_empty() {
        for (index, slot) in SLOTS.iter().enumerate() {
            let mark = Mark(index as u8);
            if let Some(text) = slot.text {
                let anchor = if slot.align == 1 { Anchor::CENTER_LEFT } else { Anchor::CENTER };
                let justify = if slot.align == 1 { Justify::Left } else { Justify::Center };
                let chosen = if slot.face == 0 { serif.clone() } else { sans.clone() };
                let parts = if let Some(font) = laid_font.as_ref() {
                    pieces(font, text, slot.font as f32, slot.gap as f32)
                } else {
                    vec![(text, 0.0)]
                };
                for (word, offset) in parts {
                    let origin = if slot.align == 1 { slot.x + offset as u32 } else { slot.x };
                    let point = anchor_at(origin, slot.y, tier);
                    commands.spawn((
                        Text2d::new(word),
                        TextFont::from_font_size(px(slot.font, TIERS[tier].0, MASTER_W) as f32).with_font(chosen.clone()),
                        TextColor(Color::srgb(0.929, 0.937, 0.961)),
                        TextLayout::new(justify, LineBreak::NoWrap),
                        TextBounds { width: Some(px(slot.w, TIERS[tier].0, MASTER_W) as f32), height: None },
                        anchor,
                        Transform::from_xyz(point.x, point.y, slot.z),
                        mark,
                        Shift(offset as u32),
                    ));
                }
            } else if let Some(image) = slot.image {
                let (_, _, image_handle) = &frames[image as usize];
                let draw_w = px(slot.w, TIERS[tier].0, MASTER_W) as f32;
                let draw_h = px(slot.h, TIERS[tier].1, MASTER_H) as f32;
                let point = anchor_at(slot.x, slot.y, tier);
                commands.spawn((
                    Sprite {
                        image: image_handle.clone(),
                        custom_size: Some(Vec2::new(draw_w, draw_h)),
                        ..default()
                    },
                    Transform::from_xyz(point.x, point.y, slot.z),
                    mark,
                ));
            }
        }
        return;
    }
    for (mark, mut sprite, mut transform) in &mut sprites {
        let slot = &SLOTS[mark.0 as usize];
        let Some(image) = slot.image else {
            continue;
        };
        let draw_w = px(slot.w, TIERS[tier].0, MASTER_W) as f32;
        let draw_h = px(slot.h, TIERS[tier].1, MASTER_H) as f32;
        let (_, _, image_handle) = &frames[image as usize];
        sprite.image = image_handle.clone();
        sprite.custom_size = Some(Vec2::new(draw_w, draw_h));
        let point = anchor_at(slot.x, slot.y, tier);
        transform.translation = Vec3::new(point.x, point.y, slot.z);
    }
    for (mark, shift, mut transform, mut font, mut bounds) in &mut texts {
        let slot = &SLOTS[mark.0 as usize];
        let origin = if slot.align == 1 { slot.x + shift.0 } else { slot.x };
        let point = anchor_at(origin, slot.y, tier);
        transform.translation = Vec3::new(point.x, point.y, slot.z);
        font.font_size = (px(slot.font, TIERS[tier].0, MASTER_W) as f32).into();
        bounds.width = Some(px(slot.w, TIERS[tier].0, MASTER_W) as f32);
    }
}

fn leave(keys: Res<ButtonInput<KeyCode>>) {
    if keys.just_pressed(KeyCode::Escape) {
        std::process::exit(0);
    }
}

fn blit(dest: &mut [u8], dest_w: i32, dest_h: i32, x: i32, y: i32, src: &[u8], src_w: i32, src_h: i32) {
    for row in 0..src_h {
        let dy = y + row;
        if dy < 0 || dy >= dest_h {
            continue;
        }
        for col in 0..src_w {
            let dx = x + col;
            if dx < 0 || dx >= dest_w {
                continue;
            }
            let si = ((row as usize * src_w as usize) + col as usize) * 4;
            let di = ((dy as usize * dest_w as usize) + dx as usize) * 4;
            let alpha = src[si + 3] as u32;
            if alpha == 0 {
                continue;
            }
            if alpha == 255 {
                dest[di] = src[si];
                dest[di + 1] = src[si + 1];
                dest[di + 2] = src[si + 2];
                dest[di + 3] = 255;
                continue;
            }
            let inv = 255 - alpha;
            dest[di] = ((src[si] as u32 * alpha + dest[di] as u32 * inv) / 255) as u8;
            dest[di + 1] = ((src[si + 1] as u32 * alpha + dest[di + 1] as u32 * inv) / 255) as u8;
            dest[di + 2] = ((src[si + 2] as u32 * alpha + dest[di + 2] as u32 * inv) / 255) as u8;
            dest[di + 3] = 255;
        }
    }
}

fn pieces<'a>(font: &fontdue::Font, text: &'a str, size: f32, gap: f32) -> Vec<(&'a str, f32)> {
    let mut laid = Vec::new();
    let mut cursor = 0.0;
    let mut first = true;
    for word in text.split(' ') {
        if word.is_empty() {
            continue;
        }
        if !first {
            cursor += gap;
        }
        first = false;
        laid.push((word, cursor));
        for ch in word.chars() {
            cursor += font.metrics(ch, size).advance_width;
        }
    }
    laid
}

fn stamp(dest: &mut [u8], dest_w: i32, dest_h: i32, font: &fontdue::Font, text: &str, x: f32, y: f32, size: f32, align: u8) {
    let Some(metrics) = font.horizontal_line_metrics(size) else {
        return;
    };
    let lines: Vec<&str> = text.split('\n').collect();
    let block = metrics.ascent - metrics.descent + metrics.new_line_size * (lines.len().saturating_sub(1) as f32);
    let mut baseline = y - block * 0.5 + metrics.ascent;
    for line in lines {
        let mut width = 0.0;
        for ch in line.chars() {
            width += font.metrics(ch, size).advance_width;
        }
        let mut pen = if align == 1 { x } else { x - width * 0.5 };
        for ch in line.chars() {
            let (glyph, bitmap) = font.rasterize(ch, size);
            let origin_x = pen as i32 + glyph.xmin;
            let origin_y = baseline as i32 - glyph.ymin - glyph.height as i32;
            for row in 0..glyph.height {
                for col in 0..glyph.width {
                    let coverage = bitmap[row * glyph.width + col] as u32;
                    if coverage == 0 {
                        continue;
                    }
                    let dx = origin_x + col as i32;
                    let dy = origin_y + row as i32;
                    if dx < 0 || dy < 0 || dx >= dest_w || dy >= dest_h {
                        continue;
                    }
                    let di = ((dy as usize * dest_w as usize) + dx as usize) * 4;
                    let inv = 255 - coverage;
                    dest[di] = ((237 * coverage + dest[di] as u32 * inv) / 255) as u8;
                    dest[di + 1] = ((239 * coverage + dest[di + 1] as u32 * inv) / 255) as u8;
                    dest[di + 2] = ((245 * coverage + dest[di + 2] as u32 * inv) / 255) as u8;
                    dest[di + 3] = 255;
                }
            }
            pen += glyph.advance_width;
        }
        baseline += metrics.new_line_size;
    }
}

fn fit_image(src: &[u8], src_w: u32, src_h: u32, dst_w: u32, dst_h: u32) -> Vec<u8> {
    let mut dst = vec![0; dst_w as usize * dst_h as usize * 4];
    for y in 0..dst_h {
        let sy = ((y as u64 * src_h as u64) / dst_h as u64) as usize;
        let row = sy * src_w as usize;
        for x in 0..dst_w {
            let sx = ((x as u64 * src_w as u64) / dst_w as u64) as usize;
            let si = (row + sx) * 4;
            let di = (y as usize * dst_w as usize + x as usize) * 4;
            dst[di] = src[si];
            dst[di + 1] = src[si + 1];
            dst[di + 2] = src[si + 2];
            dst[di + 3] = src[si + 3];
        }
    }
    dst
}

fn preview() -> Result<(), ()> {
    let table = table()?;
    let (tier_w, tier_h) = TIERS[0];
    let mut frame = vec![0; tier_w as usize * tier_h as usize * 4];
    for slot in SLOTS {
        let Some(image) = slot.image else {
            continue;
        };
        let (width, height, pixels) = decode(&table, image as usize, 0)?;
        let draw_w = px(slot.w, tier_w, MASTER_W);
        let draw_h = px(slot.h, tier_h, MASTER_H);
        let scaled = if draw_w != width || draw_h != height {
            Some(fit_image(&pixels, width, height, draw_w, draw_h))
        } else {
            None
        };
        let (src, sw, sh) = if let Some(image) = scaled.as_ref() {
            (image.as_slice(), draw_w, draw_h)
        } else {
            (pixels.as_slice(), width, height)
        };
        let center_x = px(slot.x, tier_w, MASTER_W) as i32;
        let center_y = px(slot.y, tier_h, MASTER_H) as i32;
        blit(
            &mut frame,
            tier_w as i32,
            tier_h as i32,
            center_x - sw as i32 / 2,
            center_y - sh as i32 / 2,
            src,
            sw as i32,
            sh as i32,
        );
    }
    let serif = fontdue::Font::from_bytes(KING, fontdue::FontSettings::default()).map_err(|_| ())?;
    let sans = fontdue::Font::from_bytes(KING, fontdue::FontSettings::default()).map_err(|_| ())?;
    for slot in SLOTS {
        let Some(text) = slot.text else {
            continue;
        };
        let font = if slot.face == 0 { &serif } else { &sans };
        for (word, offset) in pieces(font, text, slot.font as f32, slot.gap as f32) {
            let origin = if slot.align == 1 { slot.x as f32 + offset } else { slot.x as f32 };
            stamp(
                &mut frame,
                tier_w as i32,
                tier_h as i32,
                font,
                word,
                origin,
                px(slot.y, tier_h, MASTER_H) as f32,
                px(slot.font, tier_w, MASTER_W) as f32,
                slot.align,
            );
        }
    }
    std::fs::create_dir_all("Preview").map_err(|_| ())?;
    let file = std::fs::File::create("Preview/15360x8640.png").map_err(|_| ())?;
    let mut encoder = png::Encoder::new(file, tier_w, tier_h);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    let mut writer = encoder.write_header().map_err(|_| ())?;
    writer.write_image_data(&frame).map_err(|_| ())?;
    Ok(())
}
