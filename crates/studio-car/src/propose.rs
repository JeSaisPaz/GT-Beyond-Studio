use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use studio_core::car::{About, CarFile, Colour, Fit, Finish, Kind, Material, Turn, Wheel, Wheels};
use studio_mesh::{Fit as MeshFit, Part};
use toml_edit::Item;

use crate::Problem;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Confidence {
    pub parts: BTreeMap<String, f32>,
    pub materials: BTreeMap<String, f32>,
    pub wheels: BTreeMap<String, f32>,
    pub turns: BTreeMap<String, f32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Proposal {
    pub car: CarFile,
    pub confidence: Confidence,
}

pub fn propose(glb: &[u8]) -> Result<Proposal, Vec<Problem>> {
    propose_in(glb, studio_mesh::fit(glb, &studio_mesh::FitWish::default()).map_err(|e| vec![mesh_problem(e)])?)
}

/// A proposal for a model that is laid into the car's space as `mesh_fit` says.
pub fn propose_in(glb: &[u8], mesh_fit: studio_mesh::Fit) -> Result<Proposal, Vec<Problem>> {
    let model = studio_mesh::read_glb(glb).map_err(|e| vec![mesh_problem(e)])?;
    let fit = Fit { scale: mesh_fit.scale, turn: mesh_fit.turn, shift: mesh_fit.r#move };
    let (wheels, wheel_confidence) = match studio_mesh::guess_wheels(glb, &mesh_fit) {
        Ok(found) => {
            let confidence = found.confidence.clamp(0.0, 1.0);
            (
                Wheels {
                    fl: Some(convert_wheel(found.fl)),
                    fr: Some(convert_wheel(found.fr)),
                    rl: Some(convert_wheel(found.rl)),
                    rr: Some(convert_wheel(found.rr)),
                },
                BTreeMap::from([
                    ("fl".into(), confidence),
                    ("fr".into(), confidence),
                    ("rl".into(), confidence),
                    ("rr".into(), confidence),
                ]),
            )
        }
        Err(_) => named_wheels(glb, &mesh_fit)?,
    };
    let wheel_nodes: BTreeSet<String> = wheels
        .each()
        .into_iter()
        .filter_map(|(_, wheel)| wheel)
        .flat_map(|wheel| wheel.parts.iter().cloned())
        .collect();
    let guessed_parts = studio_mesh::guess_parts(glb).map_err(|e| vec![mesh_problem(e)])?;
    let mut parts = BTreeMap::new();
    let mut part_confidence = BTreeMap::new();
    let mut turns = BTreeMap::new();
    let mut turn_confidence = BTreeMap::new();
    for (node, name) in guessed_parts {
        if wheel_nodes.contains(&node) {
            continue;
        }
        let name = if name == "interior" && normalised(&node).contains("steeringwheel") && !normalised(&node).contains("handle") {
            "steering_wheel".to_string()
        } else {
            name
        };
        let Some(kind) = part_kind(&name) else { continue };
        part_confidence.insert(node.clone(), name_confidence(&node, kind));
        parts.insert(node, kind);
    }
    for kind in [Kind::SteeringWheel, Kind::NeedleSpeed, Kind::NeedleRpm] {
        let nodes: Vec<&String> = parts.iter().filter(|(_, held)| **held == kind).map(|(node, _)| node).collect();
        for (node, turn) in nodes.iter().zip(std::iter::repeat(usual_turn(&model, &mesh_fit, &nodes, kind))) {
            turns.insert((*node).clone(), turn);
            turn_confidence.insert((*node).clone(), 0.4);
        }
    }
    let guessed_materials = studio_mesh::guess_materials_model(&model);
    let areas = material_areas(&model);
    let mut finishes: Vec<Option<Finish>> = Vec::with_capacity(model.materials.len());
    let mut confidences: Vec<f32> = Vec::with_capacity(model.materials.len());
    for material in &model.materials {
        let name = material.name.as_str();
        let guessed = guessed_materials.get(name).map(String::as_str);
        let has_strength = material_extension(material, "KHR_materials_emissive_strength")
            .is_some_and(|_| material.emissive.iter().any(|channel| *channel > 0.02));
        let has_transmission = material_extension(material, "KHR_materials_transmission").is_some();
        let dominance = normalised(name);
        let paint_named = dominance.contains("paint") || dominance.contains("colour") || dominance.contains("color");
        let glass = material.base_color[3] < 0.95 || has_transmission || dominance.contains("glass") || dominance.contains("window") || dominance.contains("windscreen") || dominance.contains("windshield");
        let finish = if glass {
            Some((Finish::Glass, 0.95))
        } else if let Some(named) = named_hint(name) {
            Some((named, 0.9))
        } else if has_strength {
            Some((Finish::Light, 0.9))
        } else if paint_named || guessed == Some("paint") {
            Some((Finish::Paint, 0.85))
        } else if guessed.is_some_and(|kind| kind != "light") {
            finish_kind(guessed.unwrap_or_default()).map(|kind| (kind, finish_confidence(name, kind)))
        } else {
            source_finish(material).map(|kind| (kind, 0.6))
        };
        finishes.push(finish.map(|(kind, _)| kind));
        confidences.push(finish.map(|(_, confidence)| confidence).unwrap_or(0.0));
    }
    let main_paint = finishes
        .iter()
        .enumerate()
        .filter(|(_, finish)| **finish == Some(Finish::Paint))
        .max_by(|(a, _), (b, _)| areas[*a].total_cmp(&areas[*b]).then(b.cmp(a)))
        .map(|(index, _)| index);
    for (index, finish) in finishes.iter_mut().enumerate() {
        if *finish == Some(Finish::Paint) && Some(index) != main_paint {
            let material = &model.materials[index];
            *finish = Some(if material.metallic >= 0.5 { Finish::Metal } else { Finish::Plastic });
            confidences[index] = 0.5;
        }
    }
    let mut materials = BTreeMap::new();
    let mut material_confidence = BTreeMap::new();
    for (material, (finish, confidence)) in model.materials.iter().zip(finishes.into_iter().zip(confidences)) {
        let Some(kind) = finish else { continue };
        if material.name.is_empty() {
            continue;
        }
        material_confidence.insert(material.name.clone(), confidence);
        materials.insert(material.name.clone(), Material { kind: Some(kind), ..Material::default() });
    }
    let (colour_name, colour_value, colour_metallic) = main_paint
        .and_then(|index| model.materials.get(index))
        .map(|material| {
            let name = if material.name.is_empty() || material.name.len() > gtcar::MAX_NAME_BYTES {
                "Default".to_string()
            } else {
                material.name.clone()
            };
            (name, linear_hex(material.base_color), material.metallic.clamp(0.0, 1.0))
        })
        .unwrap_or_else(|| ("Default".into(), "#ffffff".into(), 0.0));
    let car = CarFile {
        format: studio_core::car::FORMAT,
        car: About {
            name: "New car".into(),
            like: "s2000_99".into(),
            replaces: false,
            maker: None,
            price: None,
            year: None,
        },
        data: None,
        fit,
        wheels,
        parts,
        turns,
        materials,
        colours: vec![Colour {
            name: colour_name,
            colour: colour_value,
            metallic: colour_metallic,
            pearl_colour: None,
            pearl: 0.0,
            design: BTreeMap::new(),
            layers: Vec::new(),
        }],
        engine: None,
        eye: None,
    };
    Ok(Proposal {
        car,
        confidence: Confidence {
            parts: part_confidence,
            materials: material_confidence,
            wheels: wheel_confidence,
            turns: turn_confidence,
        },
    })
}

pub fn render_proposal(proposal: &Proposal) -> Result<String, Vec<Problem>> {
    let mut document = toml_edit::ser::to_document(&proposal.car)
        .map_err(|e| vec![Problem::new("E_CAR_PROPOSAL", format!("the proposal cannot be written: {e}"))])?;
    comment_map(&mut document, "parts", &proposal.confidence.parts);
    comment_map(&mut document, "materials", &proposal.confidence.materials);
    comment_map(&mut document, "wheels", &proposal.confidence.wheels);
    comment_map(&mut document, "turns", &proposal.confidence.turns);
    Ok(document.to_string())
}

pub fn propose_toml(glb: &[u8]) -> Result<String, Vec<Problem>> {
    render_proposal(&propose(glb)?)
}

fn mesh_problem(error: studio_mesh::Error) -> Problem {
    Problem::new(&error.code, error.message).at("model.glb")
}

fn convert_wheel(wheel: studio_mesh::Wheel) -> Wheel {
    Wheel { centre: wheel.centre, radius: wheel.radius, width: wheel.width, parts: wheel.parts }
}

fn part_kind(name: &str) -> Option<Kind> {
    Some(match name {
        "body" => Kind::Body,
        "glass" => Kind::Glass,
        "head_light" => Kind::HeadLight,
        "tail_light" => Kind::TailLight,
        "brake_light" => Kind::BrakeLight,
        "reverse_light" => Kind::ReverseLight,
        "indicator" => Kind::Indicator,
        "plate" => Kind::Plate,
        "interior" => Kind::Interior,
        "steering_wheel" => Kind::SteeringWheel,
        "needle_speed" => Kind::NeedleSpeed,
        "needle_rpm" => Kind::NeedleRpm,
        "hidden" => Kind::Hidden,
        _ => return None,
    })
}

pub(crate) fn named_finish(name: &str) -> Option<Finish> {
    named_hint(name).or_else(|| normalised(name).contains("paint").then_some(Finish::Paint))
}

fn normalised(name: &str) -> String {
    name.chars().filter(|c| c.is_ascii_alphanumeric()).flat_map(char::to_lowercase).collect()
}

fn named_hint(name: &str) -> Option<Finish> {
    let normalized = normalised(name);
    if normalized.is_empty() {
        None
    } else if normalized.contains("tire") || normalized.contains("tyre") || normalized.contains("rubber") {
        Some(Finish::Rubber)
    } else if normalized.contains("glass") || normalized.contains("window") || normalized.contains("windscreen") || normalized.contains("windshield") {
        Some(Finish::Glass)
    } else if normalized.contains("chrome") || normalized.contains("mirror") {
        Some(Finish::Chrome)
    } else if normalized.contains("light") || normalized.contains("lamp") || normalized.contains("led") || normalized.contains("signal") {
        Some(Finish::Light)
    } else if normalized.contains("metal")
        || normalized.contains("steel")
        || normalized.contains("alloy")
        || normalized.contains("aluminium")
        || normalized.contains("aluminum")
        || normalized.contains("disc")
        || normalized.contains("rim")
        || normalized.contains("mechanical")
        || normalized.contains("hardware")
    {
        Some(Finish::Metal)
    } else if normalized.contains("plastic")
        || normalized.contains("trim")
        || normalized.contains("vinyl")
        || normalized.contains("floormat")
        || normalized.contains("interior")
        || normalized.contains("dashboard")
        || normalized.contains("dash")
        || normalized.contains("seat")
        || normalized.contains("panel")
        || normalized.contains("leather")
        || normalized.contains("carpet")
        || normalized.contains("floor")
        || normalized.contains("grille")
        || normalized.contains("bumper")
    {
        Some(Finish::Plastic)
    } else {
        None
    }
}

fn material_extension<'a>(material: &'a studio_mesh::Material, name: &str) -> Option<&'a serde_json::Value> {
    material.extra.as_ref()?.get("extensions")?.get(name)
}

