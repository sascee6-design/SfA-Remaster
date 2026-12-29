use std::time::{Duration, Instant};

use bevy::a11y::AccessibilityPlugin;
use bevy::app::{App, Startup, TaskPoolPlugin, Update};
use bevy::asset::{AssetPlugin, Assets, RenderAssetUsages};
use bevy::camera::{Camera, Camera2d, CameraPlugin, ClearColorConfig};
use bevy::camera::visibility::Visibility;
use bevy::color::Color;
use bevy::core_pipeline::CorePipelinePlugin;
use bevy::diagnostic::FrameCountPlugin;
use bevy::ecs::component::Component;
use bevy::ecs::query::{Has, With, Without};
use bevy::ecs::resource::Resource;
use bevy::ecs::system::{Commands, Query, Res, ResMut, Single};
use bevy::image::{
    CompressedImageFormats, Image, ImageFilterMode, ImageFormat, ImagePlugin, ImageSampler,
    ImageSamplerDescriptor, ImageType,
};
use bevy::input::keyboard::KeyCode;
use bevy::input::{ButtonInput, InputPlugin};
use bevy::math::Vec2;
use bevy::mesh::MeshPlugin;
use bevy::render::RenderPlugin;
use bevy::render::view::Msaa;
use bevy::sprite::{Sprite, SpritePlugin};
use bevy::sprite_render::SpriteRenderPlugin;
use bevy::time::TimePlugin;
use bevy::transform::TransformPlugin;
use bevy::transform::components::Transform;
use bevy::window::{
    ExitCondition, MonitorSelection, PrimaryWindow, Window, WindowMode, WindowPlugin,
};
use bevy::winit::{UpdateMode, WinitPlugin, WinitSettings};

use crate::Quad;

const SLIDE_SPEED: f32 = 3.4;
// Longest animation step, so that a stalled frame cannot skip the slide.
const MAX_STEP_SECS: f32 = 0.05;
const EXIT_HOLD: Duration = Duration::from_secs(7);
const IDLE: Duration = Duration::from_secs(60);
// How often a held Escape is checked. A constant: every change of the update mode forces a redraw.
const HOLD_TICK: Duration = Duration::from_millis(250);
// Shaders and textures reach the GPU over the first frames; an idle loop would leave the window black.
const WARMUP: Duration = Duration::from_secs(1);

#[derive(Resource)]
struct Scene {
    textures: &'static [&'static [u8]],
    quads: &'static [Quad],
}

#[derive(Resource)]
struct Menu {
    open: bool,
    progress: f32,
    size: Vec2,
    started: Instant,
    last: Instant,
    esc_since: Option<Instant>,
}

#[derive(Component)]
struct Panel;

#[derive(Component)]
struct Rect(Quad);

/// The one-pixel line on the panel's right side.
#[derive(Component)]
struct Edge;

pub fn run(textures: &'static [&'static [u8]], quads: &'static [Quad]) {
    let now = Instant::now();
    let menu = Menu { open: true, progress: 1.0, size: Vec2::ZERO, started: now, last: now, esc_since: None };

    App::new()
        .insert_resource(Scene { textures, quads })
        .insert_resource(menu)
        .insert_resource(WinitSettings::continuous())
        .add_plugins((
            TaskPoolPlugin::default(),
            FrameCountPlugin,
            TimePlugin,
            TransformPlugin,
            InputPlugin,
            WindowPlugin {
                primary_window: Some(Window {
                    title: String::from("blackscreen"),
                    mode: WindowMode::BorderlessFullscreen(MonitorSelection::Current),
                    decorations: false,
                    ..Window::default()
                }),
                primary_cursor_options: None,
                exit_condition: ExitCondition::DontExit,
                close_when_requested: false,
            },
            AccessibilityPlugin,
            AssetPlugin::default(),
        ))
        .add_plugins((
            WinitPlugin::default(),
            RenderPlugin::default(),
            ImagePlugin::default(),
            MeshPlugin,
            CameraPlugin,
            CorePipelinePlugin,
            SpritePlugin,
            SpriteRenderPlugin,
        ))
        .add_systems(Startup, setup)
        .add_systems(Update, tick)
        .run();
}

