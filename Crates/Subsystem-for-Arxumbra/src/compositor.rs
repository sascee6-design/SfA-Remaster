//! A minimal in-process Wayland server: it answers the handshake and releases buffers and frames.

use std::ffi::{CStr, CString};
use std::os::fd::{AsRawFd, OwnedFd, RawFd};
use std::os::unix::net::UnixListener;
use std::path::PathBuf;
use std::sync::Arc;
use std::thread;

use wayland_backend::protocol::{AllowNull, Argument, ArgumentType, Interface, Message, MessageDesc};
use wayland_backend::rs::server::{
    Backend, ClientData, ClientId, DisconnectReason, GlobalHandler, GlobalId, Handle, ObjectData,
    ObjectId,
};
use wayland_backend::smallvec::{SmallVec, smallvec};

use ArgumentType::{Array, Fd, Int, NewId, Uint};

const STR: ArgumentType = ArgumentType::Str(AllowNull::No);
const OBJECT: ArgumentType = ArgumentType::Object(AllowNull::No);
const NULLABLE: ArgumentType = ArgumentType::Object(AllowNull::Yes);

const fn msg(name: &'static str, signature: &'static [ArgumentType]) -> MessageDesc {
    MessageDesc { name, signature, since: 1, is_destructor: false, child_interface: None, arg_interfaces: &[] }
}

const fn since(since: u32, message: MessageDesc) -> MessageDesc {
    MessageDesc { since, ..message }
}

const fn dtor(name: &'static str) -> MessageDesc {
    MessageDesc { is_destructor: true, ..msg(name, &[]) }
}

const fn ctor(name: &'static str, child: &'static Interface) -> MessageDesc {
    MessageDesc { child_interface: Some(child), ..msg(name, &[NewId]) }
}

macro_rules! interfaces {
    ($($id:ident = $name:literal $version:literal [$($request:expr),* $(,)?] [$($event:expr),* $(,)?];)*) => {$(
        static $id: Interface = Interface {
            name: $name,
            version: $version,
            requests: &[$($request),*],
            events: &[$($event),*],
            c_ptr: None,
        };
    )*};
}

interfaces! {
    CALLBACK = "wl_callback" 1 [] [MessageDesc { is_destructor: true, ..msg("done", &[Uint]) }];
    BUFFER = "wl_buffer" 1 [dtor("destroy")] [msg("release", &[])];
    REGION = "wl_region" 1 [dtor("destroy"), msg("add", &[Int, Int, Int, Int]), msg("subtract", &[Int, Int, Int, Int])] [];
    SURFACE = "wl_surface" 5 [
        dtor("destroy"),
        MessageDesc { arg_interfaces: &[&BUFFER], ..msg("attach", &[NULLABLE, Int, Int]) },
        msg("damage", &[Int, Int, Int, Int]),
        ctor("frame", &CALLBACK),
        MessageDesc { arg_interfaces: &[&REGION], ..msg("set_opaque_region", &[NULLABLE]) },
        MessageDesc { arg_interfaces: &[&REGION], ..msg("set_input_region", &[NULLABLE]) },
        msg("commit", &[]),
    ] [];
    COMPOSITOR = "wl_compositor" 5 [ctor("create_surface", &SURFACE), ctor("create_region", &REGION)] [];
    SHM_POOL = "wl_shm_pool" 1 [
        MessageDesc { child_interface: Some(&BUFFER), ..msg("create_buffer", &[NewId, Int, Int, Int, Int, Uint]) },
        dtor("destroy"),
        msg("resize", &[Int]),
    ] [];
    SHM = "wl_shm" 1 [MessageDesc { child_interface: Some(&SHM_POOL), ..msg("create_pool", &[NewId, Fd, Int]) }] [msg("format", &[Uint])];
    OUTPUT = "wl_output" 4 [since(3, dtor("release"))] [
        msg("geometry", &[Int, Int, Int, Int, Int, STR, STR, Int]),
        msg("mode", &[Uint, Int, Int, Int]),
        since(2, msg("done", &[])),
        since(2, msg("scale", &[Int])),
        since(4, msg("name", &[STR])),
        since(4, msg("description", &[STR])),
    ];
    POINTER = "wl_pointer" 7 [
        MessageDesc { arg_interfaces: &[&SURFACE], ..msg("set_cursor", &[Uint, NULLABLE, Int, Int]) },
        since(3, dtor("release")),
    ] [];
    KEYBOARD = "wl_keyboard" 7 [since(3, dtor("release"))] [];
    TOUCH = "wl_touch" 7 [since(3, dtor("release"))] [];
    SEAT = "wl_seat" 7 [
        ctor("get_pointer", &POINTER),
        ctor("get_keyboard", &KEYBOARD),
        ctor("get_touch", &TOUCH),
        since(5, dtor("release")),
    ] [msg("capabilities", &[Uint]), since(2, msg("name", &[STR]))];
    POSITIONER = "xdg_positioner" 4 [dtor("destroy")] [];
    TOPLEVEL = "xdg_toplevel" 4 [dtor("destroy")] [msg("configure", &[Int, Int, Array])];
    XDG_SURFACE = "xdg_surface" 4 [dtor("destroy"), ctor("get_toplevel", &TOPLEVEL)] [msg("configure", &[Uint])];
    WM_BASE = "xdg_wm_base" 4 [
        dtor("destroy"),
        ctor("create_positioner", &POSITIONER),
        MessageDesc { child_interface: Some(&XDG_SURFACE), arg_interfaces: &[&SURFACE], ..msg("get_xdg_surface", &[NewId, OBJECT]) },
        msg("pong", &[Uint]),
    ] [msg("ping", &[Uint])];
}