fn source_finish(material: &studio_mesh::Material) -> Option<Finish> {
    let colour = material.base_color;
    let sum = colour[..3].iter().sum::<f32>();
    Some(if colour[3] < 0.95 {
        Finish::Glass
    } else if material.metallic > 0.8 && material.roughness < 0.25 {
        Finish::Chrome
    } else if material.metallic >= 0.5 {
        Finish::Metal
    } else if material.roughness >= 0.75 && sum < 0.36 {
        Finish::Rubber
    } else if material.metallic < 0.3 && material.roughness >= 0.45 {
        Finish::Plastic
    } else {
        Finish::Paint
    })
}

fn material_areas(model: &studio_mesh::Model) -> Vec<f64> {
    let mut areas = vec![0.0f64; model.materials.len()];
    for part in &model.parts {
        for triangle in &part.triangles {
            let Some(material) = triangle.material.and_then(|index| areas.get_mut(index as usize)) else {
                continue;
            };
            let [a, b, c] = triangle.v;
            let (Some(a), Some(b), Some(c)) = (
                part.positions.get(a as usize),
                part.positions.get(b as usize),
                part.positions.get(c as usize),
            ) else {
                continue;
            };
            let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
            let cross = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
            let area = 0.5 * (cross[0] * cross[0] + cross[1] * cross[1] + cross[2] * cross[2]).sqrt() as f64;
            if area.is_finite() {
                *material += area;
            }
        }
    }
    areas
}

