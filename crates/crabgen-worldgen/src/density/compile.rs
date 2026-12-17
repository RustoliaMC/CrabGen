//! Resolve JSON references and configure the seed-dependent samplers once.

use super::{Binary, Error, Grid, Id, Node, Point, Router, Unary};
use crate::{
    noise::{BlendedNoise, BlendedParameters, NoiseParameters, NormalNoise},
    random::{PositionalRandom, RandomSource, Xoroshiro, XoroshiroFactory},
};
use crabgen_data::DataPack;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

type Result<T> = std::result::Result<T, Error>;

pub(super) fn overworld(data: &DataPack, seed: i64, preset: super::NoisePreset) -> Result<Router> {
    let settings = data.worldgen("noise_settings", preset.settings())?;
    let root = &settings["noise_router"];
    let mut graph = Compiler {
        data,
        key: Xoroshiro::new(seed).fork_positional(),
        nodes: Vec::new(),
        names: BTreeMap::new(),
        loading: BTreeSet::new(),
    };
    let climate = [
        graph.compile(&root["temperature"])?,
        graph.compile(&root["vegetation"])?,
        graph.compile(&root["continents"])?,
        graph.compile(&root["erosion"])?,
        graph.compile(&root["depth"])?,
        graph.compile(&root["ridges"])?,
    ];
    let final_density = graph.compile(&root["final_density"])?;
    let surface = graph.compile(&root["chunk_surface_level"])?;
    let fluids = &settings["aquifers"];
    let aquifer = [
        graph.compile(&fluids["barrier"])?,
        graph.compile(&fluids["exclusion"])?,
        graph.compile(&fluids["fluid_level_floodedness"])?,
        graph.compile(&fluids["fluid_level_spread"])?,
        graph.compile(&fluids["lava"])?,
        graph.compile(&fluids["surface_level"])?,
    ];
    for field in ["copper_density", "iron_density", "richness", "gap"] {
        graph.named(&format!("minecraft:overworld/ore_vein/{field}"))?;
    }
    Ok(Router {
        preset,
        key: graph.key,
        nodes: graph.nodes,
        names: graph.names,
        climate,
        aquifer,
        final_density,
        surface,
    })
}

struct Compiler<'a> {
    data: &'a DataPack,
    key: XoroshiroFactory,
    nodes: Vec<Node>,
    names: BTreeMap<String, Id>,
    loading: BTreeSet<String>,
}

fn text<'a>(v: &'a Value, field: &'static str) -> Result<&'a str> {
    v[field].as_str().ok_or(Error::Field(field))
}

fn integer(v: &Value, field: &'static str) -> Result<i32> {
    v[field]
        .as_i64()
        .and_then(|i| i32::try_from(i).ok())
        .ok_or(Error::Field(field))
}

fn double(v: &Value, field: &'static str) -> Result<f64> {
    v[field].as_f64().ok_or(Error::Field(field))
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "Vanilla density values narrow to single precision"
)]
fn scalar(v: &Value) -> Result<f32> {
    let num = v.as_f64().ok_or(Error::Field("scalar"))? as f32;
    num.is_finite()
        .then_some(num)
        .ok_or(Error::Field("finite scalar"))
}

fn list<'a>(v: &'a Value, field: &'static str) -> Result<&'a [Value]> {
    v[field]
        .as_array()
        .map(Vec::as_slice)
        .ok_or(Error::Field(field))
}

