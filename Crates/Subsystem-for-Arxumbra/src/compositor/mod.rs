//! Compositor thread. Socket path, ignored signals, globals, and the
//! accept / dispatch / flush-frame / flush / poll rhythm of the archive.

mod ffi;
mod proto;

use std::os::fd::{AsRawFd, IntoRawFd};
use std::os::unix::net::UnixListener;
use std::path::PathBuf;
use std::thread;

use ffi::{EvArg, Resource};

use crate::halt;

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
    ptr: *const ffi::WlInterface,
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
    fn from_tables(tables: &proto::Tables) -> Self {
        let mut ifaces = [IfaceInfo {
            ptr: std::ptr::null(),
            version: 0,
        }; KIND_N];
        for kind in KINDS {
            if let Some(slot) = ifaces.get_mut(kind as usize) {
                slot.ptr = tables.ptr(kind);
                slot.version = proto::Tables::version(kind);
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
                // `wl_callback.done` is a destructor event. The archive marks it
                // `is_destructor`, so the server object is dropped after the send.
                callback.destroy();
            }
        }
    }

    fn make_resource(&mut self, client: ffi::Client, kind: Kind, id: u32) -> Resource {
        let Some(info) = self.ifaces.get(kind as usize).copied() else {
            return Resource::null();
        };
        if info.ptr.is_null() || id == 0 {
            return Resource::null();
        }
        let resource = ffi::create_resource(client, info.ptr, info.version, id);
        if resource.is_null() {
            return resource;
        }
        let tag = Box::into_raw(Box::new(Tag { state: self, kind }));
        ffi::arm(resource, tag);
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

fn handle_bind(state: &mut State, client: ffi::Client, version: u32, id: u32, kind: Kind) {
    let Some(info) = state.ifaces.get(kind as usize).copied() else {
        return;
    };
    let mut ver = version.min(i32::MAX as u32) as i32;
    if ver <= 0 || ver > info.version {
        ver = info.version;
    }
    let resource = ffi::create_resource(client, info.ptr, ver, id);
    if resource.is_null() {
        return;
    }
    let tag = Box::into_raw(Box::new(Tag { state, kind }));
    ffi::arm(resource, tag);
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

pub(crate) fn spawn_compositor() {
    ffi::ignore_signals();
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
    let Some(display) = ffi::display_create() else {
        halt()
    };
    let mut tables = proto::Tables::new();
    proto::wire(&mut tables);
    let mut state = State::from_tables(&tables);
    let state_ptr: *mut State = &mut state;
    let globals = [
        (Kind::Compositor, ffi::GlobalSlot::Compositor),
        (Kind::Shm, ffi::GlobalSlot::Shm),
        (Kind::Output, ffi::GlobalSlot::Output),
        (Kind::Seat, ffi::GlobalSlot::Seat),
        (Kind::WmBase, ffi::GlobalSlot::WmBase),
    ];
    for (kind, slot) in globals {
        if !ffi::add_global(
            display,
            tables.ptr(kind),
            proto::Tables::version(kind),
            state_ptr.cast(),
            slot,
        ) {
            halt();
        }
    }
    let Some((display_fd, eloop)) = ffi::event_loop_fd(display) else {
        halt()
    };
    let listen_fd = listener.as_raw_fd();
    loop {
        while let Ok((stream, _)) = listener.accept() {
            match stream.set_nonblocking(true) {
                Ok(()) | Err(_) => {}
            }
            ffi::adopt_client(display, stream.into_raw_fd());
        }
        ffi::dispatch_loop(eloop);
        state.flush_frame();
        ffi::flush_clients(display);
        ffi::poll_pair(listen_fd, display_fd);
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::panic, clippy::unwrap_used, clippy::expect_used, unsafe_code)]

    use std::io::{Read, Write};
    use std::os::unix::net::UnixStream;
    use std::time::Duration;

    use super::*;

    #[test]
    fn protocol_matches_archive_globals_and_configure() {
        let dir = "/tmp/sfa-rt";
        let _ = std::fs::create_dir_all(dir);
        unsafe { std::env::set_var("XDG_RUNTIME_DIR", dir) };
        spawn_compositor();
        let path = std::path::Path::new(dir).join(NAME);
        let mut stream = None;
        for _ in 0..50 {
            if let Ok(sock) = UnixStream::connect(&path) {
                stream = Some(sock);
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        let mut stream = stream.expect("compositor socket");
        stream
            .set_read_timeout(Some(Duration::from_millis(200)))
            .expect("timeout");
        stream
            .set_write_timeout(Some(Duration::from_secs(1)))
            .expect("write timeout");

        write_msg(&mut stream, 1, 1, &2u32.to_ne_bytes());
        let globals = wait_msgs(&mut stream, |msgs| {
            msgs.iter().filter(|(id, _, _)| *id == 2).count() >= 5
        });
        let mut found = Vec::new();
        for (id, op, payload) in &globals {
            if *id == 2 && *op == 0 {
                let mut p = payload.as_slice();
                let name = take_u32(&mut p).expect("name");
                let iface = take_str(&mut p).expect("iface");
                let version = take_u32(&mut p).expect("ver");
                found.push((name, iface, version));
            }
        }
        let expect = [
            ("wl_compositor", 5u32),
            ("wl_shm", 1),
            ("wl_output", 4),
            ("wl_seat", 7),
            ("xdg_wm_base", 4),
        ];
        assert_eq!(found.len(), 5, "{found:?}");
        for (i, (iface, ver)) in expect.iter().enumerate() {
            assert_eq!(found[i].1, *iface, "{found:?}");
            assert_eq!(found[i].2, *ver, "{found:?}");
        }

        let mut next_id = 3u32;
        let mut ids = std::collections::HashMap::new();
        for (name, iface, version) in &found {
            let mut payload = Vec::new();
            payload.extend(name.to_ne_bytes());
            push_str(&mut payload, iface);
            payload.extend(version.to_ne_bytes());
            payload.extend(next_id.to_ne_bytes());
            write_msg(&mut stream, 2, 0, &payload);
            ids.insert(iface.clone(), next_id);
            next_id += 1;
        }
        let bound = wait_msgs(&mut stream, |msgs| {
            msgs.iter()
                .any(|(id, op, _)| *id == ids["wl_shm"] && *op == 0)
                && msgs
                    .iter()
                    .any(|(id, op, _)| *id == ids["wl_output"] && *op == 2)
                && msgs
                    .iter()
                    .any(|(id, op, _)| *id == ids["wl_seat"] && *op == 1)
        });
        let shm: Vec<_> = bound
            .iter()
            .filter(|(id, _, _)| *id == ids["wl_shm"])
            .collect();
        assert!(shm.len() >= 2, "{shm:?}");
        assert_eq!(shm[0].1, 0);
        assert_eq!(take_u32(&mut shm[0].2.as_slice()), Some(0));
        assert_eq!(shm[1].1, 0);
        assert_eq!(take_u32(&mut shm[1].2.as_slice()), Some(1));

        let output: Vec<_> = bound
            .iter()
            .filter(|(id, _, _)| *id == ids["wl_output"])
            .map(|m| (m.1, m.2.clone()))
            .collect();
        assert!(output.len() >= 4, "{output:?}");
        assert_eq!(output[0].0, 0, "geometry first");
        let mut geo = output[0].1.as_slice();
        assert_eq!(take_i32(&mut geo), Some(0));
        assert_eq!(take_i32(&mut geo), Some(0));
        assert_eq!(take_i32(&mut geo), Some(600));
        assert_eq!(take_i32(&mut geo), Some(340));
        assert_eq!(take_i32(&mut geo), Some(0));
        assert_eq!(
            take_str(&mut geo).as_deref(),
            Some("Linux-Subsystem-for-Arxumbra")
        );
        assert_eq!(take_str(&mut geo).as_deref(), Some("Virtual-0"));
        assert_eq!(take_i32(&mut geo), Some(0));
        assert_eq!(output[1].0, 1, "mode");
        let mut mode = output[1].1.as_slice();
        assert_eq!(take_u32(&mut mode), Some(3));
        assert_eq!(take_i32(&mut mode), Some(1920));
        assert_eq!(take_i32(&mut mode), Some(1080));
        assert_eq!(take_i32(&mut mode), Some(60_000));
        assert_eq!(output[2].0, 3, "scale before done");
        assert_eq!(take_i32(&mut output[2].1.as_slice()), Some(1));
        assert_eq!(output[3].0, 2, "done last");

        let seat: Vec<_> = bound
            .iter()
            .filter(|(id, _, _)| *id == ids["wl_seat"])
            .collect();
        assert!(seat.len() >= 2, "{seat:?}");
        assert_eq!(seat[0].1, 0);
        assert_eq!(take_u32(&mut seat[0].2.as_slice()), Some(3));
        assert_eq!(seat[1].1, 1);
        assert_eq!(
            take_str(&mut seat[1].2.as_slice()).as_deref(),
            Some("seat0")
        );

        let surface_id = next_id;
        next_id += 1;
        write_msg(
            &mut stream,
            ids["wl_compositor"],
            0,
            &surface_id.to_ne_bytes(),
        );
        let xdg_id = next_id;
        next_id += 1;
        let mut payload = Vec::new();
        payload.extend(xdg_id.to_ne_bytes());
        payload.extend(surface_id.to_ne_bytes());
        write_msg(&mut stream, ids["xdg_wm_base"], 2, &payload);
        let top_id = next_id;
        write_msg(&mut stream, xdg_id, 1, &top_id.to_ne_bytes());
        let conf = wait_msgs(&mut stream, |msgs| {
            msgs.iter().any(|(id, op, _)| *id == top_id && *op == 0)
                && msgs.iter().any(|(id, op, _)| *id == xdg_id && *op == 0)
        });
        let top = conf
            .iter()
            .find(|(id, op, _)| *id == top_id && *op == 0)
            .expect("toplevel configure");
        let xdg = conf
            .iter()
            .find(|(id, op, _)| *id == xdg_id && *op == 0)
            .expect("xdg configure");
        let top_pos = conf.iter().position(|m| m.0 == top_id).expect("pos");
        let xdg_pos = conf.iter().position(|m| m.0 == xdg_id).expect("pos");
        assert!(
            top_pos < xdg_pos,
            "toplevel configure precedes xdg_surface configure"
        );
        let mut body = top.2.as_slice();
        assert_eq!(take_i32(&mut body), Some(1920));
        assert_eq!(take_i32(&mut body), Some(1080));
        assert_eq!(take_u32(&mut body), Some(0), "empty states array");
        assert_eq!(
            take_u32(&mut xdg.2.as_slice()),
            Some(2),
            "first serial is 2"
        );

        let cb_id = top_id + 1;
        write_msg(&mut stream, surface_id, 3, &cb_id.to_ne_bytes());
        write_msg(&mut stream, surface_id, 6, &[]);
        let done = wait_msgs(&mut stream, |msgs| {
            msgs.iter().any(|(id, op, _)| *id == cb_id && *op == 0)
        });
        let cb = done
            .iter()
            .find(|(id, op, _)| *id == cb_id && *op == 0)
            .expect("callback done");
        assert_eq!(
            take_u32(&mut cb.2.as_slice()),
            Some(3),
            "commit consumes the next serial"
        );
    }

    fn write_msg(stream: &mut UnixStream, object: u32, opcode: u16, payload: &[u8]) {
        let size = (8 + payload.len()) as u32;
        let word = (size << 16) | u32::from(opcode);
        stream.write_all(&object.to_ne_bytes()).expect("write");
        stream.write_all(&word.to_ne_bytes()).expect("write");
        stream.write_all(payload).expect("write");
        stream.flush().expect("flush");
    }

    fn push_str(buf: &mut Vec<u8>, text: &str) {
        let mut raw = text.as_bytes().to_vec();
        raw.push(0);
        let len = raw.len() as u32;
        buf.extend(len.to_ne_bytes());
        let pad = (4 - (raw.len() % 4)) % 4;
        buf.extend(raw);
        buf.extend(std::iter::repeat_n(0u8, pad));
    }

    fn take_u32(p: &mut &[u8]) -> Option<u32> {
        let bytes: [u8; 4] = p.get(..4)?.try_into().ok()?;
        *p = p.get(4..)?;
        Some(u32::from_ne_bytes(bytes))
    }

    fn take_i32(p: &mut &[u8]) -> Option<i32> {
        take_u32(p).map(|v| v as i32)
    }

    fn take_str(p: &mut &[u8]) -> Option<String> {
        let len = take_u32(p)? as usize;
        if len == 0 {
            return Some(String::new());
        }
        let raw = p.get(..len)?;
        let pad = (4 - (len % 4)) % 4;
        let total = len + pad;
        if p.len() < total {
            return None;
        }
        *p = p.get(total..)?;
        let text = raw.get(..len - 1)?;
        Some(String::from_utf8_lossy(text).into_owned())
    }

    fn wait_msgs(
        stream: &mut UnixStream,
        ready: impl Fn(&[(u32, u16, Vec<u8>)]) -> bool,
    ) -> Vec<(u32, u16, Vec<u8>)> {
        let mut acc = Vec::new();
        for _ in 0..30 {
            let mut tmp = [0u8; 4096];
            match stream.read(&mut tmp) {
                Ok(0) => break,
                Ok(n) => acc.extend_from_slice(&tmp[..n]),
                Err(err)
                    if err.kind() == std::io::ErrorKind::WouldBlock
                        || err.kind() == std::io::ErrorKind::TimedOut => {}
                Err(_) => break,
            }
            let msgs = parse_msgs(&acc);
            if ready(&msgs) {
                return msgs;
            }
            thread::sleep(Duration::from_millis(30));
        }
        let msgs = parse_msgs(&acc);
        panic!("timed out waiting for wayland events: {msgs:?}");
    }

    fn parse_msgs(buf: &[u8]) -> Vec<(u32, u16, Vec<u8>)> {
        let mut out = Vec::new();
        let mut i = 0usize;
        while i + 8 <= buf.len() {
            let Some(id_bytes) = buf.get(i..i + 4) else {
                break;
            };
            let Some(word_bytes) = buf.get(i + 4..i + 8) else {
                break;
            };
            let Ok(id_bytes) = <[u8; 4]>::try_from(id_bytes) else {
                break;
            };
            let Ok(word_bytes) = <[u8; 4]>::try_from(word_bytes) else {
                break;
            };
            let id = u32::from_ne_bytes(id_bytes);
            let word = u32::from_ne_bytes(word_bytes);
            let size = (word >> 16) as usize;
            let op = (word & 0xffff) as u16;
            if size < 8 || i + size > buf.len() {
                break;
            }
            let Some(payload) = buf.get(i + 8..i + size) else {
                break;
            };
            out.push((id, op, payload.to_vec()));
            i += size;
        }
        out
    }
}
