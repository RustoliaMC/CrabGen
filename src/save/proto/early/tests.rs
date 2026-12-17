use super::*;

mod stock;

#[test]
fn rejects_inconsistent_owner_shape_and_section_range() {
    let dimension = Dimension::Nether;
    assert!(structure_starts(dimension, [-1_875_001, 0], structures()).is_err());
    assert!(structure_starts(dimension, [0, 0], Compound::new()).is_err());
    let mut wrong = structures();
    let owner = Compound::from([
        ("ChunkX".into(), Tag::Int(1)),
        ("ChunkZ".into(), Tag::Int(0)),
    ]);
    wrong.insert(
        "starts".into(),
        Tag::Compound(Compound::from([(
            "minecraft:fortress".into(),
            Tag::Compound(owner),
        )])),
    );
    assert!(structure_starts(dimension, [0, 0], wrong).is_err());
    let bad = noise_biomes(dimension, [0, 0], structures(), &[[0; 64]; 24], |_| None);
    assert!(matches!(bad, Err(Error::NoiseSections(24))));
    let invalid = noise_biomes(dimension, [0, 0], structures(), &[[0; 64]; 16], |_| None);
    assert!(matches!(invalid, Err(Error::NoiseBiome { y: 0, cell: 0 })));
}

fn structures() -> Compound {
    Compound::from([
        ("starts".into(), Tag::Compound(Compound::new())),
        (
            "References".into(),
            Tag::Compound(Compound::from([(
                "minecraft:end_city".into(),
                Tag::LongArray(vec![1]),
            )])),
        ),
    ])
}

#[test]
fn starts_drop_references_and_noise_keeps_them() {
    let dimension = Dimension::End;
    let starts = structure_starts(dimension, [0, 0], structures()).unwrap();
    let refs = &starts.root["structures"].as_compound().unwrap()["References"];
    assert_eq!(refs, &Tag::Compound(Compound::new()));
    let entry = noise_biomes(dimension, [0, 0], structures(), &[[0; 64]; 16], |_| {
        Some("minecraft:the_end")
    })
    .unwrap();
    assert_eq!(entry.root["structures"], Tag::Compound(structures()));
    let sections = entry.root["sections"].as_list().unwrap();
    assert_eq!(sections.len(), 16);
    let fields = sections[15].as_compound().unwrap();
    assert_eq!(fields["Y"], Tag::Byte(15));
    assert_eq!(fields["biomes"], section(0)["biomes"]);
    assert!(fields.contains_key("noise_biomes"));
}
