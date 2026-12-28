use std::ffi::CString;
use std::fs;
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::net::UnixListener;
use std::path::Path;
use std::sync::Arc;
use std::thread::{self, JoinHandle};

use smallvec::{smallvec, SmallVec};
use wayland_backend::protocol::{AllowNull, Argument, ArgumentType, Interface, Message, MessageDesc};
use wayland_backend::rs::server::{
    Backend, ClientData, ClientId, DisconnectReason, GlobalHandler, GlobalId, Handle,
    ObjectData, ObjectId,
};

use crate::ScenePack;

#[repr(C)]
#[derive(Clone, Copy)]
struct PollFd {
    fd: i32,
    events: i16,
    revents: i16,
}

const POLLIN: i16 = 0x001;

unsafe extern "C" {
    fn signal(sig: i32, handler: usize) -> usize;
    fn poll(fds: *mut PollFd, nfds: usize, timeout: i32) -> i32;
}

#[cold]
fn ignore_signals() {
    unsafe {
        let _ = signal(1, 1);
        let _ = signal(2, 1);
        let _ = signal(3, 1);
        let _ = signal(15, 1);
        let _ = signal(20, 1);
    }
}

static WL_CALLBACK_IF: Interface = Interface {
    name: "wl_callback",
    version: 1,
    requests: &[],
    events: &[MessageDesc {
        name: "done",
        signature: &[ArgumentType::Uint],
        since: 1,
        is_destructor: true,
        child_interface: None,
        arg_interfaces: &[],
    }],
    c_ptr: None,
};

static WL_SURFACE_IF: Interface = Interface {
    name: "wl_surface",
    version: 5,
    requests: &[
        MessageDesc { name: "destroy", signature: &[], since: 1, is_destructor: true, child_interface: None, arg_interfaces: &[] },
        MessageDesc { name: "attach", signature: &[ArgumentType::Object(AllowNull::Yes), ArgumentType::Int, ArgumentType::Int], since: 1, is_destructor: false, child_interface: None, arg_interfaces: &[&WL_BUFFER_IF] },
        MessageDesc { name: "damage", signature: &[ArgumentType::Int, ArgumentType::Int, ArgumentType::Int, ArgumentType::Int], since: 1, is_destructor: false, child_interface: None, arg_interfaces: &[] },
        MessageDesc { name: "frame", signature: &[ArgumentType::NewId], since: 1, is_destructor: false, child_interface: Some(&WL_CALLBACK_IF), arg_interfaces: &[] },
        MessageDesc { name: "set_opaque_region", signature: &[ArgumentType::Object(AllowNull::Yes)], since: 1, is_destructor: false, child_interface: None, arg_interfaces: &[&WL_REGION_IF] },
        MessageDesc { name: "set_input_region", signature: &[ArgumentType::Object(AllowNull::Yes)], since: 1, is_destructor: false, child_interface: None, arg_interfaces: &[&WL_REGION_IF] },
        MessageDesc { name: "commit", signature: &[], since: 1, is_destructor: false, child_interface: None, arg_interfaces: &[] },
    ],
    events: &[],
    c_ptr: None,
};

static WL_REGION_IF: Interface = Interface {
    name: "wl_region",
    version: 1,
    requests: &[
        MessageDesc { name: "destroy", signature: &[], since: 1, is_destructor: true, child_interface: None, arg_interfaces: &[] },
        MessageDesc { name: "add", signature: &[ArgumentType::Int, ArgumentType::Int, ArgumentType::Int, ArgumentType::Int], since: 1, is_destructor: false, child_interface: None, arg_interfaces: &[] },
        MessageDesc { name: "subtract", signature: &[ArgumentType::Int, ArgumentType::Int, ArgumentType::Int, ArgumentType::Int], since: 1, is_destructor: false, child_interface: None, arg_interfaces: &[] },
    ],
    events: &[],
    c_ptr: None,
};

static WL_COMPOSITOR_IF: Interface = Interface {
    name: "wl_compositor",
    version: 5,
    requests: &[
        MessageDesc { name: "create_surface", signature: &[ArgumentType::NewId], since: 1, is_destructor: false, child_interface: Some(&WL_SURFACE_IF), arg_interfaces: &[] },
        MessageDesc { name: "create_region", signature: &[ArgumentType::NewId], since: 1, is_destructor: false, child_interface: Some(&WL_REGION_IF), arg_interfaces: &[] },
    ],
    events: &[],
    c_ptr: None,
};