/// What an object does with requests; the discriminant indexes `State::objects`.
#[derive(Clone, Copy)]
enum Object {
    Inert,
    Compositor,
    Surface,
    Shm,
    ShmPool,
    Seat,
    WmBase,
    XdgSurface,
}

const OBJECTS: [Object; 8] = [
    Object::Inert,
    Object::Compositor,
    Object::Surface,
    Object::Shm,
    Object::ShmPool,
    Object::Seat,
    Object::WmBase,
    Object::XdgSurface,
];

#[derive(Clone, Copy)]
enum Global {
    Compositor,
    Shm,
    Output,
    Seat,
    WmBase,
}

struct State {
    serial: u32,
    width: i32,
    height: i32,
    refresh: i32,
    make: CString,
    buffers: Vec<ObjectId>,
    callbacks: Vec<ObjectId>,
    objects: [Arc<dyn ObjectData<State>>; 8],
}

impl State {
    fn object(&self, object: Object) -> Arc<dyn ObjectData<State>> {
        Arc::clone(&self.objects[object as usize])
    }

    fn next_serial(&mut self) -> u32 {
        self.serial = self.serial.wrapping_add(1);
        self.serial
    }

    /// Releases every attached buffer and completes every pending frame callback.
    fn finish_frame(&mut self, handle: &Handle) {
        for buffer in self.buffers.drain(..) {
            send(handle, buffer, 0, smallvec![]);
        }
        if !self.callbacks.is_empty() {
            let time = self.next_serial();
            for callback in self.callbacks.drain(..) {
                send(handle, callback, 0, smallvec![Argument::Uint(time)]);
            }
        }
    }
}

type Arg = Argument<ObjectId, RawFd>;

/// A failed send means the client is already gone, so there is nothing to report.
fn send(handle: &Handle, sender_id: ObjectId, opcode: u16, args: SmallVec<[Arg; 4]>) {
    let _ = handle.send_event(Message { sender_id, opcode, args });
}

fn text(value: &CStr) -> Arg {
    Argument::Str(Some(Box::new(value.to_owned())))
}

impl ObjectData<State> for Object {
    fn request(
        self: Arc<Self>,
        handle: &Handle,
        state: &mut State,
        _: ClientId,
        message: Message<ObjectId, OwnedFd>,
    ) -> Option<Arc<dyn ObjectData<State>>> {
        match (*self, message.opcode, message.args.first()) {
            (Object::Surface, 1, Some(Argument::Object(buffer))) => state.buffers.push(buffer.clone()),
            (Object::Surface, 3, Some(Argument::NewId(callback))) => state.callbacks.push(callback.clone()),
            (Object::Surface, 6, _) => state.finish_frame(handle),
            (Object::XdgSurface, 1, Some(Argument::NewId(toplevel))) => {
                let configure = smallvec![Argument::Int(state.width), Argument::Int(state.height), Argument::Array(Box::default())];
                send(handle, toplevel.clone(), 0, configure);
                let serial = state.next_serial();
                send(handle, message.sender_id.clone(), 0, smallvec![Argument::Uint(serial)]);
            }
            _ => {}
        }
        // Every request that creates an object must hand back that object's behaviour.
        message.args.iter().any(|a| matches!(a, Argument::NewId(_))).then(|| {
            state.object(match (*self, message.opcode) {
                (Object::Compositor, 0) => Object::Surface,
                (Object::Shm, 0) => Object::ShmPool,
                (Object::WmBase, 2) => Object::XdgSurface,
                _ => Object::Inert,
            })
        })
    }

