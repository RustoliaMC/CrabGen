//! Bounded checkpoint encoding. Filenames are always derived locally.
//! A ticket is durable before the inner world transaction is admitted.
use super::{Dimension, Error, Plan, Progress, RegionPos, Session, append, journal};
use sha2::{Digest, Sha256};

pub(super) const MAGIC: &[u8; 8] = b"CGXPND01";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Ticket {
    pub id: [u8; 16],
    pub token: [u8; 32],
    pub region: RegionPos,
}

impl Ticket {
    pub(super) fn new(group: &append::Plan<'_>) -> Result<Self, Error> {
        let mut id = [0; 16];
        getrandom::fill(&mut id)?;
        Ok(Self {
            id,
            token: group.token(),
            region: group.region(),
        })
    }

    pub(super) fn matches(self, receipt: &journal::Receipt) -> bool {
        receipt.operation == journal::Operation::Append
            && receipt.id == self.id
            && receipt.token == self.token
            && receipt.region == self.region
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct State {
    pub world: [u8; 32],
    pub ticket: Ticket,
    pub progress: Progress,
}

impl Progress {
    pub(super) fn new(plan: &Plan<'_>) -> Self {
        Self {
            input: plan.input,
            token: plan.token,
            dimension: plan.dimension,
            completed: 0,
            total: plan.summary.groups,
            inserted: 0,
            promoted: 0,
            skipped_full: 0,
            unchanged_partial: 0,
            last: None,
        }
    }

    pub(super) fn advance(&mut self, counts: append::Summary) -> Result<(), Error> {
        if self.completed >= self.total {
            return Err(Error::Approval);
        }
        self.completed += 1;
        self.inserted += u64::from(counts.inserted);
        self.promoted += u64::from(counts.promoted);
        self.skipped_full += u64::from(counts.skipped_full);
        self.unchanged_partial += u64::from(counts.unchanged_partial);
        Ok(())
    }

    fn valid(&self) -> bool {
        // The supported world has fewer than 2^34 region coordinates.
        if self.total == 0 || self.total > (1_u64 << 34) || self.completed > self.total {
            return false;
        }
        let cap = self.completed * 1024;
        let counts = [
            self.inserted,
            self.promoted,
            self.skipped_full,
            self.unchanged_partial,
        ];
        if counts.iter().any(|&value| value > cap) || counts.iter().sum::<u64>() > cap {
            return false;
        }
        self.last.is_some() == (self.inserted + self.promoted > 0)
    }
}

impl State {
    pub(super) fn verify(&self, session: &Session) -> Result<(), Error> {
        session.revalidate()?;
        if journal::world_id(session.root(), self.progress.dimension)? != self.world {
            return Err(Error::Approval);
        }
        Ok(())
    }

    pub(super) fn encode(&self) -> Vec<u8> {
        let p = &self.progress;
        let mut bytes = Vec::new();
        bytes.extend_from_slice(MAGIC);
        bytes.extend_from_slice(&self.world);
        bytes.extend_from_slice(&p.input);
        bytes.extend_from_slice(&p.token);
        bytes.push(match p.dimension {
            Dimension::Overworld => 0,
            Dimension::Nether => 1,
            Dimension::End => 2,
        });
        put_ticket(&mut bytes, self.ticket);
        for count in [
            p.completed,
            p.total,
            p.inserted,
            p.promoted,
            p.skipped_full,
            p.unchanged_partial,
        ] {
            bytes.extend_from_slice(&count.to_be_bytes());
        }
        if let Some(receipt) = &p.last {
            put_ticket(
                &mut bytes,
                Ticket {
                    id: receipt.id,
                    token: receipt.token,
                    region: receipt.region,
                },
            );
            let summary = receipt.summary;
            for count in [
                summary.regions,
                summary.sidecars,
                summary.chunks,
                summary.records,
            ] {
                bytes.extend_from_slice(&count.to_be_bytes());
            }
            bytes.extend_from_slice(&summary.before_bytes.to_be_bytes());
            bytes.extend_from_slice(&summary.after_bytes.to_be_bytes());
            if let Some(masks) = &receipt.appended {
                for rows in masks.rows() {
                    for row in rows {
                        bytes.extend_from_slice(&row.to_be_bytes());
                    }
                }
            }
        }
        bytes.extend_from_slice(&Sha256::digest(&bytes));
        bytes
    }

    pub(super) fn decode(bytes: &[u8]) -> Option<Self> {
        let (mut input, hash) = bytes.split_last_chunk::<32>()?;
        if Sha256::digest(input).as_slice() != hash || take::<8>(&mut input)? != *MAGIC {
            return None;
        }
        let world = take(&mut input)?;
        let identity = take(&mut input)?;
        let token = take(&mut input)?;
        let dimension = match take(&mut input)? {
            [0] => Dimension::Overworld,
            [1] => Dimension::Nether,
            [2] => Dimension::End,
            _ => return None,
        };
        let ticket = read_ticket(&mut input)?;
        let progress = Progress {
            input: identity,
            token,
            dimension,
            completed: u64::from_be_bytes(take(&mut input)?),
            total: u64::from_be_bytes(take(&mut input)?),
            inserted: u64::from_be_bytes(take(&mut input)?),
            promoted: u64::from_be_bytes(take(&mut input)?),
            skipped_full: u64::from_be_bytes(take(&mut input)?),
            unchanged_partial: u64::from_be_bytes(take(&mut input)?),
            last: if input.is_empty() {
                None
            } else {
                Some(read_receipt(&mut input, dimension)?)
            },
        };
        if !input.is_empty() || !progress.valid() {
            return None;
        }
        if progress
            .last
            .as_ref()
            .is_some_and(|r| r.id == ticket.id && !ticket.matches(r))
        {
            return None;
        }
        Some(Self {
            world,
            ticket,
            progress,
        })
    }
}

fn take<const N: usize>(input: &mut &[u8]) -> Option<[u8; N]> {
    let (head, rest) = input.split_first_chunk::<N>()?;
    *input = rest;
    Some(*head)
}

fn put_ticket(bytes: &mut Vec<u8>, ticket: Ticket) {
    bytes.extend_from_slice(&ticket.id);
    bytes.extend_from_slice(&ticket.token);
    bytes.extend_from_slice(&ticket.region.x().to_be_bytes());
    bytes.extend_from_slice(&ticket.region.z().to_be_bytes());
}

fn read_ticket(input: &mut &[u8]) -> Option<Ticket> {
    Some(Ticket {
        id: take(input)?,
        token: take(input)?,
        region: RegionPos::new(
            i32::from_be_bytes(take(input)?),
            i32::from_be_bytes(take(input)?),
        )?,
    })
}

fn read_receipt(input: &mut &[u8], dimension: Dimension) -> Option<journal::Receipt> {
    let ticket = read_ticket(input)?;
    let summary = journal::Summary {
        regions: u32::from_be_bytes(take(input)?),
        sidecars: u32::from_be_bytes(take(input)?),
        chunks: u32::from_be_bytes(take(input)?),
        records: u32::from_be_bytes(take(input)?),
        removed_chunks: 0,
        deletions: 0,
        before_bytes: u64::from_be_bytes(take(input)?),
        after_bytes: u64::from_be_bytes(take(input)?),
    };
    let mut masks = Box::<append::Masks>::default();
    for rows in [
        &mut masks.inserted,
        &mut masks.promoted,
        &mut masks.skipped_full,
        &mut masks.unchanged_partial,
    ] {
        for row in rows {
            *row = u32::from_be_bytes(take(input)?);
        }
    }
    if !masks.valid() {
        return None;
    }
    Some(journal::Receipt {
        id: ticket.id,
        token: ticket.token,
        dimension,
        region: ticket.region,
        operation: journal::Operation::Append,
        removed: Box::new([0; 32]),
        appended: Some(masks),
        summary,
    })
}
