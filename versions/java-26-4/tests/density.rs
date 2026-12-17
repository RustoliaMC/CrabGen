//! Compare independently sampled Java 26.4 block coordinates against Rust.

use crabgen_data::DataPack;
use crabgen_java_26_4::density::Router;

#[test]
#[ignore = "requires the pinned local data and DensityVectors output"]
fn stock_density() {
    let data = DataPack::open(std::env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let reference = std::fs::read_to_string(std::env::var_os("CRABGEN_DENSITY").unwrap()).unwrap();
    let mut counts = [0; 8];
    let mut rows = 0;
    let mut lines = reference.lines().peekable();
    while let Some(line) = lines.peek() {
        let seed = line
            .split_whitespace()
            .next()
            .unwrap()
            .parse::<i64>()
            .unwrap();
        let graph = Router::overworld(&data, seed).unwrap();
        let sampler = graph.sampler();
        while let Some(line) = lines.peek() {
            let mut fields = line.split_whitespace();
            if fields.next().unwrap().parse::<i64>().unwrap() != seed {
                break;
            }
            let at = std::array::from_fn(|_| fields.next().unwrap().parse().unwrap());
            let climate = sampler.climate(at);
            for (i, value) in climate
                .into_iter()
                .chain([sampler.density(at), sampler.surface(at)])
                .enumerate()
            {
                let bits = u32::from_str_radix(fields.next().unwrap(), 16).unwrap();
                if value.to_bits() != bits {
                    if counts[i] == 0 {
                        eprintln!(
                            "seed={seed} {at:?} field {i} {} vs {value}",
                            f32::from_bits(bits)
                        );
                    }
                    counts[i] += 1;
                }
            }
            lines.next();
            rows += 1;
        }
    }
    assert!(rows > 0);
    eprintln!("{rows} points");
    assert_eq!(counts, [0; 8]);
}
