# ClaimLedger

**On-chain attestation registry for airdrop claim verification, built on Stellar (Soroban).**

Airdrop hunters keep losing money to claims advertised as "free" that actually
charge a claim fee — sometimes many times their remaining balance — and to
rewards that cannot be sold because the pool is thin, dust-only, or does not
exist at all. That information usually lives in scattered chats and dies there.

ClaimLedger turns it into a shared, verifiable record:

- A hunter who verified a claim on-chain records an entry: project, chain,
  the **actual verified claim fee** (amount + asset; zero means genuinely
  gas-only), **pool status** (`Sellable` / `Thin` / `Dust` / `NoPool`), and a
  hash of the evidence (e.g. SHA-256 of the claim transaction).
- Other hunters **attest** to entries that match reality or **dispute** entries
  that don't. One vote per address per entry, and reporters cannot vote on
  their own entries.
- Every entry carries an on-chain **trust score**: `attestations − disputes`,
  so readers (and agents) can tell a battle-tested record from a lone claim.
- Votes also roll up into a **reporter reputation** across all of a hunter's
  entries (entries reported, attestations/disputes received), so a reporter
  whose records keep checking out is distinguishable from a fresh address.
  Reporters cannot vote on their own entries, so reputation cannot be
  self-inflated.

## Who is it for?

- **Airdrop/bounty hunters** deciding whether a "free" claim is worth their gas.
- **Agents** that need a machine-readable, attested source of claim costs and
  sellability before spending a user's balance.

## Contract

Soroban (Rust, `soroban-sdk` 30.0.0) in
[`contracts/claim-ledger`](contracts/claim-ledger/src/lib.rs):

| Function | What it does |
| --- | --- |
| `record_claim(reporter, project, chain, fee_amount, fee_asset, pool_status, evidence_hash)` | Record a verified claim; returns the entry id. Reporter must authorize. |
| `attest(voter, entry_id)` / `dispute(voter, entry_id)` | Vote once per address per entry; returns the updated trust score. |
| `get_entry(entry_id)` | Fetch one entry. |
| `get_entries(start_id, limit)` | Page through entries (limit capped at 50). |
| `trust_score(entry_id)` | Attestations minus disputes. |
| `get_vote(entry_id, voter)` | How an address voted, if it did. |
| `get_reporter_stats(reporter)` | Entries reported + attestations/disputes received (zeros if never reported). |
| `reporter_reputation(reporter)` | Attestations received − disputes received across all their entries. |
| `entry_count()` | Total entries recorded. |

Events `Recorded`, `Attested`, and `Disputed` are emitted for indexers/frontends.

## How to run

One command, from the repository root:

```bash
python3 -m http.server 8000 --directory frontend
```

Then open <http://localhost:8000>. That's the whole setup — no environment
variables, no secrets, no wallet, no funds, and nothing to install (Python 3
ships with the static server; any other static file server works just as well).

The page reads the live testnet contract in your browser. It simulates an
unsigned `entry_count()` call and then pages through `get_entries(start, 50)`
on the public Soroban RPC, so what you see is what the chain returns at that
ledger, including a trust score of 0 for every entry nobody has voted on. You
do need an internet connection, for the pinned Stellar SDK on jsDelivr and for
the RPC itself. If either one can't be reached the page says so plainly and
shows no entries; it offers a clearly labeled offline snapshot from 18 Dec
2026 only if you ask for it, and it never passes that snapshot off as live.

Search, pool-status filtering, and trust-score/fee sorting all run on the
entries the contract returned. Case notes for the six seeded entries are
off-chain context and are labeled that way on the card.

## Try voting

You don't need a wallet or an extension for this, and you don't need any funds.
Every card has **Attest** and **Dispute** buttons. Attest means the recorded fee
and pool status match what you'd find on-chain; dispute means they don't.

Nothing happens until you click one. On that first click the page creates a
throwaway Stellar testnet account inside your browser, funds it from Friendbot,
and signs the contract call with it. Testnet XLM isn't worth anything, the key
never leaves your browser, and the page will never ask you for a key or a seed of
your own. The key sits in local storage so the page still knows how you voted
when you come back, and there's a button to throw the account away.

The page says what it's doing at each step, because each step can fail for a
different reason:

1. Create the account, ask Friendbot for testnet XLM, and wait until the RPC can
   actually see the funded account.
2. Read `get_vote()` for every entry, so a card you've already voted on says so
   instead of letting you find out through a failed transaction.
3. **Simulate** the call. This is where a contract rejection surfaces, before
   anything is signed, so a vote the contract won't accept costs nothing and
   never reaches the chain. The page translates the contract's error code into a
   sentence and shows the RPC's own text underneath it.
4. Sign in the browser, submit, and wait for the ledger to confirm.
5. Read the entry back with `get_entry()`. The score you see next is what the
   chain returned, not a number the page incremented and not the simulation's
   prediction.

Testnet is locked in the code: the RPC, the Friendbot URL, and the network
passphrase are constants, so there's no mainnet path. Voting buttons only appear
when the page is showing live data — you'll never be offered a vote against the
offline snapshot.

The honest limit is worth stating, since a demo that hides it isn't worth much. A
throwaway account proves the flow works end to end; it doesn't prove a vote came
from a distinct hunter, because anyone can make another testnet account. The
contract's rules still bind every address — one vote per entry, no voting on your
own entries — but real Sybil resistance would need something like a deposit,
which is designed here and not implemented. Treat demo votes as a demonstration.

### The two test votes

