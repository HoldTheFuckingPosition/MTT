use crate::state::*;
use anchor_lang::{prelude::*, system_program};

pub const FOUNDER: Pubkey = pubkey!("8xavSWRWPUcbBYLfgWNSaW24QXqC7js8Vqb38sPeVVLh");
pub const ALPENCLOCK: Pubkey = pubkey!("GaGQ2vyb3xuUwjKiq9tQQWoqhzWYh7LbiLXvqG2sUzzG");

pub fn native_time(account: &AccountInfo) -> Result<i64> {
    require_keys_eq!(*account.key, ALPENCLOCK, ControlError::InvalidClock);
    require_keys_eq!(
        *account.owner,
        system_program::ID,
        ControlError::InvalidClock
    );
    require!(!account.executable, ControlError::InvalidClock);
    let data = account.try_borrow_data()?;
    let bytes: [u8; 8] = data
        .as_ref()
        .try_into()
        .map_err(|_| error!(ControlError::InvalidClock))?;
    let time = i64::from_le_bytes(bytes);
    require!(time > 0, ControlError::InvalidClock);
    Ok(time)
}

pub fn restart_slot() -> Result<u64> {
    use anchor_lang::solana_program::sysvar::last_restart_slot::LastRestartSlot;
    Ok(LastRestartSlot::get()?.last_restart_slot)
}

pub fn pay(from: &AccountInfo, to: &AccountInfo, amount: u64) -> Result<()> {
    if amount == 0 {
        return Ok(());
    }
    require_keys_eq!(*from.owner, crate::ID, ControlError::InvalidAccount);
    require_keys_neq!(*from.key, *to.key, ControlError::InvalidAccount);
    let remaining = from
        .lamports()
        .checked_sub(amount)
        .ok_or(ControlError::Insolvent)?;
    require!(
        remaining >= Rent::get()?.minimum_balance(from.data_len()),
        ControlError::Insolvent
    );
    let balance = to
        .lamports()
        .checked_add(amount)
        .ok_or(ControlError::Overflow)?;
    **from.try_borrow_mut_lamports()? = remaining;
    **to.try_borrow_mut_lamports()? = balance;
    Ok(())
}

pub fn collect<'info>(
    from: &AccountInfo<'info>,
    to: &AccountInfo<'info>,
    system: &AccountInfo<'info>,
    amount: u64,
) -> Result<()> {
    require_keys_eq!(
        *system.key,
        system_program::ID,
        ControlError::InvalidAccount
    );
    if amount == 0 {
        return Ok(());
    }
    // Self-attribution keeps the buyer's commission in the buyer's own account.
    if from.key == to.key {
        return Ok(());
    }
    system_program::transfer(
        CpiContext::new(
            system.clone(),
            system_program::Transfer {
                from: from.clone(),
                to: to.clone(),
            },
        ),
        amount,
    )
}

#[derive(Accounts)]
pub struct Initialize<'info> {
    #[account(mut, address=FOUNDER)]
    pub founder: Signer<'info>,
    #[account(init, payer=founder, space=8+Config::INIT_SPACE, seeds=[b"config"], bump)]
    pub config: Account<'info, Config>,
    #[account(init, payer=founder, space=8+Funding::INIT_SPACE, seeds=[b"funding"], bump)]
    pub funding: Account<'info, Funding>,
    pub system_program: Program<'info, System>,
}

pub fn init(
    ctx: Context<Initialize>,
    team: Pubkey,
    piv1: Pubkey,
    piv_global: Pubkey,
) -> Result<()> {
    let recipients = [team, piv1, piv_global];
    for (i, key) in recipients.iter().enumerate() {
        require!(
            !recipients[..i].contains(key) && *key != Pubkey::default(),
            ControlError::InvalidAccount
        );
    }
    let c = &mut ctx.accounts.config;
    c.founder = ctx.accounts.founder.key();
    c.team = team;
    c.piv1 = piv1;
    c.piv_global = piv_global;
    c.verifier = mtt_verifier::ID;
    c.selected_core = crate::ID;
    c.active_core = crate::ID;
    c.route = 1;
    c.previous_route = 1;
    Ok(())
}

