use std::time::Duration;

use bevy::a11y::AccessibilityPlugin;
use bevy::app::{App, Startup, TaskPoolPlugin, Update};
use bevy::asset::{AssetPlugin, Assets, Handle, RenderAssetUsages};
use bevy::camera::visibility::Visibility;
use bevy::camera::{Camera, Camera2d, CameraPlugin, ClearColor, ClearColorConfig};
use bevy::color::Color;
use bevy::core_pipeline::CorePipelinePlugin;
use bevy::diagnostic::FrameCountPlugin;
use bevy::ecs::component::Component;
use bevy::ecs::query::With;
use bevy::ecs::resource::Resource;
use bevy::ecs::system::{Commands, Res, ResMut, Single};
use bevy::image::{
    CompressedImageFormats, Image, ImageFilterMode, ImageFormat, ImagePlugin, ImageSampler,
    ImageSamplerDescriptor, ImageType,
};
use bevy::input::keyboard::KeyCode;
use bevy::input::{ButtonInput, InputPlugin};
use bevy::math::{Vec2, Vec3};
use bevy::mesh::MeshPlugin;
use bevy::render::pipelined_rendering::PipelinedRenderingPlugin;
use bevy::render::RenderPlugin;
use bevy::sprite::{Sprite, SpritePlugin};
use bevy::sprite_render::SpriteRenderPlugin;
use bevy::time::{Time, TimePlugin};
use bevy::transform::components::Transform;
use bevy::transform::TransformPlugin;
use bevy::window::{
    ExitCondition, MonitorSelection, PresentMode, PrimaryWindow, Window, WindowMode,
    WindowPlugin,
};
use bevy::winit::{UpdateMode, WinitPlugin, WinitSettings};

use crate::{ScenePack, SpriteDesc};

const SLIDE_SPEED: f32 = 3.4;
const EXIT_HOLD_SECS: f32 = 7.0;
const IDLE_WAIT: Duration = Duration::from_secs(60);
const MAX_CACHED_TEXTURES: usize = 16;

#[derive(Component)]
struct MenuPanel;

#[derive(Resource)]
struct AppScene(ScenePack);

#[repr(C, align(32))]
#[derive(Resource)]
struct MenuState {
    target: f32,
    progress: f32,
    esc_hold: f32,
    base_x: f32,
    neg_panel_w: f32,
    active_mode: bool,
}

#[inline(always)]
fn load_bc7_ktx2(bytes: &[u8]) -> Image {
    Image::from_buffer(
        bytes,
        ImageType::Format(ImageFormat::Ktx2),
        CompressedImageFormats::BC,
        true,
        ImageSampler::Descriptor(ImageSamplerDescriptor {
            mag_filter: ImageFilterMode::Linear,
            min_filter: ImageFilterMode::Linear,
            mipmap_filter: ImageFilterMode::Linear,
            anisotropy_clamp: 16,
            ..ImageSamplerDescriptor::linear()
        }),
        RenderAssetUsages::RENDER_WORLD,
    )
    .unwrap()
}