static WL_BUFFER_IF: Interface = Interface {
    name: "wl_buffer",
    version: 1,
    requests: &[MessageDesc { name: "destroy", signature: &[], since: 1, is_destructor: true, child_interface: None, arg_interfaces: &[] }],
    events: &[MessageDesc { name: "release", signature: &[], since: 1, is_destructor: false, child_interface: None, arg_interfaces: &[] }],
    c_ptr: None,
};

static WL_SHM_POOL_IF: Interface = Interface {
    name: "wl_shm_pool",
    version: 1,
    requests: &[
        MessageDesc { name: "create_buffer", signature: &[ArgumentType::NewId, ArgumentType::Int, ArgumentType::Int, ArgumentType::Int, ArgumentType::Int, ArgumentType::Uint], since: 1, is_destructor: false, child_interface: Some(&WL_BUFFER_IF), arg_interfaces: &[] },
        MessageDesc { name: "destroy", signature: &[], since: 1, is_destructor: true, child_interface: None, arg_interfaces: &[] },
        MessageDesc { name: "resize", signature: &[ArgumentType::Int], since: 1, is_destructor: false, child_interface: None, arg_interfaces: &[] },
    ],
    events: &[],
    c_ptr: None,
};

static WL_SHM_IF: Interface = Interface {
    name: "wl_shm",
    version: 1,
    requests: &[MessageDesc { name: "create_pool", signature: &[ArgumentType::NewId, ArgumentType::Fd, ArgumentType::Int], since: 1, is_destructor: false, child_interface: Some(&WL_SHM_POOL_IF), arg_interfaces: &[] }],
    events: &[MessageDesc { name: "format", signature: &[ArgumentType::Uint], since: 1, is_destructor: false, child_interface: None, arg_interfaces: &[] }],
    c_ptr: None,
};

static WL_OUTPUT_IF: Interface = Interface {
    name: "wl_output",
    version: 4,
    requests: &[MessageDesc { name: "release", signature: &[], since: 3, is_destructor: true, child_interface: None, arg_interfaces: &[] }],
    events: &[
        MessageDesc { name: "geometry", signature: &[ArgumentType::Int, ArgumentType::Int, ArgumentType::Int, ArgumentType::Int, ArgumentType::Int, ArgumentType::Str(AllowNull::No), ArgumentType::Str(AllowNull::No), ArgumentType::Int], since: 1, is_destructor: false, child_interface: None, arg_interfaces: &[] },
        MessageDesc { name: "mode", signature: &[ArgumentType::Uint, ArgumentType::Int, ArgumentType::Int, ArgumentType::Int], since: 1, is_destructor: false, child_interface: None, arg_interfaces: &[] },
        MessageDesc { name: "done", signature: &[], since: 2, is_destructor: false, child_interface: None, arg_interfaces: &[] },
        MessageDesc { name: "scale", signature: &[ArgumentType::Int], since: 2, is_destructor: false, child_interface: None, arg_interfaces: &[] },
        MessageDesc { name: "name", signature: &[ArgumentType::Str(AllowNull::No)], since: 4, is_destructor: false, child_interface: None, arg_interfaces: &[] },
        MessageDesc { name: "description", signature: &[ArgumentType::Str(AllowNull::No)], since: 4, is_destructor: false, child_interface: None, arg_interfaces: &[] },
    ],
    c_ptr: None,
};

static WL_POINTER_IF: Interface = Interface {
    name: "wl_pointer",
    version: 7,
    requests: &[
        MessageDesc { name: "set_cursor", signature: &[ArgumentType::Uint, ArgumentType::Object(AllowNull::Yes), ArgumentType::Int, ArgumentType::Int], since: 1, is_destructor: false, child_interface: None, arg_interfaces: &[&WL_SURFACE_IF] },
        MessageDesc { name: "release", signature: &[], since: 3, is_destructor: true, child_interface: None, arg_interfaces: &[] },
    ],
    events: &[],
    c_ptr: None,
};

static WL_KEYBOARD_IF: Interface = Interface {
    name: "wl_keyboard",
    version: 7,
    requests: &[MessageDesc { name: "release", signature: &[], since: 3, is_destructor: true, child_interface: None, arg_interfaces: &[] }],
    events: &[],
    c_ptr: None,
};