fn linear_hex(colour: [f32; 4]) -> String {
    let channel = |value: f32| {
        let value = value.clamp(0.0, 1.0);
        let srgb = if value <= 0.0031308 { value * 12.92 } else { 1.055 * value.powf(1.0 / 2.4) - 0.055 };
        (srgb * 255.0).round() as u8
    };
    format!("#{:02x}{:02x}{:02x}", channel(colour[0]), channel(colour[1]), channel(colour[2]))
}

fn finish_kind(name: &str) -> Option<Finish> {
    Some(match name {
        "paint" => Finish::Paint,
        "metal" => Finish::Metal,
        "chrome" => Finish::Chrome,
        "glass" => Finish::Glass,
        "rubber" => Finish::Rubber,
        "plastic" => Finish::Plastic,
        "light" => Finish::Light,
        _ => return None,
    })
}

fn name_confidence(name: &str, kind: Kind) -> f32 {
    let name = name.to_lowercase();
    let words: &[&str] = match kind {
        Kind::Body => &["body", "chassis", "shell", "hull"],
        Kind::Wheel => &["wheel", "tyre", "tire"],
        Kind::Glass => &["glass", "window", "windscreen", "windshield"],
        Kind::HeadLight => &["headlight", "head_light", "headlamp"],
        Kind::TailLight => &["taillight", "tail_light", "taillamp"],
        Kind::BrakeLight => &["brake", "stop"],
        Kind::ReverseLight => &["reverse", "backup"],
        Kind::Indicator => &["indicator", "blinker", "turnsignal", "signal"],
        Kind::Plate => &["plate", "license", "licence"],
        Kind::Interior => &["interior", "cabin", "cockpit", "seat", "dashboard"],
        Kind::SteeringWheel => &["steering"],
        Kind::NeedleSpeed | Kind::NeedleRpm => &["needle", "gauge"],
        Kind::Hidden => &["hidden"],
    };
    if words.iter().any(|word| name.contains(word)) { 0.9 } else { 0.55 }
}

