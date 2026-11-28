use crate::{economy::reconcile_funding, native_time, pay, state::*, ControlError};
use anchor_lang::prelude::*;

#[derive(Accounts)]
pub struct SelectCore<'info> {
    pub founder: Signer<'info>,
    #[account(mut,seeds=[b"config"],bump,has_one=founder)]
    pub config: Account<'info, Config>,
    /// CHECK: must be an executable loader-owned program.
    #[account(executable,owner=anchor_lang::solana_program::bpf_loader_upgradeable::ID)]
    pub selected_program: UncheckedAccount<'info>,
}

pub fn select(ctx: Context<SelectCore>) -> Result<()> {
    let c = &mut ctx.accounts.config;
    require!(
        c.current_round == 0 || c.next_open_at > 0,
        ControlError::RoundGate
    );
    c.selected_core = ctx.accounts.selected_program.key();
    Ok(())
}

/// A selected successor signs through its own canonical PDA. Only rent-free
/// compartment 3 crosses into its round. Previous core accounts remain intact.
#[derive(Accounts)]
#[instruction(round_id:u64)]
pub struct AdmitSuccessor<'info> {
    #[account(mut,seeds=[b"config"],bump)]
    pub config: Account<'info, Config>,
    #[account(mut,seeds=[b"funding"],bump)]
    pub funding: Account<'info, Funding>,
    #[account(seeds=[b"official"], bump, seeds::program=config.selected_core)]
    pub official: Signer<'info>,
    /// CHECK: canonical account already initialized by the selected successor.
    #[account(mut,owner=config.selected_core,seeds=[b"round",&round_id.to_le_bytes()],bump,seeds::program=config.selected_core)]
    pub round: UncheckedAccount<'info>,
    /// CHECK: native_time verifies the address, ownership and layout.
    pub alpenclock: UncheckedAccount<'info>,
}

pub fn admit(ctx: Context<AdmitSuccessor>, round_id: u64) -> Result<()> {
    let c = &mut ctx.accounts.config;
    let now = native_time(&ctx.accounts.alpenclock)?;
    require!(
        c.selected_core != crate::ID && c.current_round.checked_add(1) == Some(round_id),
        ControlError::RoundGate
    );
    require!(
        c.current_round == 0 || (c.next_open_at > 0 && now >= c.next_open_at),
        ControlError::RoundGate
    );
    let funding = &mut ctx.accounts.funding;
    reconcile_funding(funding)?;
    pay(
        &funding.to_account_info(),
        &ctx.accounts.round,
        funding.compartments[2],
    )?;
    funding.compartments[2] = 0;
    c.current_round = round_id;
    c.active_core = c.selected_core;
    c.next_open_at = 0;
    Ok(())
}

#[derive(Accounts)]
pub struct SuccessorFinalized<'info> {
    #[account(mut,seeds=[b"config"],bump)]
    pub config: Account<'info, Config>,
    #[account(seeds=[b"official"], bump, seeds::program=config.active_core)]
    pub official: Signer<'info>,
}

pub fn finalized(ctx: Context<SuccessorFinalized>, round_id: u64, next_open_at: i64) -> Result<()> {
    let c = &mut ctx.accounts.config;
    require!(
        c.active_core != crate::ID
            && c.current_round == round_id
            && c.next_open_at == 0
            && next_open_at > 0,
        ControlError::RoundGate
    );
    c.next_open_at = next_open_at;
    Ok(())
}
