use crate::{collect, math, native_time, pay, restart_slot, state::*};
use anchor_lang::{prelude::*, system_program};
use solana_curve25519::edwards::{validate_edwards, PodEdwardsPoint};

#[derive(Accounts)]
#[instruction(round_id: u64)]
pub struct StartRound<'info> {
    #[account(mut)]
    pub payer: Signer<'info>,
    #[account(mut, seeds=[b"config"], bump)]
    pub config: Account<'info, Config>,
    #[account(mut, seeds=[b"funding"], bump)]
    pub funding: Account<'info, Funding>,
    #[account(init, payer=payer, space=8+Round::INIT_SPACE, seeds=[b"round", &round_id.to_le_bytes()[..]], bump)]
    pub round: Box<Account<'info, Round>>,
    #[account(init, payer=payer, space=8+RewardEscrow::INIT_SPACE, seeds=[b"rewards", round.key().as_ref()], bump)]
    pub rewards: Account<'info, RewardEscrow>,
    /// CHECK: native_time validates the execution clock's identity, owner, and layout.
    pub alpenclock: UncheckedAccount<'info>,
    /// CHECK: canonical runtime-owned SlotHashes contains newest parent first.
    #[account(address=anchor_lang::solana_program::sysvar::slot_hashes::ID,
              owner=anchor_lang::solana_program::sysvar::ID)]
    pub slot_hashes: UncheckedAccount<'info>,
    pub system_program: Program<'info, System>,
}

pub fn start_round(ctx: Context<StartRound>, round_id: u64) -> Result<()> {
    let now = native_time(&ctx.accounts.alpenclock.to_account_info())?;
    let config = &mut ctx.accounts.config;
    require_keys_eq!(config.selected_core, crate::ID, EconomyError::RoundGate);
    require!(
        config.current_round.checked_add(1) == Some(round_id),
        EconomyError::RoundGate
    );
    require!(
        config.current_round == 0 || (config.next_open_at > 0 && now >= config.next_open_at),
        EconomyError::RoundGate
    );
    reconcile_funding(&mut ctx.accounts.funding)?;
    let seed = ctx.accounts.funding.compartments[2];
    let round = &mut ctx.accounts.round;
    pay(
        &ctx.accounts.funding.to_account_info(),
        &round.to_account_info(),
        seed,
    )?;
    ctx.accounts.funding.compartments[2] = 0;
    round.id = round_id;
    round.phase = AWAITING_FIRST;
    round.next_step = 1;
    round.jackpot = seed;
    let marker = restart_slot()?;
    round.restart_handled = marker;
    if marker > 0 {
        let hashes = ctx.accounts.slot_hashes.try_borrow_data()?;
        let header: &[u8; 16] = hashes
            .get(..16)
            .and_then(|s| s.try_into().ok())
            .ok_or(EconomyError::InvalidParent)?;
        let (fields, _) = header.as_chunks::<8>();
        let count = u64::from_le_bytes(fields[0]);
        let parent = u64::from_le_bytes(fields[1]);
        require!(
            count <= 512 && hashes.len() >= 8 + count as usize * 40,
            EconomyError::InvalidParent
        );
        // In the first produced bank after a restart the parent's footer may
        // predate the halt. Opening and buying in that one bank must still
        // leave a later observation available to extend the filing window.
        if count == 0 || parent <= marker {
            round.restart_handled = marker - 1;
            round.observed_restart = marker;
            round.observed_slot = Clock::get()?.slot;
        }
    }
    ctx.accounts.rewards.round = round_id;
    config.current_round = round_id;
    config.active_core = crate::ID;
    config.next_open_at = 0;
    emit!(Opened { round_id, seed });
    Ok(())
}