fn texture(bytes: &[u8]) -> Image {
    Image::from_buffer(
        bytes,
        ImageType::Format(ImageFormat::Ktx2),
        CompressedImageFormats::BC,
        true,
        ImageSampler::Descriptor(ImageSamplerDescriptor {
            mipmap_filter: ImageFilterMode::Linear,
            anisotropy_clamp: 16,
            ..ImageSamplerDescriptor::linear()
        }),
        RenderAssetUsages::RENDER_WORLD,
    )
    .expect("embedded KTX2 texture")
}

fn setup(mut commands: Commands, mut images: ResMut<Assets<Image>>, scene: Res<Scene>) {
    commands.spawn((
        Camera2d,
        Camera { clear_color: ClearColorConfig::Custom(Color::BLACK), ..Camera::default() },
        Msaa::Off,
    ));

    let handles: Vec<_> = scene.textures.iter().map(|bytes| images.add(texture(bytes))).collect();

    commands.spawn((Panel, Transform::default(), Visibility::Visible)).with_children(|panel| {
        for (depth, quad) in (1..).zip(scene.quads) {
            panel.spawn((
                Rect(*quad),
                Sprite { image: handles[quad.texture].clone(), ..Sprite::default() },
                Transform::from_xyz(0.0, 0.0, depth as f32),
            ));
        }
        panel.spawn((
            Edge,
            Rect(scene.quads[0]),
            Sprite::from_color(Color::srgba(1.0, 1.0, 1.0, 0.18), Vec2::ONE),
            Transform::from_xyz(0.0, 0.0, 1.5),
        ));
    });
}

fn tick(
    keys: Res<ButtonInput<KeyCode>>,
    scene: Res<Scene>,
    window: Single<&Window, With<PrimaryWindow>>,
    mut menu: ResMut<Menu>,
    mut winit: ResMut<WinitSettings>,
    mut panel: Single<&mut Transform, With<Panel>>,
    mut rects: Query<(&Rect, &mut Sprite, &mut Transform, Has<Edge>), Without<Panel>>,
) {
    // Not Bevy's `Time`: it is stamped by the previous render, so after a sleep it is the whole sleep old.
    let now = Instant::now();
    // The first frame after a sleep must not count the sleep as animation time.
    let dt = if winit.focused_mode == UpdateMode::Continuous { (now - menu.last).as_secs_f32().min(MAX_STEP_SECS) } else { 0.0 };

    menu.open ^= keys.just_pressed(KeyCode::F1);
    menu.esc_since = keys.pressed(KeyCode::Escape).then(|| menu.esc_since.unwrap_or(now));
    if menu.esc_since.is_some_and(|since| now - since >= EXIT_HOLD) {
        std::process::exit(0);
    }

    let target = f32::from(u8::from(menu.open));
    let step = dt * SLIDE_SPEED;
    let progress = menu.progress + (target - menu.progress).clamp(-step, step);
    let size = window.size();
    let resized = size != menu.size;

    // The window reaches its fullscreen size after startup, so layout follows the window.
    if resized {
        for (&Rect(q), mut sprite, mut transform, edge) in &mut rects {
            let (min, extent) = (Vec2::new(q.x, q.y) * size, Vec2::new(q.w, q.h) * size);
            let (width, center_x) = if edge {
                (1.0, min.x + extent.x - 0.5)
            } else {
                (extent.x, min.x + extent.x * 0.5)
            };
            sprite.custom_size = Some(Vec2::new(width, extent.y));
            transform.translation.x = center_x;
            transform.translation.y = size.y * 0.5 - min.y - extent.y * 0.5;
        }
    }
    if resized || progress != menu.progress {
        let eased = progress * progress * (3.0 - 2.0 * progress);
        panel.translation.x = -size.x * 0.5 - scene.quads[0].w * size.x * (1.0 - eased);
    }

    // Render continuously only while something moves; a held Escape just needs a slow tick.
    let mode = if progress != target || now - menu.started < WARMUP {
        UpdateMode::Continuous
    } else {
        UpdateMode::reactive_low_power(if menu.esc_since.is_some() { HOLD_TICK } else { IDLE })
    };
    if winit.focused_mode != mode {
        winit.focused_mode = mode;
        winit.unfocused_mode = mode;
    }
    (menu.progress, menu.size, menu.last) = (progress, size, now);
}
