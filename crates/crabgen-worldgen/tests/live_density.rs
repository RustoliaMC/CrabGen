//! Bitwise comparison with the scalar and volume paths of Java Edition 26.3.

use crabgen_data::DataPack;
use crabgen_worldgen::density::Router;
use std::{env, fs};

#[expect(
    clippy::unwrap_used,
    reason = "A truncated stock fixture must fail the test"
)]
fn take<const N: usize>(data: &mut &[u8]) -> [u8; N] {
    let (head, tail) = data.split_first_chunk().unwrap();
    *data = tail;
    *head
}

#[test]
#[ignore = "requires the 26.3 cache and LiveDensity.java output"]
fn scalar_and_volume() {
    let pack = DataPack::open_for(env::var_os("CRABGEN_DATA_263").unwrap(), "26.3").unwrap();
    let bytes = fs::read(env::var_os("CRABGEN_DENSITY_263").unwrap()).unwrap();
    let mut data = bytes.as_slice();
    let mut differences = [0_u32; 4];
    for (seed, x0, z0) in [
        (12345_i64, 1024, 1024),
        (0, -1, -1),
        (12345, 1018, 1011),
        (0, -8, 7),
    ] {
        assert_eq!(i64::from_be_bytes(take(&mut data)), seed);
        assert_eq!(i32::from_be_bytes(take(&mut data)), x0);
        assert_eq!(i32::from_be_bytes(take(&mut data)), z0);
        let router = Router::overworld(&pack, seed).unwrap();
        let volume = router.volume_sampler();
        let scalar = router.sampler();
        for surface in [false, true] {
            for z in 0..16 {
                for x in 0..16 {
                    for y in 0..384 {
                        let at = [x0 * 16 + x, y - 64, z0 * 16 + z];
                        for (sample, path) in [(&volume, 0), (&scalar, 1)] {
                            if path == 1 && y & 31 != x + z {
                                continue;
                            }
                            let value = if surface {
                                sample.surface(at)
                            } else {
                                sample.density(at)
                            };
                            let expected = u32::from_be_bytes(take(&mut data));
                            if expected != value.to_bits() {
                                let count = &mut differences[usize::from(surface) * 2 + path];
                                if *count == 0 {
                                    eprintln!(
                                        "seed={seed} {at:?} surface={surface} path={path} expected {expected:08x}, got {:08x}",
                                        value.to_bits()
                                    );
                                }
                                *count += 1;
                            }
                        }
                    }
                }
            }
        }
    }
    assert_eq!(data.len(), 0, "unexpected trailing bytes");
    assert_eq!(differences, [0; 4]);
}