static WL_SEAT_IF: Interface = Interface {
    name: "wl_seat",
    version: 7,
    requests: &[
        MessageDesc { name: "get_pointer", signature: &[ArgumentType::NewId], since: 1, is_destructor: false, child_interface: Some(&WL_POINTER_IF), arg_interfaces: &[] },
        MessageDesc { name: "get_keyboard", signature: &[ArgumentType::NewId], since: 1, is_destructor: false, child_interface: Some(&WL_KEYBOARD_IF), arg_interfaces: &[] },
        MessageDesc { name: "get_touch", signature: &[ArgumentType::NewId], since: 1, is_destructor: false, child_interface: None, arg_interfaces: &[] },
        MessageDesc { name: "release", signature: &[], since: 5, is_destructor: true, child_interface: None, arg_interfaces: &[] },
    ],
    events: &[
        MessageDesc { name: "capabilities", signature: &[ArgumentType::Uint], since: 1, is_destructor: false, child_interface: None, arg_interfaces: &[] },
        MessageDesc { name: "name", signature: &[ArgumentType::Str(AllowNull::No)], since: 2, is_destructor: false, child_interface: None, arg_interfaces: &[] },
    ],
    c_ptr: None,
};

static XDG_POSITIONER_IF: Interface = Interface {
    name: "xdg_positioner",
    version: 4,
    requests: &[MessageDesc { name: "destroy", signature: &[], since: 1, is_destructor: true, child_interface: None, arg_interfaces: &[] }],
    events: &[],
    c_ptr: None,
};

static XDG_TOPLEVEL_IF: Interface = Interface {
    name: "xdg_toplevel",
    version: 4,
    requests: &[MessageDesc { name: "destroy", signature: &[], since: 1, is_destructor: true, child_interface: None, arg_interfaces: &[] }],
    events: &[MessageDesc { name: "configure", signature: &[ArgumentType::Int, ArgumentType::Int, ArgumentType::Array], since: 1, is_destructor: false, child_interface: None, arg_interfaces: &[] }],
    c_ptr: None,
};

static XDG_SURFACE_IF: Interface = Interface {
    name: "xdg_surface",
    version: 4,
    requests: &[
        MessageDesc { name: "destroy", signature: &[], since: 1, is_destructor: true, child_interface: None, arg_interfaces: &[] },
        MessageDesc { name: "get_toplevel", signature: &[ArgumentType::NewId], since: 1, is_destructor: false, child_interface: Some(&XDG_TOPLEVEL_IF), arg_interfaces: &[] },
    ],
    events: &[MessageDesc { name: "configure", signature: &[ArgumentType::Uint], since: 1, is_destructor: false, child_interface: None, arg_interfaces: &[] }],
    c_ptr: None,
};

static XDG_WM_BASE_IF: Interface = Interface {
    name: "xdg_wm_base",
    version: 4,
    requests: &[
        MessageDesc { name: "destroy", signature: &[], since: 1, is_destructor: true, child_interface: None, arg_interfaces: &[] },
        MessageDesc { name: "create_positioner", signature: &[ArgumentType::NewId], since: 1, is_destructor: false, child_interface: Some(&XDG_POSITIONER_IF), arg_interfaces: &[] },
        MessageDesc { name: "get_xdg_surface", signature: &[ArgumentType::NewId, ArgumentType::Object(AllowNull::No)], since: 1, is_destructor: false, child_interface: Some(&XDG_SURFACE_IF), arg_interfaces: &[&WL_SURFACE_IF] },
        MessageDesc { name: "pong", signature: &[ArgumentType::Uint], since: 1, is_destructor: false, child_interface: None, arg_interfaces: &[] },
    ],
    events: &[MessageDesc { name: "ping", signature: &[ArgumentType::Uint], since: 1, is_destructor: false, child_interface: None, arg_interfaces: &[] }],
    c_ptr: None,
};

struct EmptyClient;
impl ClientData for EmptyClient {
    fn initialized(&self, _client_id: ClientId) {}
    fn disconnected(&self, _client_id: ClientId, _reason: DisconnectReason) {}
}

