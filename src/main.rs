use bevy::asset::{AssetMetaCheck, AssetPlugin};
use bevy::camera::Camera2d;
use bevy::input::ButtonInput;
use bevy::input::keyboard::KeyCode;
use bevy::prelude::*;
use bevy::sprite::Anchor;
use bevy::text::{Justify, LineBreak, TextBounds, TextLayout};
use bevy::window::{PresentMode, PrimaryWindow, WindowResolution};

const DESIGN_W: f32 = 1920.0;
const DESIGN_H: f32 = 1080.0;

struct Slot {
    image: Option<&'static str>,
    text: Option<&'static str>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    font: f32,
    z: f32,
    cover: bool,
    left: bool,
}

const SLOTS: [Slot; 18] = [
    Slot { image: Some("background.ktx2"), text: None, x: 960.0, y: 540.0, w: 1920.0, h: 1080.0, font: 0.0, z: 0.0, cover: true, left: false },
    Slot { image: Some("card.ktx2"), text: None, x: 960.0, y: 560.0, w: 1760.0, h: 820.0, font: 0.0, z: 1.0, cover: false, left: false },
    Slot { image: Some("plate.ktx2"), text: None, x: 250.0, y: 390.0, w: 220.0, h: 220.0, font: 0.0, z: 2.0, cover: false, left: false },
    Slot { image: Some("flask.ktx2"), text: None, x: 250.0, y: 390.0, w: 112.0, h: 112.0, font: 0.0, z: 3.0, cover: false, left: false },
    Slot { image: None, text: Some("Laboratory"), x: 400.0, y: 330.0, w: 760.0, h: 0.0, font: 58.0, z: 4.0, cover: false, left: true },
    Slot { image: None, text: Some("Distill your ideas into projects of your own making,\nfrom raw thought to finished craft"), x: 400.0, y: 500.0, w: 1280.0, h: 0.0, font: 22.0, z: 4.0, cover: false, left: true },
    Slot { image: Some("plate.ktx2"), text: None, x: 500.0, y: 760.0, w: 150.0, h: 150.0, font: 0.0, z: 2.0, cover: false, left: false },
    Slot { image: Some("cpu.ktx2"), text: None, x: 500.0, y: 760.0, w: 78.0, h: 78.0, font: 0.0, z: 3.0, cover: false, left: false },
    Slot { image: None, text: Some("Operating System"), x: 500.0, y: 852.0, w: 360.0, h: 0.0, font: 18.0, z: 4.0, cover: false, left: false },
    Slot { image: Some("plate.ktx2"), text: None, x: 920.0, y: 760.0, w: 150.0, h: 150.0, font: 0.0, z: 2.0, cover: false, left: false },
    Slot { image: Some("terminal.ktx2"), text: None, x: 920.0, y: 760.0, w: 78.0, h: 78.0, font: 0.0, z: 3.0, cover: false, left: false },
    Slot { image: None, text: Some("Command Line Interface"), x: 920.0, y: 852.0, w: 420.0, h: 0.0, font: 18.0, z: 4.0, cover: false, left: false },
    Slot { image: Some("plate.ktx2"), text: None, x: 1340.0, y: 760.0, w: 150.0, h: 150.0, font: 0.0, z: 2.0, cover: false, left: false },
    Slot { image: Some("window.ktx2"), text: None, x: 1340.0, y: 760.0, w: 78.0, h: 78.0, font: 0.0, z: 3.0, cover: false, left: false },
    Slot { image: None, text: Some("Graphical User Interface"), x: 1340.0, y: 852.0, w: 440.0, h: 0.0, font: 18.0, z: 4.0, cover: false, left: false },
    Slot { image: Some("plate.ktx2"), text: None, x: 1680.0, y: 700.0, w: 210.0, h: 210.0, font: 0.0, z: 2.0, cover: false, left: false },
    Slot { image: Some("rocket.ktx2"), text: None, x: 1680.0, y: 688.0, w: 112.0, h: 112.0, font: 0.0, z: 3.0, cover: false, left: false },
    Slot { image: None, text: Some("Launch"), x: 1680.0, y: 822.0, w: 260.0, h: 0.0, font: 24.0, z: 4.0, cover: false, left: false },
];