#[derive(Accounts)]
#[instruction(round_id: u64)]
pub struct Buy<'info> {
    #[account(mut)]
    pub buyer: Signer<'info>,
    #[account(seeds=[b"config"], bump, constraint=config.current_round == round_id @ EconomyError::WrongRound,
              constraint=config.active_core == crate::ID @ EconomyError::WrongRound)]
    pub config: Account<'info, Config>,
    #[account(mut, seeds=[b"round", &round_id.to_le_bytes()[..]], bump, constraint=round.id == round_id @ EconomyError::WrongRound)]
    pub round: Box<Account<'info, Round>>,
    #[account(mut, seeds=[b"rewards",round.key().as_ref()], bump, constraint=rewards.round == round_id @ EconomyError::WrongRound)]
    pub rewards: Account<'info, RewardEscrow>,
    #[account(init_if_needed, payer=buyer, space=8+Position::INIT_SPACE, seeds=[b"position",round.key().as_ref(),buyer.key().as_ref()], bump)]
    pub position: Box<Account<'info, Position>>,
    #[account(mut,seeds=[b"funding"],bump)]
    pub funding: Account<'info, Funding>,
    #[account(mut,address=config.team)]
    pub team: SystemAccount<'info>,
    #[account(mut,address=config.piv1)]
    pub piv1: SystemAccount<'info>,
    #[account(mut,address=config.piv_global)]
    pub piv_global: SystemAccount<'info>,
    /// CHECK: native_time validates the execution clock's identity, owner, and layout.
    pub alpenclock: UncheckedAccount<'info>,
    pub system_program: Program<'info, System>,
}

fn usable(account: &AccountInfo, requested: Pubkey, amount: u64, rent: &Rent) -> bool {
    account.key == &requested
        && account.is_writable
        && !account.executable
        && account.owner == &system_program::ID
        && account.data_is_empty()
        && account.lamports() > 0
        && account
            .lamports()
            .checked_add(amount)
            .is_some_and(|v| v >= rent.minimum_balance(0))
        && validate_edwards(&PodEdwardsPoint(requested.to_bytes()))
}

fn credit_position(position: &mut Position, index: math::Limbs) -> Result<()> {
    let (whole, carry) = math::earned(
        index,
        position.index_checkpoint,
        position.shares,
        position.carry,
    )
    .ok_or(EconomyError::Arithmetic)?;
    position.earned_unclaimed = position
        .earned_unclaimed
        .checked_add(whole)
        .ok_or(EconomyError::Arithmetic)?;
    position.carry = carry;
    position.index_checkpoint = index;
    Ok(())
}

