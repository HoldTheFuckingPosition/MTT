use anchor_lang::{prelude::*, system_program};

declare_id!("HX4oku4EmehVdwRK1kyGT8C9M45We8i4GCwDyZJ8UYEs");

pub const CORE_ID: Pubkey = pubkey!("3RBaUfNigZwCWmGd6TAbaXLn3dW9iGKdxNua9swTU2gh");
pub const ADJUDICATOR: Pubkey = pubkey!("Gau2PpXzEh63fxbxZMwp8BE79ci2MByEDRw3BoUw4QWk");
pub const ALPENCLOCK: Pubkey = pubkey!("GaGQ2vyb3xuUwjKiq9tQQWoqhzWYh7LbiLXvqG2sUzzG");
pub const CASE_DISCRIMINATOR: [u8; 8] = [24, 222, 147, 26, 60, 162, 154, 176];
pub const SCHEMA_V1: u8 = 1;
pub const REJECTED: u8 = 0;
pub const UPHELD: u8 = 1;
pub const INDETERMINATE: u8 = 2;

#[program]
pub mod mtt_verifier {
    use super::*;

    pub fn publish_verdict(
        ctx: Context<PublishVerdict>,
        round: Pubkey,
        attempt: u64,
        outcome: u8,
    ) -> Result<()> {
        require!(outcome <= INDETERMINATE, VerdictError::InvalidOutcome);
        let data = ctx.accounts.case.try_borrow_data()?;
        require!(
            data.starts_with(&CASE_DISCRIMINATOR),
            VerdictError::InvalidCase
        );
        let header = CaseHeader::deserialize(&mut &data[8..])
            .map_err(|_| error!(VerdictError::InvalidCase))?;
        require!(
            header.version == SCHEMA_V1 && header.round == round && header.attempt == attempt,
            VerdictError::InvalidCase
        );
        require!(
            header.route == 1 || (header.route == 2 && cfg!(feature = "route-v2")),
            VerdictError::InvalidRoute
        );
        let now = execution_time(&ctx.accounts.alpenclock.to_account_info())?;
        require!(
            now >= header.filed_at && now < header.review_until,
            VerdictError::Closed
        );
        ctx.accounts.verdict.set_inner(Verdict {
            version: SCHEMA_V1,
            producer: crate::ID,
            core: CORE_ID,
            round,
            attempt,
            route: header.route,
            filed_at: header.filed_at,
            review_until: header.review_until,
            published_at: now,
            outcome,
        });
        Ok(())
    }
}

/// Frozen prefix of the core-owned Case. Both programs use the same wire type.
#[derive(AnchorSerialize, AnchorDeserialize, InitSpace, Clone, Copy)]
pub struct CaseHeader {
    pub version: u8,
    pub round: Pubkey,
    pub attempt: u64,
    pub route: u8,
    pub filed_at: i64,
    pub review_until: i64,
}

#[account]
#[derive(InitSpace)]
pub struct Verdict {
    pub version: u8,
    pub producer: Pubkey,
    pub core: Pubkey,
    pub round: Pubkey,
    pub attempt: u64,
    pub route: u8,
    pub filed_at: i64,
    pub review_until: i64,
    pub published_at: i64,
    pub outcome: u8,
}

#[derive(Accounts)]
#[instruction(round: Pubkey, attempt: u64)]
pub struct PublishVerdict<'info> {
    #[account(mut, address = ADJUDICATOR)]
    pub adjudicator: Signer<'info>,
    /// CHECK: Core owner, PDA and discriminator bind the shared prefix read above.
    #[account(owner = CORE_ID, seeds = [b"case", round.as_ref(), &attempt.to_le_bytes()],
        bump, seeds::program = CORE_ID)]
    pub case: UncheckedAccount<'info>,
    #[account(init, payer = adjudicator, space = 8 + Verdict::INIT_SPACE,
        seeds = [b"verdict", CORE_ID.as_ref(), round.as_ref(), &attempt.to_le_bytes()], bump)]
    pub verdict: Account<'info, Verdict>,
    /// CHECK: Validated by execution_time, including address, owner and data length.
    pub alpenclock: UncheckedAccount<'info>,
    pub system_program: Program<'info, System>,
}

pub fn execution_time(account: &AccountInfo) -> Result<i64> {
    require_keys_eq!(*account.key, ALPENCLOCK, VerdictError::InvalidClock);
    require_keys_eq!(
        *account.owner,
        system_program::ID,
        VerdictError::InvalidClock
    );
    require!(!account.executable, VerdictError::InvalidClock);
    let data = account.try_borrow_data()?;
    let bytes: [u8; 8] = data
        .as_ref()
        .try_into()
        .map_err(|_| error!(VerdictError::InvalidClock))?;
    let now = i64::from_le_bytes(bytes);
    require!(now > 0, VerdictError::InvalidClock);
    Ok(now)
}

#[error_code(offset = 6500)]
pub enum VerdictError {
    #[msg("The account is not an authenticated MTT case")]
    InvalidCase,
    #[msg("This verifier does not serve the case's manual route")]
    InvalidRoute,
    #[msg("The verdict is outside the eight-day review period")]
    Closed,
    #[msg("Unknown verdict")]
    InvalidOutcome,
    #[msg("Invalid Testnet execution clock")]
    InvalidClock,
}
