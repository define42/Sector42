//! CPU scene building and game simulation run on native Rust and WASM.
//! Only the browser bindings and the GPU backend depend on the web platform.
#[cfg(target_arch = "wasm32")]
mod browser;
#[cfg(target_arch = "wasm32")]
mod renderer;

mod combat;
mod demo;
mod duel;
mod scene;
mod simulation;
mod textures;
mod walk;

pub use demo::station;
pub use scene::Scene;
pub use simulation::Simulation;
