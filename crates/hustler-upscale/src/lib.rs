//! FSR and XeSS, upscaling and frames between frames, for the PC renderer.
//!
//! The game calls AMD's FidelityFX for its upscaler on one of the consoles, with everything such a library wants to know of a frame. The older program answers that
//! call with AMD's and Intel's libraries for the PC. Its files for that are compiled here as they are (`larp-gpu/src/ffx.rs`, `fsr.rs`, `fsrfg.rs`,
//! `xess.rs`, `xefg.rs`), so what a new release of the shared part changes in them changes here. They ask for lists, textures and options in the words of the older program's
//! renderer; [`around`] has those words for this one. If one of the files wants something new of its surroundings, this crate does not compile,
//! and says what.
//!
//! * [`choice`]: which upscaler answers, and how large the game draws for it.
//! * [`call`]: the game's four calls.
//! * [`inputs`]: what a frame between two frames is made from, kept from the game's call to its present.
//! * [`between`]: AMD's frames between frames. (Intel's come from its own swap chain: [`xess_chain`].)
#![allow(clippy::missing_safety_doc, reason = "the contracts stand at the functions that call these")]

#[path = "../../larp-gpu/src/ffx.rs"]
#[allow(dead_code, clippy::all)]
mod ffx;
#[path = "../../larp-gpu/src/fsr.rs"]
#[allow(dead_code, clippy::all)]
mod fsr;
#[path = "../../larp-gpu/src/fsrfg.rs"]
#[allow(dead_code, clippy::all)]
mod fsrfg;
#[path = "../../larp-gpu/src/xefg.rs"]
#[allow(dead_code, clippy::all)]
mod xefg;
#[path = "../../larp-gpu/src/xess.rs"]
#[allow(dead_code, clippy::all)]
mod xess;

mod around;
use around::{barriers, cardzones, descriptor, dlss, dlssfg, draw, hdr, host, list, object, resource, sharpen};

pub mod between;
pub mod call;
pub mod choice;
pub mod inputs;
pub mod xess_chain;

pub use around::{begin, set_sharpness};
