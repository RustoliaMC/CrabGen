//! Replay the ignored local output of TemplateVectors.java.

use super::*;
use std::{
    collections::BTreeSet,
    env,
    fs::File,
    io::{BufRead, BufReader},
};

fn transforms() -> impl Iterator<Item = Transform> {
    [Mirror::None, Mirror::LeftRight, Mirror::FrontBack]
        .into_iter()
        .flat_map(|mirror| {
            [
                Rotation::None,
                Rotation::Clockwise90,
                Rotation::Clockwise180,
                Rotation::Counterclockwise90,
            ]
            .into_iter()
            .map(move |rotation| Transform {
                origin: [-117, 64, 231],
                pivot: [3, 7, -11],
                mirror,
                rotation,
            })
        })
}

#[derive(Default)]
struct Check(i64);

impl Check {
    fn add(&mut self, value: i64) {
        self.0 = self.0.wrapping_mul(1_000_003).wrapping_add(value);
    }

    fn length(&mut self, n: usize) {
        self.add(i64::try_from(n).unwrap());
    }

    fn triple(&mut self, v: [i32; 3]) {
        for n in v {
            self.add(i64::from(n));
        }
    }

    fn text(&mut self, value: &str) {
        self.length(value.encode_utf16().count());
        for unit in value.encode_utf16() {
            self.add(i64::from(unit));
        }
    }

    fn object(&mut self, value: &Compound) {
        self.add(i64::from(TagType::Compound as u8));
        self.length(value.len());
        for (name, tag) in value {
            self.text(name);
            self.metadata(tag);
        }
    }

    fn metadata(&mut self, tag: &Tag) {
        if !matches!(tag, Tag::Compound(_)) {
            self.add(i64::from(tag.tag_type() as u8));
        }
        match tag {
            Tag::Byte(n) => self.add(i64::from(*n)),
            Tag::Short(n) => self.add(i64::from(*n)),
            Tag::Int(n) => self.add(i64::from(*n)),
            Tag::Long(n) => self.add(*n),
            Tag::Float(n) => self.add(i64::from(n.to_bits().cast_signed())),
            Tag::Double(n) => self.add(n.to_bits().cast_signed()),
            Tag::String(v) => self.text(v),
            Tag::Compound(v) => self.object(v),
            Tag::List(_, items) => {
                self.length(items.len());
                for item in items {
                    self.metadata(item);
                }
            }
            Tag::ByteArray(items) => {
                self.length(items.len());
                for n in items {
                    self.metadata(&Tag::Byte(n.cast_signed()));
                }
            }
            Tag::IntArray(items) => {
                self.length(items.len());
                for &n in items {
                    self.metadata(&Tag::Int(n));
                }
            }
            Tag::LongArray(items) => {
                self.length(items.len());
                for &n in items {
                    self.metadata(&Tag::Long(n));
                }
            }
        }
    }
}

fn checksum(template: &Template) -> i64 {
    let mut check = Check::default();
    for palette in template.palettes() {
        check.length(palette.len());
        for state in palette {
            check.add(i64::from(state.get()));
        }
    }
    for block in template.blocks() {
        check.triple(block.position);
        check.length(block.palette_index);
        if let Some(metadata) = &block.nbt {
            check.object(metadata);
        } else {
            check.add(0);
        }
    }
    for entity in template.entities() {
        check.triple(entity.block_position);
        for n in entity.position {
            check.add(n.to_bits().cast_signed());
        }
        check.object(&entity.nbt);
    }
    for transform in transforms() {
        let bounds = transform.bounds(template.size()).unwrap();
        check.triple(bounds.min);
        check.triple(bounds.max);
    }
    check.0
}

fn check_point(row: &[&str], transform: Transform) {
    let block = transform.block([5, -4, 9]).unwrap();
    let point = transform.point([5.75, -4.25, 9.125]).unwrap();
    for i in 0..3 {
        assert_eq!(block[i], row[i + 1].parse::<i32>().unwrap());
        assert_eq!(
            point[i].to_bits(),
            row[i + 4].parse::<f64>().unwrap().to_bits()
        );
    }
}

fn check_state(row: &[&str], registry: &BlockRegistry) -> StateId {
    assert_eq!(row.len(), 14);
    let id = StateId::new(row[1].parse().unwrap());
    for (transform, expected) in transforms().zip(&row[2..]) {
        let actual = transform.state(registry, id).unwrap();
        let expected = StateId::new(expected.parse().unwrap());
        assert_eq!(actual, expected, "{transform:?} {:?}", registry.state(id));
    }
    id
}

fn check_template(row: &[&str], data: &DataPack, registry: &BlockRegistry) -> Template {
    let path = row[1]
        .strip_prefix("structure/")
        .unwrap()
        .strip_suffix(".nbt")
        .unwrap();
    let template = Template::load(data, registry, &format!("minecraft:{path}"))
        .unwrap_or_else(|error| panic!("{path}: {error}"));
    let size = [row[2], row[3], row[4]].map(|n| n.parse::<i32>().unwrap());
    assert_eq!(template.size(), size, "{path}");
    assert_eq!(template.blocks().len(), row[5].parse::<usize>().unwrap());
    assert_eq!(template.entities().len(), row[6].parse::<usize>().unwrap());
    assert_eq!(
        checksum(&template),
        row[7].parse::<i64>().unwrap(),
        "{path}"
    );
    template
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_TEMPLATES from TemplateVectors.java"]
fn stock_templates_and_transforms() {
    let data = DataPack::open(env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let registry = BlockRegistry::load(&data).unwrap();
    let input = File::open(env::var_os("CRABGEN_TEMPLATES").unwrap()).unwrap();
    let mut points = transforms();
    let mut states = BTreeSet::new();
    let mut paths = BTreeSet::new();
    let mut blocks = 0;
    let mut metadata = 0;
    let mut entities = 0;
    let mut palettes = 0;
    for line in BufReader::new(input).lines() {
        let line = line.unwrap();
        let row: Vec<_> = line.split_whitespace().collect();
        match row[0] {
            "point" => check_point(&row, points.next().unwrap()),
            "state" => assert!(states.insert(check_state(&row, &registry))),
            "template" => {
                let template = check_template(&row, &data, &registry);
                assert!(paths.insert(format!("data/minecraft/{}", row[1])));
                blocks += template.blocks().len();
                metadata += template.blocks().iter().filter(|b| b.nbt.is_some()).count();
                entities += template.entities().len();
                palettes += template.palettes().len();
            }
            _ => panic!("unknown template vector {line}"),
        }
    }
    assert_eq!(points.next(), None);
    assert_eq!(states.len(), registry.state_count());
    assert_eq!(states.len(), 37_840);
    assert_eq!(paths.len(), 1511);
    for path in data
        .paths()
        .filter(|p| p.starts_with("data/minecraft/structure/"))
    {
        assert!(paths.contains(path), "{path}");
    }
    assert_eq!(
        (blocks, metadata, entities, palettes),
        (1_170_656, 5590, 288, 1651)
    );
}
