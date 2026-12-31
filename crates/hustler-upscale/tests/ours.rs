//! What is ours in this crate. (the older program's files are tested where they live. The libraries themselves need a card.)
use hustler_upscale::call;
use hustler_upscale::choice::{self, Upscaler};
use hustler_upscale::inputs::{Camera, View};

#[test]
fn the_game_draws_whole_squares_and_never_more_than_the_picture_has() {
    let of = |picture, part| choice::rounded(picture, part);
    // The six modes for the usual screen.
    let modes = [1.0, 0.77, 2.0 / 3.0, 0.58, 0.5, 1.0 / 3.0].map(|part| of([2560, 1440], part));
    assert_eq!(modes, [[2560, 1440], [1968, 1104], [1712, 960], [1488, 832], [1280, 720], [848, 480]]);
    assert_eq!(of([1920, 1080], 1.0), [1920, 1072], "1080 is no number of squares");
    assert_eq!(of([20, 20], 0.2), [16, 16]);
}

#[test]
fn xess_draws_at_its_own_steps() {
    let of = |picture, part| choice::rounded(picture, choice::for_upscaler(Upscaler::Xess, part));
    assert_eq!([[1920, 1080], [2560, 1440], [3440, 1440], [3840, 2160]].map(|p| of(p, 0.58)), [[1136, 640], [1504, 848], [2032, 848], [2256, 1280]]);
    assert_eq!(of([2560, 1440], 0.5), [1280, 720]);
    assert_eq!(choice::for_upscaler(Upscaler::Fsr, 0.58), 0.58);
}

#[test]
fn without_a_library_the_game_keeps_its_own() {
    choice::want(Some(2));
    // (Nothing is in place, and there is no card.)
    assert_eq!((choice::now(), choice::has_news(), choice::wants_own()), (Upscaler::Own, false, false));
    choice::want(None);
    assert!(choice::wants_own());
}

#[repr(C)]
struct Asks {
    kind: u64,
    next: usize,
    first: i32,
    second: i32,
    to: [usize; 2],
}

#[test]
fn the_offsets_within_a_pixel_are_amds() {
    let (mut x, mut y, mut count) = (9.0f32, 9.0f32, 0i32);
    let mut ask = |kind, first, second, to| {
        let mut q = Asks { kind, next: 0, first, second, to };
        call::query(std::ptr::null_mut(), (&raw mut q).cast())
    };
    assert_eq!(ask(0x1_0004, 1280, 2560, [&raw mut count as usize, 0]), 0);
    assert_eq!(count, 32);
    let to = [&raw mut x as usize, &raw mut y as usize];
    assert_eq!(ask(0x1_0005, 0, 32, to), 0);
    assert!((x - 0.0).abs() < 1e-6 && (y - (1.0 / 3.0 - 0.5)).abs() < 1e-6, "{x} {y}");
    assert_eq!(ask(0x1_0005, 33, 32, to), 0);
    assert!((x - (0.25 - 0.5)).abs() < 1e-6, "it begins anew: {x}");
    assert_ne!(ask(0x1_0005, 0, 0, to), 0);
    assert_ne!(ask(77, 0, 0, [0; 2]), 0);
}

#[test]
fn a_camera_counts_only_if_it_is_the_one_of_the_call() {
    let matrix = [[1.0, 0.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, -1.0, 0.0, 0.0], [10.0, 20.0, 30.0, 1.0]];
    let camera = Camera { matrix, near: 0.1, far: 1000.0, degrees: 60.0, aspect: 16.0 / 9.0 };
    let angle = 60f32.to_radians();
    let v = View::of(&camera, [1000.0, 0.1], angle, true).expect("the planes may come the other way round");
    assert_eq!((v.at, v.forward), ([10.0, 20.0, 30.0], [0.0, 1.0, 0.0]));
    // Where the camera is, is nought for it; what is before it lies in the negative of its third direction.
    let seen = |p: [f32; 4]| -> [f32; 4] { std::array::from_fn(|c| (0..4).map(|r| p[r] * v.from_world[r][c]).sum()) };
    assert_eq!(seen([10.0, 20.0, 30.0, 1.0])[..3], [0.0; 3]);
    assert_eq!(seen([10.0, 25.0, 30.0, 1.0])[2], -5.0);
    // Near is one and far is nought.
    let depth = |z: f32| (z * v.to_clip[2][2] + v.to_clip[3][2]) / (z * v.to_clip[2][3]);
    assert!((depth(-0.1) - 1.0).abs() < 1e-4 && depth(-1000.0).abs() < 1e-4);
    assert!(View::of(&camera, [0.1, 500.0], angle, true).is_none());
    assert!(View::of(&camera, [0.1, 1000.0], angle * 1.1, true).is_none());
    let bent = Camera { matrix: [[1.0, 0.5, 0.0, 0.0], matrix[1], matrix[2], matrix[3]], ..camera };
    assert!(View::of(&bent, [0.1, 1000.0], angle, true).is_none());
}
