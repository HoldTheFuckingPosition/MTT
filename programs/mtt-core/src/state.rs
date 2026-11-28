use anchor_lang::prelude::*;

pub const AWAITING_FIRST: u8 = 0;
pub const ACTIVE: u8 = 1;
pub const DISPUTED: u8 = 2;
pub const COOLDOWN: u8 = 3;
pub const AWAITING_RESUME: u8 = 4;
pub const FINALIZED: u8 = 5;
pub const SECOND_NS: i64 = 1_000_000_000;
pub const DAY_NS: i64 = 86_400 * SECOND_NS;

#[account]
#[derive(InitSpace)]
pub struct Config {
    pub founder: Pubkey,
    pub team: Pubkey,
    pub piv1: Pubkey,
    pub piv_global: Pubkey,
    pub verifier: Pubkey,
    pub active_core: Pubkey,
    pub selected_core: Pubkey,
    pub current_round: u64,
    pub next_open_at: i64,
    pub route: u8,
    pub previous_route: u8,
    pub route_activated_at: i64,
}

#[account]
#[derive(InitSpace)]
pub struct Funding {
    pub compartments: [u64; 3],
    pub cursor: u8,
}

#[account]
#[derive(InitSpace)]
pub struct Round {
    pub id: u64,
    pub phase: u8,
    pub total_shares: u64,
    pub last_step: u8,
    pub next_step: u8,
    pub throne: Pubkey,
    pub deadline: i64,
    pub jackpot: u64,
    pub reward_reserve: u64,
    pub reward_index: [u64; 4],
    pub reward_dust: u128,
    pub attempt: u64,
    pub filing_until: i64,
    pub restart_handled: u64,
    pub observed_restart: u64,
    pub observed_slot: u64,
    pub review_until: i64,
    pub cooldown_until: i64,
    pub next_open_at: i64,
    pub winner: Pubkey,
    pub jackpot_unlock: i64,
}

#[account]
#[derive(InitSpace)]
pub struct RewardEscrow {
    pub round: u64,
}

#[account]
#[derive(InitSpace)]
pub struct Position {
    pub round: u64,
    pub player: Pubkey,
    pub shares: u64,
    pub index_checkpoint: [u64; 4],
    pub carry: u128,
    pub earned_unclaimed: u64,
    pub claimed: u128,
}
