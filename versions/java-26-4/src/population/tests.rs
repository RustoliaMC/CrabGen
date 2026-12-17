//! Placement and stream comparison against `PopulationVectors.java`.
mod replay;
use super::*;

#[test]
fn unsupported_creatures_and_tables_are_rejected() {
    assert!(matches!(
        Creature::parse("minecraft:bat"),
        Err(Error::Creature(_))
    ));
    assert!(Profile::parse(&serde_json::json!({})).is_err());
}

struct Field {
    outcome: Screen,
    attempted: Vec<Candidate>,
    yaw: Vec<u32>,
}

impl Field {
    fn new(outcome: Screen) -> Self {
        Self {
            outcome,
            attempted: Vec::new(),
            yaw: Vec::new(),
        }
    }
}

impl PlacementContext for Field {
    fn biome(&self, _: Pos) -> Option<&str> {
        Some("meadow")
    }
    fn height(&self, _: HeightSource, _: Column) -> Option<i32> {
        Some(64)
    }
}

impl PopulationWorld for Field {
    fn land_pathfindable(&self, at: Pos) -> Result<bool, Error> {
        assert_eq!(at[1], 63);
        Ok(true)
    }
    fn screen(&mut self, candidate: Candidate) -> Result<Screen, Error> {
        self.attempted.push(candidate);
        Ok(self.outcome)
    }
    fn spawn(&mut self, request: Inhabitant) -> Result<bool, Error> {
        self.yaw.push(request.yaw.to_bits());
        Ok(true)
    }
}

fn pigs() -> Population {
    let profile = Profile::parse(&serde_json::json!({
        "minecraft:gameplay/creature_world_gen_spawn_probability":0.03,
        "minecraft:gameplay/natural_mob_spawns":{
            "modifier":"overlay",
            "argument":{"spawns_by_category":{"creature":[
                {"type":"minecraft:pig","weight":1,"count":4}
            ]}}
        }
    }))
    .unwrap();
    Population {
        profiles: BTreeMap::from([("meadow".into(), profile)]),
    }
}

#[test]
fn last_success_still_walks_and_consumes_the_final_chance_draw() {
    let mut field = Field::new(Screen::Ready);
    let outcome = pigs().populate(&mut field, 12345, [-37, 36]).unwrap();
    assert_eq!(
        outcome,
        Summary {
            groups: 1,
            members: 4,
            attempts: 4,
            requests: 4,
            accepted: 4,
            draws: 37
        }
    );
    let columns: Vec<_> = field.attempted.iter().map(|c| (c.block, c.draws)).collect();
    assert_eq!(
        columns,
        [
            ([-582, 63, 590], 8),
            ([-582, 63, 586], 21),
            ([-581, 63, 587], 26),
            ([-582, 63, 587], 31),
        ]
    );
    assert_eq!(
        field.yaw,
        [1_125_171_329, 1_125_335_125, 1_133_384_556, 1_133_871_832]
    );
}

#[test]
fn collision_retry_preserves_position_and_stream_while_blocked_walks() {
    let population = pigs();
    let mut field = Field::new(Screen::Retry);
    let outcome = population.populate(&mut field, 12345, [-17, 16]).unwrap();
    assert_eq!(
        (outcome.attempts, outcome.requests, outcome.draws),
        (16, 0, 9)
    );
    assert!(
        field
            .attempted
            .iter()
            .all(|c| c.block == [-264, 63, 264] && c.draws == 8)
    );
    let mut blocked = Field::new(Screen::Blocked);
    let other = population.populate(&mut blocked, 12345, [-17, 16]).unwrap();
    assert_eq!(other.requests, 0);
    assert!(other.draws > outcome.draws);
    assert!(blocked.attempted.iter().any(|c| c.block != [-264, 63, 264]));
}

#[test]
fn negative_fractional_coordinates_floor_for_species_rules() {
    let group = Group {
        index: 0,
        creature: Creature::Camel,
        size: 1,
        anchor: [-16, -1],
    };
    let progress = Progress {
        member: 0,
        attempt: 0,
        accepted: 0,
        draws: 0,
    };
    let point = group
        .candidate(
            &Field::new(Screen::Ready),
            [-16, -16],
            group.anchor,
            progress,
        )
        .unwrap();
    assert_eq!(point.block, [-16, 63, -1]);
    assert_eq!(point.rule_block, [-15, 63, -2]);
    let mut field = Field::new(Screen::Ready);
    assert!(matches!(
        pigs().populate(&mut field, 0, [i32::MAX, 0]),
        Err(Error::Chunk(_))
    ));
}
