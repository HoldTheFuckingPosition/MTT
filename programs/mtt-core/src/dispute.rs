use crate::state::*;
use crate::{collect, native_time, pay, restart_slot};
use anchor_lang::prelude::*;
use mtt_verifier::{CaseHeader, Verdict, INDETERMINATE, REJECTED, SCHEMA_V1, UPHELD};

pub const BOND: u64 = 10_000_000_000;
pub const MAX_BONUS: u64 = 5_000_000_000;
const REVIEW: i64 = 8 * DAY_NS;
const PENDING: u8 = 255;
const TIMEOUT: u8 = 3;

#[account]
#[derive(InitSpace)]
pub struct Case {
    pub header: CaseHeader,
    pub challenger: Pubkey,
    pub last_buyer: Pubkey,
    pub ground: u8,
    pub evidence: [u8; 32],
    pub outcome: u8,
    pub award_recipient: Pubkey,
    pub award_amount: u64,
    pub award_unlock: i64,
    pub claimed: bool,
}

#[derive(Accounts)]
pub struct FileChallenge<'info> {
    #[account(mut)]
    pub challenger: Signer<'info>,
    #[account(seeds = [b"config"], bump, constraint = config.current_round == round.id
        && config.active_core == crate::ID @ DisputeError::WrongRound)]
    pub config: Account<'info, Config>,
    #[account(mut, seeds = [b"round", &round.id.to_le_bytes()], bump)]
    pub round: Account<'info, Round>,
    #[account(init, payer = challenger, space = 8 + Case::INIT_SPACE,
        seeds = [b"case", round.key().as_ref(), &round.attempt.to_le_bytes()], bump)]
    pub case: Account<'info, Case>,
    /// CHECK: execution clock identity, layout and owner checked in native_time.
    pub alpenclock: UncheckedAccount<'info>,
    pub system_program: Program<'info, System>,
}

pub fn file_challenge(ctx: Context<FileChallenge>, ground: u8, evidence: [u8; 32]) -> Result<()> {
    let now = native_time(&ctx.accounts.alpenclock.to_account_info())?;
    let r = &mut ctx.accounts.round;
    require!(
        r.phase == ACTIVE && now >= r.deadline && now < r.filing_until,
        DisputeError::WrongWindow
    );
    require!(
        ground == 1 || (ground == 2 && r.last_step >= 7),
        DisputeError::Ground
    );
    require!(evidence != [0; 32], DisputeError::Evidence);
    let review_until = after(now, REVIEW)?;
    let cfg = &ctx.accounts.config;
    let route = if r.deadline <= cfg.route_activated_at {
        cfg.previous_route
    } else {
        cfg.route
    };
    let c = &mut ctx.accounts.case;
    c.header = CaseHeader {
        version: SCHEMA_V1,
        round: r.key(),
        attempt: r.attempt,
        route,
        filed_at: now,
        review_until,
    };
    c.challenger = ctx.accounts.challenger.key();
    c.last_buyer = r.throne;
    c.ground = ground;
    c.evidence = evidence;
    c.outcome = PENDING;
    collect(
        &ctx.accounts.challenger.to_account_info(),
        &c.to_account_info(),
        &ctx.accounts.system_program.to_account_info(),
        BOND,
    )?;
    r.phase = DISPUTED;
    r.review_until = review_until;
    Ok(())
}

#[event]
pub struct CaseEvidence {
    pub case: Pubkey,
    pub contributor: Pubkey,
    pub digest: [u8; 32],
    pub observed_at: i64,
}

#[derive(Accounts)]
pub struct PostEvidence<'info> {
    pub contributor: Signer<'info>,
    #[account(seeds = [b"case", case.header.round.as_ref(), &case.header.attempt.to_le_bytes()], bump)]
    pub case: Account<'info, Case>,
    /// CHECK: execution clock identity, layout and owner checked in native_time.
    pub alpenclock: UncheckedAccount<'info>,
}

pub fn post_evidence(ctx: Context<PostEvidence>, digest: [u8; 32]) -> Result<()> {
    let now = native_time(&ctx.accounts.alpenclock.to_account_info())?;
    let c = &ctx.accounts.case;
    require!(
        c.outcome == PENDING && now >= c.header.filed_at && now < c.header.review_until,
        DisputeError::WrongWindow
    );
    require!(digest != [0; 32], DisputeError::Evidence);
    emit!(CaseEvidence {
        case: c.key(),
        contributor: ctx.accounts.contributor.key(),
        digest,
        observed_at: now
    });
    Ok(())
}

