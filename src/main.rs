#![allow(non_snake_case)]

use Subsystem_for_Arxumbra::{Quad, application, compositor};

macro_rules! textures {
    ($($name:literal),*) => { [$(include_bytes!(concat!("../assets/", $name, "_bc7_z22.ktx2")).as_slice()),*] };
}

static TEXTURES: [&[u8]; 7] =
    textures!["panel", "icon_2k", "title", "divider", "button", "btn_home", "btn_modules"];

const fn quad(texture: usize, x: f32, y: f32, w: f32, h: f32) -> Quad {
    Quad { texture, x, y, w, h }
}

/// Draw order, back to front, in fractions of the window. The first quad is the sliding panel.
static QUADS: [Quad; 8] = [
    quad(0, 0.0, 0.0, 0.333, 1.0),
    quad(1, 0.0023, 0.0042, 0.0542, 0.0963),
    quad(2, 0.0627, 0.0150, 0.2626, 0.0748),
    quad(3, 0.0023, 0.0908, 0.3283, 0.1208),
    quad(4, 0.0265, 0.2320, 0.2800, 0.1274),
    quad(5, 0.1446, 0.2568, 0.0438, 0.0778),
    quad(4, 0.0265, 0.3817, 0.2800, 0.1274),
    quad(6, 0.1446, 0.4065, 0.0438, 0.0778),
];

fn main() {
    compositor::spawn(c"Linux-Subsystem-for-Arxumbra", 1920, 1080, 60_000);
    application::run(&TEXTURES, &QUADS);
}
