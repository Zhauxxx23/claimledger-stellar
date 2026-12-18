//! ClaimLedger — on-chain attestation registry for airdrop claim verification.
//!
//! Airdrop hunters repeatedly burn money on claims advertised as "free" that
//! actually charge a claim fee, or on rewards that cannot be sold because the
//! pool is thin, dust-only, or does not exist. ClaimLedger lets a hunter record
//! what they verified on-chain — project, chain, the *actual* claim fee, pool
//! status, and a hash of the evidence (e.g. the claim transaction) — and lets
//! other hunters attest to or dispute that record. Each entry carries a simple
//! trust score: `attest_count - dispute_count`. Votes also roll up into a
//! per-reporter reputation (entries reported, attestations/disputes received),
//! so a hunter whose records keep checking out is distinguishable on-chain
//! from a fresh address posting its first claim.
//!
//! Rules enforced on-chain:
//! - The reporter must authorize `record_claim`; voters must authorize votes.
//! - One vote per address per entry (attest *or* dispute, never both, never twice).
//! - The reporter cannot vote on their own entry (no self-inflated scores).

#![no_std]

use soroban_sdk::{
    contract, contracterror, contractevent, contractimpl, contracttype, Address, BytesN, Env,
    String, Vec,
};

/// Whether the reward token can actually be sold, as verified by the reporter.
#[contracttype]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum PoolStatus {
    /// Live pool with real liquidity; reward can be swapped out.
    Sellable = 0,
    /// Pool exists but is too thin to exit at a sane price.
    Thin = 1,
    /// Pool exists but the reward is worth dust.
    Dust = 2,
    /// No pool / not trading yet.
    NoPool = 3,
}

/// The kind of vote an address cast on an entry.
#[contracttype]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum VoteKind {
    Attest = 0,
    Dispute = 1,
}

/// One verified claim record.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClaimEntry {
    pub id: u64,
    pub reporter: Address,
    pub project: String,
    pub chain: String,
    /// Verified claim fee in the smallest unit of `fee_asset`
    /// (e.g. wei for BNB/ETH). Zero means genuinely gas-only/free.
    pub fee_amount: i128,
    pub fee_asset: String,
    pub pool_status: PoolStatus,
    /// Hash of the evidence, e.g. SHA-256 of the claim tx hash / calldata.
    pub evidence_hash: BytesN<32>,
    pub attest_count: u32,
    pub dispute_count: u32,
    pub created_ledger: u32,
}

/// Aggregated track record of one reporter across all their entries.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReporterStats {
    pub entries_reported: u32,
    pub attestations_received: u32,
    pub disputes_received: u32,
}

impl ReporterStats {
    fn zero() -> Self {
        ReporterStats {
            entries_reported: 0,
            attestations_received: 0,
            disputes_received: 0,
        }
    }

    /// Reputation score: attestations received minus disputes received.
    pub fn reputation(&self) -> i32 {
        self.attestations_received as i32 - self.disputes_received as i32
    }
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
enum DataKey {
    NextId,
    Entry(u64),
    Vote(u64, Address),
    Reporter(Address),
}

#[contracterror]
#[derive(Clone, Copy, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum Error {
    EntryNotFound = 1,
    AlreadyVoted = 2,
    ReporterCannotVote = 3,
    EmptyField = 4,
    NegativeFee = 5,
}

/// Entries/votes live in persistent storage; extend TTL on write so records
/// survive roughly 30 days of ledgers without being archived.
const TTL_THRESHOLD: u32 = 100_000;
const TTL_EXTEND_TO: u32 = 518_400; // ~30 days at 5s/ledger

/// Emitted when a new claim entry is recorded.
#[contractevent]
pub struct Recorded {
    #[topic]
    pub reporter: Address,
    pub entry_id: u64,
}

/// Emitted when a hunter attests to an entry.
#[contractevent]
pub struct Attested {
    #[topic]
    pub voter: Address,
    pub entry_id: u64,
}

/// Emitted when a hunter disputes an entry.
#[contractevent]
pub struct Disputed {
    #[topic]
    pub voter: Address,
    pub entry_id: u64,
}

#[contract]
pub struct ClaimLedger;

#[contractimpl]
impl ClaimLedger {
    /// Record a verified claim. Returns the new entry id (starting at 1).
    #[allow(clippy::too_many_arguments)]
    pub fn record_claim(
        env: Env,
        reporter: Address,
        project: String,
        chain: String,
        fee_amount: i128,
        fee_asset: String,
        pool_status: PoolStatus,
        evidence_hash: BytesN<32>,
    ) -> Result<u64, Error> {
        reporter.require_auth();

        if project.is_empty() || chain.is_empty() || fee_asset.is_empty() {
            return Err(Error::EmptyField);
        }
        if fee_amount < 0 {
            return Err(Error::NegativeFee);
        }

        let id: u64 = env.storage().instance().get(&DataKey::NextId).unwrap_or(1);
        env.storage().instance().set(&DataKey::NextId, &(id + 1));

        let entry = ClaimEntry {
            id,
            reporter: reporter.clone(),
            project,
            chain,
            fee_amount,
            fee_asset,
            pool_status,
            evidence_hash,
            attest_count: 0,
            dispute_count: 0,
            created_ledger: env.ledger().sequence(),
        };
        let key = DataKey::Entry(id);
        env.storage().persistent().set(&key, &entry);
        env.storage()
            .persistent()
            .extend_ttl(&key, TTL_THRESHOLD, TTL_EXTEND_TO);

        let mut stats = Self::stats_of(&env, &reporter);
        stats.entries_reported += 1;
        Self::save_stats(&env, &reporter, &stats);

        Recorded {
            reporter,
            entry_id: id,
        }
        .publish(&env);
        Ok(id)
    }

