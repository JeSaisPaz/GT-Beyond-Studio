mod common;

use studio_car::{propose, propose_toml, render_proposal};
use studio_core::car::{CarFile, Finish, Kind};

#[test]
fn proposes_roles_materials_wheels_and_confidence() {
    let proposal = propose(&common::small_car()).expect("proposal");
    assert_eq!(proposal.car.parts.get("windscreen"), Some(&Kind::Glass));
    assert_eq!(proposal.car.parts.get("head_light_left"), Some(&Kind::HeadLight));
    assert_eq!(proposal.car.parts.get("steering_wheel"), Some(&Kind::SteeringWheel));
    assert_eq!(proposal.car.parts.get("needle_speed"), Some(&Kind::NeedleSpeed));
    assert_eq!(proposal.car.materials.get("Paint").and_then(|m| m.kind), Some(Finish::Paint));
    assert_eq!(proposal.car.materials.get("Rubber").and_then(|m| m.kind), Some(Finish::Rubber));
    assert!(proposal.car.wheels.fl.as_ref().is_some_and(|w| w.parts.contains(&"wheel_fl".into())));
    assert!(proposal.car.wheels.fr.is_some());
    assert!(proposal.car.wheels.rl.is_some());
    assert!(proposal.car.wheels.rr.is_some());
    for (node, _) in &proposal.car.parts {
        assert!((0.0..=1.0).contains(&proposal.confidence.parts[node]), "confidence for {node}");
    }
    for (name, _) in &proposal.car.materials {
        assert!((0.0..=1.0).contains(&proposal.confidence.materials[name]), "confidence for {name}");
    }
    for wheel in ["fl", "fr", "rl", "rr"] {
        assert!((0.0..=1.0).contains(&proposal.confidence.wheels[wheel]), "confidence for {wheel}");
    }
    assert!(proposal.confidence.turns.contains_key("steering_wheel"));
    assert!(proposal.confidence.turns.contains_key("needle_speed"));
}

#[test]
fn clear_material_names_outrank_misleading_pbr_defaults() {
    let mut model = common::model();
    model.materials[common::PAINT as usize].name = "Paint 1 Carmine".into();
    model.materials[common::PAINT as usize].metallic = 1.0;
    model.materials[common::PAINT as usize].roughness = 0.1;
    model.materials[common::RUBBER as usize].name = "Tiretread".into();
    model.materials[common::RUBBER as usize].base_color = [1.0; 4];
    model.materials[common::RUBBER as usize].metallic = 1.0;
    model.materials[common::RUBBER as usize].roughness = 0.4;
    let proposal = propose(&studio_mesh::write_glb(&model)).expect("proposal");
    assert_eq!(proposal.car.materials["Paint 1 Carmine"].kind, Some(Finish::Paint));
    assert_eq!(proposal.car.materials["Tiretread"].kind, Some(Finish::Rubber));
}

#[test]
fn proposal_toml_keeps_confidence_as_comments_and_parses() {
    let glb = common::small_car();
    let proposal = propose(&glb).expect("proposal");
    let text = render_proposal(&proposal).expect("render");
    assert!(text.contains("confidence"), "confidence is visible beside the guesses: {text}");
    let parsed = CarFile::parse("car.toml", &text).expect("proposal TOML is a valid car.toml");
    assert_eq!(parsed.parts, proposal.car.parts);
    assert_eq!(parsed.materials, proposal.car.materials);
    assert_eq!(propose_toml(&glb).expect("one-step proposal"), text);
}