#[derive(Accounts)]
pub struct ResolveCase<'info> {
    #[account(mut, seeds = [b"config"], bump, constraint = config.current_round == round.id
        && config.active_core == crate::ID @ DisputeError::WrongRound)]
    pub config: Account<'info, Config>,
    #[account(mut, seeds = [b"round", &round.id.to_le_bytes()], bump)]
    pub round: Account<'info, Round>,
    #[account(mut, seeds = [b"case", round.key().as_ref(), &round.attempt.to_le_bytes()], bump)]
    pub case: Account<'info, Case>,
    #[account(mut, seeds = [b"funding"], bump)]
    pub funding: Account<'info, Funding>,
    /// CHECK: always the real external verdict PDA, including when uninitialized on timeout.
    #[account(seeds = [b"verdict", crate::ID.as_ref(), round.key().as_ref(), &round.attempt.to_le_bytes()],
        bump, seeds::program = mtt_verifier::ID)]
    pub verdict: UncheckedAccount<'info>,
    /// CHECK: execution clock identity, layout and owner checked in native_time.
    pub alpenclock: UncheckedAccount<'info>,
}

pub fn resolve_case(ctx: Context<ResolveCase>) -> Result<()> {
    let now = native_time(&ctx.accounts.alpenclock.to_account_info())?;
    let r = &mut ctx.accounts.round;
    let c = &mut ctx.accounts.case;
    require!(
        r.phase == DISPUTED && c.outcome == PENDING && now >= c.header.review_until,
        DisputeError::WrongWindow
    );
    require!(
        r.review_until == c.header.review_until
            && c.header.round == r.key()
            && c.header.attempt == r.attempt
            && c.last_buyer == r.throne,
        DisputeError::WrongRound
    );
    let outcome = read_outcome(&ctx.accounts.verdict, &c.header)?;
    let unlock = after(c.header.review_until, DAY_NS)?;
    c.outcome = outcome;
    c.award_amount = BOND;
    c.award_unlock = unlock;
    c.award_recipient = c.challenger;
    r.cooldown_until = unlock;
    if outcome == UPHELD {
        let f = &mut ctx.accounts.funding;
        crate::economy::reconcile_funding(f)?;
        let bonus = MAX_BONUS.min(f.compartments[0]);
        f.compartments[0] -= bonus;
        pay(&f.to_account_info(), &c.to_account_info(), bonus)?;
        c.award_amount = BOND + bonus;
        r.phase = COOLDOWN;
    } else {
        if outcome == REJECTED {
            c.award_recipient = c.last_buyer;
        } else {
            // An indeterminate verdict and timeout both refund on resolution.
            c.award_unlock = c.header.review_until;
        }
        set_winner_and_open(r, &mut ctx.accounts.config, unlock, unlock);
    }
    Ok(())
}

/// A missing, obsolete or malformed record at the authenticated PDA carries no
/// timely admissible verdict. A verifier upgrade cannot strand the core escrow.
fn read_outcome(account: &AccountInfo, h: &CaseHeader) -> Result<u8> {
    if account.owner != &mtt_verifier::ID
        || account.executable
        || account.data_len() != 8 + Verdict::INIT_SPACE
    {
        return Ok(TIMEOUT);
    }
    let data = account.try_borrow_data()?;
    let Ok(v) = Verdict::try_deserialize(&mut &data[..]) else {
        return Ok(TIMEOUT);
    };
    let valid = v.version == SCHEMA_V1
        && v.producer == mtt_verifier::ID
        && v.core == crate::ID
        && v.round == h.round
        && v.attempt == h.attempt
        && v.route == h.route
        && v.filed_at == h.filed_at
        && v.review_until == h.review_until
        && v.published_at >= h.filed_at
        && v.published_at < h.review_until
        && v.outcome <= INDETERMINATE;
    Ok(if valid { v.outcome } else { TIMEOUT })
}

#[derive(Accounts)]
pub struct RecoverFiling<'info> {
    #[account(mut, seeds = [b"round", &round.id.to_le_bytes()], bump)]
    pub round: Account<'info, Round>,
    /// CHECK: execution clock identity, layout and owner checked in native_time.
    pub alpenclock: UncheckedAccount<'info>,
}

pub fn recover_filing(ctx: Context<RecoverFiling>) -> Result<()> {
    let now = native_time(&ctx.accounts.alpenclock.to_account_info())?;
    let slot = Clock::get()?.slot;
    let marker = restart_slot()?;
    let r = &mut ctx.accounts.round;
    require!(r.phase == ACTIVE, DisputeError::WrongWindow);
    if marker <= r.restart_handled {
        return Ok(());
    }
    if r.observed_restart != marker {
        r.observed_restart = marker;
        r.observed_slot = slot;
    } else if slot > r.observed_slot {
        r.filing_until = r.filing_until.max(after(now, DAY_NS)?);
        r.restart_handled = marker;
        r.observed_slot = 0;
        r.observed_restart = 0;
    }
    Ok(())
}

#[derive(Accounts)]
pub struct FinalizeUnchallenged<'info> {
    #[account(mut, seeds = [b"config"], bump, constraint = config.current_round == round.id
        && config.active_core == crate::ID @ DisputeError::WrongRound)]
    pub config: Account<'info, Config>,
    #[account(mut, seeds = [b"round", &round.id.to_le_bytes()], bump)]
    pub round: Account<'info, Round>,
    /// CHECK: execution clock identity, layout and owner checked in native_time.
    pub alpenclock: UncheckedAccount<'info>,
}

