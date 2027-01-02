//! Direct bindings to libwayland-server 1.21 (`libwayland-server.so.0`).
//!
//! Every `unsafe` block in the crate lives here. Callbacks handed to C are
//! total: they do not panic, and they do not unwind into libwayland.

#![allow(unsafe_code)]

use std::ffi::{CStr, c_char, c_void};
use std::os::fd::RawFd;

use super::{Incoming, Kind, Tag};

#[repr(C)]
pub struct WlDisplay {
    _private: [u8; 0],
}

#[repr(C)]
pub struct WlEventLoop {
    _private: [u8; 0],
}

#[repr(C)]
pub struct WlClient {
    _private: [u8; 0],
}

#[repr(C)]
pub struct WlResource {
    _private: [u8; 0],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct WlMessage {
    pub name: *const c_char,
    pub signature: *const c_char,
    pub types: *const *const WlInterface,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct WlInterface {
    pub name: *const c_char,
    pub version: i32,
    pub method_count: i32,
    pub methods: *const WlMessage,
    pub event_count: i32,
    pub events: *const WlMessage,
}

#[repr(C)]
pub struct WlArray {
    pub size: usize,
    pub alloc: usize,
    pub data: *mut c_void,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub union WlArgument {
    pub i: i32,
    pub u: u32,
    pub s: *const c_char,
    pub o: *mut c_void,
    pub n: u32,
    pub a: *mut WlArray,
    pub h: i32,
}

impl WlArgument {
    pub const fn from_u(v: u32) -> Self {
        Self { u: v }
    }
}

impl WlInterface {
    pub const fn blank() -> Self {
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
    pub const fn blank() -> Self {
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

unsafe extern "C" {
    fn wl_display_create() -> *mut WlDisplay;
    fn wl_display_get_event_loop(display: *mut WlDisplay) -> *mut WlEventLoop;
    fn wl_display_flush_clients(display: *mut WlDisplay);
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
pub struct Display(*mut WlDisplay);

#[derive(Clone, Copy)]
pub struct Client(*mut WlClient);

#[derive(Clone, Copy)]
pub struct Resource(*mut WlResource);

impl Resource {
    pub fn null() -> Self {
        Self(std::ptr::null_mut())
    }

    pub fn is_null(self) -> bool {
        self.0.is_null()
    }

    pub fn client(self) -> Client {
        if self.0.is_null() {
            return Client(std::ptr::null_mut());
        }
        // SAFETY: resource was created by libwayland and not yet destroyed.
        // Called only on the compositor thread during a request or bind.
        Client(unsafe { wl_resource_get_client(self.0) })
    }

    pub fn destroy(self) {
        if self.0.is_null() {
            return;
        }
        // SAFETY: resource is live and owned by this compositor; destroy runs
        // the Tag destructor below, which frees the box we allocated.
        unsafe { wl_resource_destroy(self.0) }
    }

    pub fn post(self, opcode: u32, args: &[EvArg]) {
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
        // SAFETY: `raw` and `array` stay alive for the call. libwayland copies
        // argument bytes before returning (wl_closure_marshal). Strings are
        // static. The resource belongs to this client and is still mapped.
        unsafe { wl_resource_post_event_array(self.0, opcode, raw.as_mut_ptr()) }
    }
}

#[derive(Clone, Copy)]
pub enum EvArg {
    I(i32),
    U(u32),
    S(&'static CStr),
    EmptyArray,
}

pub fn ignore_signals() {
    // SAFETY: SIG_IGN is the reserved handler value 1, same as the archive
    // compositor. Signals are process-wide and ignored before the thread starts.
    unsafe {
        for sig in [1, 2, 3, 15, 20] {
            signal(sig, SIG_IGN);
        }
    }
}

pub fn display_create() -> Option<Display> {
    // SAFETY: wl_display_create has no preconditions. Null means allocation failure.
    let ptr = unsafe { wl_display_create() };
    if ptr.is_null() {
        None
    } else {
        Some(Display(ptr))
    }
}

pub fn event_loop_fd(display: Display) -> Option<(i32, *mut WlEventLoop)> {
    if display.0.is_null() {
        return None;
    }
    // SAFETY: display was created by display_create and is still alive.
    let eloop = unsafe { wl_display_get_event_loop(display.0) };
    if eloop.is_null() {
        return None;
    }
    let fd = unsafe { wl_event_loop_get_fd(eloop) };
    if fd < 0 { None } else { Some((fd, eloop)) }
}

pub fn dispatch_loop(eloop: *mut WlEventLoop) {
    if eloop.is_null() {
        return;
    }
    // SAFETY: eloop belongs to a live display. timeout 0 does not block; the
    // caller already polled the fd. The callback trampoline is total.
    unsafe {
        wl_event_loop_dispatch(eloop, 0);
    }
}

pub fn flush_clients(display: Display) {
    if display.0.is_null() {
        return;
    }
    // SAFETY: display is live. Flushes queued events; no callback into Rust.
    unsafe { wl_display_flush_clients(display.0) }
}

pub fn add_global(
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
    // SAFETY: interface points at Tables storage that outlives the display.
    // state points at State on the compositor thread stack, which outlives
    // the display because the thread never returns. bind does not unwind.
    let global = unsafe { wl_global_create(display.0, interface, version, state, bind) };
    !global.is_null()
}

pub fn adopt_client(display: Display, fd: RawFd) {
    if display.0.is_null() || fd < 0 {
        return;
    }
    // SAFETY: fd is a non-blocking CLOEXEC socket transferred from UnixStream
    // via into_raw_fd. On success libwayland owns it; on failure it closes it.
    unsafe {
        wl_client_create(display.0, fd);
    }
}

pub fn create_resource(
    client: Client,
    interface: *const WlInterface,
    version: i32,
    id: u32,
) -> Resource {
    if client.0.is_null() || interface.is_null() || id == 0 {
        return Resource(std::ptr::null_mut());
    }
    // SAFETY: client is live, id is the new_id supplied by that client, and
    // interface outlives the client (Tables on the compositor stack).
    Resource(unsafe { wl_resource_create(client.0, interface, version, id) })
}

pub fn arm(resource: Resource, tag: *mut Tag) {
    if resource.0.is_null() || tag.is_null() {
        return;
    }
    // SAFETY: tag is a Box<Tag> from Box::into_raw. destroy_tag frees it.
    // trampoline is total and only runs on this thread during dispatch.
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

pub fn poll_pair(listener: i32, display_fd: i32) {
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
    // SAFETY: fds is a live 2-element array. timeout -1 blocks until traffic.
    // No busy-spin. The call does not invoke Rust callbacks.
    unsafe {
        poll(fds.as_mut_ptr(), fds.len(), -1);
    }
}

#[derive(Clone, Copy)]
pub enum GlobalSlot {
    Compositor,
    Shm,
    Output,
    Seat,
    WmBase,
}

unsafe extern "C" fn destroy_tag(resource: *mut WlResource) {
    if resource.is_null() {
        return;
    }
    // SAFETY: user data is the Box<Tag> installed by arm, or null if arm was
    // not called. from_raw pairs with into_raw exactly once, here.
    let ptr = unsafe { wl_resource_get_user_data(resource) } as *mut Tag;
    if !ptr.is_null() {
        drop(unsafe { Box::from_raw(ptr) });
    }
}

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
    // SAFETY: user data was set by arm to a live Tag. Dispatch is single-threaded.
    let tag_ptr = unsafe { wl_resource_get_user_data(target) } as *mut Tag;
    if tag_ptr.is_null() {
        return 0;
    }
    // SAFETY: tag_ptr is the Box installed by arm and not yet destroyed.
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
        // SAFETY: message points at our Tables signature, a static C string.
        let sig_ptr = unsafe { (*message).signature };
        if !sig_ptr.is_null() {
            let sig = unsafe { CStr::from_ptr(sig_ptr) };
            match first_code(sig.to_bytes()) {
                b'o' => {
                    // SAFETY: demarshal wrote an object pointer (or null) into arg 0.
                    let obj = unsafe { (*args).o } as *mut WlResource;
                    incoming.has_object = true;
                    incoming.object = Resource(obj);
                }
                b'n' => {
                    // SAFETY: demarshal wrote the raw new_id into arg 0 `.n`.
                    // libwayland 1.21 does not create that resource (lookup_objects
                    // resolves only 'o').
                    incoming.has_new_id = true;
                    incoming.new_id = unsafe { (*args).n };
                }
                _ => {}
            }
        }
    }
    // SAFETY: `state` is the compositor-thread State. Dispatch does not run
    // concurrently with other uses of that State. The reference lasts only
    // for this call and is not stored.
    super::handle_request(unsafe { &mut *state }, incoming);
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

unsafe extern "C" fn bind_compositor(
    client: *mut WlClient,
    data: *mut c_void,
    version: u32,
    id: u32,
) {
    bind(client, data, version, id, Kind::Compositor);
}
unsafe extern "C" fn bind_shm(client: *mut WlClient, data: *mut c_void, version: u32, id: u32) {
    bind(client, data, version, id, Kind::Shm);
}
unsafe extern "C" fn bind_output(client: *mut WlClient, data: *mut c_void, version: u32, id: u32) {
    bind(client, data, version, id, Kind::Output);
}
unsafe extern "C" fn bind_seat(client: *mut WlClient, data: *mut c_void, version: u32, id: u32) {
    bind(client, data, version, id, Kind::Seat);
}
unsafe extern "C" fn bind_wm_base(client: *mut WlClient, data: *mut c_void, version: u32, id: u32) {
    bind(client, data, version, id, Kind::WmBase);
}

fn bind(client: *mut WlClient, data: *mut c_void, version: u32, id: u32, kind: Kind) {
    if client.is_null() || data.is_null() || id == 0 {
        return;
    }
    // SAFETY: `data` is the compositor-thread State passed to wl_global_create.
    // Bind runs only on that thread, and the reference is not stored.
    super::handle_bind(
        unsafe { &mut *(data as *mut super::State) },
        Client(client),
        version,
        id,
        kind,
    );
}
