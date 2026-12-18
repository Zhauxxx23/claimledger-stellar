#!/usr/bin/env bash
# ClaimLedger — Stellar TESTNET deploy + seed. No mainnet, no real funds.
# Refuses to run without explicit confirmation:
#   CONFIRM_DEPLOY=1 ./scripts/deploy-testnet.sh
set -euo pipefail
cd "$(dirname "$0")/.."

if [ "${CONFIRM_DEPLOY:-}" != "1" ]; then
  echo "Refusing: set CONFIRM_DEPLOY=1 to deploy to Stellar testnet." >&2
  echo "Dry check only: verifying local build artifacts..."
  test -f target/wasm32v1-none/release/claim_ledger.wasm
  sha256sum target/wasm32v1-none/release/claim_ledger.wasm
  echo "Wasm present. Nothing was deployed, no keys created, no transaction sent."
  exit 0
fi

export PATH="$HOME/.cargo/bin:$HOME/.local/bin:$PATH"  # cargo needed by `stellar contract build`
STELLAR="${STELLAR:-$HOME/.local/bin/stellar}"
IDENTITY="${IDENTITY:-claimledger-deployer}"
NETWORK="testnet"   # hardcoded: this script can never touch mainnet

# 1) Testnet identity (Friendbot-funded). Reuse if it already exists.
if ! "$STELLAR" keys address "$IDENTITY" >/dev/null 2>&1; then
  # stellar CLI v30 dropped --global; identities are global (~/.config/stellar) by default
  "$STELLAR" keys generate "$IDENTITY" --network "$NETWORK" --fund
fi
REPORTER="$("$STELLAR" keys address "$IDENTITY")"
echo "Deployer/reporter (testnet): $REPORTER"

# 2) Build + deploy (set CONTRACT_ID=... to resume seeding an existing deploy)
if [ -z "${CONTRACT_ID:-}" ]; then
  "$STELLAR" contract build
  CONTRACT_ID="$("$STELLAR" contract deploy \
    --wasm target/wasm32v1-none/release/claim_ledger.wasm \
    --source-account "$IDENTITY" --network "$NETWORK" --alias claim-ledger)"
fi
echo "CONTRACT_ID=$CONTRACT_ID"
EXISTING="$("$STELLAR" contract invoke --contract-id "$CONTRACT_ID" \
  --source-account "$IDENTITY" --network "$NETWORK" --send=no -- entry_count 2>/dev/null | tr -d '" \n')"
echo "Existing entries: ${EXISTING:-0}"
if [ "${EXISTING:-0}" != "0" ]; then echo "Already seeded; skipping seed to avoid duplicates."; exit 0; fi

# 3) Seed the six verified Dec 2026 cases shown in the frontend demo.
#    fee_amount is in wei (smallest unit of BNB); 0 = genuinely gas-only.
#    evidence_hash = SHA-256 of the case note (placeholder until tx-hash evidence is attached).
seed() { # project fee_wei pool_status note
  # CLI v30: String args are JSON (need quotes), PoolStatus enum is numeric
  local hash status; hash="$(printf '%s' "$4" | sha256sum | cut -d' ' -f1)"
  case "$3" in Sellable) status=0;; Thin) status=1;; Dust) status=2;; NoPool) status=3;; *) echo "bad status $3" >&2; exit 1;; esac
  "$STELLAR" contract invoke --contract-id "$CONTRACT_ID" \
    --source-account "$IDENTITY" --network "$NETWORK" -- \
    record_claim --reporter "$REPORTER" --project "\"$1\"" --chain '"BSC"' \
    --fee_amount "$2" --fee_asset '"BNB"' --pool_status "$status" --evidence_hash "$hash"
}
seed "COINAGE (OG Coinage)" 4496400000000000 Dust     "Mint free, claim fee 0.0044964 BNB; pool drained to ~0.0084 WBNB after 16 Dec unlock, claim grosses ~0.0000125 BNB."
seed "TRIFORGE"             2200000000000000 NoPool   "Advertised free; claim txs show fixed ~0.0022 BNB fee."
seed "BALAJIS"              2300000000000000 Thin     "Only OG NFT mint free; token claim ~0.0023 BNB, pool extremely thin."
seed "PARUS"                0                Dust     "Gas-only mint; pool drained, claim grosses less than gas."
seed "NOEL (Christmas NFT)" 0                NoPool   "First mint gas-only (sim value 0); pure collectible, no pool."
seed "AGC"                  0                Sellable "Swappable in 52-token scan, still only dust value."

# 4) Verify on-chain read-back
"$STELLAR" contract invoke --contract-id "$CONTRACT_ID" \
  --source-account "$IDENTITY" --network "$NETWORK" --send=no -- entry_count
echo "Done. Record CONTRACT_ID above in README.md and set it in frontend/index.html."
