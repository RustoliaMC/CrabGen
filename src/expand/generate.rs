//! Calculate new output separately from any replay used to prove ownership.
//! Live save bytes are never used as the baseline for their own replacement.

use super::{
    ChunkPlan, ChunkPos, Dimension, Error, Inputs, Progress, Request, Settings, Status, benchmark,
    check, decorated,
};
use crabgen_data::DataPack;
use crabgen_scheduler::{Cancellation, Pool};

pub(super) struct Output {
    pub proposed: decorated::Report,
    pub previous: Vec<decorated::Record>,
}

impl Request {
    pub(super) fn compute(
        &self,
        inputs: &Inputs,
        stop: &Cancellation,
        notify: &mut impl FnMut(Progress),
    ) -> Result<Output, Error> {
        let data = DataPack::open(&self.data)?;
        let threads = self.threads.min(benchmark::available_threads()).get();
        let bytes = u64::try_from(threads)
            .ok()
            .and_then(|n| n.checked_mul(8 << 20))
            .ok_or(Error::Footprint)?;
        let mut pool = Pool::new(threads, 1, bytes)?;
        let mut run = |plan, phase: fn(decorated::Phase) -> Progress| {
            check(stop)?;
            generate(&inputs.settings, &data, &mut pool, plan, stop, |event| {
                notify(phase(event));
            })
        };
        let previous = if let Some(plan) = self.previous(inputs)? {
            run(plan, Progress::Replaying)?.support
        } else {
            Vec::new()
        };
        let proposed = run(ChunkPlan::from(self.area), Progress::Generating)?;
        Ok(Output { proposed, previous })
    }

    // A contained full rectangle is a *hypothesis*. The journal requires
    // exact independent evidence for each stored record before advancing it.
    fn previous(&self, inputs: &Inputs) -> Result<Option<ChunkPlan>, Error> {
        let preview = &inputs.preview;
        if preview.targets.full == 0
            || preview.targets.partial + preview.support.partial == 0
            || preview.support.full > 0
        {
            return Ok(None);
        }
        let mut x = i32::MAX;
        let mut z = i32::MAX;
        let mut east = i32::MIN;
        let mut south = i32::MIN;
        for p in self.area.regions().flat_map(|m| m.chunks()) {
            if matches!(inputs.slots.status(p), Some(Status::Full)) {
                x = x.min(p.x);
                z = z.min(p.z);
                east = east.max(p.x);
                south = south.max(p.z);
            }
        }
        if x > east || z > south {
            return Err(Error::Footprint);
        }
        let plan = ChunkPlan {
            x: x..=east,
            z: z..=south,
            mask: None,
        };
        if plan.chunk_count() != preview.targets.full {
            return Ok(None);
        }
        Ok(Some(plan))
    }
}

fn generate(
    settings: &Settings,
    data: &DataPack,
    pool: &mut Pool,
    plan: ChunkPlan,
    stop: &Cancellation,
    notify: impl FnMut(decorated::Phase),
) -> Result<decorated::Report, Error> {
    let world = settings.world();
    let options = settings.options();
    let difficulty = decorated::resident_difficulty(options.difficulty)
        .with_multiplier(settings.local_multiplier())?;
    let mut compute = decorated::Compute::Dedicated(pool);
    let result = match settings.dimension() {
        Dimension::Overworld => decorated::Trial {
            seed: world.seed,
            preset: world.preset,
            plan,
            structures: world.structures,
        }
        .generate(
            data,
            &mut compute,
            stop,
            None,
            (options, difficulty),
            notify,
        )
        .map(|(output, _)| output),
        dimension => decorated::generate_dimension(
            data,
            (world, difficulty),
            dimension,
            &plan,
            &mut compute,
            stop,
            notify,
        ),
    };
    check(stop)?;
    let mut report = result?;
    if let Some(name) = report.missing.first() {
        return Err(decorated::Error::Unplaced(name.clone()).into());
    }
    if settings.game_time() != 0 {
        for record in report.records.iter_mut().chain(&mut report.support) {
            check(stop)?;
            set_time(record, settings.game_time())?;
        }
    }
    Ok(report)
}

// The ordinary fresh-world encoder starts at tick zero. Preserve a stopped
// world's game time here without changing the clock or scheduling any ticks.
fn set_time(record: &mut decorated::Record, ticks: i64) -> Result<(), decorated::Error> {
    use crabgen_nbt::{Limits, Tag, decode, encode};
    let mut document = decode(&record.terrain, Limits::default())?;
    let Some(Tag::Long(value)) = document.root.get_mut("LastUpdate") else {
        return Err(decorated::Error::Incomplete("generation time"));
    };
    *value = ticks;
    record.terrain = encode(&document, Limits::default())?;
    Ok(())
}

pub(super) fn position(record: &decorated::Record) -> ChunkPos {
    ChunkPos::new(record.position[0], record.position[1])
}