#[cold]
fn setup(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut state: ResMut<MenuState>,
    scene: Res<AppScene>,
    window: Single<&Window, With<PrimaryWindow>>,
) {
    let vw = window.width();
    let vh = window.height();
    let base_x = -vw * 0.5;
    let panel_w = scene.0.items.get(1).map_or(vw * 0.333, |d| d.w * vw);
    let half_vh = vh * 0.5;
    state.base_x = base_x;
    state.neg_panel_w = -panel_w;

    commands.spawn((
        Camera2d,
        Camera {
            clear_color: ClearColorConfig::Custom(Color::BLACK),
            ..Camera::default()
        },
    ));

    let items = scene.0.items;
    let mut cache: [Option<(usize, usize, Handle<Image>)>; MAX_CACHED_TEXTURES] =
        [const { None }; MAX_CACHED_TEXTURES];
    let mut cache_len = 0usize;

    commands
        .spawn((
            MenuPanel,
            Transform::from_xyz(base_x, 0.0, 0.0),
            Visibility::Visible,
        ))
        .with_children(|panel| {
            for (i, d) in items.iter().enumerate().skip(1) {
                let ptr = d.s.as_ptr() as usize;
                let len = d.s.len();
                let mut found = None;
                for slot in cache[..cache_len].iter().flatten() {
                    if slot.0 == ptr && slot.1 == len {
                        found = Some(slot.2.clone());
                        break;
                    }
                }
                let handle = match found {
                    Some(h) => h,
                    None => {
                        let h = images.add(load_bc7_ktx2(d.s));
                        if cache_len < MAX_CACHED_TEXTURES {
                            cache[cache_len] = Some((ptr, len, h.clone()));
                            cache_len += 1;
                        }
                        h
                    }
                };

                let px = d.x * vw;
                let py = d.y * vh;
                let pw = d.w * vw;
                let ph = d.h * vh;
                let cy = half_vh - py - ph * 0.5;

                panel.spawn((
                    Sprite {
                        image: handle,
                        custom_size: Some(Vec2::new(pw, ph)),
                        ..Sprite::default()
                    },
                    Transform::from_xyz(px + pw * 0.5, cy, i as f32),
                ));

                if i == 1 {
                    panel.spawn((
                        Sprite::from_color(
                            Color::srgba(1.0, 1.0, 1.0, 0.18),
                            Vec2::new(1.0, ph),
                        ),
                        Transform::from_xyz(px + pw - 0.5, cy, 1.5),
                    ));
                }
            }
        });
}

#[inline(always)]
fn menu_tick(
    keys: Res<ButtonInput<KeyCode>>,
    time: Res<Time>,
    mut state: ResMut<MenuState>,
    mut winit: ResMut<WinitSettings>,
    mut transform: Single<&mut Transform, With<MenuPanel>>,
) {
    let dt = time.delta_secs();
    let f1 = keys.just_pressed(KeyCode::F1) as u8 as f32;
    state.target = (state.target - f1).abs();

    let esc = keys.pressed(KeyCode::Escape);
    state.esc_hold = if esc { state.esc_hold + dt } else { 0.0 };
    if state.esc_hold >= EXIT_HOLD_SECS {
        std::process::exit(0);
    }

    let dir = state.target * 2.0 - 1.0;
    let next = (state.progress + dir * (dt * SLIDE_SPEED)).clamp(0.0, 1.0);
    let anim = next != state.progress;
    if anim {
        state.progress = next;
        let s = next * next * (3.0 - 2.0 * next);
        transform.translation = Vec3::new(state.base_x + state.neg_panel_w * (1.0 - s), 0.0, 0.0);
    }

    let active = anim || esc;
    if active != state.active_mode {
        state.active_mode = active;
        let mode = if active {
            UpdateMode::Continuous
        } else {
            UpdateMode::reactive_low_power(IDLE_WAIT)
        };
        winit.focused_mode = mode;
        winit.unfocused_mode = mode;
    }
}

pub struct Application {
    scene: ScenePack,
    app: App,
}

impl Application {
    #[inline(always)]
    pub fn Initialization(items: &'static [SpriteDesc]) -> Self {
        let scene = ScenePack::new(items);
        let mut app = App::new();
        app.insert_resource(ClearColor(Color::BLACK))
            .insert_resource(AppScene(scene))
            .insert_resource(WinitSettings {
                focused_mode: UpdateMode::reactive_low_power(IDLE_WAIT),
                unfocused_mode: UpdateMode::reactive_low_power(IDLE_WAIT),
            })
            .insert_resource(MenuState {
                target: 1.0,
                progress: 1.0,
                esc_hold: 0.0,
                base_x: 0.0,
                neg_panel_w: 0.0,
                active_mode: false,
            })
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
                        present_mode: PresentMode::AutoVsync,
                        resizable: false,
                        decorations: false,
                        focused: true,
                        visible: true,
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
                PipelinedRenderingPlugin,
                CorePipelinePlugin,
                SpritePlugin,
                SpriteRenderPlugin,
            ))
            .add_systems(Startup, setup)
            .add_systems(Update, menu_tick);
        Self { scene, app }
    }

    #[inline(always)]
    pub const fn scene(&self) -> ScenePack {
        self.scene
    }

    #[inline(always)]
    pub fn Spawning(mut application: Self) {
        application.app.run();
    }
}
