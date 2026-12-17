use super::*;

fn badlands(mode: u8) -> [Substance; HEIGHT] {
    let mut column = [Substance::Air; HEIGHT];
    let layers = match mode {
        1 => 143,
        2 => 185,
        3 => 0,
        _ => 113,
    };
    column[..layers].fill(Substance::Solid);
    if (4..=6).contains(&mode) {
        column[56 + 64] = Substance::Water;
    }
    if mode == 5 {
        column[59 + 64] = Substance::Solid;
    }
    if mode >= 6 {
        column[61 + 64] = Substance::Lava;
    }
    column
}

#[test]
fn badlands_avoid_exposed_water_and_preserve_buried_gaps() {
    for mode in [4, 6] {
        let mut column = badlands(mode);
        raise_badlands(&mut column, 80);
        assert_eq!(column, badlands(mode));
    }
    for mode in [0, 1, 3, 5, 7] {
        let mut column = badlands(mode);
        let initial = column;
        let occupied = initial
            .iter()
            .rposition(|s| *s != Substance::Air)
            .map_or(0, |i| i + 1);
        raise_badlands(&mut column, 80);
        assert_eq!(&column[..occupied], &initial[..occupied]);
        assert!(column[occupied..145].iter().all(|&s| s == Substance::Solid));
        assert_eq!(column[145], Substance::Air);
    }
    let mut tall = badlands(2);
    raise_badlands(&mut tall, 80);
    assert_eq!(tall, badlands(2));
}

#[test]
fn temperature_modifier_is_separate_from_altitude() {
    let temperature = Temperature::new().unwrap();
    // At the lattice origin both frozen samplers are zero.
    assert_eq!(
        temperature.at([0, 63, 0], 0.0, true).to_bits(),
        0.2_f32.to_bits()
    );
    assert_eq!(
        temperature.at([0, 80, 0], 0.5, false).to_bits(),
        0.5_f32.to_bits()
    );
    assert_eq!(
        temperature.at([0, 120, 0], 0.5, false).to_bits(),
        0.45_f32.to_bits()
    );
}

#[test]
fn iceberg_replaces_only_eligible_air_and_water() {
    let materials = Materials {
        targets: Box::new([Target::Air, Target::Water, Target::Other]),
        ice: StateId::new(3),
        snow: StateId::new(4),
    };
    let mut states = [StateId::new(0); HEIGHT];
    states[..128].fill(StateId::new(1));
    states[64 + 74] = StateId::new(2);
    materials
        .place(&mut states, 55, 28.0, &mut Xoroshiro::new(12))
        .unwrap();
    assert!(states[..64 + 55].iter().all(|s| s.get() == 1));
    assert_eq!(states[64 + 63].get(), 1);
    assert_eq!(states[64 + 74].get(), 2);
    assert_eq!(states[64 + 91].get(), 0);
    assert!(states[64 + 55..64 + 63].contains(&materials.ice));
    assert!(states[64 + 64..64 + 91].contains(&materials.ice));
}

struct Ocean {
    states: [StateId; 6],
}

impl Ocean {
    fn new(blocks: &BlockRegistry) -> Self {
        let states = [
            "air",
            "water",
            "stone",
            "cave_air",
            "packed_ice",
            "snow_block",
        ]
        .map(|name| blocks.default_state(name).unwrap());
        Self { states }
    }

    fn column(&self, mode: u8) -> [StateId; HEIGHT] {
        let [air, water, stone, cave, ..] = self.states;
        let mut column = [air; HEIGHT];
        column[..85].fill(stone);
        column[85..127].fill(water);
        match mode {
            1 => column[77 + 64] = stone,
            2 => column[54 + 64] = air,
            3 => column[68 + 64] = cave,
            4 => column[63 + 64] = water,
            5 => column[60 + 64] = stone,
            6 => column[61 + 64] = cave,
            7 => column[383] = stone,
            _ => {}
        }
        column
    }

    fn label(&self, id: StateId) -> u8 {
        b"AWSCPN"
            .iter()
            .copied()
            .zip(self.states)
            .find_map(|(c, value)| (value == id).then_some(c))
            .unwrap()
    }
}

fn check_column(ext: &Extensions, input: &Ocean, seed: i64, line: &str) {
    let mut fields = line.split_ascii_whitespace();
    let mut next = || fields.next().unwrap();
    let x = next().parse::<i32>().unwrap();
    let y = next().parse::<i32>().unwrap();
    let z = next().parse::<i32>().unwrap();
    let min = next().parse::<i32>().unwrap();
    let mode = next().parse::<u8>().unwrap();
    let deep = next().parse::<bool>().unwrap();
    let melt = next().parse::<bool>().unwrap();
    let cold = next().parse::<bool>().unwrap();
    let noise = next().parse::<i32>().unwrap().cast_unsigned();
    let eroded = next().as_bytes();
    let frozen = next().as_bytes();
    assert_eq!(fields.next(), None);
    let temp = ext.temperature();
    assert_eq!(
        temp.frozen_noise(f64::from(x) * 0.05, f64::from(z) * 0.05)
            .to_bits(),
        noise,
        "frozen noise at {x} {z}"
    );
    let base = if deep { 0.5 } else { 0.0 };
    assert_eq!(ext.melts(x, z, deep), melt, "melt at {x} {z}");
    assert_eq!(
        temp.at([x, y, z], base, true) < 0.15,
        cold,
        "cold at {x} {y} {z}"
    );

    let mut column = badlands(mode);
    ext.eroded_badlands(x, z, &mut column);
    let labels = column.map(|s| match s {
        Substance::Solid => b'S',
        Substance::Air => b'A',
        Substance::Water => b'W',
        Substance::Lava => b'L',
    });
    assert_eq!(labels, eroded, "badlands at {seed} {x} {z}");
    let mut column = input.column(mode);
    ext.frozen_ocean(x, z, min, melt, &mut column).unwrap();
    assert_eq!(
        column.map(|s| input.label(s)),
        frozen,
        "ice at {seed} {x} {z}"
    );
}

#[test]
#[ignore = "requires the local cache and ExtensionVectors.java output"]
fn stock_columns() {
    let data = DataPack::open(std::env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let registry = BlockRegistry::load(&data).unwrap();
    let input = Ocean::new(&registry);
    let reference =
        std::fs::read_to_string(std::env::var_os("CRABGEN_EXTENSIONS").unwrap()).unwrap();
    let mut lines = reference.lines();
    for seed in [0, 12345, -1, i64::MIN, i64::MAX] {
        assert_eq!(lines.next().unwrap(), format!("seed {seed}"));
        let router = Router::overworld(&data, seed).unwrap();
        let ext = Extensions::new(seed, &router, &data, &registry).unwrap();
        for _ in 0..2048 {
            check_column(&ext, &input, seed, lines.next().unwrap());
        }
        let mut invalid = input.column(1);
        invalid[0] = StateId::new(u16::MAX);
        let original = invalid;
        assert!(matches!(
            ext.frozen_ocean(0, 0, -64, true, &mut invalid),
            Err(Error::UnknownState(_))
        ));
        assert_eq!(invalid, original);
    }
    assert_eq!(lines.next(), None);
}