#[derive(Component)]
struct Placed(usize);

fn main() {
    App::new()
        .add_plugins(
            DefaultPlugins
                .set(AssetPlugin {
                    file_path: "Resources".to_string(),
                    meta_check: AssetMetaCheck::Never,
                    ..default()
                })
                .set(WindowPlugin {
                    primary_window: Some(Window {
                        title: "Laboratory".into(),
                        resolution: WindowResolution::new(1600, 900),
                        present_mode: PresentMode::Fifo,
                        ..default()
                    }),
                    ..default()
                }),
        )
        .insert_resource(ClearColor(Color::BLACK))
        .add_systems(Startup, spawn)
        .add_systems(Update, (place, leave))
        .run();
}

fn spawn(mut commands: Commands, assets: Res<AssetServer>) {
    commands.spawn(Camera2d);
    let font = assets.load("KingQueen.ttf");
    for (index, slot) in SLOTS.iter().enumerate() {
        let transform = Transform::from_xyz(0.0, 0.0, slot.z);
        let placed = Placed(index);
        if let Some(text) = slot.text {
            let anchor = if slot.left { Anchor::CENTER_LEFT } else { Anchor::TOP_CENTER };
            commands.spawn((
                Text2d::new(text),
                TextFont::from_font_size(slot.font).with_font(font.clone()),
                TextColor(Color::srgb(0.929, 0.937, 0.961)),
                TextLayout::new(if slot.left { Justify::Left } else { Justify::Center }, LineBreak::WordBoundary),
                TextBounds { width: Some(slot.w), height: None },
                anchor,
                transform,
                placed,
            ));
        } else if let Some(image) = slot.image {
            commands.spawn((
                Sprite {
                    image: assets.load(image),
                    custom_size: Some(Vec2::new(slot.w, slot.h)),
                    ..default()
                },
                transform,
                placed,
            ));
        }
    }
}

fn place(
    windows: Query<&Window, With<PrimaryWindow>>,
    mut seen: Local<Vec2>,
    mut sprites: Query<(&Placed, &mut Transform, &mut Sprite), Without<Text2d>>,
    mut texts: Query<(&Placed, &mut Transform, &mut TextFont, &mut TextBounds), With<Text2d>>,
) {
    let Ok(window) = windows.single() else {
        return;
    };
    let ww = window.width();
    let wh = window.height();
    if ww < 1.0 || wh < 1.0 {
        return;
    }
    let size = Vec2::new(ww, wh);
    if *seen == size {
        return;
    }
    *seen = size;
    let fit = (ww / DESIGN_W).min(wh / DESIGN_H);
    let cover = (ww / DESIGN_W).max(wh / DESIGN_H);
    for (Placed(index), mut transform, mut sprite) in &mut sprites {
        let slot = &SLOTS[*index];
        let scale = if slot.cover { cover } else { fit };
        transform.translation = Vec3::new(world_x(slot.x, scale, slot.cover), world_y(slot.y, scale, slot.cover), slot.z);
        sprite.custom_size = Some(Vec2::new(slot.w * scale, slot.h * scale));
    }
    for (Placed(index), mut transform, mut font, mut bounds) in &mut texts {
        let slot = &SLOTS[*index];
        transform.translation = Vec3::new(world_x(slot.x, fit, false), world_y(slot.y, fit, false), slot.z);
        font.font_size = (slot.font * fit).into();
        bounds.width = Some(slot.w * fit);
    }
}

fn world_x(x: f32, scale: f32, cover: bool) -> f32 {
    if cover { 0.0 } else { (x - DESIGN_W * 0.5) * scale }
}

fn world_y(y: f32, scale: f32, cover: bool) -> f32 {
    if cover { 0.0 } else { (DESIGN_H * 0.5 - y) * scale }
}

fn leave(keys: Res<ButtonInput<KeyCode>>) {
    if keys.just_pressed(KeyCode::Escape) {
        std::process::exit(0);
    }
}