fn finish_confidence(name: &str, kind: Finish) -> f32 {
    let name = name.to_lowercase();
    let words: &[&str] = match kind {
        Finish::Paint => &["paint", "colour", "color"],
        Finish::Metal => &["metal", "steel", "alloy", "aluminium", "aluminum"],
        Finish::Chrome => &["chrome"],
        Finish::Glass => &["glass", "window", "transparent", "clear"],
        Finish::Rubber => &["rubber", "tyre", "tire", "tread"],
        Finish::Plastic => &["plastic", "trim", "vinyl", "bumper"],
        Finish::Light => &["light", "lamp", "emissive", "led"],
    };
    if words.iter().any(|word| name.contains(word)) { 0.9 } else { 0.6 }
}

/// How a steering wheel or needle usually turns. All `nodes` turn together; the wheel lies on its column, which is
/// read from its shape.
pub fn usual_turn(model: &studio_mesh::Model, fit: &studio_mesh::Fit, nodes: &[&String], kind: Kind) -> Turn {
    match kind {
        Kind::SteeringWheel => Turn {
            pivot: None,
            axis: flat_side(model, fit, nodes).unwrap_or([0.0, 0.0, -1.0]),
            angles: [-450.0, 450.0],
            values: [-1.0, 1.0],
        },
        Kind::NeedleSpeed => Turn {
            pivot: None,
            axis: [0.0, 0.0, 1.0],
            angles: [0.0, 270.0],
            values: [0.0, 260.0],
        },
        _ => Turn {
            pivot: None,
            axis: [0.0, 0.0, 1.0],
            angles: [0.0, 270.0],
            values: [0.0, 8000.0],
        },
    }
}