pub fn finalize_unchallenged(ctx: Context<FinalizeUnchallenged>) -> Result<()> {
    let r = &mut ctx.accounts.round;
    let now = native_time(&ctx.accounts.alpenclock.to_account_info())?;
    require!(
        r.phase == ACTIVE && now >= r.filing_until,
        DisputeError::WrongWindow
    );
    require!(
        restart_slot()? == r.restart_handled && r.observed_restart == 0,
        DisputeError::RestartRequired
    );
    let unlock = r.filing_until;
    set_winner_and_open(r, &mut ctx.accounts.config, unlock, after(unlock, DAY_NS)?);
    Ok(())
}

fn set_winner_and_open(round: &mut Round, config: &mut Config, unlock: i64, next: i64) {
    round.phase = FINALIZED;
    round.winner = round.throne;
    round.jackpot_unlock = unlock;
    round.next_open_at = next;
    config.next_open_at = next;
}

#[derive(Accounts)]
pub struct ResumeRound<'info> {
    #[account(mut, seeds = [b"round", &round.id.to_le_bytes()], bump)]
    pub round: Account<'info, Round>,
    /// CHECK: execution clock identity, layout and owner checked in native_time.
    pub alpenclock: UncheckedAccount<'info>,
}

pub fn resume_round(ctx: Context<ResumeRound>) -> Result<()> {
    let now = native_time(&ctx.accounts.alpenclock.to_account_info())?;
    let r = &mut ctx.accounts.round;
    require!(
        r.phase == COOLDOWN && now >= r.cooldown_until,
        DisputeError::WrongWindow
    );
    r.phase = AWAITING_RESUME;
    r.deadline = 0;
    r.filing_until = 0;
    r.review_until = 0;
    r.cooldown_until = 0;
    r.throne = Pubkey::default();
    Ok(())
}

#[derive(Accounts)]
pub struct ClaimCase<'info> {
    #[account(mut)]
    pub recipient: Signer<'info>,
    #[account(mut, seeds = [b"case", case.header.round.as_ref(), &case.header.attempt.to_le_bytes()],
        bump, constraint = case.award_recipient == recipient.key() @ DisputeError::WrongRecipient)]
    pub case: Account<'info, Case>,
    /// CHECK: execution clock identity, layout and owner checked in native_time.
    pub alpenclock: UncheckedAccount<'info>,
}

pub fn claim_case(ctx: Context<ClaimCase>) -> Result<()> {
    let c = &mut ctx.accounts.case;
    let now = native_time(&ctx.accounts.alpenclock.to_account_info())?;
    require!(
        c.outcome != PENDING && now >= c.award_unlock && !c.claimed,
        DisputeError::WrongWindow
    );
    c.claimed = true;
    pay(
        &c.to_account_info(),
        &ctx.accounts.recipient.to_account_info(),
        c.award_amount,
    )
}

#[derive(Accounts)]
pub struct ClaimJackpot<'info> {
    #[account(mut)]
    pub recipient: Signer<'info>,
    #[account(mut, seeds = [b"round", &round.id.to_le_bytes()], bump,
        constraint = round.winner == recipient.key() @ DisputeError::WrongRecipient)]
    pub round: Account<'info, Round>,
    /// CHECK: execution clock identity, layout and owner checked in native_time.
    pub alpenclock: UncheckedAccount<'info>,
}

pub fn claim_jackpot(ctx: Context<ClaimJackpot>) -> Result<()> {
    let r = &mut ctx.accounts.round;
    let now = native_time(&ctx.accounts.alpenclock.to_account_info())?;
    require!(
        r.phase == FINALIZED && now >= r.jackpot_unlock && r.jackpot > 0,
        DisputeError::WrongWindow
    );
    let amount = r.jackpot;
    r.jackpot = 0;
    pay(
        &r.to_account_info(),
        &ctx.accounts.recipient.to_account_info(),
        amount,
    )
}

fn after(now: i64, duration: i64) -> Result<i64> {
    now.checked_add(duration)
        .ok_or_else(|| error!(DisputeError::Overflow))
}

#[error_code(offset = 6300)]
pub enum DisputeError {
    #[msg("The official round or expiration attempt does not match")]
    WrongRound,
    #[msg("This action is outside its phase or execution window")]
    WrongWindow,
    #[msg("This challenge ground does not apply to the last sold step")]
    Ground,
    #[msg("A nonzero evidence digest is required")]
    Evidence,
    #[msg("Register and complete the marked-restart filing extension first")]
    RestartRequired,
    #[msg("Only the recorded recipient may claim the award")]
    WrongRecipient,
    #[msg("Timestamp overflow")]
    Overflow,
}