    /// Attest that an entry matches reality. Returns the updated trust score.
    pub fn attest(env: Env, voter: Address, entry_id: u64) -> Result<i32, Error> {
        Self::vote(&env, voter, entry_id, VoteKind::Attest)
    }

    /// Dispute an entry (fee/status wrong). Returns the updated trust score.
    pub fn dispute(env: Env, voter: Address, entry_id: u64) -> Result<i32, Error> {
        Self::vote(&env, voter, entry_id, VoteKind::Dispute)
    }

    fn vote(env: &Env, voter: Address, entry_id: u64, kind: VoteKind) -> Result<i32, Error> {
        voter.require_auth();

        let key = DataKey::Entry(entry_id);
        let mut entry: ClaimEntry = env
            .storage()
            .persistent()
            .get(&key)
            .ok_or(Error::EntryNotFound)?;

        if entry.reporter == voter {
            return Err(Error::ReporterCannotVote);
        }

        let vote_key = DataKey::Vote(entry_id, voter.clone());
        if env.storage().persistent().has(&vote_key) {
            return Err(Error::AlreadyVoted);
        }
        env.storage().persistent().set(&vote_key, &kind);
        env.storage()
            .persistent()
            .extend_ttl(&vote_key, TTL_THRESHOLD, TTL_EXTEND_TO);

        match kind {
            VoteKind::Attest => entry.attest_count += 1,
            VoteKind::Dispute => entry.dispute_count += 1,
        }
        // Roll the vote into the reporter's track record. The reporter
        // cannot vote on their own entry, so this can never be self-inflated.
        let mut stats = Self::stats_of(env, &entry.reporter);
        match kind {
            VoteKind::Attest => stats.attestations_received += 1,
            VoteKind::Dispute => stats.disputes_received += 1,
        }
        Self::save_stats(env, &entry.reporter, &stats);

        env.storage().persistent().set(&key, &entry);
        env.storage()
            .persistent()
            .extend_ttl(&key, TTL_THRESHOLD, TTL_EXTEND_TO);

        match kind {
            VoteKind::Attest => Attested { voter, entry_id }.publish(env),
            VoteKind::Dispute => Disputed { voter, entry_id }.publish(env),
        }

        Ok(Self::score_of(&entry))
    }

    /// Fetch one entry by id.
    pub fn get_entry(env: Env, entry_id: u64) -> Result<ClaimEntry, Error> {
        env.storage()
            .persistent()
            .get(&DataKey::Entry(entry_id))
            .ok_or(Error::EntryNotFound)
    }

    /// Trust score of an entry: attestations minus disputes.
    pub fn trust_score(env: Env, entry_id: u64) -> Result<i32, Error> {
        let entry = Self::get_entry(env, entry_id)?;
        Ok(Self::score_of(&entry))
    }

    fn score_of(entry: &ClaimEntry) -> i32 {
        entry.attest_count as i32 - entry.dispute_count as i32
    }

    fn stats_of(env: &Env, reporter: &Address) -> ReporterStats {
        env.storage()
            .persistent()
            .get(&DataKey::Reporter(reporter.clone()))
            .unwrap_or_else(ReporterStats::zero)
    }

    fn save_stats(env: &Env, reporter: &Address, stats: &ReporterStats) {
        let key = DataKey::Reporter(reporter.clone());
        env.storage().persistent().set(&key, stats);
        env.storage()
            .persistent()
            .extend_ttl(&key, TTL_THRESHOLD, TTL_EXTEND_TO);
    }

    /// Track record of a reporter across all their entries. An address that
    /// never reported anything returns all zeros.
    pub fn get_reporter_stats(env: Env, reporter: Address) -> ReporterStats {
        Self::stats_of(&env, &reporter)
    }

    /// Reputation of a reporter: attestations received minus disputes
    /// received across every entry they reported.
    pub fn reporter_reputation(env: Env, reporter: Address) -> i32 {
        Self::stats_of(&env, &reporter).reputation()
    }

    /// How a given address voted on an entry, if it voted at all.
    pub fn get_vote(env: Env, entry_id: u64, voter: Address) -> Option<VoteKind> {
        env.storage()
            .persistent()
            .get(&DataKey::Vote(entry_id, voter))
    }

    /// Total number of entries recorded so far.
    pub fn entry_count(env: Env) -> u64 {
        let next: u64 = env.storage().instance().get(&DataKey::NextId).unwrap_or(1);
        next - 1
    }

    /// Page through entries (ids are 1-based). `limit` is capped at 50.
    pub fn get_entries(env: Env, start_id: u64, limit: u32) -> Vec<ClaimEntry> {
        let mut out = Vec::new(&env);
        let count = Self::entry_count(env.clone());
        let limit = limit.min(50) as u64;
        let mut id = if start_id == 0 { 1 } else { start_id };
        while id <= count && (out.len() as u64) < limit {
            if let Some(entry) = env
                .storage()
                .persistent()
                .get::<DataKey, ClaimEntry>(&DataKey::Entry(id))
            {
                out.push_back(entry);
            }
            id += 1;
        }
        out
    }
}

#[cfg(test)]
mod test;
