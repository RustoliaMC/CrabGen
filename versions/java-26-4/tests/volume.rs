//! Compare raw Java 26.4 chunk density values before material rules.

use crabgen_data::DataPack;
use crabgen_java_26_4::{
    aquifer::{Aquifer, Substance},
    density::Router,
};
use std::{
    fs::File,
    io::{BufRead, BufReader},
};

#[test]
#[ignore = "requires pinned data and AquiferVectors output"]
fn stock_volume() {
    let data = DataPack::open(std::env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let reference = File::open(std::env::var_os("CRABGEN_VOLUME").unwrap()).unwrap();
    let mut lines = BufReader::new(reference)
        .lines()
        .map(Result::unwrap)
        .peekable();
    let mut differences = 0;
    let mut fluids = 0;
    let mut rows = 0;
    while let Some(line) = lines.peek() {
        let seed = line
            .split_whitespace()
            .next()
            .unwrap()
            .parse::<i64>()
            .unwrap();
        let graph = Router::overworld(&data, seed).unwrap();
        let sampler = graph.volume_sampler();
        let mut current = None;
        let mut aquifer = None;
        while let Some(line) = lines.peek() {
            let mut fields = line.split_whitespace();
            if fields.next().unwrap().parse::<i64>().unwrap() != seed {
                break;
            }
            let at: [i32; 3] = std::array::from_fn(|_| fields.next().unwrap().parse().unwrap());
            let chunk = [at[0].div_euclid(16), at[2].div_euclid(16)];
            if current != Some(chunk) {
                current = Some(chunk);
                aquifer = Some(Aquifer::new(seed, chunk, &sampler).unwrap());
            }
            let expected = u32::from_str_radix(fields.next().unwrap(), 16).unwrap();
            let density = sampler.density(at);
            let actual = density.to_bits();
            if actual != expected {
                if differences < 10 {
                    eprintln!("seed={seed} {at:?} expected {expected:08x} got {actual:08x}");
                }
                differences += 1;
            }
            let substance = match fields.next().unwrap() {
                "solid" => Substance::Solid,
                "air" => Substance::Air,
                "water" => Substance::Water,
                "lava" => Substance::Lava,
                other => panic!("unexpected material {other}"),
            };
            let flag = fields.next().unwrap().parse::<u8>().unwrap();
            assert!(flag <= 1);
            let result = aquifer.as_mut().unwrap().sample(at, density).unwrap();
            if result != (substance, flag == 1) {
                if fluids < 10 {
                    eprintln!("seed={seed} {at:?} expected {substance:?} {flag} got {result:?}");
                }
                fluids += 1;
            }
            rows += 1;
            lines.next();
        }
    }
    assert!(rows > 0);
    assert_eq!(rows % (16 * 16 * 384), 0);
    eprintln!("{rows} positions");
    assert_eq!((differences, fluids), (0, 0));
}
