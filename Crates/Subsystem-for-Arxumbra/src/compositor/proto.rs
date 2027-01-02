//! Wayland interface tables matching the archive compositor descriptors.
//!
//! `wire` fills self-referential C pointers. The `Tables` value must not be
//! moved afterwards: libwayland stores these addresses for the display lifetime.

use std::ffi::CStr;

use super::Kind;
use super::ffi::{WlInterface, WlMessage};

pub struct Tables {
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
    pub fn new() -> Self {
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

    pub fn ptr(&self, kind: Kind) -> *const WlInterface {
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

    pub fn version(kind: Kind) -> i32 {
        match kind {
            Kind::Callback | Kind::Buffer | Kind::Region | Kind::ShmPool | Kind::Shm => 1,
            Kind::Surface | Kind::Compositor => 5,
            Kind::Output | Kind::Positioner | Kind::Toplevel | Kind::XdgSurface | Kind::WmBase => 4,
            Kind::Pointer | Kind::Keyboard | Kind::Touch | Kind::Seat => 7,
            Kind::Inert => 0,
        }
    }
}

/// # Invariant
/// After this returns, `tables` must stay put. Every `wl_interface` pointer
/// handed to libwayland aliases fields of this value.
pub fn wire(t: &mut Tables) {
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