fn named_wheels(glb: &[u8], fit: &MeshFit) -> Result<(Wheels, BTreeMap<String, f32>), Vec<Problem>> {
    let model = studio_mesh::read_glb(glb).map_err(|e| vec![mesh_problem(e)])?;
    let mut groups: BTreeMap<&str, Vec<&Part>> = BTreeMap::new();
    for part in &model.parts {
        if let Some(slot) = wheel_slot(&part.name) {
            groups.entry(slot).or_default().push(part);
        }
    }
    let mut wheels = Wheels::default();
    let mut confidence = BTreeMap::new();
    for (slot, parts) in groups {
        let Some((min, max)) = finished_bounds(&parts, fit) else { continue };
        let centre: [f32; 3] = std::array::from_fn(|axis| (min[axis] + max[axis]) * 0.5);
        let size: [f32; 3] = std::array::from_fn(|axis| max[axis] - min[axis]);
        let radius = size[1].max(size[2]) * 0.5;
        let width = if size[0] > 1e-6 { size[0] } else { size.into_iter().fold(f32::INFINITY, f32::min) };
        let wheel = Wheel { centre, radius, width, parts: parts.iter().map(|part| part.name.clone()).collect() };
        match slot {
            "fl" => wheels.fl = Some(wheel),
            "fr" => wheels.fr = Some(wheel),
            "rl" => wheels.rl = Some(wheel),
            "rr" => wheels.rr = Some(wheel),
            _ => continue,
        }
        confidence.insert(slot.into(), 0.85);
    }
    Ok((wheels, confidence))
}

fn wheel_slot(name: &str) -> Option<&'static str> {
    let normalized: String = name.chars().filter(|c| c.is_ascii_alphanumeric()).flat_map(char::to_lowercase).collect();
    if !normalized.contains("wheel") && !normalized.contains("tyre") && !normalized.contains("tire") {
        return None;
    }
    let front = normalized.contains("front") || normalized.ends_with("fl") || normalized.ends_with("fr");
    let rear = normalized.contains("rear") || normalized.ends_with("rl") || normalized.ends_with("rr");
    let left = normalized.contains("left") || normalized.contains("frontl") || normalized.contains("rearl")
        || normalized.ends_with("fl") || normalized.ends_with("rl");
    let right = normalized.contains("right") || normalized.contains("frontr") || normalized.contains("rearr")
        || normalized.ends_with("fr") || normalized.ends_with("rr");
    match (front, rear, left, right) {
        (true, false, true, false) => Some("fl"),
        (true, false, false, true) => Some("fr"),
        (false, true, true, false) => Some("rl"),
        (false, true, false, true) => Some("rr"),
        _ => None,
    }
}

fn finished_bounds(parts: &[&Part], fit: &MeshFit) -> Option<([f32; 3], [f32; 3])> {
    let mut min = [f32::INFINITY; 3];
    let mut max = [f32::NEG_INFINITY; 3];
    let mut any = false;
    for position in parts.iter().flat_map(|part| part.positions.iter()) {
        if !position.iter().all(|v| v.is_finite()) {
            continue;
        }
        let position = fit.apply_point(*position);
        any = true;
        for axis in 0..3 {
            min[axis] = min[axis].min(position[axis]);
            max[axis] = max[axis].max(position[axis]);
        }
    }
    any.then_some((min, max))
}

