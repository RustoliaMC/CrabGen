//! Verify the placement engine with stock species gates as recorded inputs.

use super::*;
use std::{
    collections::BTreeSet,
    str::{FromStr, Lines, SplitAsciiWhitespace},
};

fn read<T: FromStr>(row: &mut SplitAsciiWhitespace<'_>) -> T
where
    T::Err: std::fmt::Debug,
{
    row.next().unwrap().parse().unwrap()
}

fn bits(value: f64) -> i64 {
    value.to_bits().cast_signed()
}

#[derive(Default)]
struct Totals {
    inputs: usize,
    members: u64,
    attempts: u64,
    requests: u64,
    accepted: u64,
    draws: i32,
    external: i32,
    groups: u64,
    blocked: usize,
    retry: usize,
    success: BTreeSet<Creature>,
}

struct Response {
    candidate: Candidate,
    yaw: u32,
    placed: bool,
}

struct Replay<'a, 'b> {
    header: &'a str,
    biome: &'a str,
    at: Pos,
    mode: u8,
    lines: &'b mut Lines<'a>,
    totals: &'b mut Totals,
    response: Option<Response>,
    member: u8,
    attempt: u8,
    accepted: u8,
}

impl PlacementContext for Replay<'_, '_> {
    fn biome(&self, at: Pos) -> Option<&str> {
        assert!(self.spawn_mobs());
        assert_eq!(at, self.at);
        Some(self.biome)
    }

    fn height(&self, source: HeightSource, _: Column) -> Option<i32> {
        assert!(matches!(source, HeightSource::Live(_)));
        Some(64)
    }
}

impl PopulationWorld for Replay<'_, '_> {
    fn spawn_mobs(&self) -> bool {
        self.mode != 8
    }
    fn land_pathfindable(&self, at: Pos) -> Result<bool, Error> {
        assert_eq!(at[1], 63);
        Ok(matches!(self.mode, 2 | 3))
    }
    fn screen(&mut self, c: Candidate) -> Result<Screen, Error> {
        assert!(self.response.is_none());
        if c.member == 0 && c.attempt == 0 {
            let group = c.group;
            let [x, z] = group.anchor;
            let line = format!("group {} {} {x} {z}", group.creature.id(), group.size);
            assert_eq!(line, self.lines.next().unwrap(), "{}", self.header);
            self.member = 0;
            self.attempt = 0;
            self.accepted = 0;
        }
        assert_eq!(
            (c.member, c.attempt, c.accepted),
            (self.member, self.attempt, self.accepted)
        );
        self.attempt += 1;
        if self.attempt == 4 {
            self.attempt = 0;
            self.member += 1;
        }
        let mut row = self.lines.next().unwrap().split_ascii_whitespace();
        assert_eq!(row.next(), Some("try"), "{}", self.header);
        let x: i32 = read(&mut row);
        let z = read(&mut row);
        let y = read(&mut row);
        assert_eq!(c.block, [x, y, z], "{}", self.header);
        assert_eq!(row.next(), Some(c.group.creature.heightmap().key()));
        assert_eq!(c.draws, read::<i32>(&mut row), "{}", self.header);
        let status = row.next().unwrap();
        if status == "blocked" {
            self.totals.blocked += 1;
            return Ok(Screen::Blocked);
        }
        for v in c.bounds.min.into_iter().chain(c.bounds.max) {
            assert_eq!(bits(v), read::<i64>(&mut row), "{}", self.header);
        }
        if status == "retry" {
            self.totals.retry += 1;
            return Ok(Screen::Retry);
        }
        assert_eq!(status, "ready");
        let yaw = read(&mut row);
        let outcome = row.next().unwrap();
        let placed = outcome != "rejected";
        if placed {
            assert_eq!(outcome, c.group.creature.id());
            for v in c.position {
                assert_eq!(bits(v), read::<i64>(&mut row));
            }
        }
        assert_eq!(row.next(), None);
        self.response = Some(Response {
            candidate: c,
            yaw,
            placed,
        });
        Ok(Screen::Ready)
    }
    fn spawn(&mut self, request: Inhabitant) -> Result<bool, Error> {
        let response = self.response.take().unwrap();
        assert_eq!(request.candidate, response.candidate);
        assert_eq!(request.yaw.to_bits(), response.yaw);
        if response.placed {
            self.totals.success.insert(request.candidate.group.creature);
            self.member = request.candidate.member + 1;
            self.accepted += 1;
            self.attempt = 0;
        }
        Ok(response.placed)
    }
}

fn metadata(profile: &Profile, row: &mut SplitAsciiWhitespace<'_>, lines: &mut Lines<'_>) {
    assert_eq!(profile.probability.to_bits(), read::<f32>(row).to_bits());
    assert_eq!(profile.entries.len(), read::<usize>(row));
    for entry in &profile.entries {
        let mut item = lines.next().unwrap().split_ascii_whitespace();
        assert_eq!(item.next(), Some("species"));
        let species = entry.creature;
        assert_eq!(item.next(), Some(species.id()));
        assert_eq!(read::<i32>(&mut item), entry.weight);
        for v in [species.width(), species.width() / 2.0, species.height()] {
            assert_eq!(read::<f32>(&mut item).to_bits(), v.to_bits());
        }
        assert_eq!(item.next(), Some(species.heightmap().key()));
        assert_eq!(read::<bool>(&mut item), species.on_ground());
    }
}

#[test]
#[ignore = "requires verified CRABGEN_DATA and CRABGEN_POPULATION from PopulationVectors.java"]
fn stock_groups_and_attempts() {
    let data = DataPack::open(std::env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let population = Population::load(&data).unwrap();
    assert_eq!(population.profiles.len(), 57);
    let file = std::env::var_os("CRABGEN_POPULATION").unwrap();
    let text = std::fs::read_to_string(file).unwrap();
    let mut lines = text.lines();
    let mut biome = "";
    let mut totals = Totals::default();
    while let Some(header) = lines.next() {
        let mut row = header.split_ascii_whitespace();
        let kind = row.next().unwrap();
        if kind == "biome" {
            biome = row.next().unwrap();
            metadata(&population.profiles[biome], &mut row, &mut lines);
            continue;
        }
        assert_eq!(kind, "chunk");
        let seed = read(&mut row);
        let chunk: [i32; 2] = [read(&mut row), read(&mut row)];
        let mode = read(&mut row);
        let mut world = Replay {
            header,
            biome,
            at: [chunk[0] * 16, 319, chunk[1] * 16],
            mode,
            lines: &mut lines,
            totals: &mut totals,
            response: None,
            member: 0,
            attempt: 0,
            accepted: 0,
        };
        let mut random = Random::new(LegacyRandom::new(0));
        let summary = population
            .run(&mut world, seed, chunk, &mut random)
            .unwrap();
        assert!(world.response.is_none());
        let mut tail = lines.next().unwrap().split_ascii_whitespace();
        assert_eq!(tail.next(), Some("end"), "{header}");
        assert_eq!(summary.draws, read::<i32>(&mut tail), "{header}");
        assert_eq!(random.next_long(), read::<i64>(&mut tail), "{header}");
        let external = read::<i32>(&mut tail);
        let after = read::<i64>(&mut tail);
        if external == 0 {
            let mut region = crate::simple_blocks::region_random(seed, chunk);
            assert_eq!(region.next_long(), after, "{header}");
        }
        totals.external += external;
        totals.draws += summary.draws;
        totals.groups += summary.groups;
        totals.members += summary.members;
        totals.inputs += 1;
        totals.requests += summary.requests;
        totals.attempts += summary.attempts;
        totals.accepted += summary.accepted;
    }
    assert_eq!(totals.inputs, 7335);
    assert_eq!(
        (totals.groups, totals.members, totals.attempts),
        (580, 1974, 6210)
    );
    assert_eq!((totals.requests, totals.accepted), (1402, 562));
    assert_eq!((totals.blocked, totals.retry), (1152, 3656));
    assert_eq!((totals.draws, totals.external), (50_986, 2500));
    assert_eq!(totals.success.len(), 19);
}