pub fn buy<'info>(
    ctx: Context<'_, '_, '_, 'info, Buy<'info>>,
    round_id: u64,
    quantity: u64,
    max_cost: u64,
    beneficiary: Option<Pubkey>,
) -> Result<()> {
    let now = native_time(&ctx.accounts.alpenclock.to_account_info())?;
    let round = &mut ctx.accounts.round;
    require!(
        match round.phase {
            AWAITING_FIRST | AWAITING_RESUME => round.deadline == 0,
            ACTIVE => now < round.deadline,
            _ => false,
        },
        EconomyError::Closed
    );
    let q = math::quote(round.total_shares, quantity).ok_or(EconomyError::InvalidQuantity)?;
    require!(q.cost <= max_cost, EconomyError::ExcessCost);
    let legs = math::split(q.cost, round.total_shares == 0).ok_or(EconomyError::Arithmetic)?;
    let team = ctx.accounts.team.to_account_info();
    let rent = Rent::get()?;
    let recipient = beneficiary
        .and_then(|key| {
            ctx.remaining_accounts
                .first()
                .filter(|a| usable(a, key, legs.affiliate, &rent))
        })
        .unwrap_or(&team);
    let buyer = ctx.accounts.buyer.to_account_info();
    let round_account = round.to_account_info();
    collect(
        &buyer,
        &round_account,
        &ctx.accounts.system_program.to_account_info(),
        q.cost,
    )?;
    pay(
        &round_account,
        &ctx.accounts.rewards.to_account_info(),
        legs.rewards,
    )?;
    pay(&round_account, recipient, legs.affiliate)?;
    pay(&round_account, &team, legs.team)?;
    pay(
        &round_account,
        &ctx.accounts.piv1.to_account_info(),
        legs.piv1,
    )?;
    pay(
        &round_account,
        &ctx.accounts.piv_global.to_account_info(),
        legs.piv_global,
    )?;
    pay(
        &round_account,
        &ctx.accounts.funding.to_account_info(),
        legs.funding,
    )?;
    // Includes any ordinary transfer that arrived before this buy. A failed order rolls all legs back.
    reconcile_funding(&mut ctx.accounts.funding)?;

    let position = &mut ctx.accounts.position;
    if position.player == Pubkey::default() {
        position.player = *buyer.key;
        position.round = round_id;
    }
    require!(
        position.player == *buyer.key && position.round == round_id,
        EconomyError::WrongPosition
    );
    let (index, residue) = math::distribute(round.reward_index, legs.rewards, round.total_shares)
        .ok_or(EconomyError::Arithmetic)?;
    credit_position(position, index)?;
    position.shares = position
        .shares
        .checked_add(quantity)
        .ok_or(EconomyError::Arithmetic)?;
    round.reward_index = index;
    round.reward_dust = round
        .reward_dust
        .checked_add(residue as u128)
        .ok_or(EconomyError::Arithmetic)?;
    round.reward_reserve = round
        .reward_reserve
        .checked_add(legs.rewards)
        .ok_or(EconomyError::Arithmetic)?;
    round.jackpot = round
        .jackpot
        .checked_add(legs.jackpot)
        .ok_or(EconomyError::Arithmetic)?;
    round.phase = ACTIVE;
    round.total_shares = q.shares_after;
    round.throne = *buyer.key;
    round.last_step = q.last_step;
    round.next_step = q.next_step;
    round.attempt = round
        .attempt
        .checked_add(1)
        .ok_or(EconomyError::Arithmetic)?;
    round.deadline = now
        .checked_add(q.duration * SECOND_NS)
        .ok_or(EconomyError::Arithmetic)?;
    round.filing_until = round
        .deadline
        .checked_add(DAY_NS)
        .ok_or(EconomyError::Arithmetic)?;
    round.review_until = 0;
    round.cooldown_until = 0;
    round.next_open_at = 0;
    round.winner = Pubkey::default();
    round.jackpot_unlock = 0;
    // A buy can land in the first block after a registered restart while the
    // execution clock still reports the pre-halt parent time. Preserve the
    // marker and any first observation for the standalone recovery instruction.
    emit!(Purchased {
        round_id,
        buyer: *buyer.key,
        quantity,
        principal: q.cost,
        beneficiary,
        commission_recipient: *recipient.key,
        last_step: q.last_step,
        next_step: q.next_step,
        deadline: round.deadline,
        attempt: round.attempt,
    });
    Ok(())
}

#[derive(Accounts)]
#[instruction(round_id: u64)]
pub struct DonateJackpot<'info> {
    #[account(mut)]
    pub donor: Signer<'info>,
    #[account(seeds=[b"config"],bump,constraint=config.current_round == round_id && config.active_core == crate::ID @ EconomyError::WrongRound)]
    pub config: Account<'info, Config>,
    #[account(mut,seeds=[b"round",&round_id.to_le_bytes()[..]],bump,constraint=round.id == round_id @ EconomyError::WrongRound)]
    pub round: Account<'info, Round>,
    pub system_program: Program<'info, System>,
}

pub fn donate_jackpot(ctx: Context<DonateJackpot>, _round_id: u64, amount: u64) -> Result<()> {
    let round = &mut ctx.accounts.round;
    require!(
        amount > 0 && round.phase != FINALIZED && round.winner == Pubkey::default(),
        EconomyError::Closed
    );
    collect(
        &ctx.accounts.donor.to_account_info(),
        &round.to_account_info(),
        &ctx.accounts.system_program.to_account_info(),
        amount,
    )?;
    round.jackpot = round
        .jackpot
        .checked_add(amount)
        .ok_or(EconomyError::Arithmetic)?;
    Ok(())
}

#[derive(Accounts)]
#[instruction(round_id: u64)]
pub struct ClaimShares<'info> {
    #[account(mut)]
    pub player: Signer<'info>,
    #[account(mut,seeds=[b"round",&round_id.to_le_bytes()[..]],bump,constraint=round.id == round_id @ EconomyError::WrongRound)]
    pub round: Account<'info, Round>,
    #[account(mut,seeds=[b"rewards",round.key().as_ref()],bump,constraint=rewards.round == round_id @ EconomyError::WrongRound)]
    pub rewards: Account<'info, RewardEscrow>,
    #[account(mut,seeds=[b"position",round.key().as_ref(),player.key().as_ref()],bump,has_one=player,
              constraint=position.round == round_id @ EconomyError::WrongRound)]
    pub position: Account<'info, Position>,
}

