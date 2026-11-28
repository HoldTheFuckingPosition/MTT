use anchor_lang::prelude::*;
pub mod control;
pub mod dispute;
pub mod economy;
pub mod math;
pub mod registry;
pub mod state;

pub use control::*;
pub use dispute::*;
pub use economy::*;
pub use registry::*;
pub use state::*;

declare_id!("3RBaUfNigZwCWmGd6TAbaXLn3dW9iGKdxNua9swTU2gh");

#[program]
pub mod mtt_core {
    use super::*;
    pub fn initialize(
        ctx: Context<Initialize>,
        team: Pubkey,
        piv1: Pubkey,
        piv_global: Pubkey,
    ) -> Result<()> {
        control::init(ctx, team, piv1, piv_global)
    }
    pub fn activate_route(ctx: Context<ActivateRoute>) -> Result<()> {
        control::activate(ctx)
    }
    pub fn select_next_version(ctx: Context<SelectCore>) -> Result<()> {
        registry::select(ctx)
    }
    pub fn admit_successor_round(ctx: Context<AdmitSuccessor>, round_id: u64) -> Result<()> {
        registry::admit(ctx, round_id)
    }
    pub fn successor_finalized(
        ctx: Context<SuccessorFinalized>,
        round_id: u64,
        next_open_at: i64,
    ) -> Result<()> {
        registry::finalized(ctx, round_id, next_open_at)
    }
    pub fn probe_clock(
        ctx: Context<ProbeClock>,
        nonce: u64,
        period_ns: i64,
        action: u8,
    ) -> Result<()> {
        let _ = nonce;
        control::probe(ctx, period_ns, action)
    }
    pub fn start_round(ctx: Context<StartRound>, round_id: u64) -> Result<()> {
        economy::start_round(ctx, round_id)
    }
    pub fn buy<'info>(
        ctx: Context<'_, '_, '_, 'info, Buy<'info>>,
        round_id: u64,
        quantity: u64,
        max_cost: u64,
        beneficiary: Option<Pubkey>,
    ) -> Result<()> {
        economy::buy(ctx, round_id, quantity, max_cost, beneficiary)
    }
    pub fn donate_jackpot(ctx: Context<DonateJackpot>, round_id: u64, amount: u64) -> Result<()> {
        economy::donate_jackpot(ctx, round_id, amount)
    }
    pub fn claim_shares(ctx: Context<ClaimShares>, round_id: u64) -> Result<()> {
        economy::claim_shares(ctx, round_id)
    }
    pub fn contribute(ctx: Context<Contribute>, amount: u64) -> Result<()> {
        economy::contribute(ctx, amount)
    }
    pub fn sync_funding(ctx: Context<SyncFunding>) -> Result<()> {
        economy::sync_funding(ctx)
    }
    pub fn file_challenge(
        ctx: Context<FileChallenge>,
        ground: u8,
        evidence: [u8; 32],
    ) -> Result<()> {
        dispute::file_challenge(ctx, ground, evidence)
    }
    pub fn post_evidence(ctx: Context<PostEvidence>, digest: [u8; 32]) -> Result<()> {
        dispute::post_evidence(ctx, digest)
    }
    pub fn recover_filing(ctx: Context<RecoverFiling>) -> Result<()> {
        dispute::recover_filing(ctx)
    }
    pub fn resume_round(ctx: Context<ResumeRound>) -> Result<()> {
        dispute::resume_round(ctx)
    }
    pub fn finalize_unchallenged(ctx: Context<FinalizeUnchallenged>) -> Result<()> {
        dispute::finalize_unchallenged(ctx)
    }
    pub fn resolve_case(ctx: Context<ResolveCase>) -> Result<()> {
        dispute::resolve_case(ctx)
    }
    pub fn claim_case(ctx: Context<ClaimCase>) -> Result<()> {
        dispute::claim_case(ctx)
    }
    pub fn claim_jackpot(ctx: Context<ClaimJackpot>) -> Result<()> {
        dispute::claim_jackpot(ctx)
    }
}