#[repr(C, align(64))]
struct State {
    serial: u32,
    commits: u32,
    w: i32,
    h: i32,
    r: i32,
    make: CString,
    model: CString,
    seat_name: CString,
    scene: ScenePack,
    callbacks: SmallVec<[ObjectId; 4]>,
    buffers: SmallVec<[ObjectId; 4]>,
    noop: Arc<dyn ObjectData<State>>,
    surface_obj: Arc<dyn ObjectData<State>>,
    shm_pool_obj: Arc<dyn ObjectData<State>>,
    xdg_surface_obj: Arc<dyn ObjectData<State>>,
}

impl State {
    #[inline(always)]
    fn next_serial(&mut self) -> u32 {
        self.serial = self.serial.wrapping_add(1);
        self.serial
    }

    #[inline(always)]
    fn flush_frame(&mut self, handle: &Handle) {
        for buf in self.buffers.drain(..) {
            let _ = handle.send_event(Message {
                sender_id: buf,
                opcode: 0,
                args: smallvec![],
            });
        }
        if !self.callbacks.is_empty() {
            let ts = self.next_serial();
            for id in self.callbacks.drain(..) {
                let _ = handle.send_event(Message {
                    sender_id: id,
                    opcode: 0,
                    args: smallvec![Argument::Uint(ts)],
                });
            }
        }
    }
}

struct NoopObj;
impl ObjectData<State> for NoopObj {
    fn request(self: Arc<Self>, _h: &Handle, _d: &mut State, _c: ClientId, _m: Message<ObjectId, OwnedFd>) -> Option<Arc<dyn ObjectData<State>>> {
        None
    }
    fn destroyed(self: Arc<Self>, _h: &Handle, _d: &mut State, _c: ClientId, _o: ObjectId) {}
}

struct CompositorObj;
impl ObjectData<State> for CompositorObj {
    fn request(self: Arc<Self>, _h: &Handle, d: &mut State, _c: ClientId, msg: Message<ObjectId, OwnedFd>) -> Option<Arc<dyn ObjectData<State>>> {
        match msg.opcode {
            0 => Some(Arc::clone(&d.surface_obj)),
            1 => Some(Arc::clone(&d.noop)),
            _ => None,
        }
    }
    fn destroyed(self: Arc<Self>, _h: &Handle, _d: &mut State, _c: ClientId, _o: ObjectId) {}
}

struct SurfaceObj;
impl ObjectData<State> for SurfaceObj {
    fn request(self: Arc<Self>, h: &Handle, d: &mut State, _c: ClientId, msg: Message<ObjectId, OwnedFd>) -> Option<Arc<dyn ObjectData<State>>> {
        match msg.opcode {
            1 => {
                if let Some(Argument::Object(buf)) = msg.args.first() {
                    d.buffers.push(buf.clone());
                }
                None
            }
            3 => {
                if let Some(Argument::NewId(cb_id)) = msg.args.first() {
                    d.callbacks.push(cb_id.clone());
                }
                Some(Arc::clone(&d.noop))
            }
            6 => {
                d.commits = d.commits.wrapping_add(1);
                d.flush_frame(h);
                None
            }
            _ => None,
        }
    }
    fn destroyed(self: Arc<Self>, _h: &Handle, _d: &mut State, _c: ClientId, _o: ObjectId) {}
}

struct ShmObj;
impl ObjectData<State> for ShmObj {
    fn request(self: Arc<Self>, _h: &Handle, d: &mut State, _c: ClientId, msg: Message<ObjectId, OwnedFd>) -> Option<Arc<dyn ObjectData<State>>> {
        if msg.opcode == 0 { Some(Arc::clone(&d.shm_pool_obj)) } else { None }
    }
    fn destroyed(self: Arc<Self>, _h: &Handle, _d: &mut State, _c: ClientId, _o: ObjectId) {}
}

struct ShmPoolObj;
impl ObjectData<State> for ShmPoolObj {
    fn request(self: Arc<Self>, _h: &Handle, d: &mut State, _c: ClientId, msg: Message<ObjectId, OwnedFd>) -> Option<Arc<dyn ObjectData<State>>> {
        if msg.opcode == 0 { Some(Arc::clone(&d.noop)) } else { None }
    }
    fn destroyed(self: Arc<Self>, _h: &Handle, _d: &mut State, _c: ClientId, _o: ObjectId) {}
}