    fn destroyed(self: Arc<Self>, _: &Handle, _: &mut State, _: ClientId, _: ObjectId) {}
}

impl GlobalHandler<State> for Global {
    fn bind(
        self: Arc<Self>,
        handle: &Handle,
        state: &mut State,
        _: ClientId,
        _: GlobalId,
        id: ObjectId,
    ) -> Arc<dyn ObjectData<State>> {
        let event = |opcode, args| send(handle, id.clone(), opcode, args);
        state.object(match *self {
            Global::Compositor => Object::Compositor,
            Global::Shm => {
                event(0, smallvec![Argument::Uint(0)]); // ARGB8888
                event(0, smallvec![Argument::Uint(1)]); // XRGB8888
                Object::Shm
            }
            Global::Output => {
                use Argument::{Int, Uint};
                event(0, smallvec![Int(0), Int(0), Int(600), Int(340), Int(0), text(&state.make), text(c"Virtual-0"), Int(0)]);
                event(1, smallvec![Uint(3), Int(state.width), Int(state.height), Int(state.refresh)]);
                event(3, smallvec![Int(1)]);
                event(2, smallvec![]);
                Object::Inert
            }
            Global::Seat => {
                event(0, smallvec![Argument::Uint(3)]); // pointer | keyboard
                event(1, smallvec![text(c"seat0")]);
                Object::Seat
            }
            Global::WmBase => Object::WmBase,
        })
    }
}

struct Client;

impl ClientData for Client {
    fn initialized(&self, _: ClientId) {}
    fn disconnected(&self, _: ClientId, _: DisconnectReason) {}
}

#[repr(C)]
struct PollFd {
    fd: i32,
    events: i16,
    revents: i16,
}

unsafe extern "C" {
    fn signal(signum: i32, handler: usize) -> usize;
    fn poll(fds: *mut PollFd, count: usize, timeout: i32) -> i32;
}

/// Ignores termination signals, then serves `$XDG_RUNTIME_DIR/<name>` on its own thread.
pub fn spawn(name: &'static CStr, width: i32, height: i32, refresh: i32) {
    const SIG_IGN: usize = 1;
    for signum in [1, 2, 3, 15, 20] {
        // SAFETY: installing SIG_IGN for a valid signal number has no preconditions.
        unsafe { signal(signum, SIG_IGN) };
    }

    let title = name.to_str().expect("UTF-8 socket name");
    let path = std::env::var_os("XDG_RUNTIME_DIR").map_or_else(|| PathBuf::from("/run"), PathBuf::from).join(title);
    let _ = std::fs::remove_file(&path);
    let listener = UnixListener::bind(&path).expect("bind Wayland socket");
    listener.set_nonblocking(true).expect("non-blocking Wayland socket");

    thread::Builder::new()
        .name(title.to_owned())
        .spawn(move || serve(listener, name, width, height, refresh))
        .expect("spawn compositor thread");
}

fn serve(listener: UnixListener, make: &CStr, width: i32, height: i32, refresh: i32) -> ! {
    let mut backend = Backend::<State>::new().expect("Wayland server backend");
    let mut handle = backend.handle();
    for (interface, global) in [
        (&COMPOSITOR, Global::Compositor),
        (&SHM, Global::Shm),
        (&OUTPUT, Global::Output),
        (&SEAT, Global::Seat),
        (&WM_BASE, Global::WmBase),
    ] {
        handle.create_global(interface, interface.version, Arc::new(global));
    }

    let mut state = State {
        serial: 1,
        width,
        height,
        refresh,
        make: make.to_owned(),
        buffers: Vec::new(),
        callbacks: Vec::new(),
        objects: OBJECTS.map(|object| Arc::new(object) as Arc<dyn ObjectData<State>>),
    };
    let client: Arc<dyn ClientData> = Arc::new(Client);
    const POLLIN: i16 = 1;
    let mut fds = [listener.as_raw_fd(), backend.poll_fd().as_raw_fd()]
        .map(|fd| PollFd { fd, events: POLLIN, revents: 0 });

    loop {
        while let Ok((stream, _)) = listener.accept() {
            let _ = handle.insert_client(stream, Arc::clone(&client));
        }
        let _ = backend.dispatch_all_clients(&mut state);
        state.finish_frame(&handle);
        let _ = backend.flush(None);
        // SAFETY: `fds` is a live array of `fds.len()` pollfd structures.
        unsafe { poll(fds.as_mut_ptr(), fds.len(), -1) };
    }
}
