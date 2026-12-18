use super::*;
use soroban_sdk::{testutils::Address as _, BytesN, Env, String};

fn setup() -> (Env, ClaimLedgerClient<'static>, Address) {
    let env = Env::default();
    env.mock_all_auths();
    let contract_id = env.register(ClaimLedger, ());
    let client = ClaimLedgerClient::new(&env, &contract_id);
    let reporter = Address::generate(&env);
    (env, client, reporter)
}

fn record_sample(env: &Env, client: &ClaimLedgerClient, reporter: &Address) -> u64 {
    // Mirrors a real pattern: a claim advertised as free that actually
    // charged 0.0022 BNB, with no sellable pool behind it.
    client.record_claim(
        reporter,
        &String::from_str(env, "EXAMPLEDROP"),
        &String::from_str(env, "BSC"),
        &2_200_000_000_000_000i128, // 0.0022 BNB in wei
        &String::from_str(env, "BNB"),
        &PoolStatus::NoPool,
        &BytesN::from_array(env, &[7u8; 32]),
    )
}

#[test]
fn record_and_get_entry() {
    let (env, client, reporter) = setup();
    assert_eq!(client.entry_count(), 0);

    let id = record_sample(&env, &client, &reporter);
    assert_eq!(id, 1);
    assert_eq!(client.entry_count(), 1);

    let entry = client.get_entry(&id);
    assert_eq!(entry.reporter, reporter);
    assert_eq!(entry.project, String::from_str(&env, "EXAMPLEDROP"));
    assert_eq!(entry.chain, String::from_str(&env, "BSC"));
    assert_eq!(entry.fee_amount, 2_200_000_000_000_000i128);
    assert_eq!(entry.fee_asset, String::from_str(&env, "BNB"));
    assert_eq!(entry.pool_status, PoolStatus::NoPool);
    assert_eq!(entry.evidence_hash, BytesN::from_array(&env, &[7u8; 32]));
    assert_eq!(entry.attest_count, 0);
    assert_eq!(entry.dispute_count, 0);
    assert_eq!(client.trust_score(&id), 0);

    // Ids keep incrementing.
    let id2 = record_sample(&env, &client, &reporter);
    assert_eq!(id2, 2);
    assert_eq!(client.get_entries(&1, &50).len(), 2);
    assert_eq!(client.get_entries(&2, &50).len(), 1);
}

#[test]
fn attest_and_dispute_update_score() {
    let (env, client, reporter) = setup();
    let id = record_sample(&env, &client, &reporter);

    let alice = Address::generate(&env);
    let bob = Address::generate(&env);
    let carol = Address::generate(&env);

    assert_eq!(client.attest(&alice, &id), 1);
    assert_eq!(client.attest(&bob, &id), 2);
    assert_eq!(client.dispute(&carol, &id), 1);

    let entry = client.get_entry(&id);
    assert_eq!(entry.attest_count, 2);
    assert_eq!(entry.dispute_count, 1);
    assert_eq!(client.trust_score(&id), 1);

    assert_eq!(client.get_vote(&id, &alice), Some(VoteKind::Attest));
    assert_eq!(client.get_vote(&id, &carol), Some(VoteKind::Dispute));
    assert_eq!(client.get_vote(&id, &reporter), None);
}

#[test]
fn double_vote_is_rejected() {
    let (env, client, reporter) = setup();
    let id = record_sample(&env, &client, &reporter);
    let alice = Address::generate(&env);

    client.attest(&alice, &id);

    // Second attest from the same address fails...
    let res = client.try_attest(&alice, &id);
    assert_eq!(res, Err(Ok(Error::AlreadyVoted)));

    // ...and so does switching sides to dispute.
    let res = client.try_dispute(&alice, &id);
    assert_eq!(res, Err(Ok(Error::AlreadyVoted)));

    // Score is untouched by the rejected votes.
    assert_eq!(client.trust_score(&id), 1);
}

#[test]
fn reporter_cannot_vote_on_own_entry() {
    let (env, client, reporter) = setup();
    let id = record_sample(&env, &client, &reporter);

    let res = client.try_attest(&reporter, &id);
    assert_eq!(res, Err(Ok(Error::ReporterCannotVote)));
    let res = client.try_dispute(&reporter, &id);
    assert_eq!(res, Err(Ok(Error::ReporterCannotVote)));
    assert_eq!(client.trust_score(&id), 0);
}

#[test]
fn missing_entry_and_bad_input_are_rejected() {
    let (env, client, reporter) = setup();

    assert_eq!(client.try_get_entry(&99), Err(Ok(Error::EntryNotFound)));
    let alice = Address::generate(&env);
    assert_eq!(
        client.try_attest(&alice, &99),
        Err(Ok(Error::EntryNotFound))
    );

    // Empty project name.
    let res = client.try_record_claim(
        &reporter,
        &String::from_str(&env, ""),
        &String::from_str(&env, "BSC"),
        &0i128,
        &String::from_str(&env, "BNB"),
        &PoolStatus::Sellable,
        &BytesN::from_array(&env, &[1u8; 32]),
    );
    assert_eq!(res, Err(Ok(Error::EmptyField)));

    // Negative fee makes no sense.
    let res = client.try_record_claim(
        &reporter,
        &String::from_str(&env, "EXAMPLEDROP"),
        &String::from_str(&env, "BSC"),
        &-1i128,
        &String::from_str(&env, "BNB"),
        &PoolStatus::Sellable,
        &BytesN::from_array(&env, &[1u8; 32]),
    );
    assert_eq!(res, Err(Ok(Error::NegativeFee)));

    assert_eq!(client.entry_count(), 0);
}

#[test]
fn votes_are_scoped_per_entry() {
    let (env, client, reporter) = setup();
    let id1 = record_sample(&env, &client, &reporter);
    let id2 = record_sample(&env, &client, &reporter);
    let alice = Address::generate(&env);

    // The same hunter may attest one entry and dispute another.
    assert_eq!(client.attest(&alice, &id1), 1);
    assert_eq!(client.dispute(&alice, &id2), -1);
    assert_eq!(client.trust_score(&id1), 1);
    assert_eq!(client.trust_score(&id2), -1);
}

#[test]
fn reporter_reputation_aggregates_across_entries() {
    let (env, client, reporter) = setup();
    let id1 = record_sample(&env, &client, &reporter);
    let id2 = record_sample(&env, &client, &reporter);

    let alice = Address::generate(&env);
    let bob = Address::generate(&env);
    let carol = Address::generate(&env);

    client.attest(&alice, &id1);
    client.attest(&bob, &id1);
    client.dispute(&carol, &id2);
    client.attest(&alice, &id2);

    let stats = client.get_reporter_stats(&reporter);
    assert_eq!(stats.entries_reported, 2);
    assert_eq!(stats.attestations_received, 3);
    assert_eq!(stats.disputes_received, 1);
    assert_eq!(client.reporter_reputation(&reporter), 2);

    // A rejected self-vote must not move the reporter's reputation.
    assert_eq!(
        client.try_attest(&reporter, &id1),
        Err(Ok(Error::ReporterCannotVote))
    );
    assert_eq!(client.reporter_reputation(&reporter), 2);
}

#[test]
fn unknown_reporter_has_zero_stats() {
    let (env, client, _reporter) = setup();
    let stranger = Address::generate(&env);

    let stats = client.get_reporter_stats(&stranger);
    assert_eq!(stats.entries_reported, 0);
    assert_eq!(stats.attestations_received, 0);
    assert_eq!(stats.disputes_received, 0);
    assert_eq!(client.reporter_reputation(&stranger), 0);
}