struct SeatObj;
impl ObjectData<State> for SeatObj {
    fn request(self: Arc<Self>, _h: &Handle, d: &mut State, _c: ClientId, msg: Message<ObjectId, OwnedFd>) -> Option<Arc<dyn ObjectData<State>>> {
        match msg.opcode {
            0 | 1 => Some(Arc::clone(&d.noop)),
            _ => None,
        }
    }
    fn destroyed(self: Arc<Self>, _h: &Handle, _d: &mut State, _c: ClientId, _o: ObjectId) {}
}

struct XdgWmBaseObj;
impl ObjectData<State> for XdgWmBaseObj {
    fn request(self: Arc<Self>, _h: &Handle, d: &mut State, _c: ClientId, msg: Message<ObjectId, OwnedFd>) -> Option<Arc<dyn ObjectData<State>>> {
        match msg.opcode {
            1 => Some(Arc::clone(&d.noop)),
            2 => Some(Arc::clone(&d.xdg_surface_obj)),
            _ => None,
        }
    }
    fn destroyed(self: Arc<Self>, _h: &Handle, _d: &mut State, _c: ClientId, _o: ObjectId) {}
}

struct XdgSurfaceObj;
impl ObjectData<State> for XdgSurfaceObj {
    fn request(self: Arc<Self>, h: &Handle, d: &mut State, _c: ClientId, msg: Message<ObjectId, OwnedFd>) -> Option<Arc<dyn ObjectData<State>>> {
        if msg.opcode == 1 {
            if let Some(Argument::NewId(top_id)) = msg.args.first() {
                let _ = h.send_event(Message {
                    sender_id: top_id.clone(),
                    opcode: 0,
                    args: smallvec![Argument::Int(d.w), Argument::Int(d.h), Argument::Array(Box::new(Vec::new()))],
                });
            }
            let s = d.next_serial();
            let _ = h.send_event(Message {
                sender_id: msg.sender_id,
                opcode: 0,
                args: smallvec![Argument::Uint(s)],
            });
            return Some(Arc::clone(&d.noop));
        }
        None
    }
    fn destroyed(self: Arc<Self>, _h: &Handle, _d: &mut State, _c: ClientId, _o: ObjectId) {}
}

struct GlobalCompositor;
impl GlobalHandler<State> for GlobalCompositor {
    fn bind(self: Arc<Self>, _h: &Handle, _d: &mut State, _c: ClientId, _g: GlobalId, _o: ObjectId) -> Arc<dyn ObjectData<State>> {
        Arc::new(CompositorObj)
    }
}

struct GlobalShm;
impl GlobalHandler<State> for GlobalShm {
    fn bind(self: Arc<Self>, h: &Handle, _d: &mut State, _c: ClientId, _g: GlobalId, o: ObjectId) -> Arc<dyn ObjectData<State>> {
        let _ = h.send_event(Message { sender_id: o.clone(), opcode: 0, args: smallvec![Argument::Uint(0)] });
        let _ = h.send_event(Message { sender_id: o, opcode: 0, args: smallvec![Argument::Uint(1)] });
        Arc::new(ShmObj)
    }
}

struct GlobalOutput;
impl GlobalHandler<State> for GlobalOutput {
    fn bind(self: Arc<Self>, h: &Handle, d: &mut State, _c: ClientId, _g: GlobalId, o: ObjectId) -> Arc<dyn ObjectData<State>> {
        let _ = h.send_event(Message {
            sender_id: o.clone(),
            opcode: 0,
            args: smallvec![
                Argument::Int(0),
                Argument::Int(0),
                Argument::Int(600),
                Argument::Int(340),
                Argument::Int(0),
                Argument::Str(Some(Box::new(d.make.clone()))),
                Argument::Str(Some(Box::new(d.model.clone()))),
                Argument::Int(0),
            ],
        });
        let _ = h.send_event(Message {
            sender_id: o.clone(),
            opcode: 1,
            args: smallvec![Argument::Uint(3), Argument::Int(d.w), Argument::Int(d.h), Argument::Int(d.r)],
        });
        let _ = h.send_event(Message {
            sender_id: o.clone(),
            opcode: 3,
            args: smallvec![Argument::Int(1)],
        });
        let _ = h.send_event(Message { sender_id: o, opcode: 2, args: smallvec![] });
        Arc::clone(&d.noop)
    }
}

