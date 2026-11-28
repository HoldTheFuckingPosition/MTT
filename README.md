# Mega Treasury Tussle V1

Mega Treasury Tussle is a SOL jackpot game deployed on **Solana Testnet**. A successful purchase of whole, nontransferable shares puts the buyer on the throne and resets the round deadline. Earlier shares earn a portion of later purchases. A player can lose the full purchase price. This repository contains the on-chain programs, their Anchor interfaces, and a local review suite.

## Programs and custody

| Program | Testnet Program ID | Finalized installation |
| --- | --- | --- |
| Game and custody | `3RBaUfNigZwCWmGd6TAbaXLn3dW9iGKdxNua9swTU2gh` | [Slot 470191360](https://explorer.solana.com/tx/ysAJZxEXdF1Tbqkx5e3gPZAnio3L5jfn8PsKGZzdK6gN58oiyKobP2396HQW2vkXPEgpQ1Zxe6xK8aWNPvPebDz?cluster=testnet) |
| Manual verifier | `HX4oku4EmehVdwRK1kyGT8C9M45We8i4GCwDyZJ8UYEs` | [Slot 470187050](https://explorer.solana.com/tx/4jWgBAzAEZ6zugpGW8hnKPxfTwe8Drdd6pwK6rEYfbEqcmikFFERpKthBKTFq1hkUPfmbYkc3PbF2HFQgMg8Agyi?cluster=testnet) |

**Game and custody.** The core owns the round jackpot, share reward escrow, funding vault, positions and challenge cases. A normal purchase sends 40% to prior shares, 40% to the jackpot, 5% to the interface, 5% to the team, 4.5% each to the PIV1 and PIV Global recipients, and 1% to the funding vault. The opening purchase sends 80% to the jackpot. An absent or ineligible interface directs its 5% to the team. Testnet uses dedicated integration accounts. The core checks the signed maximum spend and the execution-time deadline. Receiving a share reward, jackpot or case award requires a claim to the recorded recipient. [Core source](programs/mtt-core/src) · [Core IDL](idl/mtt_core.json)

**Manual verifier.** During a filed challenge's eight-day review, the adjudicator can publish a rejected, upheld or indeterminate verdict. The verifier binds the verdict to the core, round, expiration attempt, route and review window. The core authenticates that record and applies the payout rules. A missing timely verdict takes the timeout path. An upheld challenge allows the same round to resume after a 24-hour cooldown. The next valid buy starts its timer. The verifier crate supplies the shared case header and verdict layout to both programs through a local Cargo dependency. [Verifier and shared types](programs/mtt-verifier/src/lib.rs) · [Settlement logic](programs/mtt-core/src/dispute.rs) · [Verifier IDL](idl/mtt_verifier.json)

| Authority | Testnet public key | Scope |
| --- | --- | --- |
| Founder | `8xavSWRWPUcbBYLfgWNSaW24QXqC7js8Vqb38sPeVVLh` | Initializes the integration recipients, activates the next verdict route and selects an eligible successor core for future rounds. |
| Manual adjudicator | `Gau2PpXzEh63fxbxZMwp8BE79ci2MByEDRw3BoUw4QWk` | Signs a case-specific verdict during the review window. The core controls the escrow and its recipients. |
| Core upgrade authority | `2iMUp82hapeAyGVjSJmhXKeKY8Haq9ge8xvyaCFQqKSM` | Can replace the core bytecode, including the rules governing custody. |
| Verifier upgrade authority | `BjiUDoKExqm55Cbd64BvEP63HV9hT49HqgncPdFCn3Vj` | Can replace the verdict producer at the same Program ID. Its records can affect the core's settlement decisions. |

## Build, test and verify

The reference build used Linux x86-64, host Rust/Cargo 1.97.1, Anchor CLI 0.32.1, Agave CLI 4.2.0 (bundled `cargo-build-sbf` 4.1.0), platform-tools v1.54 (SBF Rust 1.89.0), and Python 3.12. The build script targets sBPF v3 and uses the workspace lockfile. Install the pinned Agave release and put its `bin` directory on your PATH. With Rustup and Anchor Version Manager installed, the commands below set up the other tools. [Agave release](https://github.com/anza-xyz/agave/releases/tag/v4.2.0) · [Anchor Version Manager](https://www.anchor-lang.com/docs/references/avm) · [Platform tools](https://github.com/anza-xyz/platform-tools/releases/tag/v1.54)

```sh
git clone https://github.com/HoldTheFuckingPosition/MTT.git
cd MTT
rustup toolchain install 1.97.1 --profile minimal
avm install 0.32.1
avm use 0.32.1
cargo build-sbf --version
./scripts/build.sh
python3 -m pip install --target target/review-python -r tests/requirements.txt
export PYTHONPATH="$PWD/target/review-python"
./scripts/test.sh
python3 scripts/verify_testnet.py --elf-dir target/deploy
```

The build emits `target/deploy/mtt_core.so` and `mtt_verifier.so` and regenerates both IDLs. It also builds the route-v2 verifier and a successor core for local compatibility tests. The verifier on Testnet was installed with its default route-1 build. The final command reads the public Testnet RPC. It authenticates the cluster, original loader transactions, canonical ProgramData accounts, retained authorities and active executable bytes. It reports a difference if a subsequent upgrade changes the deployed version. [Verification script](scripts/verify_testnet.py)

## Source and binary provenance

The verifier was installed on **2026-11-28 at 20:20:50 UTC** and the core at **20:36:20 UTC**. Both came from a working directory before its first Git commit. The handoff cited `1ba728d1227c835344ab8a5100b1d7858af05cff`, the private workspace's **20:54:03 UTC** snapshot. Neither installation records a contemporaneous Git revision. The association between source and deployment is established by rebuilding and comparing the bytes.

The published `programs/` directory has exactly the same Git tree as that snapshot. The root Cargo manifests and lockfile, Rust toolchain pin, successor fixture crate and generated IDLs also match. The public revision has separate history, portable build and test scripts, local simulator fixtures, review documentation, and selected public-chain evidence. Operational services, signing material and private site configuration are outside this source export.

```sh
git rev-parse HEAD:programs   # c8f5b08c164db418364a2310646f09ffc07cf59b
git rev-parse HEAD:Cargo.lock # c909ed78161bf806c08ac5b2bfe7df362fd0b74d
sha256sum target/deploy/mtt_core.so target/deploy/mtt_verifier.so
git diff --exit-code -- idl
```

| Deployed default build | ELF bytes | SHA-256 of the clean build and installed ELF |
| --- | ---: | --- |
| Core | 436,016 | `f91d8bbea5384235a9386d988184ab9b06fa62582a8a0010c90e7083bfebddd1` |
| Verifier | 179,688 | `d5da423a626a26e379702d72fc4adf58798e97416d428842498918b424b2252c` |

The verifier's allocation contains 32 trailing zero bytes. The verifier check compares the complete ELF and validates those bytes separately. The core occupies its entire allocation. [Recorded deployment identities](evidence/testnet-deployments.json) · [Finalized byte comparison](evidence/testnet-verification.json)

## Qualification at publication

| Location | Status | Evidence |
| --- | --- | --- |
| Local Rust and LiteSVM | Passed | Eight Rust tests and 18 runtime tests. Coverage includes all 14 price steps, atomic rejection, exact-rational reward checks, funding caps, deadline equality, registered restart recovery, dispute outcomes and timeout, resumption, verifier compatibility and historical claims. [Runtime tests](tests) |
| Finalized Testnet transactions | Passed | Integration contribution and seed, purchase splits, share claims, Phantom buy and claim, and one- and three-player scenarios. Sixteen finalized attempts exercised both sides of 12-second native deadlines under ordinary and shared-account traffic. Three signed attempts in an earlier throttled trial had no finalized receipt. [Public signatures and results](evidence/testnet-gameplay.json) |
| Real-time Testnet qualification | Pending as of 2026-11-28 | Uncontested jackpot payout, a verifier upgrade with a case open, two eight-day case reviews, and adjudicated round resumption. The status here is a publication snapshot. |

The local simulator runs the actual compiled programs. For the two fixed founder and adjudicator identities it models the signer flags inside LiteSVM and checks all other required signatures. Ordinary player transactions use newly generated in-memory keypairs and full signature verification. These local authority calls establish program behavior under a controlled clock. Testnet transaction signatures are listed separately. [Local harness](tests/runtime.py)