fn comment_map(document: &mut toml_edit::DocumentMut, table: &str, confidence: &BTreeMap<String, f32>) {
    if let Some(item) = document.get_mut(table) {
        let expanded = match item {
            Item::Value(toml_edit::Value::InlineTable(inline)) => Some(Item::Table(inline.clone().into_table())),
            _ => None,
        };
        if let Some(expanded) = expanded {
            *item = expanded;
        }
    }
    let Some(items) = document.get_mut(table).and_then(Item::as_table_mut) else { return };
    let names: Vec<String> = items.iter().map(|(name, _)| name.to_string()).collect();
    for name in names {
        let Some(value) = confidence.get(&name) else { continue };
        let Some(item) = items.get_mut(&name) else { continue };
        let text = format!("{value:.2}");
        match item {
            Item::Value(value) => value.decor_mut().set_suffix(format!(" # confidence: {text}")),
            Item::Table(table) => table.decor_mut().set_prefix(format!("# confidence: {text}\n")),
            _ => {}
        }
    }
}

/// The direction in which a round, flat shape is thinnest, towards the back of the car.
fn flat_side(model: &studio_mesh::Model, fit: &studio_mesh::Fit, nodes: &[&String]) -> Option<[f32; 3]> {
    let points: Vec<[f64; 3]> = model
        .parts
        .iter()
        .filter(|part| nodes.contains(&&part.name))
        .flat_map(|part| &part.positions)
        .map(|point| fit.apply_point(*point).map(f64::from))
        .collect();
    let count = points.len() as f64;
    if points.len() < 8 {
        return None;
    }
    let middle: [f64; 3] = std::array::from_fn(|axis| points.iter().map(|point| point[axis]).sum::<f64>() / count);
    let mut spread = [[0.0f64; 3]; 3];
    for point in &points {
        for row in 0..3 {
            for column in 0..3 {
                spread[row][column] += (point[row] - middle[row]) * (point[column] - middle[column]) / count;
            }
        }
    }
    // The strongest direction of `trace - spread` is the weakest one of `spread`; stepping finds it.
    let trace = spread[0][0] + spread[1][1] + spread[2][2];
    let mut axis = [0.1f64, 0.3, -1.0];
    for _ in 0..200 {
        let next: [f64; 3] = std::array::from_fn(|row| {
            trace * axis[row] - (0..3).map(|column| spread[row][column] * axis[column]).sum::<f64>()
        });
        let length = next.iter().map(|v| v * v).sum::<f64>().sqrt();
        if !length.is_normal() {
            return None;
        }
        axis = next.map(|v| v / length);
    }
    let sign = if axis[2] > 0.0 { -1.0 } else { 1.0 };
    Some(axis.map(|v| (v * sign) as f32))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_steering_wheel_turns_about_its_leaning_column() {
        let lean = 25f32.to_radians();
        // A ring that leans back: its flat side points along (0, sin, -cos).
        let positions = (0..64)
            .map(|n| {
                let (sin, cos) = (n as f32 / 64.0 * std::f32::consts::TAU).sin_cos();
                [0.4 + 0.18 * cos, 0.8 + 0.18 * sin * lean.cos(), 0.3 + 0.18 * sin * lean.sin()]
            })
            .collect();
        let name = "ring".to_string();
        let part = studio_mesh::Part { name: name.clone(), positions, ..Default::default() };
        let model = studio_mesh::Model { parts: vec![part], ..Default::default() };
        let fit = studio_mesh::Fit { scale: 1.0, turn: [0.0; 3], r#move: [0.0; 3] };
        let axis = usual_turn(&model, &fit, &[&name], Kind::SteeringWheel).axis;
        for (found, wanted) in axis.iter().zip([0.0, lean.sin(), -lean.cos()]) {
            assert!((found - wanted).abs() < 0.001, "{axis:?}");
        }
    }
}