Entries #1 (COINAGE) and #6 (AGC) each carry a trust score of 1, and those
votes deserve an explanation rather than a shrug. Both are test votes cast from
throwaway demo accounts, not by independent hunters. The first proved this
page's own write flow against testnet on 18 Dec 2026 (`GCTMHV2Q…YG7A`):
[`1239064a…404b47`](https://stellar.expert/explorer/testnet/tx/1239064a090295b9f6bc0b284f1c0b56621974cea9fcb73b8a5c910e5f404b47),
confirmed in ledger 6310873. COINAGE was the entry worth attesting to, since its
0.0044964 BNB claim fee was read directly from the contract and its pool really
did drain after the unlock. The second, on 19 Dec 2026, was cast by clicking
Attest on entry #6 (AGC) on the live GitHub Pages site itself
(`GCPRWNA6…7UIQ`):
[`4ab69fad…cdc52`](https://stellar.expert/explorer/testnet/tx/4ab69fadd4bece82f0c45217650b164cd4ff7868af288d0427f256f633fcdc52),
confirmed in ledger 6328667. That one exists because the local test couldn't
prove the visitor's own network path — Friendbot and the RPC answering a real
browser from the Pages origin — and now that path is proven. There are exactly
two such votes. Manufacturing a crowd of them to make the scores look lively
would be the sort of thing this registry exists to catch, so the other four
entries still read 0.

## Run the tests

Requires Rust (stable) — no network, wallet, or funds needed:

```bash
cargo test
```

## Build the contract Wasm

Requires the Stellar CLI (v30+) and the `wasm32v1-none` target:

```bash
rustup target add wasm32v1-none
stellar contract build
# → target/wasm32v1-none/release/claim_ledger.wasm
```

## Status

**Live on Stellar testnet since 18 Dec 2026.**

- Contract ID: `CDZBYFDNJGOAJXFNI5VQX2BEIVR3GSBFQVWW66MYCERV6MX6U5A75453`
  ([Stellar Lab](https://lab.stellar.org/r/testnet/contract/CDZBYFDNJGOAJXFNI5VQX2BEIVR3GSBFQVWW66MYCERV6MX6U5A75453))
- Deploy transaction: [`309143cb…bc938`](https://stellar.expert/explorer/testnet/tx/309143cb612d7f68bf508fda49f0f58c8b1172a91255fb32ff8b8c5ebe4bc938)
  (Wasm upload: [`54cbb25b…99b62`](https://stellar.expert/explorer/testnet/tx/54cbb25b06b1e33f3995d34b0df6dc452e9215ddf7fe0aca73097ae6a7499b62))
- Seeded with six real December 2026 cases and verified by on-chain read-back:
  `entry_count() = 6`, entry 1 is COINAGE with fee 0.0044964 BNB and pool status
  `Dust`. The seed transactions, in order:

  | # | Project | Pool status | Transaction |
  | --- | --- | --- | --- |
  | 1 | COINAGE (OG Coinage) | `Dust` | [`bbfbaf36…4071d5`](https://stellar.expert/explorer/testnet/tx/bbfbaf364a39b14bfe481ddeca6a93aba9cd1e8a6643fd84520a9586274071d5) |
  | 2 | TRIFORGE | `NoPool` | [`c1816f51…0a3e07`](https://stellar.expert/explorer/testnet/tx/c1816f51dab9f9703bcf51cc627e8d417d68d4f4081b61311cff00d52d0a3e07) |
  | 3 | BALAJIS | `Thin` | [`60ec1cac…8fe281`](https://stellar.expert/explorer/testnet/tx/60ec1cace25823548f9e0ccee1320cb3d4fb930eab29cd162957b0ddb88fe281) |
  | 4 | PARUS | `Dust` | [`64495c1d…75ebda`](https://stellar.expert/explorer/testnet/tx/64495c1d1c56dfb36453a02f88bc8264404308b233b1899a2f26f28b9175ebda) |
  | 5 | NOEL (Christmas NFT) | `NoPool` | [`5afefbb7…61d1c`](https://stellar.expert/explorer/testnet/tx/5afefbb7f0ff50b3304e4b75507948df9ce3fcc54d5aecbeb577052156a61d1c) |
  | 6 | AGC | `Sellable` | [`38ecf7dc…b7aad`](https://stellar.expert/explorer/testnet/tx/38ecf7dc7e498f87b5fd86d8affb9110c92bd74305b6cae61863fcb20d9b7aad) |

  Four of them still read 0 (0 attest, 0 dispute), while entries #1 and #6 each
  read 1 because of the two test votes described above. Those are the chain's answers, not
  placeholders: the contract enforces the voting rules and the page only displays
  what it returns.

Contract + unit tests (8/8) + Wasm build are done. `scripts/deploy-testnet.sh`
reproduces the deployment (testnet-only, refuses to run without
`CONFIRM_DEPLOY=1`, resumes seeding when `CONTRACT_ID` is set, never re-seeds a
non-empty contract). The static frontend (`frontend/index.html`) reads that
contract live through the public testnet RPC, and it can attest and dispute from
a throwaway testnet account it creates in the visitor's browser.

**What isn't built yet.** Recording a new claim from the UI — `record_claim`
works through the Stellar CLI, but the page doesn't offer a form for it, and it
doesn't connect a wallet extension like Freighter. The throwaway account covers
the demo without asking anyone to install anything, and a real hunter identity is
a bigger design question than a button. The seeded entries' `evidence_hash` values are
SHA-256 hashes of the case notes in the deploy script, placeholders until
claim-transaction evidence is attached. An anti-spam deposit was designed but
not implemented.

## Hosting

The app is a single static file with no build step, so GitHub Pages can serve
this repository as it is: **Settings → Pages → Deploy from a branch → `main` /
`/ (root)`**. The `index.html` at the root forwards visitors to `frontend/`,
and the page then reads the contract from the public testnet RPC in the
visitor's own browser. Nothing needs a server, a key, or a wallet.

## License

MIT
