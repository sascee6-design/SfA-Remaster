#![allow(non_snake_case)]

#[repr(C, align(32))]
#[derive(Clone, Copy)]
pub struct SpriteDesc {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub s: &'static [u8],
}

#[repr(C, align(64))]
#[derive(Clone, Copy)]
pub struct ScenePack {
    pub items: &'static [SpriteDesc],
}

impl ScenePack {
    pub const EMPTY: Self = Self { items: &[] };

    #[inline(always)]
    pub const fn new(items: &'static [SpriteDesc]) -> Self {
        Self { items }
    }
}

#[cfg(feature = "Compositor")]
mod compositor;
#[cfg(feature = "Compositor")]
pub use compositor::Compositor;

#[cfg(feature = "Application")]
mod application;
#[cfg(feature = "Application")]
pub use application::Application;

#[cfg(feature = "Entry-point")]
#[macro_export]
macro_rules! Entry_point {
    (
        0: $s:expr, $w:expr, $h:expr, $r:expr $(,)?;
        1: $(
            $idx:literal :
                x: $x:expr,
                y: $y:expr,
                w: $w_i:expr,
                h: $h_i:expr,
                s: $src:expr
        ),+ $(,)? ;
    ) => {
        static __ARXUMBRA_SCENE: &[$crate::SpriteDesc] = &[
            $(
                $crate::SpriteDesc {
                    x: $x,
                    y: $y,
                    w: $w_i,
                    h: $h_i,
                    s: include_bytes!($src),
                },
            )+
        ];
        fn main() {
            let mut c = $crate::Compositor::Initialization($s, $w, $h, $r);
            let a = $crate::Application::Initialization(__ARXUMBRA_SCENE);
            c.accept_scene(a.scene());
            let _ = $crate::Compositor::Spawning(c);
            $crate::Application::Spawning(a);
        }
    };
    (
        0: $s:expr, $w:expr, $h:expr, $r:expr $(,)?;
    ) => {
        fn main() {
            let c = $crate::Compositor::Initialization($s, $w, $h, $r);
            let _ = $crate::Compositor::Spawning(c).join();
        }
    };
    (
        1: $(
            $idx:literal :
                x: $x:expr,
                y: $y:expr,
                w: $w_i:expr,
                h: $h_i:expr,
                s: $src:expr
        ),+ $(,)? ;
    ) => {
        static __ARXUMBRA_SCENE: &[$crate::SpriteDesc] = &[
            $(
                $crate::SpriteDesc {
                    x: $x,
                    y: $y,
                    w: $w_i,
                    h: $h_i,
                    s: include_bytes!($src),
                },
            )+
        ];
        fn main() {
            let a = $crate::Application::Initialization(__ARXUMBRA_SCENE);
            $crate::Application::Spawning(a);
        }
    };
}