impl Compiler<'_> {
    fn add(&mut self, node: Node) -> Id {
        let id = Id(self.nodes.len());
        self.nodes.push(node);
        id
    }

    fn named(&mut self, name: &str) -> Result<Id> {
        if let Some(&id) = self.names.get(name) {
            return Ok(id);
        }
        if !self.loading.insert(name.to_owned()) {
            return Err(Error::Cycle(name.to_owned()));
        }
        let definition = self.data.worldgen("density_function", name)?;
        let id = self.compile(&definition)?;
        self.loading.remove(name);
        self.names.insert(name.to_owned(), id);
        Ok(id)
    }

    fn compile(&mut self, v: &Value) -> Result<Id> {
        if let Some(name) = v.as_str() {
            return self.named(name);
        }
        if v.is_number() {
            return Ok(self.add(Node::Constant(scalar(v)?)));
        }
        let ty = text(v, "type")?;
        let op = ty
            .strip_prefix("minecraft:")
            .ok_or_else(|| Error::Unsupported(ty.into()))?;
        let node = match op {
            // Fresh terrain with no legacy blending.
            "beardifier" => Node::Beardifier,
            "blend_offset" => Node::Constant(0.0),
            "blend_alpha" => Node::Constant(1.0),
            "cache" | "blend_density" => return self.compile(&v["input"]),
            "spline" => return self.spline(&v["spline"]),
            "add" | "sub" | "mul" | "div" | "min" | "max" => {
                let operation = match op {
                    "add" => Binary::Add,
                    "sub" => Binary::Sub,
                    "mul" => Binary::Mul,
                    "div" => Binary::Div,
                    "min" => Binary::Min,
                    _ => Binary::Max,
                };
                Node::Binary(
                    operation,
                    self.compile(&v["left"])?,
                    self.compile(&v["right"])?,
                )
            }
            "abs" | "negate" | "square" | "cube" | "squeeze" | "quarter_negative"
            | "half_negative" => {
                let operation = match op {
                    "abs" => Unary::Abs,
                    "negate" => Unary::Negate,
                    "square" => Unary::Square,
                    "cube" => Unary::Cube,
                    "squeeze" => Unary::Squeeze,
                    "half_negative" => Unary::HalfNegative,
                    _ => Unary::QuarterNegative,
                };
                Node::Unary(operation, self.compile(&v["input"])?)
            }
            "noise" => self.noise(v)?,
            "shift_a" => Node::ShiftA(self.normal(text(v, "noise")?)?),
            "shift_b" => Node::ShiftB(self.normal(text(v, "noise")?)?),
            "old_blended_noise" => self.blended(v)?,
            "gradient" => gradient(v)?,
            "lerp" => Node::Lerp {
                alpha: self.compile(&v["alpha"])?,
                first: self.compile(&v["first"])?,
                second: self.compile(&v["second"])?,
            },
            "clamp" => {
                let (min, max) = (scalar(&v["min"])?, scalar(&v["max"])?);
                if min > max {
                    return Err(Error::Field("clamp bounds"));
                }
                Node::Clamp {
                    input: self.compile(&v["input"])?,
                    min,
                    max,
                }
            }
            "range_choice" => Node::Range {
                input: self.compile(&v["input"])?,
                min: scalar(&v["min_inclusive"])?,
                max: scalar(&v["max_exclusive"])?,
                inside: self.compile(&v["when_in_range"])?,
                outside: self.compile(&v["when_out_of_range"])?,
            },
            "interval_select" => self.interval(v)?,
            "upscale" => Node::Upscale(grid(v)?, self.compile(&v["input"])?),
            "interpolated" => Node::Interpolated(interpolated(v)?, self.compile(&v["input"])?),
            "find_top_surface" => self.surface(v)?,
            _ => return Err(Error::Unsupported(ty.to_owned())),
        };
        Ok(self.add(node))
    }

    fn spline(&mut self, v: &Value) -> Result<Id> {
        if v.is_number() {
            return self.compile(v);
        }
        let coordinate = self.compile(&v["coordinate"])?;
        let mut points = Vec::new();
        for point in list(v, "points")? {
            points.push(Point {
                location: scalar(&point["location"])?,
                derivative: scalar(&point["derivative"])?,
                value: self.spline(&point["value"])?,
            });
        }
        if points.is_empty() || !points.is_sorted_by(|a, b| a.location < b.location) {
            return Err(Error::Field("spline knots"));
        }
        Ok(self.add(Node::Spline { coordinate, points }))
    }

    fn interval(&mut self, v: &Value) -> Result<Node> {
        let input = self.compile(&v["input"])?;
        let thresholds = list(v, "thresholds")?
            .iter()
            .map(scalar)
            .collect::<Result<Vec<_>>>()?;
        let choices = list(v, "functions")?
            .iter()
            .map(|f| self.compile(f))
            .collect::<Result<Vec<_>>>()?;
        if !thresholds.is_sorted() || choices.len() != thresholds.len() + 1 {
            return Err(Error::Field("interval_select"));
        }
        Ok(Node::Interval {
            input,
            thresholds,
            choices,
        })
    }

    fn surface(&mut self, v: &Value) -> Result<Node> {
        let step = integer(v, "cell_height")?;
        let lower = integer(v, "lower_bound")?;
        if !(1..=64).contains(&step) || !(-4096..=4096).contains(&lower) {
            return Err(Error::Field("surface bounds"));
        }
        Ok(Node::Surface {
            density: self.compile(&v["density"])?,
            upper: self.compile(&v["upper_bound"])?,
            lower,
            step,
        })
    }

    fn noise(&mut self, v: &Value) -> Result<Node> {
        let xz = double(v, "xz_scale")?;
        let mut axis = |key: &str| v.get(key).map(|s| self.compile(s)).transpose();
        let shift = [axis("shift_x")?, axis("shift_y")?, axis("shift_z")?];
        Ok(Node::Noise {
            sampler: self.normal(text(v, "noise")?)?,
            scale: [xz, double(v, "y_scale")?, xz],
            shift,
        })
    }

    fn normal(&self, id: &str) -> Result<NormalNoise> {
        normal(self.data, self.key, id)
    }

    fn blended(&self, v: &Value) -> Result<Node> {
        let params = BlendedParameters {
            xz_scale: double(v, "xz_scale")?,
            y_scale: double(v, "y_scale")?,
            xz_factor: double(v, "xz_factor")?,
            y_factor: double(v, "y_factor")?,
            smear_scale_multiplier: double(v, "smear_scale_multiplier")?,
        };
        Ok(Node::Blended(Box::new(BlendedNoise::new(
            &mut self.key.by_name("minecraft:terrain"),
            params,
        )?)))
    }
}

