#[cfg(target_arch = "wasm32")]
mod browser;
#[cfg(any(test, target_arch = "wasm32"))]
mod demo;
#[cfg(target_arch = "wasm32")]
mod renderer;
#[cfg(any(test, target_arch = "wasm32"))]
mod scene;
#[cfg(any(test, target_arch = "wasm32"))]
mod textures;

#[cfg(any(test, target_arch = "wasm32"))]
mod simulation;