pub fn claim_shares(ctx: Context<ClaimShares>, round_id: u64) -> Result<()> {
    let round = &mut ctx.accounts.round;
    let position = &mut ctx.accounts.position;
    credit_position(position, round.reward_index)?;
    let amount = position.earned_unclaimed;
    if amount == 0 {
        return Ok(());
    }
    pay(
        &ctx.accounts.rewards.to_account_info(),
        &ctx.accounts.player.to_account_info(),
        amount,
    )?;
    position.claimed = position
        .claimed
        .checked_add(amount as u128)
        .ok_or(EconomyError::Arithmetic)?;
    position.earned_unclaimed = 0;
    round.reward_reserve = round
        .reward_reserve
        .checked_sub(amount)
        .ok_or(EconomyError::Arithmetic)?;
    emit!(SharesClaimed {
        round_id,
        player: ctx.accounts.player.key(),
        amount
    });
    Ok(())
}

#[derive(Accounts)]
pub struct Contribute<'info> {
    #[account(mut)]
    pub donor: Signer<'info>,
    #[account(mut,seeds=[b"funding"],bump)]
    pub funding: Account<'info, Funding>,
    pub system_program: Program<'info, System>,
}

pub fn contribute(ctx: Context<Contribute>, amount: u64) -> Result<()> {
    require!(amount > 0, EconomyError::InvalidQuantity);
    collect(
        &ctx.accounts.donor.to_account_info(),
        &ctx.accounts.funding.to_account_info(),
        &ctx.accounts.system_program.to_account_info(),
        amount,
    )?;
    reconcile_funding(&mut ctx.accounts.funding)
}

#[derive(Accounts)]
pub struct SyncFunding<'info> {
    #[account(mut,seeds=[b"funding"],bump)]
    pub funding: Account<'info, Funding>,
}

pub fn sync_funding(ctx: Context<SyncFunding>) -> Result<()> {
    reconcile_funding(&mut ctx.accounts.funding)
}

pub fn reconcile_funding(funding: &mut Account<Funding>) -> Result<()> {
    let account = funding.to_account_info();
    let minimum = Rent::get()?.minimum_balance(account.data_len());
    let occupied = funding
        .compartments
        .iter()
        .try_fold(minimum, |sum, v| sum.checked_add(*v))
        .ok_or(EconomyError::Arithmetic)?;
    let incoming = account
        .lamports()
        .checked_sub(occupied)
        .ok_or(EconomyError::Insolvent)?;
    (funding.compartments, funding.cursor) =
        math::deposit(funding.compartments, funding.cursor, incoming)
            .ok_or(EconomyError::Arithmetic)?;
    Ok(())
}

#[event]
pub struct Opened {
    pub round_id: u64,
    pub seed: u64,
}

#[event]
pub struct Purchased {
    pub round_id: u64,
    pub buyer: Pubkey,
    pub quantity: u64,
    pub principal: u64,
    pub beneficiary: Option<Pubkey>,
    pub commission_recipient: Pubkey,
    pub last_step: u8,
    pub next_step: u8,
    pub deadline: i64,
    pub attempt: u64,
}

#[event]
pub struct SharesClaimed {
    pub round_id: u64,
    pub player: Pubkey,
    pub amount: u64,
}

#[error_code(offset = 6100)]
pub enum EconomyError {
    #[msg("Invalid native parent slot history")]
    InvalidParent,
    #[msg("Official next round is ineligible")]
    RoundGate,
    #[msg("Round identity is stale or incorrect")]
    WrongRound,
    #[msg("This action is unavailable in the current round phase")]
    Closed,
    #[msg("Amount is outside the supported integer range")]
    InvalidQuantity,
    #[msg("The execution price exceeds the signed maximum")]
    ExcessCost,
    #[msg("Accounting exceeds its supported range")]
    Arithmetic,
    #[msg("Wallet position has the wrong identity")]
    WrongPosition,
    #[msg("Funding vault cannot cover its reserve and rent")]
    Insolvent,
}