pub(super) fn normal(data: &DataPack, key: XoroshiroFactory, id: &str) -> Result<NormalNoise> {
    let v = data.worldgen("noise", id)?;
    let modifiers = if v.get("amplitude_modifiers").is_some() {
        list(&v, "amplitude_modifiers")?
            .iter()
            .map(|a| a.as_f64().ok_or(Error::Field("amplitude_modifiers")))
            .collect::<Result<Vec<_>>>()?
    } else {
        Vec::new()
    };
    let octave_count = match v.get("octave_count") {
        None => 1,
        Some(_) => {
            u8::try_from(integer(&v, "octave_count")?).map_err(|_| Error::Field("octave_count"))?
        }
    };
    let params = NoiseParameters {
        base_octave: integer(&v, "base_octave")?,
        octave_count,
        base_amplitude: double(&v, "base_amplitude")?,
        amplitude_modifiers: &modifiers,
        ..NoiseParameters::default()
    };
    Ok(NormalNoise::new(&mut key.by_name(id), params)?)
}

fn interpolated(v: &Value) -> Result<Grid> {
    let xz = integer(v, "cell_size_xz")?;
    let y = integer(v, "cell_size_y")?;
    Grid::new([xz, y, xz]).map_err(|_| Error::Field("cell_size"))
}

fn grid(v: &Value) -> Result<Grid> {
    let size = |axis: &str| {
        if text(&v[axis], "mode")? != "interpolate_linear" {
            return Err(Error::Field("mode"));
        }
        integer(&v[axis], "cell_size")
    };
    Grid::new([size("x")?, size("y")?, size("z")?]).map_err(|_| Error::Field("cell_size"))
}

#[expect(
    clippy::cast_precision_loss,
    reason = "Coordinate range fits vanilla's single precision gradient"
)]
fn gradient(v: &Value) -> Result<Node> {
    if text(v, "axis")? != "y" {
        return Err(Error::Field("gradient axis"));
    }
    let from = integer(v, "from_coordinate")?;
    let to = integer(v, "to_coordinate")?;
    let base = scalar(&v["from_value"])?;
    let end = scalar(&v["to_value"])?;
    if from >= to {
        return Err(Error::Field("gradient bounds"));
    }
    let slope = (end - base) / (to as f32 - from as f32);
    Ok(Node::Gradient {
        from,
        to,
        base,
        slope,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reject_invalid_parameters_before_sampling() {
        let mut input = json!({
            "axis": "y", "from_coordinate": -64, "to_coordinate": -40,
            "from_value": 0, "to_value": 1,
        });
        assert!(gradient(&input).is_ok());
        input["to_coordinate"] = json!(-64);
        assert!(gradient(&input).is_err());
        assert!(scalar(&json!(1e200)).is_err());
        assert!(integer(&json!({"a": 2_147_483_648_i64}), "a").is_err());
        let legacy = json!({"cell_size_xz": 4, "cell_size_y": 8});
        assert_eq!(interpolated(&legacy).unwrap().sizes(), [4, 8, 4]);
        assert!(interpolated(&json!({"cell_size_xz": 4, "cell_size_y":0})).is_err());
        assert!(interpolated(&json!({"cell_size_xz": 16})).is_err());
        let linear = json!({"mode":"interpolate_linear", "cell_size":4});
        let mut axes = json!({"x":linear,"y":linear,"z":linear});
        assert_eq!(grid(&axes).unwrap().sizes(), [4, 4, 4]);
        axes["y"]["cell_size"] = json!(0);
        assert!(grid(&axes).is_err());
        axes["y"]["mode"] = json!("unknown");
        assert!(matches!(grid(&axes), Err(Error::Field("mode"))));
    }
}