struct GlobalSeat;
impl GlobalHandler<State> for GlobalSeat {
    fn bind(self: Arc<Self>, h: &Handle, d: &mut State, _c: ClientId, _g: GlobalId, o: ObjectId) -> Arc<dyn ObjectData<State>> {
        let _ = h.send_event(Message { sender_id: o.clone(), opcode: 0, args: smallvec![Argument::Uint(3)] });
        let _ = h.send_event(Message {
            sender_id: o,
            opcode: 1,
            args: smallvec![Argument::Str(Some(Box::new(d.seat_name.clone())))],
        });
        Arc::new(SeatObj)
    }
}

struct GlobalXdgWmBase;
impl GlobalHandler<State> for GlobalXdgWmBase {
    fn bind(self: Arc<Self>, _h: &Handle, _d: &mut State, _c: ClientId, _g: GlobalId, _o: ObjectId) -> Arc<dyn ObjectData<State>> {
        Arc::new(XdgWmBaseObj)
    }
}

#[cold]
fn bind_socket(s: &str) -> UnixListener {
    let dir = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| String::from("/run"));
    let path = format!("{}/{}", dir, s);
    let p = Path::new(&path);
    if p.exists() {
        let _ = fs::remove_file(p);
    }
    let listener = UnixListener::bind(p).unwrap();
    let _ = listener.set_nonblocking(true);
    listener
}

pub struct Compositor {
    s: String,
    w: i32,
    h: i32,
    r: i32,
    scene: ScenePack,
}

impl Compositor {
    #[inline(always)]
    pub fn Initialization(s: &str, w: i32, h: i32, r: i32) -> Self {
        ignore_signals();
        Self {
            s: String::from(s),
            w,
            h,
            r,
            scene: ScenePack::EMPTY,
        }
    }

    #[inline(always)]
    pub fn accept_scene(&mut self, scene: ScenePack) {
        self.scene = scene;
    }

    #[inline(always)]
    pub const fn scene(&self) -> ScenePack {
        self.scene
    }

    #[inline(always)]
    pub fn socketName(&self) -> &str {
        &self.s
    }

    pub fn Spawning(compositor: Self) -> JoinHandle<()> {
        let Compositor { s, w, h, r, scene } = compositor;
        let make = CString::new(s.as_str()).unwrap();
        let listener = bind_socket(&s);
        let client_data: Arc<dyn ClientData> = Arc::new(EmptyClient);
        thread::Builder::new()
            .name(s)
            .spawn(move || {
                let mut backend = Backend::<State>::new().unwrap();
                let mut handle = backend.handle();
                handle.create_global(&WL_COMPOSITOR_IF, 5, Arc::new(GlobalCompositor));
                handle.create_global(&WL_SHM_IF, 1, Arc::new(GlobalShm));
                handle.create_global(&WL_OUTPUT_IF, 4, Arc::new(GlobalOutput));
                handle.create_global(&WL_SEAT_IF, 7, Arc::new(GlobalSeat));
                handle.create_global(&XDG_WM_BASE_IF, 4, Arc::new(GlobalXdgWmBase));

                let mut state = State {
                    serial: 1,
                    commits: 0,
                    w,
                    h,
                    r,
                    make,
                    model: CString::from(c"Virtual-0"),
                    seat_name: CString::from(c"seat0"),
                    scene,
                    callbacks: SmallVec::new(),
                    buffers: SmallVec::new(),
                    noop: Arc::new(NoopObj),
                    surface_obj: Arc::new(SurfaceObj),
                    shm_pool_obj: Arc::new(ShmPoolObj),
                    xdg_surface_obj: Arc::new(XdgSurfaceObj),
                };
                let mut fds = [
                    PollFd {
                        fd: listener.as_raw_fd(),
                        events: POLLIN,
                        revents: 0,
                    },
                    PollFd {
                        fd: backend.poll_fd().as_raw_fd(),
                        events: POLLIN,
                        revents: 0,
                    },
                ];

                loop {
                    while let Ok((stream, _)) = listener.accept() {
                        let _ = handle.insert_client(stream, Arc::clone(&client_data));
                    }
                    let _ = backend.dispatch_all_clients(&mut state);
                    state.flush_frame(&handle);
                    let _ = backend.flush(None);
                    fds[0].revents = 0;
                    fds[1].revents = 0;
                    let _ = unsafe { poll(fds.as_mut_ptr(), fds.len(), -1) };
                }
            })
            .unwrap()
    }
}
