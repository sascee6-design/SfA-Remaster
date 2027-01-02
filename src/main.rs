#![allow(non_snake_case)]

use std::ffi::{CStr, c_char, c_void};
use std::os::fd::{AsRawFd, IntoRawFd, RawFd};
use std::os::unix::net::UnixListener;
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant};

use bevy::asset::RenderAssetUsages;
use bevy::camera::Viewport;
use bevy::image::{Image, ImageSampler};
use bevy::input::keyboard::KeyCode;
use bevy::input::ButtonInput;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::sprite::SpriteAlphaMode;
use bevy::window::{MonitorSelection, PresentMode, PrimaryWindow, WindowMode, WindowResolution};

#[cold]
fn halt() -> ! {
    std::process::exit(1);
}

fn main() {
    let bytes = match std::fs::read("Projects/Subsystem-for-Arxumbra/Src/Entry-point") {
        Ok(bytes) => bytes,
        Err(_) => halt(),
    };
    let spec = parse(&bytes);
    match spec.kind {
        0 | 1 => {}
        2 => {
            spawn_compositor();
            run_window(&spec.sprites);
        }
        _ => halt(),
    }
}

const POW10: [f64; 10] = [1.0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9];

#[derive(Clone, Copy)]
struct Entry {
    id: u32,
    rect: [f32; 4],
}

struct EntrySpec {
    kind: u8,
    sprites: Vec<Entry>,
}

fn parse(bytes: &[u8]) -> EntrySpec {
    let mut kind = 2u8;
    let mut sprites = Vec::new();
    let mut cur_id = u32::MAX;
    let mut vals = [0.0f32; 4];
    let mut vi = 0usize;
    for raw in bytes.split(|&c| c == b'\n') {
        let mut indent = 0usize;
        while indent < raw.len() && raw[indent] == b' ' {
            indent += 1;
        }
        let body = trim(raw.get(indent..).unwrap_or(&[]));
        if body.is_empty() {
            continue;
        }
        if indent == 0 {
            if let Some(c) = body.first() {
                if c.is_ascii_digit() {
                    kind = c - b'0';
                }
            }
            cur_id = u32::MAX;
            vi = 0;
        } else if kind == 2 && indent == 2 {
            let key = body.strip_suffix(b":").unwrap_or(body);
            cur_id = parse_u32(key);
            vi = 0;
        } else if kind == 2 && indent == 4 && cur_id != u32::MAX {
            if let Some(slot) = vals.get_mut(vi) {
                *slot = parse_f32(body);
                vi += 1;
                if vi == 4 {
                    sprites.push(Entry {
                        id: cur_id,
                        rect: vals,
                    });
                    vi = 0;
                }
            }
        }
    }
    EntrySpec { kind, sprites }
}

fn trim(b: &[u8]) -> &[u8] {
    let mut s = 0usize;
    let mut e = b.len();
    while s < e && (b[s] == b'\r' || b[s] == b' ' || b[s] == b'\t') {
        s += 1;
    }
    while e > s && (b[e - 1] == b'\r' || b[e - 1] == b' ' || b[e - 1] == b'\t') {
        e -= 1;
    }
    b.get(s..e).unwrap_or(&[])
}

fn parse_u32(b: &[u8]) -> u32 {
    let mut v = 0u32;
    for &c in b {
        if c.is_ascii_digit() {
            v = v.wrapping_mul(10).wrapping_add(u32::from(c - b'0'));
        }
    }
    v
}

fn parse_f32(b: &[u8]) -> f32 {
    let t = trim(b);
    let mut neg = false;
    let mut i = 0usize;
    if i < t.len() && t[i] == b'-' {
        neg = true;
        i += 1;
    }
    let mut mant = 0u64;
    let mut frac = 0usize;
    while i < t.len() && t[i].is_ascii_digit() {
        mant = mant.wrapping_mul(10).wrapping_add(u64::from(t[i] - b'0'));
        i += 1;
    }
    if i < t.len() && t[i] == b'.' {
        i += 1;
        while i < t.len() && t[i].is_ascii_digit() && frac < 9 {
            mant = mant.wrapping_mul(10).wrapping_add(u64::from(t[i] - b'0'));
            frac += 1;
            i += 1;
        }
    }
    let scale = match POW10.get(frac) {
        Some(v) => *v,
        None => 1.0,
    };
    let v = (mant as f64) / scale;
    (if neg { -v } else { v }) as f32
}

struct Tex<'a> {
    vk_format: u32,
    width: u32,
    height: u32,
    levels: Vec<&'a [u8]>,
}

fn decode(bytes: &[u8]) -> Option<Tex<'_>> {
    if bytes.len() < 80 || bytes.get(..12) != Some(KTX2_IDENT.as_slice()) {
        return None;
    }
    let vk_format = u32_at(bytes, 12)?;
    let width = u32_at(bytes, 20)?;
    let height = u32_at(bytes, 24)?;
    if width == 0 || height == 0 {
        return None;
    }
    let declared = u32_at(bytes, 40)?;
    let level_count = declared.max(1) as usize;
    if level_count > 32 {
        return None;
    }
    let index_bytes = level_count.checked_mul(24)?;
    let index_end = 80usize.checked_add(index_bytes)?;
    if index_end > bytes.len() {
        return None;
    }
    let mut levels = Vec::with_capacity(level_count);
    let mut p = 80usize;
    while p < index_end {
        let off = u64_at(bytes, p)? as usize;
        let len = u64_at(bytes, p + 8)? as usize;
        let end = off.checked_add(len)?;
        if end > bytes.len() {
            return None;
        }
        let level = p.saturating_sub(80) / 24;
        let mw = (width >> level).max(1);
        let mh = (height >> level).max(1);
        let need = (mw as usize).checked_mul(4)?.checked_mul(mh as usize)?;
        if len < need {
            return None;
        }
        levels.push(bytes.get(off..end)?);
        p += 24;
    }
    if levels.len() != level_count {
        return None;
    }
    Some(Tex {
        vk_format,
        width,
        height,
        levels,
    })
}

