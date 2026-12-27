use crate::{demo, renderer::Renderer, scene::Scene, simulation::Simulation};
use wasm_bindgen::prelude::*;
use web_sys::HtmlCanvasElement;

#[wasm_bindgen]
pub struct Engine {
    gpu: Renderer,
    sim: Simulation,
}

#[wasm_bindgen]
impl Engine {
    pub async fn start(canvas: HtmlCanvasElement, webgl: bool) -> Result<Engine, JsValue> {
        console_error_panic_hook::set_once();
        let scene = demo::station();
        let gpu = Renderer::new(canvas, &scene, webgl).await?;
        Ok(Self {
            gpu,
            sim: Simulation::new(scene),
        })
    }
    pub fn backend(&self) -> String {
        self.gpu.backend.clone()
    }
    pub fn load(&mut self, bytes: &[u8]) -> Result<String, JsValue> {
        let scene = Scene::from_quake(bytes)?;
        let name = scene.name.clone();
        self.gpu.replace(&scene);
        self.sim = Simulation::new(scene);
        Ok(name)
    }
    pub fn station(&mut self) {
        let scene = demo::station();
        self.gpu.replace(&scene);
        self.sim = Simulation::new(scene);
    }
    pub fn restart(&mut self) {
        self.sim.restart();
    }
    pub fn look(&mut self, dx: f32, dy: f32) {
        self.sim.look(dx, dy);
    }
    pub fn frame(
        &mut self,
        width: u32,
        height: u32,
        dt: f32,
        time: f32,
        keys: u32,
    ) -> Result<u8, JsValue> {
        if width == 0 || height == 0 {
            return Ok(self.sim.mask);
        }
        if dt > 0. {
            self.sim.update(dt, keys);
        }
        self.gpu.draw(
            width,
            height,
            self.sim.camera(width as f32 / height as f32, time),
        )?;
        Ok(self.sim.mask)
    }
}
