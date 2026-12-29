#![allow(non_snake_case)]

pub mod application;
pub mod compositor;

/// A textured rectangle; `x`, `y`, `w`, `h` are fractions of the window, origin top-left.
#[derive(Clone, Copy)]
pub struct Quad {
    pub texture: usize,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