const KTX2_IDENT: [u8; 12] = [
    0xAB, b'K', b'T', b'X', b' ', b'2', b'0', 0xBB, b'\r', b'\n', 0x1A, b'\n',
];

fn u32_at(bytes: &[u8], off: usize) -> Option<u32> {
    let s = bytes.get(off..off.checked_add(4)?)?;
    let mut a = [0u8; 4];
    a.copy_from_slice(s);
    Some(u32::from_le_bytes(a))
}

#[allow(unsafe_code)]
fn u64_at(bytes: &[u8], off: usize) -> Option<u64> {
    let s = bytes.get(off..off.checked_add(8)?)?;
    let mut a = [0u8; 8];
    a.copy_from_slice(s);
    Some(u64::from_le_bytes(a))
}


const TITLE: &str = "Linux-Subsystem-for-Arxumbra";
const EXIT_HOLD: Duration = Duration::from_secs(7);

#[derive(Resource)]
struct SceneSprites(Vec<Entry>);

#[derive(Resource)]
struct EscHold(Option<Instant>);

#[derive(Component)]
struct Placed([f32; 4]);

fn run_window(entries: &[Entry]) {
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: TITLE.into(),
                decorations: false,
                mode: WindowMode::BorderlessFullscreen(MonitorSelection::Primary),
                present_mode: PresentMode::Fifo,
                resolution: WindowResolution::new(1920, 1080),
                ..Default::default()
            }),
            ..Default::default()
        }))
        .insert_resource(SceneSprites(entries.to_vec()))
        .insert_resource(EscHold(None))
        .add_systems(Startup, spawn_scene)
        .add_systems(Update, (fit_view, hold_escape))
        .run();
}

fn tex_format(vk: u32) -> TextureFormat {
    match vk {
        37 => TextureFormat::Rgba8Unorm,
        _ => TextureFormat::Rgba8UnormSrgb,
    }
}

