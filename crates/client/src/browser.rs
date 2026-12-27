use crate::{
    demo, md3,
    renderer::Renderer,
    scene::{LAYER_BYTES, Scene},
    simulation::Simulation,
};
use wasm_bindgen::prelude::*;
use web_sys::HtmlCanvasElement;

#[wasm_bindgen]
pub struct Engine {
    gpu: Renderer,
    sim: Simulation,
    pending: Option<sector42_bsp::ibsp::Level>,
    pending_actor: Option<md3::Model>,
    pending_item: Option<(String, md3::Model)>,
    pending_weapon: Option<md3::Model>,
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
            pending_actor: None,
            pending_item: None,
            pending_weapon: None,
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
    // A failed import must leave the currently equipped model intact.
    pub fn prepare_weapon(
        &mut self,
        bytes: &[u8],
        barrel: &[u8],
        hand: &[u8],
        id: &str,
    ) -> Result<Vec<String>, JsValue> {
        self.discard_weapon();
        let mut model = md3::load_with_barrel(bytes, barrel)?;
        md3::position_weapon(&mut model, hand, id);
        if !(1..=64).contains(&model.materials.len()) || model.vertices.is_empty() {
            return Err("Weapon needs geometry and between 1 and 64 materials".into());
        }
        let names = model.materials.clone();
        self.pending_weapon = Some(model);
        Ok(names)
    }
    pub fn install_weapon(&mut self, tiles: Vec<u8>) -> Result<(), JsValue> {
        let model = self.pending_weapon.take().ok_or("No pending weapon")?;
        if tiles.len() != model.materials.len() * LAYER_BYTES * 16 {
            return Err("Invalid weapon texture layers".into());
        }
        self.gpu.install_weapon(model.vertices, &tiles);
        Ok(())
    }
    pub fn discard_weapon(&mut self) {
        self.pending_weapon = None;
    }
    pub fn enable_arena(&mut self, aas: &[u8]) -> Result<(), JsValue> {
        Ok(self.sim.enable_arena(aas)?)
    }
    pub fn set_profile(&mut self, settings: &[f32]) {
        if let Some(d) = self.sim.duel.as_mut()
            && let [attack, accuracy, reaction, aggression, jumper] = *settings
            && settings.iter().all(|n| n.is_finite())
        {
            d.profile = crate::duel::Profile {
                attack: attack.clamp(0., 1.),
                accuracy: accuracy.clamp(0., 1.),
                reaction: reaction.clamp(0., 5.),
                aggression: aggression.clamp(0., 1.),
                jumper: jumper.clamp(0., 1.),
            };
        }
    }
    pub fn pickup_models(&self) -> Vec<String> {
        let mut models = Vec::new();
        if let Some(d) = &self.sim.duel {
            for group in d.items.chunk_by(|a, b| a.model == b.model) {
                if !self.gpu.has_pickup(group[0].model) {
                    models.push(group[0].model.to_owned());
                }
            }
        }
        models
    }
    pub fn prepare_pickup(
        &mut self,
        id: &str,
        bytes: &[u8],
        barrel: &[u8],
    ) -> Result<Vec<String>, JsValue> {
        self.pending_item = None;
        if !self.pickup_models().iter().any(|key| key == id) {
            return Err("Unknown pickup".into());
        }
        let model = md3::load_with_barrel(bytes, barrel)?;
        if model.materials.is_empty() || model.vertices.is_empty() {
            return Err("Empty pickup".into());
        }
        let names = model.materials.clone();
        self.pending_item = Some((id.to_owned(), model));
        Ok(names)
    }
    pub fn install_pickup(&mut self, tiles: Vec<u8>) -> Result<(), JsValue> {
        let (name, model) = self.pending_item.take().ok_or("Missing pickup")?;
        if tiles.len() != model.materials.len() * LAYER_BYTES * 4 {
            return Err("Invalid pickup textures".into());
        }
        self.gpu.install_pickup(name, model.vertices, &tiles);
        Ok(())
    }
    #[allow(clippy::too_many_arguments)]
    pub fn prepare_actor(
        &mut self,
        lower: &[u8],
        upper: &[u8],
        head: &[u8],
        gun: &[u8],
        barrel: &[u8],
        skin: &str,
        cfg: &str,
    ) -> Result<Vec<String>, JsValue> {
        let model = md3::character(lower, upper, head, gun, barrel, skin, cfg)?;
        let names = model.materials.clone();
        self.pending_actor = Some(model);
        Ok(names)
    }
    pub fn install_actor(&mut self, tiles: Vec<u8>) -> Result<(), JsValue> {
        let model = self.pending_actor.take().ok_or("Missing opponent")?;
        if tiles.len() != model.materials.len() * LAYER_BYTES * 4 {
            return Err("Invalid opponent textures".into());
        }
        self.gpu.install_actor(&model.vertices, &tiles);
        Ok(())
    }
    pub fn clear_actor(&mut self) {
        self.pending_actor = None;
        self.gpu.clear_actor();
    }
    pub fn clear_weapon(&mut self) {
        self.discard_weapon();
        self.gpu.clear_weapon();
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
    pub fn select_weapon(&mut self, id: &str) {
        if let Some(duel) = &mut self.sim.duel {
            duel.equip(id);
        }
    }
    pub fn pad_launch(&self) -> bool {
        self.sim.pad_launch
    }
    pub fn is_ibsp(&self) -> bool {
        self.sim.ibsp
    }
    pub fn pickup(&self) -> String {
        self.sim
            .duel
            .as_ref()
            .and_then(|d| d.pickup)
            .unwrap_or_default()
            .into()
    }
    pub fn armor(&self) -> u8 {
        self.sim.duel.as_ref().map_or(0, |d| d.inventory.armor)
    }
    pub fn rival_armor(&self) -> u8 {
        self.sim.duel.as_ref().map_or(0, |d| d.rival.armor)
    }
    pub fn quad(&self) -> f32 {
        self.sim.duel.as_ref().map_or(0., |d| d.inventory.quad)
    }
    pub fn haste(&self) -> f32 {
        self.sim.duel.as_ref().map_or(0., |d| d.inventory.haste)
    }
    pub fn regen(&self) -> f32 {
        self.sim.duel.as_ref().map_or(0., |d| d.inventory.regen)
    }
    pub fn ammo(&self) -> i32 {
        self.sim.duel.as_ref().map_or(-1, |d| {
            let i = d.arsenal.weapon as usize;
            if d.arena_mode && i >= 2 {
                d.inventory.ammo[i] as i32
            } else {
                -1
            }
        })
    }
    pub fn slot(&self) -> u8 {
        self.sim.duel.as_ref().map_or(0, |d| d.arsenal.weapon as u8)
    }
    pub fn rival_slot(&self) -> u8 {
        self.sim
            .duel
            .as_ref()
            .map_or(0, |d| d.rival_gun.weapon as u8)
    }
    pub fn usable_slots(&self) -> u16 {
        self.sim.duel.as_ref().map_or(0, |d| {
            d.inventory
                .ammo
                .iter()
                .enumerate()
                .fold(d.inventory.weapons, |mask, (i, n)| {
                    if i >= 2 && *n == 0 {
                        mask & !(1 << i)
                    } else {
                        mask
                    }
                })
        })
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
            dt > 0.,
            self.sim.duel.as_ref().map_or(&[], |d| d.items.as_slice()),
        )?;
        Ok(self.sim.mask)
    }
}
