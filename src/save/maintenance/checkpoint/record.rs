//! Fixed-size progress records and self-checking transaction history.
use super::{Dimension, Error, Plan, Progress, Session, disk, journal};
use sha2::{Digest, Sha256};

pub(super) const MAGIC: &[u8; 8] = b"CGMAINT1";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Checkpoint {
    pub progress: Progress,
    pub expected: [u8; 32],
    world: [u8; 32],
    dimension: Dimension,
    pub(super) last: Option<[u8; 16]>,
}

impl Checkpoint {
    pub(super) fn new(plan: &Plan) -> Self {
        Self {
            progress: Progress {
                token: plan.token,
                completed: 0,
                total: plan.summary.groups,
                removed_chunks: 0,
                reclaimed_bytes: 0,
            },
            expected: [0; 32],
            world: plan.world,
            dimension: plan.dimension,
            last: None,
        }
    }

    pub(super) fn verify_world(&self, session: &Session) -> Result<(), Error> {
        session.revalidate()?;
        if journal::world_id(session.root(), self.dimension)? != self.world {
            return Err(Error::Approval);
        }
        Ok(())
    }

    pub(super) fn record(
        &mut self,
        session: &mut Session,
        receipt: &journal::Receipt,
    ) -> Result<(), Error> {
        self.verify_world(session)?;
        if receipt.token != self.expected || receipt.dimension != self.dimension {
            return Err(Error::Approval);
        }
        let previous = *self;
        let replay = self.last == Some(receipt.id);
        if !replay {
            if self.progress.completed >= self.progress.total {
                return Err(Error::Approval);
            }
            self.progress.completed += 1;
            self.progress.removed_chunks = self
                .progress
                .removed_chunks
                .checked_add(u64::from(receipt.summary.removed_chunks))
                .ok_or(Error::Approval)?;
            self.progress.reclaimed_bytes = self
                .progress
                .reclaimed_bytes
                .checked_add(receipt.summary.reclaimed_bytes())
                .ok_or(Error::Approval)?;
            self.last = Some(receipt.id);
        }
        disk::history(session, receipt.id, &self.history(receipt))?;
        if !replay {
            disk::publish(session, Some(&previous), self)?;
        }
        #[cfg(test)]
        crate::save::maintenance::tests::before_install(session.root())?;
        receipt.acknowledge(session)?;
        Ok(())
    }

    pub(super) fn encode(&self) -> Vec<u8> {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(MAGIC);
        bytes.push(match self.dimension {
            Dimension::Overworld => 0,
            Dimension::Nether => 1,
            Dimension::End => 2,
        });
        bytes.extend_from_slice(&self.world);
        bytes.extend_from_slice(&self.progress.token);
        bytes.extend_from_slice(&self.expected);
        let progress = self.progress;
        for word in [
            progress.completed,
            progress.total,
            progress.removed_chunks,
            progress.reclaimed_bytes,
        ] {
            bytes.extend_from_slice(&word.to_be_bytes());
        }
        if let Some(last) = self.last {
            bytes.extend_from_slice(&last);
        }
        bytes.extend_from_slice(&Sha256::digest(&bytes));
        bytes
    }

    pub(super) fn decode(bytes: &[u8]) -> Option<Self> {
        let (mut input, digest) = bytes.split_last_chunk::<32>()?;
        if Sha256::digest(input).as_slice() != digest || take::<8>(&mut input)? != *MAGIC {
            return None;
        }
        let dimension = match take(&mut input)? {
            [0] => Dimension::Overworld,
            [1] => Dimension::Nether,
            [2] => Dimension::End,
            _ => return None,
        };
        let world = take(&mut input)?;
        let token = take(&mut input)?;
        let expected = take(&mut input)?;
        let progress = Progress {
            token,
            completed: u64::from_be_bytes(take(&mut input)?),
            total: u64::from_be_bytes(take(&mut input)?),
            removed_chunks: u64::from_be_bytes(take(&mut input)?),
            reclaimed_bytes: u64::from_be_bytes(take(&mut input)?),
        };
        let last = if progress.completed == 0 {
            None
        } else {
            Some(take(&mut input)?)
        };
        if !input.is_empty() || progress.total == 0 || progress.completed > progress.total {
            return None;
        }
        Some(Self {
            progress,
            expected,
            world,
            dimension,
            last,
        })
    }

    pub(super) fn matches_history(&self, bytes: &[u8]) -> bool {
        let Some((payload, digest)) = bytes.split_last_chunk::<32>() else {
            return false;
        };
        let header = self.encode().len();
        if payload.len() != header + 8 + 128 + 24 + 16
            || Sha256::digest(payload).as_slice() != digest
        {
            return false;
        }
        let Some(mut saved) = Self::decode(&payload[..header]) else {
            return false;
        };
        // The next group may have installed its own expected token after
        // successfully recording the previous transaction.
        saved.expected = self.expected;
        saved == *self
    }

    fn history(&self, receipt: &journal::Receipt) -> Vec<u8> {
        let mut bytes = self.encode();
        bytes.extend_from_slice(&receipt.region.x().to_be_bytes());
        bytes.extend_from_slice(&receipt.region.z().to_be_bytes());
        for row in receipt.removed.as_ref() {
            bytes.extend_from_slice(&row.to_be_bytes());
        }
        let stats = receipt.summary;
        for number in [
            stats.regions,
            stats.sidecars,
            stats.chunks,
            stats.records,
            stats.removed_chunks,
            stats.deletions,
        ] {
            bytes.extend_from_slice(&number.to_be_bytes());
        }
        bytes.extend_from_slice(&stats.before_bytes.to_be_bytes());
        bytes.extend_from_slice(&stats.after_bytes.to_be_bytes());
        bytes.extend_from_slice(&Sha256::digest(&bytes));
        bytes
    }
}

fn take<const N: usize>(input: &mut &[u8]) -> Option<[u8; N]> {
    let (head, rest) = input.split_first_chunk::<N>()?;
    *input = rest;
    Some(*head)
}
