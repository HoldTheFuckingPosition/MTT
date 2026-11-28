//! Local-only compatibility client for the original core's official-round gate.
use anchor_lang::prelude::*;

declare_id!("8qPAyLDJNvDw2hU3qrSMJrvjTcSgUoPG51o8cYXLHedG");

#[program]
pub mod mtt_successor_fixture {
    use super::*;
    pub fn start(ctx: Context<Start>, round_id: u64) -> Result<()> {
        let bump = [ctx.bumps.official];
        let seeds: &[&[u8]] = &[b"official", &bump];
        let round = &mut ctx.accounts.round;
        round.id = round_id;
        let previous = round.to_account_info().lamports();
        let cpi = mtt_core::cpi::accounts::AdmitSuccessor {
            config: ctx.accounts.config.to_account_info(),
            funding: ctx.accounts.funding.to_account_info(),
            official: ctx.accounts.official.to_account_info(),
            round: round.to_account_info(),
            alpenclock: ctx.accounts.alpenclock.to_account_info(),
        };
        mtt_core::cpi::admit_successor_round(
            CpiContext::new_with_signer(ctx.accounts.core.to_account_info(), cpi, &[seeds]),
            round_id,
        )?;
        round.seed = round
            .to_account_info()
            .lamports()
            .checked_sub(previous)
            .ok_or(ProgramError::ArithmeticOverflow)?;
        Ok(())
    }
}

#[account]
#[derive(InitSpace)]
pub struct SuccessorRound {
    pub id: u64,
    pub seed: u64,
}

#[derive(Accounts)]
#[instruction(round_id:u64)]
pub struct Start<'info> {
    #[account(mut)]
    pub payer: Signer<'info>,
    /// CHECK: the registry validates both of its canonical account addresses.
    #[account(mut)]
    pub config: UncheckedAccount<'info>,
    /// CHECK: validated by the original core.
    #[account(mut)]
    pub funding: UncheckedAccount<'info>,
    /// CHECK: canonical signer of this successor.
    #[account(seeds=[b"official"],bump)]
    pub official: UncheckedAccount<'info>,
    #[account(init,payer=payer,space=8+SuccessorRound::INIT_SPACE,seeds=[b"round",&round_id.to_le_bytes()[..]],bump)]
    pub round: Account<'info, SuccessorRound>,
    /// CHECK: validated by the original core.
    pub alpenclock: UncheckedAccount<'info>,
    pub core: Program<'info, mtt_core::program::MttCore>,
    pub system_program: Program<'info, System>,
}
