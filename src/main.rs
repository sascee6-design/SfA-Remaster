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
    #[allow(dead_code)]
    h: u32,
    font: u32,
    z: f32,
    left: bool,
}

const SLOTS: [Slot; 18] = [
    Slot { image: Some(0), text: None, x: 7680, y: 4320, w: 15360, h: 8640, font: 0, z: 0.0, left: false },
    Slot { image: Some(1), text: None, x: 7680, y: 4480, w: 14080, h: 6560, font: 0, z: 1.0, left: false },
    Slot { image: Some(2), text: None, x: 2000, y: 3120, w: 1760, h: 1760, font: 0, z: 2.0, left: false },
    Slot { image: Some(5), text: None, x: 2000, y: 3120, w: 896, h: 896, font: 0, z: 3.0, left: false },
    Slot { image: None, text: Some("Laboratory"), x: 3200, y: 2640, w: 6080, h: 0, font: 464, z: 4.0, left: true },
    Slot { image: None, text: Some("Distill your ideas into projects of your own making,\nfrom raw thought to finished craft"), x: 3200, y: 4000, w: 10240, h: 0, font: 176, z: 4.0, left: true },
    Slot { image: Some(3), text: None, x: 4000, y: 6080, w: 1200, h: 1200, font: 0, z: 2.0, left: false },
    Slot { image: Some(6), text: None, x: 4000, y: 6080, w: 624, h: 624, font: 0, z: 3.0, left: false },
    Slot { image: None, text: Some("Operating System"), x: 4000, y: 6816, w: 2880, h: 0, font: 144, z: 4.0, left: false },
    Slot { image: Some(3), text: None, x: 7360, y: 6080, w: 1200, h: 1200, font: 0, z: 2.0, left: false },
    Slot { image: Some(7), text: None, x: 7360, y: 6080, w: 624, h: 624, font: 0, z: 3.0, left: false },
    Slot { image: None, text: Some("Command Line Interface"), x: 7360, y: 6816, w: 3360, h: 0, font: 144, z: 4.0, left: false },
    Slot { image: Some(3), text: None, x: 10720, y: 6080, w: 1200, h: 1200, font: 0, z: 2.0, left: false },
    Slot { image: Some(8), text: None, x: 10720, y: 6080, w: 624, h: 624, font: 0, z: 3.0, left: false },
    Slot { image: None, text: Some("Graphical User Interface"), x: 10720, y: 6816, w: 3520, h: 0, font: 144, z: 4.0, left: false },
    Slot { image: Some(4), text: None, x: 13440, y: 5600, w: 1680, h: 1680, font: 0, z: 2.0, left: false },
    Slot { image: Some(9), text: None, x: 13440, y: 5504, w: 896, h: 896, font: 0, z: 3.0, left: false },
    Slot { image: None, text: Some("Launch"), x: 13440, y: 6576, w: 2080, h: 0, font: 192, z: 4.0, left: false },
];

#[derive(Component)]
struct Mark(u8);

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
    mut texts: Query<(&Mark, &mut Transform, &mut TextFont, &mut TextBounds), With<Text2d>>,
    mut font_handle: Local<Option<Handle<Font>>>,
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
    let handle = if let Some(handle) = font_handle.clone() {
        handle
    } else {
        let created = fonts.add(Font::from_bytes(table.font.to_vec()));
        *font_handle = Some(created.clone());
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
    if sprites.is_empty() && texts.is_empty() {
        for (index, slot) in SLOTS.iter().enumerate() {
            let point = anchor_at(slot.x, slot.y, tier);
            let transform = Transform::from_xyz(point.x, point.y, slot.z);
            let mark = Mark(index as u8);
            if let Some(text) = slot.text {
                let anchor = if slot.left { Anchor::CENTER_LEFT } else { Anchor::TOP_CENTER };
                let justify = if slot.left { Justify::Left } else { Justify::Center };
                commands.spawn((
                    Text2d::new(text),
                    TextFont::from_font_size(px(slot.font, TIERS[tier].0, MASTER_W) as f32).with_font(handle.clone()),
                    TextColor(Color::srgb(0.929, 0.937, 0.961)),
                    TextLayout::new(justify, LineBreak::WordBoundary),
                    TextBounds { width: Some(px(slot.w, TIERS[tier].0, MASTER_W) as f32), height: None },
                    anchor,
                    transform,
                    mark,
                ));
            } else if let Some(image) = slot.image {
                let (frame_w, frame_h, image_handle) = &frames[image as usize];
                commands.spawn((
                    Sprite {
                        image: image_handle.clone(),
                        custom_size: Some(Vec2::new(*frame_w as f32, *frame_h as f32)),
                        ..default()
                    },
                    transform,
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
        let (frame_w, frame_h, image_handle) = &frames[image as usize];
        sprite.image = image_handle.clone();
        sprite.custom_size = Some(Vec2::new(*frame_w as f32, *frame_h as f32));
        let point = anchor_at(slot.x, slot.y, tier);
        transform.translation = Vec3::new(point.x, point.y, slot.z);
    }
    for (mark, mut transform, mut font, mut bounds) in &mut texts {
        let slot = &SLOTS[mark.0 as usize];
        let point = anchor_at(slot.x, slot.y, tier);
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

fn stamp(dest: &mut [u8], dest_w: i32, dest_h: i32, font: &fontdue::Font, text: &str, x: f32, y: f32, size: f32, left: bool) {
    let Some(metrics) = font.horizontal_line_metrics(size) else {
        return;
    };
    let lines: Vec<&str> = text.split('\n').collect();
    let block = metrics.ascent - metrics.descent + metrics.new_line_size * (lines.len().saturating_sub(1) as f32);
    let mut baseline = if left { y - block * 0.5 + metrics.ascent } else { y + metrics.ascent };
    for line in lines {
        let mut width = 0.0;
        for ch in line.chars() {
            width += font.metrics(ch, size).advance_width;
        }
        let mut pen = if left { x } else { x - width * 0.5 };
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

fn preview() -> Result<(), ()> {
    let table = table()?;
    let (tier_w, tier_h) = TIERS[0];
    let mut frame = vec![0; tier_w as usize * tier_h as usize * 4];
    for slot in SLOTS {
        let Some(image) = slot.image else {
            continue;
        };
        let (width, height, pixels) = decode(&table, image as usize, 0)?;
        let center_x = px(slot.x, tier_w, MASTER_W) as i32;
        let center_y = px(slot.y, tier_h, MASTER_H) as i32;
        blit(
            &mut frame,
            tier_w as i32,
            tier_h as i32,
            center_x - width as i32 / 2,
            center_y - height as i32 / 2,
            &pixels,
            width as i32,
            height as i32,
        );
    }
    let font = fontdue::Font::from_bytes(table.font, fontdue::FontSettings::default()).map_err(|_| ())?;
    for slot in SLOTS {
        let Some(text) = slot.text else {
            continue;
        };
        stamp(
            &mut frame,
            tier_w as i32,
            tier_h as i32,
            &font,
            text,
            px(slot.x, tier_w, MASTER_W) as f32,
            px(slot.y, tier_h, MASTER_H) as f32,
            px(slot.font, tier_w, MASTER_W) as f32,
            slot.left,
        );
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
