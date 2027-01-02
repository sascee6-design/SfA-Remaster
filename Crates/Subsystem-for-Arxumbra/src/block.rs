//! Busy-poll a future that is already driven by the caller.
//!
//! The waker never dereferences its data pointer. `request_adapter` /
//! `request_device` are polled until `Ready`, matching the archive `block_on`.

#![allow(unsafe_code)]

use std::future::Future;
use std::pin::pin;
use std::task::{Context, Poll, RawWaker, RawWakerVTable, Waker};
use std::thread;

pub fn block_on<F: Future>(fut: F) -> F::Output {
    static VT: RawWakerVTable = RawWakerVTable::new(
        |_| RawWaker::new(std::ptr::null(), &VT),
        |_| {},
        |_| {},
        |_| {},
    );
    // SAFETY: every vtable entry ignores the data pointer, which is null.
    // The loop polls until Ready, so a dropped wake cannot hang the call.
    let waker = unsafe { Waker::from_raw(RawWaker::new(std::ptr::null(), &VT)) };
    let mut cx = Context::from_waker(&waker);
    let mut fut = pin!(fut);
    loop {
        if let Poll::Ready(value) = fut.as_mut().poll(&mut cx) {
            return value;
        }
        thread::yield_now();
    }
}