#[derive(Accounts)]
pub struct ActivateRoute<'info> {
    pub founder: Signer<'info>,
    #[account(mut,seeds=[b"config"],bump,has_one=founder)]
    pub config: Account<'info, Config>,
    /// CHECK: canonical pinned runtime clock validated by native_time.
    pub alpenclock: UncheckedAccount<'info>,
}

pub fn activate(ctx: Context<ActivateRoute>) -> Result<()> {
    let c = &mut ctx.accounts.config;
    require!(c.route == 1, ControlError::InvalidRoute);
    c.route_activated_at = native_time(&ctx.accounts.alpenclock.to_account_info())?;
    c.previous_route = c.route;
    c.route = 2;
    Ok(())
}

#[account]
#[derive(InitSpace)]
pub struct TimingProbe {
    pub owner: Pubkey,
    pub started: i64,
    pub deadline: i64,
    pub observed: i64,
    pub slot: u64,
    pub clock_seconds: i64,
    pub restart: u64,
    pub count: u64,
}

#[derive(Accounts)]
#[instruction(nonce:u64)]
pub struct ProbeClock<'info> {
    #[account(mut)]
    pub signer: Signer<'info>,
    #[account(init_if_needed,payer=signer,space=8+TimingProbe::INIT_SPACE,seeds=[b"probe",signer.key().as_ref(),&nonce.to_le_bytes()],bump)]
    pub probe: Account<'info, TimingProbe>,
    /// CHECK: canonical runtime clock validated by native_time.
    pub alpenclock: UncheckedAccount<'info>,
    pub system_program: Program<'info, System>,
}

pub fn probe(ctx: Context<ProbeClock>, period: i64, action: u8) -> Result<()> {
    require!(period == 12 * SECOND_NS, ControlError::InvalidWindow);
    let now = native_time(&ctx.accounts.alpenclock.to_account_info())?;
    let p = &mut ctx.accounts.probe;
    let clock = Clock::get()?;
    let target = if action == 0 {
        now.checked_add(period).ok_or(ControlError::Overflow)?
    } else {
        p.deadline
    };
    msg!(
        "MTT_PROBE action={} now={} deadline={} slot={}",
        action,
        now,
        target,
        clock.slot
    );
    match action {
        0 => {
            require!(p.count == 0, ControlError::InvalidWindow);
            p.owner = ctx.accounts.signer.key();
            p.started = now;
            p.deadline = now.checked_add(period).ok_or(ControlError::Overflow)?;
        }
        1..=3 => {
            require!(
                p.count > 0 && p.owner == ctx.accounts.signer.key(),
                ControlError::InvalidWindow
            );
            if action == 2 {
                require!(now < p.deadline, ControlError::InvalidWindow);
            }
            if action == 3 {
                require!(now >= p.deadline, ControlError::InvalidWindow);
            }
        }
        _ => return err!(ControlError::InvalidWindow),
    }
    p.observed = now;
    p.slot = clock.slot;
    p.clock_seconds = clock.unix_timestamp;
    p.restart = restart_slot()?;
    p.count = p.count.checked_add(1).ok_or(ControlError::Overflow)?;
    Ok(())
}

#[error_code]
pub enum ControlError {
    #[msg("Invalid canonical execution clock")]
    InvalidClock,
    #[msg("Account identity or role is invalid")]
    InvalidAccount,
    #[msg("Insufficient spendable balance above rent")]
    Insolvent,
    #[msg("Arithmetic exceeds its supported range")]
    Overflow,
    #[msg("The timing probe is outside the requested window")]
    InvalidWindow,
    #[msg("The requested verifier route is unavailable")]
    InvalidRoute,
    #[msg("The official round gate is closed")]
    RoundGate,
}
