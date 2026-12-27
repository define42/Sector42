use crate::{demo, renderer::Renderer, scene::Scene, simulation::Simulation};
use wasm_bindgen::prelude::*;
use web_sys::HtmlCanvasElement;

#[wasm_bindgen]
pub struct Engine {
    gpu: Renderer,
    sim: Simulation,
    pending: Option<sector42_bsp::ibsp::Level>,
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
            pending: None,
        })
    }
    pub fn backend(&self) -> String {
        self.gpu.backend.clone()
    }
    pub fn maps(bytes: &[u8]) -> Result<Vec<String>, JsValue> {
        Ok(sector42_bsp::maps(bytes)?)
    }
    pub fn palette(bytes: &[u8]) -> Vec<u8> {
        sector42_bsp::palette(bytes).unwrap_or_default().to_vec()
    }
    pub fn load(&mut self, bytes: &[u8], id: &str, palette: &[u8]) -> Result<String, JsValue> {
        let scene = Scene::from_quake(sector42_bsp::load_with_palette(bytes, id, palette)?)?;
        let name = scene.name.clone();
        self.gpu.replace(&scene);
        self.sim = Simulation::new(scene);
        Ok(name)
    }
    // Decode the map once, then let the browser read only referenced tiles.
    pub fn prepare_ibsp(&mut self, bytes: &[u8]) -> Result<Vec<String>, JsValue> {
        self.pending = None;
        let level = sector42_bsp::ibsp::load(bytes)?;
        if level.materials.len() > crate::scene::MAX_LAYERS {
            return Err("Arena exceeds 256 material slots".into());
        }
        let names = level.materials.clone();
        self.pending = Some(level);
        Ok(names)
    }
    pub fn discard_ibsp(&mut self) {
        self.pending = None;
    }
    pub fn install_ibsp(&mut self, tiles: Vec<u8>) -> Result<String, JsValue> {
        let scene = Scene::from_ibsp(self.pending.take().ok_or("No pending arena")?, tiles)?;
        let name = scene.name.clone();
        self.gpu.replace(&scene);
        self.sim = Simulation::new(scene);
        Ok(name)
    }
    pub fn can_hunt(&self) -> bool {
        self.sim.can_hunt()
    }
    pub fn station(&mut self) {
        let scene = demo::station();
        self.gpu.replace(&scene);
        self.sim = Simulation::new(scene);
    }
    pub fn restart(&mut self, hunt: bool, duel: bool, difficulty: u8) {
        self.sim.hunting = (hunt || duel) && self.sim.can_hunt();
        self.sim.difficulty = difficulty;
        self.sim.duel = (duel && self.sim.hunting).then(|| crate::duel::Duel::new(difficulty));
        self.sim.restart();
    }
    pub fn health(&self) -> u8 {
        self.sim
            .duel
            .as_ref()
            .map_or(self.sim.hunt.health, |d| d.health)
    }
    pub fn kills(&self) -> u8 {
        self.sim
            .duel
            .as_ref()
            .map_or(self.sim.hunt.kills, |d| d.points)
    }
    pub fn rival_points(&self) -> u8 {
        self.sim.duel.as_ref().map_or(0, |d| d.rival_points)
    }
    pub fn rival_health(&self) -> u8 {
        self.sim.duel.as_ref().map_or(0, |d| d.rival_health)
    }
    pub fn events(&self) -> u8 {
        self.sim
            .duel
            .as_ref()
            .map_or(self.sim.hunt.events, |d| d.events)
    }
    pub fn bearing(&self) -> f32 {
        self.sim.bearing()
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