fn image_of(id: u32) -> Image {
    let path = format!("Projects/Subsystem-for-Arxumbra/Resources/{id}.ktx2");
    let raw = match std::fs::read(&path) {
        Ok(raw) => raw,
        Err(_) => halt(),
    };
    let Some(decoded) = decode(&raw) else { halt() };
    let mut data = Vec::new();
    for level in &decoded.levels {
        data.extend_from_slice(level);
    }
    let mut image = Image::new(
        Extent3d {
            width: decoded.width,
            height: decoded.height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        tex_format(decoded.vk_format),
        RenderAssetUsages::RENDER_WORLD,
    );
    image.texture_descriptor.mip_level_count = decoded.levels.len().max(1) as u32;
    image.sampler = ImageSampler::linear();
    image
}

fn letterbox(w: f32, h: f32) -> [f32; 4] {
    let t = 16.0f32 / 9.0f32;
    if w / h > t {
        let vw = h * t;
        [(w - vw) * 0.5, 0.0, vw, h]
    } else {
        let vh = w / t;
        [0.0, (h - vh) * 0.5, w, vh]
    }
}

fn place(rect: [f32; 4], vw: f32, vh: f32) -> (Vec3, Vec2) {
    let pw = rect[2] * vw;
    let ph = rect[3] * vh;
    let px = rect[0] * vw;
    let py = rect[1] * vh;
    (
        Vec3::new(px + pw * 0.5 - vw * 0.5, vh * 0.5 - (py + ph * 0.5), 0.0),
        Vec2::new(pw, ph),
    )
}

fn spawn_scene(
    mut commands: Commands,
    scene: Res<SceneSprites>,
    mut images: ResMut<Assets<Image>>,
) {
    commands.spawn((
        Camera2d,
        Camera {
            clear_color: ClearColorConfig::Custom(Color::BLACK),
            ..Default::default()
        },
    ));
    let mut handles = std::collections::HashMap::<u32, Handle<Image>>::new();
    for entry in &scene.0 {
        let handle = match handles.get(&entry.id) {
            Some(handle) => handle.clone(),
            None => {
                let handle = images.add(image_of(entry.id));
                handles.insert(entry.id, handle.clone());
                handle
            }
        };
        let (translation, size) = place(entry.rect, 1920.0, 1080.0);
        let mut sprite = Sprite::from_image(handle);
        sprite.custom_size = Some(size);
        sprite.alpha_mode = SpriteAlphaMode::Blend;
        commands.spawn((
            sprite,
            Transform::from_translation(translation),
            Placed(entry.rect),
        ));
    }
}

fn fit_view(
    windows: Query<&Window, With<PrimaryWindow>>,
    mut cameras: Query<&mut Camera>,
    mut sprites: Query<(&Placed, &mut Transform, &mut Sprite)>,
) {
    let mut size = None;
    for window in &windows {
        size = Some((
            window.resolution.physical_width() as f32,
            window.resolution.physical_height() as f32,
        ));
    }
    let Some((w, h)) = size else {
        return;
    };
    if w < 1.0 || h < 1.0 {
        return;
    }
    let frame = letterbox(w, h);
    for mut camera in &mut cameras {
        camera.viewport = Some(Viewport {
            physical_position: UVec2::new(frame[0] as u32, frame[1] as u32),
            physical_size: UVec2::new(frame[2] as u32, frame[3] as u32),
            depth: 0.0..1.0,
        });
    }
    for (placed, mut transform, mut sprite) in &mut sprites {
        let (translation, size) = place(placed.0, frame[2], frame[3]);
        transform.translation = translation;
        sprite.custom_size = Some(size);
    }
}

fn hold_escape(keys: Res<ButtonInput<KeyCode>>, mut esc: ResMut<EscHold>) {
    if keys.pressed(KeyCode::Escape) {
        let since = *esc.0.get_or_insert_with(Instant::now);
        if Instant::now().saturating_duration_since(since) >= EXIT_HOLD {
            std::process::exit(0);
        }
    } else {
        esc.0 = None;
    }
}

#[repr(C)]
struct WlDisplay {
    _private: [u8; 0],
}

#[repr(C)]
struct WlEventLoop {
    _private: [u8; 0],
}

#[repr(C)]
struct WlClient {
    _private: [u8; 0],
}

#[repr(C)]
struct WlResource {
    _private: [u8; 0],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct WlMessage {
    name: *const c_char,
    signature: *const c_char,
    types: *const *const WlInterface,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct WlInterface {
    name: *const c_char,
    version: i32,
    method_count: i32,
    methods: *const WlMessage,
    event_count: i32,
    events: *const WlMessage,
}

#[repr(C)]
struct WlArray {
    size: usize,
    alloc: usize,
    data: *mut c_void,
}

#[repr(C)]
#[derive(Clone, Copy)]
union WlArgument {
    i: i32,
    u: u32,
    s: *const c_char,
    o: *mut c_void,
    n: u32,
    a: *mut WlArray,
    h: i32,
}

impl WlArgument {
    const fn from_u(v: u32) -> Self {
        Self { u: v }
    }
}

impl WlInterface {
    const fn blank() -> Self {
        Self {
            name: std::ptr::null(),
            version: 0,
            method_count: 0,
            methods: std::ptr::null(),
            event_count: 0,
            events: std::ptr::null(),
        }
    }
}

impl WlMessage {
    const fn blank() -> Self {
        Self {
            name: std::ptr::null(),
            signature: std::ptr::null(),
            types: std::ptr::null(),
        }
    }
}

#[repr(C)]
struct PollFd {
    fd: i32,
    events: i16,
    revents: i16,
}

#[allow(unsafe_code)]
unsafe extern "C" {
    fn wl_display_create() -> *mut WlDisplay;
    fn wl_display_get_event_loop(display: *mut WlDisplay) -> *mut WlEventLoop;
    fn wl_display_flush_clients(display: *mut WlDisplay);
    #[allow(unsafe_code)]
    fn wl_global_create(
        display: *mut WlDisplay,
        interface: *const WlInterface,
        version: i32,
        data: *mut c_void,
        bind: unsafe extern "C" fn(*mut WlClient, *mut c_void, u32, u32),
    ) -> *mut c_void;
    fn wl_client_create(display: *mut WlDisplay, fd: RawFd) -> *mut WlClient;
    fn wl_event_loop_dispatch(loop_: *mut WlEventLoop, timeout: i32) -> i32;
    fn wl_event_loop_get_fd(loop_: *mut WlEventLoop) -> i32;
    fn wl_resource_create(
        client: *mut WlClient,
        interface: *const WlInterface,
        version: i32,
        id: u32,
    ) -> *mut WlResource;
    #[allow(unsafe_code)]
    fn wl_resource_set_dispatcher(
        resource: *mut WlResource,
        dispatcher: unsafe extern "C" fn(
            *const c_void,
            *mut WlResource,
            u32,
            *const WlMessage,
            *mut WlArgument,
        ) -> i32,
        implementation: *const c_void,
        data: *mut c_void,
        destroy: unsafe extern "C" fn(*mut WlResource),
    );
    fn wl_resource_destroy(resource: *mut WlResource);
    fn wl_resource_post_event_array(resource: *mut WlResource, opcode: u32, args: *mut WlArgument);
    fn wl_resource_get_user_data(resource: *mut WlResource) -> *mut c_void;
    fn wl_resource_get_client(resource: *mut WlResource) -> *mut WlClient;
    fn poll(fds: *mut PollFd, count: usize, timeout: i32) -> i32;
    fn signal(signum: i32, handler: usize) -> usize;
}

const POLLIN: i16 = 1;
const SIG_IGN: usize = 1;

#[derive(Clone, Copy)]
struct Display(*mut WlDisplay);

#[derive(Clone, Copy)]
struct Client(*mut WlClient);

#[derive(Clone, Copy)]
struct Resource(*mut WlResource);

impl Resource {
    fn null() -> Self {
        Self(std::ptr::null_mut())
    }

    fn is_null(self) -> bool {
        self.0.is_null()
    }

    #[allow(unsafe_code)]
    fn client(self) -> Client {
        if self.0.is_null() {
            return Client(std::ptr::null_mut());
        }
        Client(unsafe { wl_resource_get_client(self.0) })
    }

    #[allow(unsafe_code)]
    fn destroy(self) {
        if self.0.is_null() {
            return;
        }
        unsafe { wl_resource_destroy(self.0) }
    }

    #[allow(unsafe_code)]
    fn post(self, opcode: u32, args: &[EvArg]) {
        if self.0.is_null() || args.len() > 8 {
            return;
        }
        let mut raw = [WlArgument::from_u(0); 8];
        let mut array = WlArray {
            size: 0,
            alloc: 0,
            data: std::ptr::null_mut(),
        };
        for (i, arg) in args.iter().enumerate() {
            raw[i] = match *arg {
                EvArg::I(v) => WlArgument { i: v },
                EvArg::U(v) => WlArgument { u: v },
                EvArg::S(text) => WlArgument { s: text.as_ptr() },
                EvArg::EmptyArray => WlArgument { a: &mut array },
            };
        }
        unsafe { wl_resource_post_event_array(self.0, opcode, raw.as_mut_ptr()) }
    }
}

#[derive(Clone, Copy)]
enum EvArg {
    I(i32),
    U(u32),
    S(&'static CStr),
    EmptyArray,
}

#[allow(unsafe_code)]
fn ignore_signals() {
    unsafe {
        for sig in [1, 2, 3, 15, 20] {
            signal(sig, SIG_IGN);
        }
    }
}

#[allow(unsafe_code)]
fn display_create() -> Option<Display> {
    let ptr = unsafe { wl_display_create() };
    if ptr.is_null() {
        None
    } else {
        Some(Display(ptr))
    }
}

#[allow(unsafe_code)]
fn event_loop_fd(display: Display) -> Option<(i32, *mut WlEventLoop)> {
    if display.0.is_null() {
        return None;
    }
    let eloop = unsafe { wl_display_get_event_loop(display.0) };
    if eloop.is_null() {
        return None;
    }
    let fd = unsafe { wl_event_loop_get_fd(eloop) };
    if fd < 0 { None } else { Some((fd, eloop)) }
}

#[allow(unsafe_code)]
fn dispatch_loop(eloop: *mut WlEventLoop) {
    if eloop.is_null() {
        return;
    }
    unsafe {
        wl_event_loop_dispatch(eloop, 0);
    }
}

#[allow(unsafe_code)]
fn flush_clients(display: Display) {
    if display.0.is_null() {
        return;
    }
    unsafe { wl_display_flush_clients(display.0) }
}

#[allow(unsafe_code)]
fn add_global(
    display: Display,
    interface: *const WlInterface,
    version: i32,
    state: *mut c_void,
    which: GlobalSlot,
) -> bool {
    if display.0.is_null() || interface.is_null() || version <= 0 {
        return false;
    }
    let bind = match which {
        GlobalSlot::Compositor => bind_compositor,
        GlobalSlot::Shm => bind_shm,
        GlobalSlot::Output => bind_output,
        GlobalSlot::Seat => bind_seat,
        GlobalSlot::WmBase => bind_wm_base,
    };
    let global = unsafe { wl_global_create(display.0, interface, version, state, bind) };
    !global.is_null()
}

#[allow(unsafe_code)]
fn adopt_client(display: Display, fd: RawFd) {
    if display.0.is_null() || fd < 0 {
        return;
    }
    unsafe {
        wl_client_create(display.0, fd);
    }
}

#[allow(unsafe_code)]
fn create_resource(
    client: Client,
    interface: *const WlInterface,
    version: i32,
    id: u32,
) -> Resource {
    if client.0.is_null() || interface.is_null() || id == 0 {
        return Resource(std::ptr::null_mut());
    }
    Resource(unsafe { wl_resource_create(client.0, interface, version, id) })
}

#[allow(unsafe_code)]
fn arm(resource: Resource, tag: *mut Tag) {
    if resource.0.is_null() || tag.is_null() {
        return;
    }
    unsafe {
        wl_resource_set_dispatcher(
            resource.0,
            trampoline,
            std::ptr::null(),
            tag.cast(),
            destroy_tag,
        );
    }
}

#[allow(unsafe_code)]
fn poll_pair(listener: i32, display_fd: i32) {
    if listener < 0 || display_fd < 0 {
        return;
    }
    let mut fds = [
        PollFd {
            fd: listener,
            events: POLLIN,
            revents: 0,
        },
        PollFd {
            fd: display_fd,
            events: POLLIN,
            revents: 0,
        },
    ];
    unsafe {
        poll(fds.as_mut_ptr(), fds.len(), -1);
    }
}

#[derive(Clone, Copy)]
enum GlobalSlot {
    Compositor,
    Shm,
    Output,
    Seat,
    WmBase,
}

#[allow(unsafe_code)]
unsafe extern "C" fn destroy_tag(resource: *mut WlResource) {
    if resource.is_null() {
        return;
    }
    let ptr = unsafe { wl_resource_get_user_data(resource) } as *mut Tag;
    if !ptr.is_null() {
        drop(unsafe { Box::from_raw(ptr) });
    }
}

#[allow(unsafe_code)]
unsafe extern "C" fn trampoline(
    _implementation: *const c_void,
    target: *mut WlResource,
    opcode: u32,
    message: *const WlMessage,
    args: *mut WlArgument,
) -> i32 {
    if target.is_null() {
        return 0;
    }
    let tag_ptr = unsafe { wl_resource_get_user_data(target) } as *mut Tag;
    if tag_ptr.is_null() {
        return 0;
    }
    let tag = unsafe { &*tag_ptr };
    if tag.state.is_null() {
        return 0;
    }
    let state = tag.state;
    let kind = tag.kind;
    let mut incoming = Incoming {
        resource: Resource(target),
        kind,
        opcode: opcode as u16,
        has_object: false,
        object: Resource(std::ptr::null_mut()),
        has_new_id: false,
        new_id: 0,
    };
    if !message.is_null() && !args.is_null() {
        let sig_ptr = unsafe { (*message).signature };
        if !sig_ptr.is_null() {
            let sig = unsafe { CStr::from_ptr(sig_ptr) };
            match first_code(sig.to_bytes()) {
                b'o' => {
                    let obj = unsafe { (*args).o } as *mut WlResource;
                    incoming.has_object = true;
                    incoming.object = Resource(obj);
                }
                b'n' => {
                    incoming.has_new_id = true;
                    incoming.new_id = unsafe { (*args).n };
                }
                _ => {}
            }
        }
    }
    handle_request(unsafe { &mut *state }, incoming);
    0
}

fn first_code(sig: &[u8]) -> u8 {
    for &b in sig {
        if b.is_ascii_digit() || b == b'?' {
            continue;
        }
        return b;
    }
    0
}

#[allow(unsafe_code)]
unsafe extern "C" fn bind_compositor(
    client: *mut WlClient,
    data: *mut c_void,
    version: u32,
    id: u32,
) {
    bind(client, data, version, id, Kind::Compositor);
}
#[allow(unsafe_code)]
unsafe extern "C" fn bind_shm(client: *mut WlClient, data: *mut c_void, version: u32, id: u32) {
    bind(client, data, version, id, Kind::Shm);
}
#[allow(unsafe_code)]
unsafe extern "C" fn bind_output(client: *mut WlClient, data: *mut c_void, version: u32, id: u32) {
    bind(client, data, version, id, Kind::Output);
}
#[allow(unsafe_code)]
unsafe extern "C" fn bind_seat(client: *mut WlClient, data: *mut c_void, version: u32, id: u32) {
    bind(client, data, version, id, Kind::Seat);
}
#[allow(unsafe_code)]
unsafe extern "C" fn bind_wm_base(client: *mut WlClient, data: *mut c_void, version: u32, id: u32) {
    bind(client, data, version, id, Kind::WmBase);
}

#[allow(unsafe_code)]
fn bind(client: *mut WlClient, data: *mut c_void, version: u32, id: u32, kind: Kind) {
    if client.is_null() || data.is_null() || id == 0 {
        return;
    }
    handle_bind(
        unsafe { &mut *(data as *mut State) },
        Client(client),
        version,
        id,
        kind,
    );
}


struct Tables {
    callback: WlInterface,
    buffer: WlInterface,
    region: WlInterface,
    surface: WlInterface,
    compositor: WlInterface,
    shm_pool: WlInterface,
    shm: WlInterface,
    output: WlInterface,
    pointer: WlInterface,
    keyboard: WlInterface,
    touch: WlInterface,
    seat: WlInterface,
    positioner: WlInterface,
    toplevel: WlInterface,
    xdg_surface: WlInterface,
    wm_base: WlInterface,

    callback_events: [WlMessage; 1],
    buffer_methods: [WlMessage; 1],
    buffer_events: [WlMessage; 1],
    region_methods: [WlMessage; 3],
    surface_methods: [WlMessage; 7],
    compositor_methods: [WlMessage; 2],
    shm_pool_methods: [WlMessage; 3],
    shm_methods: [WlMessage; 1],
    shm_events: [WlMessage; 1],
    output_methods: [WlMessage; 1],
    output_events: [WlMessage; 6],
    pointer_methods: [WlMessage; 2],
    keyboard_methods: [WlMessage; 1],
    touch_methods: [WlMessage; 1],
    seat_methods: [WlMessage; 4],
    seat_events: [WlMessage; 2],
    positioner_methods: [WlMessage; 1],
    toplevel_methods: [WlMessage; 1],
    toplevel_events: [WlMessage; 1],
    xdg_surface_methods: [WlMessage; 2],
    xdg_surface_events: [WlMessage; 1],
    wm_methods: [WlMessage; 4],
    wm_events: [WlMessage; 1],

    attach_types: [*const WlInterface; 3],
    frame_types: [*const WlInterface; 1],
    region_types: [*const WlInterface; 1],
    comp_surface_types: [*const WlInterface; 1],
    comp_region_types: [*const WlInterface; 1],
    pool_buffer_types: [*const WlInterface; 6],
    pool_types: [*const WlInterface; 3],
    cursor_types: [*const WlInterface; 4],
    pointer_types: [*const WlInterface; 1],
    keyboard_types: [*const WlInterface; 1],
    touch_types: [*const WlInterface; 1],
    positioner_types: [*const WlInterface; 1],
    xdg_types: [*const WlInterface; 2],
    toplevel_types: [*const WlInterface; 1],
}

fn msg(name: &'static CStr, signature: &'static CStr) -> WlMessage {
    WlMessage {
        name: name.as_ptr(),
        signature: signature.as_ptr(),
        types: std::ptr::null(),
    }
}

fn face(
    slot: &mut WlInterface,
    name: &'static CStr,
    version: i32,
    methods: *const WlMessage,
    method_count: i32,
    events: *const WlMessage,
    event_count: i32,
) {
    slot.name = name.as_ptr();
    slot.version = version;
    slot.methods = methods;
    slot.method_count = method_count;
    slot.events = events;
    slot.event_count = event_count;
}

impl Tables {
    fn new() -> Self {
        Self {
            callback: WlInterface::blank(),
            buffer: WlInterface::blank(),
            region: WlInterface::blank(),
            surface: WlInterface::blank(),
            compositor: WlInterface::blank(),
            shm_pool: WlInterface::blank(),
            shm: WlInterface::blank(),
            output: WlInterface::blank(),
            pointer: WlInterface::blank(),
            keyboard: WlInterface::blank(),
            touch: WlInterface::blank(),
            seat: WlInterface::blank(),
            positioner: WlInterface::blank(),
            toplevel: WlInterface::blank(),
            xdg_surface: WlInterface::blank(),
            wm_base: WlInterface::blank(),
            callback_events: [WlMessage::blank()],
            buffer_methods: [WlMessage::blank()],
            buffer_events: [WlMessage::blank()],
            region_methods: [WlMessage::blank(); 3],
            surface_methods: [WlMessage::blank(); 7],
            compositor_methods: [WlMessage::blank(); 2],
            shm_pool_methods: [WlMessage::blank(); 3],
            shm_methods: [WlMessage::blank()],
            shm_events: [WlMessage::blank()],
            output_methods: [WlMessage::blank()],
            output_events: [WlMessage::blank(); 6],
            pointer_methods: [WlMessage::blank(); 2],
            keyboard_methods: [WlMessage::blank()],
            touch_methods: [WlMessage::blank()],
            seat_methods: [WlMessage::blank(); 4],
            seat_events: [WlMessage::blank(); 2],
            positioner_methods: [WlMessage::blank()],
            toplevel_methods: [WlMessage::blank()],
            toplevel_events: [WlMessage::blank()],
            xdg_surface_methods: [WlMessage::blank(); 2],
            xdg_surface_events: [WlMessage::blank()],
            wm_methods: [WlMessage::blank(); 4],
            wm_events: [WlMessage::blank()],
            attach_types: [std::ptr::null(); 3],
            frame_types: [std::ptr::null()],
            region_types: [std::ptr::null()],
            comp_surface_types: [std::ptr::null()],
            comp_region_types: [std::ptr::null()],
            pool_buffer_types: [std::ptr::null(); 6],
            pool_types: [std::ptr::null(); 3],
            cursor_types: [std::ptr::null(); 4],
            pointer_types: [std::ptr::null()],
            keyboard_types: [std::ptr::null()],
            touch_types: [std::ptr::null()],
            positioner_types: [std::ptr::null()],
            xdg_types: [std::ptr::null(); 2],
            toplevel_types: [std::ptr::null()],
        }
    }

    fn ptr(&self, kind: Kind) -> *const WlInterface {
        match kind {
            Kind::Callback => &self.callback,
            Kind::Buffer => &self.buffer,
            Kind::Region => &self.region,
            Kind::Surface => &self.surface,
            Kind::Compositor => &self.compositor,
            Kind::ShmPool => &self.shm_pool,
            Kind::Shm => &self.shm,
            Kind::Output => &self.output,
            Kind::Pointer => &self.pointer,
            Kind::Keyboard => &self.keyboard,
            Kind::Touch => &self.touch,
            Kind::Seat => &self.seat,
            Kind::Positioner => &self.positioner,
            Kind::Toplevel => &self.toplevel,
            Kind::XdgSurface => &self.xdg_surface,
            Kind::WmBase => &self.wm_base,
            Kind::Inert => std::ptr::null(),
        }
    }

    fn version(kind: Kind) -> i32 {
        match kind {
            Kind::Callback | Kind::Buffer | Kind::Region | Kind::ShmPool | Kind::Shm => 1,
            Kind::Surface | Kind::Compositor => 5,
            Kind::Output | Kind::Positioner | Kind::Toplevel | Kind::XdgSurface | Kind::WmBase => 4,
            Kind::Pointer | Kind::Keyboard | Kind::Touch | Kind::Seat => 7,
            Kind::Inert => 0,
        }
    }
}

fn wire(t: &mut Tables) {
    t.callback_events[0] = msg(c"done", c"u");
    t.buffer_methods[0] = msg(c"destroy", c"");
    t.buffer_events[0] = msg(c"release", c"");
    t.region_methods[0] = msg(c"destroy", c"");
    t.region_methods[1] = msg(c"add", c"iiii");
    t.region_methods[2] = msg(c"subtract", c"iiii");
    t.surface_methods[0] = msg(c"destroy", c"");
    t.surface_methods[1] = msg(c"attach", c"?oii");
    t.surface_methods[2] = msg(c"damage", c"iiii");
    t.surface_methods[3] = msg(c"frame", c"n");
    t.surface_methods[4] = msg(c"set_opaque_region", c"?o");
    t.surface_methods[5] = msg(c"set_input_region", c"?o");
    t.surface_methods[6] = msg(c"commit", c"");
    t.compositor_methods[0] = msg(c"create_surface", c"n");
    t.compositor_methods[1] = msg(c"create_region", c"n");
    t.shm_pool_methods[0] = msg(c"create_buffer", c"niiiiu");
    t.shm_pool_methods[1] = msg(c"destroy", c"");
    t.shm_pool_methods[2] = msg(c"resize", c"i");
    t.shm_methods[0] = msg(c"create_pool", c"nhi");
    t.shm_events[0] = msg(c"format", c"u");
    t.output_methods[0] = msg(c"release", c"3");
    t.output_events[0] = msg(c"geometry", c"iiiiissi");
    t.output_events[1] = msg(c"mode", c"uiii");
    t.output_events[2] = msg(c"done", c"2");
    t.output_events[3] = msg(c"scale", c"2i");
    t.output_events[4] = msg(c"name", c"4s");
    t.output_events[5] = msg(c"description", c"4s");
    t.pointer_methods[0] = msg(c"set_cursor", c"u?oii");
    t.pointer_methods[1] = msg(c"release", c"3");
    t.keyboard_methods[0] = msg(c"release", c"3");
    t.touch_methods[0] = msg(c"release", c"3");
    t.seat_methods[0] = msg(c"get_pointer", c"n");
    t.seat_methods[1] = msg(c"get_keyboard", c"n");
    t.seat_methods[2] = msg(c"get_touch", c"n");
    t.seat_methods[3] = msg(c"release", c"5");
    t.seat_events[0] = msg(c"capabilities", c"u");
    t.seat_events[1] = msg(c"name", c"2s");
    t.positioner_methods[0] = msg(c"destroy", c"");
    t.toplevel_methods[0] = msg(c"destroy", c"");
    t.toplevel_events[0] = msg(c"configure", c"iia");
    t.xdg_surface_methods[0] = msg(c"destroy", c"");
    t.xdg_surface_methods[1] = msg(c"get_toplevel", c"n");
    t.xdg_surface_events[0] = msg(c"configure", c"u");
    t.wm_methods[0] = msg(c"destroy", c"");
    t.wm_methods[1] = msg(c"create_positioner", c"n");
    t.wm_methods[2] = msg(c"get_xdg_surface", c"no");
    t.wm_methods[3] = msg(c"pong", c"u");
    t.wm_events[0] = msg(c"ping", c"u");

    face(
        &mut t.callback,
        c"wl_callback",
        1,
        std::ptr::null(),
        0,
        t.callback_events.as_ptr(),
        1,
    );
    face(
        &mut t.buffer,
        c"wl_buffer",
        1,
        t.buffer_methods.as_ptr(),
        1,
        t.buffer_events.as_ptr(),
        1,
    );
    face(
        &mut t.region,
        c"wl_region",
        1,
        t.region_methods.as_ptr(),
        3,
        std::ptr::null(),
        0,
    );
    face(
        &mut t.surface,
        c"wl_surface",
        5,
        t.surface_methods.as_ptr(),
        7,
        std::ptr::null(),
        0,
    );
    face(
        &mut t.compositor,
        c"wl_compositor",
        5,
        t.compositor_methods.as_ptr(),
        2,
        std::ptr::null(),
        0,
    );
    face(
        &mut t.shm_pool,
        c"wl_shm_pool",
        1,
        t.shm_pool_methods.as_ptr(),
        3,
        std::ptr::null(),
        0,
    );
    face(
        &mut t.shm,
        c"wl_shm",
        1,
        t.shm_methods.as_ptr(),
        1,
        t.shm_events.as_ptr(),
        1,
    );
    face(
        &mut t.output,
        c"wl_output",
        4,
        t.output_methods.as_ptr(),
        1,
        t.output_events.as_ptr(),
        6,
    );
    face(
        &mut t.pointer,
        c"wl_pointer",
        7,
        t.pointer_methods.as_ptr(),
        2,
        std::ptr::null(),
        0,
    );
    face(
        &mut t.keyboard,
        c"wl_keyboard",
        7,
        t.keyboard_methods.as_ptr(),
        1,
        std::ptr::null(),
        0,
    );
    face(
        &mut t.touch,
        c"wl_touch",
        7,
        t.touch_methods.as_ptr(),
        1,
        std::ptr::null(),
        0,
    );
    face(
        &mut t.seat,
        c"wl_seat",
        7,
        t.seat_methods.as_ptr(),
        4,
        t.seat_events.as_ptr(),
        2,
    );
    face(
        &mut t.positioner,
        c"xdg_positioner",
        4,
        t.positioner_methods.as_ptr(),
        1,
        std::ptr::null(),
        0,
    );
    face(
        &mut t.toplevel,
        c"xdg_toplevel",
        4,
        t.toplevel_methods.as_ptr(),
        1,
        t.toplevel_events.as_ptr(),
        1,
    );
    face(
        &mut t.xdg_surface,
        c"xdg_surface",
        4,
        t.xdg_surface_methods.as_ptr(),
        2,
        t.xdg_surface_events.as_ptr(),
        1,
    );
    face(
        &mut t.wm_base,
        c"xdg_wm_base",
        4,
        t.wm_methods.as_ptr(),
        4,
        t.wm_events.as_ptr(),
        1,
    );

    t.attach_types[0] = &t.buffer;
    t.attach_types[1] = std::ptr::null();
    t.attach_types[2] = std::ptr::null();
    t.frame_types[0] = &t.callback;
    t.region_types[0] = &t.region;
    t.comp_surface_types[0] = &t.surface;
    t.comp_region_types[0] = &t.region;
    t.pool_buffer_types[0] = &t.buffer;
    t.pool_types[0] = &t.shm_pool;
    t.cursor_types[1] = &t.surface;
    t.pointer_types[0] = &t.pointer;
    t.keyboard_types[0] = &t.keyboard;
    t.touch_types[0] = &t.touch;
    t.positioner_types[0] = &t.positioner;
    t.xdg_types[0] = &t.xdg_surface;
    t.xdg_types[1] = &t.surface;
    t.toplevel_types[0] = &t.toplevel;

    t.surface_methods[1].types = t.attach_types.as_ptr();
    t.surface_methods[3].types = t.frame_types.as_ptr();
    t.surface_methods[4].types = t.region_types.as_ptr();
    t.surface_methods[5].types = t.region_types.as_ptr();
    t.compositor_methods[0].types = t.comp_surface_types.as_ptr();
    t.compositor_methods[1].types = t.comp_region_types.as_ptr();
    t.shm_pool_methods[0].types = t.pool_buffer_types.as_ptr();
    t.shm_methods[0].types = t.pool_types.as_ptr();
    t.pointer_methods[0].types = t.cursor_types.as_ptr();
    t.seat_methods[0].types = t.pointer_types.as_ptr();
    t.seat_methods[1].types = t.keyboard_types.as_ptr();
    t.seat_methods[2].types = t.touch_types.as_ptr();
    t.wm_methods[1].types = t.positioner_types.as_ptr();
    t.wm_methods[2].types = t.xdg_types.as_ptr();
    t.xdg_surface_methods[1].types = t.toplevel_types.as_ptr();
}


const COMP_W: i32 = 1920;
const COMP_H: i32 = 1080;
const COMP_HZ: i32 = 60_000;
const NAME: &str = "Linux-Subsystem-for-Arxumbra";
const KIND_N: usize = 17;

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
enum Kind {
    Inert = 0,
    Compositor = 1,
    Surface = 2,
    Shm = 3,
    ShmPool = 4,
    Seat = 5,
    WmBase = 6,
    XdgSurface = 7,
    Region = 8,
    Buffer = 9,
    Callback = 10,
    Output = 11,
    Pointer = 12,
    Keyboard = 13,
    Touch = 14,
    Positioner = 15,
    Toplevel = 16,
}

const KINDS: [Kind; KIND_N] = [
    Kind::Inert,
    Kind::Compositor,
    Kind::Surface,
    Kind::Shm,
    Kind::ShmPool,
    Kind::Seat,
    Kind::WmBase,
    Kind::XdgSurface,
    Kind::Region,
    Kind::Buffer,
    Kind::Callback,
    Kind::Output,
    Kind::Pointer,
    Kind::Keyboard,
    Kind::Touch,
    Kind::Positioner,
    Kind::Toplevel,
];

#[derive(Clone, Copy)]
struct IfaceInfo {
    ptr: *const WlInterface,
    version: i32,
}

struct State {
    serial: u32,
    bufs: Vec<Resource>,
    cbs: Vec<Resource>,
    ifaces: [IfaceInfo; KIND_N],
}

struct Tag {
    state: *mut State,
    kind: Kind,
}

struct Incoming {
    resource: Resource,
    kind: Kind,
    opcode: u16,
    has_object: bool,
    object: Resource,
    has_new_id: bool,
    new_id: u32,
}

impl State {
    fn from_tables(tables: &Tables) -> Self {
        let mut ifaces = [IfaceInfo {
            ptr: std::ptr::null(),
            version: 0,
        }; KIND_N];
        for kind in KINDS {
            if let Some(slot) = ifaces.get_mut(kind as usize) {
                slot.ptr = tables.ptr(kind);
                slot.version = Tables::version(kind);
            }
        }
        Self {
            serial: 1,
            bufs: Vec::with_capacity(4),
            cbs: Vec::with_capacity(4),
            ifaces,
        }
    }

    fn next_serial(&mut self) -> u32 {
        self.serial = self.serial.wrapping_add(1);
        self.serial
    }

    fn flush_frame(&mut self) {
        for buffer in self.bufs.drain(..) {
            buffer.post(0, &[]);
        }
        if !self.cbs.is_empty() {
            let serial = self.next_serial();
            for callback in self.cbs.drain(..) {
                callback.post(0, &[EvArg::U(serial)]);
                callback.destroy();
            }
        }
    }

    fn make_resource(&mut self, client: Client, kind: Kind, id: u32) -> Resource {
        let Some(info) = self.ifaces.get(kind as usize).copied() else {
            return Resource::null();
        };
        if info.ptr.is_null() || id == 0 {
            return Resource::null();
        }
        let resource = create_resource(client, info.ptr, info.version, id);
        if resource.is_null() {
            return resource;
        }
        let tag = Box::into_raw(Box::new(Tag { state: self, kind }));
        arm(resource, tag);
        resource
    }
}

fn child_kind(parent: Kind, opcode: u16) -> Option<Kind> {
    Some(match (parent, opcode) {
        (Kind::Compositor, 0) => Kind::Surface,
        (Kind::Compositor, 1) => Kind::Region,
        (Kind::Shm, 0) => Kind::ShmPool,
        (Kind::ShmPool, 0) => Kind::Buffer,
        (Kind::Surface, 3) => Kind::Callback,
        (Kind::Seat, 0) => Kind::Pointer,
        (Kind::Seat, 1) => Kind::Keyboard,
        (Kind::Seat, 2) => Kind::Touch,
        (Kind::WmBase, 1) => Kind::Positioner,
        (Kind::WmBase, 2) => Kind::XdgSurface,
        (Kind::XdgSurface, 1) => Kind::Toplevel,
        _ => return None,
    })
}

fn is_destructor(kind: Kind, opcode: u16) -> bool {
    matches!(
        (kind, opcode),
        (Kind::Buffer, 0)
            | (Kind::Region, 0)
            | (Kind::Surface, 0)
            | (Kind::ShmPool, 1)
            | (Kind::Output, 0)
            | (Kind::Pointer, 1)
            | (Kind::Keyboard, 0)
            | (Kind::Touch, 0)
            | (Kind::Seat, 3)
            | (Kind::Positioner, 0)
            | (Kind::Toplevel, 0)
            | (Kind::XdgSurface, 0)
            | (Kind::WmBase, 0)
    )
}

fn handle_bind(state: &mut State, client: Client, version: u32, id: u32, kind: Kind) {
    let Some(info) = state.ifaces.get(kind as usize).copied() else {
        return;
    };
    let mut ver = version.min(i32::MAX as u32) as i32;
    if ver <= 0 || ver > info.version {
        ver = info.version;
    }
    let resource = create_resource(client, info.ptr, ver, id);
    if resource.is_null() {
        return;
    }
    let tag = Box::into_raw(Box::new(Tag { state, kind }));
    arm(resource, tag);
    match kind {
        Kind::Shm => {
            resource.post(0, &[EvArg::U(0)]);
            resource.post(0, &[EvArg::U(1)]);
        }
        Kind::Output => {
            resource.post(
                0,
                &[
                    EvArg::I(0),
                    EvArg::I(0),
                    EvArg::I(600),
                    EvArg::I(340),
                    EvArg::I(0),
                    EvArg::S(c"Linux-Subsystem-for-Arxumbra"),
                    EvArg::S(c"Virtual-0"),
                    EvArg::I(0),
                ],
            );
            resource.post(
                1,
                &[
                    EvArg::U(3),
                    EvArg::I(COMP_W),
                    EvArg::I(COMP_H),
                    EvArg::I(COMP_HZ),
                ],
            );
            resource.post(3, &[EvArg::I(1)]);
            resource.post(2, &[]);
        }
        Kind::Seat => {
            resource.post(0, &[EvArg::U(3)]);
            resource.post(1, &[EvArg::S(c"seat0")]);
        }
        _ => {}
    }
}

fn handle_request(state: &mut State, incoming: Incoming) {
    let child = if incoming.has_new_id {
        match child_kind(incoming.kind, incoming.opcode) {
            Some(kind) => state.make_resource(incoming.resource.client(), kind, incoming.new_id),
            None => Resource::null(),
        }
    } else {
        Resource::null()
    };
    match (incoming.kind, incoming.opcode) {
        (Kind::Surface, 1) => {
            if incoming.has_object && !incoming.object.is_null() {
                state.bufs.push(incoming.object);
            }
        }
        (Kind::Surface, 3) => {
            if !child.is_null() {
                state.cbs.push(child);
            }
        }
        (Kind::Surface, 6) => state.flush_frame(),
        (Kind::XdgSurface, 1) => {
            if !child.is_null() {
                child.post(0, &[EvArg::I(COMP_W), EvArg::I(COMP_H), EvArg::EmptyArray]);
                let serial = state.next_serial();
                incoming.resource.post(0, &[EvArg::U(serial)]);
            }
        }
        _ => {}
    }
    if is_destructor(incoming.kind, incoming.opcode) {
        incoming.resource.destroy();
    }
}

fn spawn_compositor() {
    ignore_signals();
    let base = match std::env::var_os("XDG_RUNTIME_DIR") {
        Some(dir) => PathBuf::from(dir),
        None => PathBuf::from("/run"),
    };
    let path = base.join(NAME);
    match std::fs::remove_file(&path) {
        Ok(()) | Err(_) => {}
    }
    let listener = match UnixListener::bind(&path) {
        Ok(listener) => listener,
        Err(_) => halt(),
    };
    match listener.set_nonblocking(true) {
        Ok(()) | Err(_) => {}
    }
    match thread::Builder::new()
        .name(NAME.to_owned())
        .spawn(move || compositor_loop(listener))
    {
        Ok(_) | Err(_) => {}
    }
}

fn compositor_loop(listener: UnixListener) {
    let Some(display) = display_create() else {
        halt()
    };
    let mut tables = Tables::new();
    wire(&mut tables);
    let mut state = State::from_tables(&tables);
    let state_ptr: *mut State = &mut state;
    let globals = [
        (Kind::Compositor, GlobalSlot::Compositor),
        (Kind::Shm, GlobalSlot::Shm),
        (Kind::Output, GlobalSlot::Output),
        (Kind::Seat, GlobalSlot::Seat),
        (Kind::WmBase, GlobalSlot::WmBase),
    ];
    for (kind, slot) in globals {
        if !add_global(
            display,
            tables.ptr(kind),
            Tables::version(kind),
            state_ptr.cast(),
            slot,
        ) {
            halt();
        }
    }
    let Some((display_fd, eloop)) = event_loop_fd(display) else {
        halt()
    };
    let listen_fd = listener.as_raw_fd();
    loop {
        while let Ok((stream, _)) = listener.accept() {
            match stream.set_nonblocking(true) {
                Ok(()) | Err(_) => {}
            }
            adopt_client(display, stream.into_raw_fd());
        }
        dispatch_loop(eloop);
        state.flush_frame();
        flush_clients(display);
        poll_pair(listen_fd, display_fd);
    }
}

