//! Integer-only purchase, dividend, and reserve accounting.
//!
//! A round issues at most u64::MAX whole shares at no more than 6,000,000 lamports
//! per share. Its lifetime gross is below 2^87 lamports, so the Q128 index and
//! each player's economically attainable Q128 credit fit into 256 bits, even when
//! earlier claims have already left custody. The per-order division residue is
//! strictly smaller than the pre-order share count. Those counts strictly increase,
//! so total unassigned Q128 units are at most n(n-1)/2 < 2^127. Keeping that residue
//! separate prevents a later position from receiving an earlier order's remainder.

pub const PRICES: [u64; 14] = [
    60_000, 120_000, 300_000, 480_000, 720_000, 900_000, 1_200_000, 1_500_000, 1_800_000,
    2_400_000, 3_000_000, 6_000_000, 6_000_000, 6_000_000,
];
pub const QUOTAS: [u64; 13] = [
    2_083_333,
    4_166_666,
    2_083_333,
    10_416_666,
    8_680_555,
    55_555_555,
    52_083_333,
    333_333_333,
    347_222_222,
    2_083_333_333,
    2_083_333_333,
    8_333_333_333,
    10_416_666_666,
];
pub const DURATIONS: [i64; 14] = [
    64_800, 54_000, 43_200, 32_400, 21_600, 10_800, 3_600, 1_800, 900, 300, 60, 30, 21, 12,
];
const CAPS: [u64; 3] = [17_000_000_000, 100_000_000_000, u64::MAX];

#[derive(Debug, PartialEq, Eq)]
pub struct Quote {
    pub cost: u64,
    pub shares_after: u64,
    pub last_step: u8,
    pub next_step: u8,
    pub duration: i64,
}

pub fn quote(sold: u64, quantity: u64) -> Option<Quote> {
    if quantity == 0 {
        return None;
    }
    let shares_after = sold.checked_add(quantity)?;
    let mut previously_sold = sold;
    let mut unfilled = quantity;
    let mut cost = 0u64;
    for (index, price) in PRICES.iter().enumerate() {
        let quota = QUOTAS.get(index).copied().unwrap_or(u64::MAX);
        let available = quota.saturating_sub(previously_sold);
        previously_sold = previously_sold.saturating_sub(quota);
        let filled = available.min(unfilled);
        cost = cost.checked_add(filled.checked_mul(*price)?)?;
        unfilled -= filled;
        if unfilled == 0 {
            let step = index as u8 + 1;
            return Some(Quote {
                cost,
                shares_after,
                last_step: step,
                next_step: if filled == available && index < QUOTAS.len() {
                    step + 1
                } else {
                    step
                },
                duration: DURATIONS[index],
            });
        }
    }
    None
}

#[derive(Debug)]
pub struct Legs {
    pub rewards: u64,
    pub jackpot: u64,
    pub affiliate: u64,
    pub team: u64,
    pub piv1: u64,
    pub piv_global: u64,
    pub funding: u64,
}

pub fn split(cost: u64, first: bool) -> Option<Legs> {
    // Each configured unit price is a multiple of 200, so all seven legs are exact.
    if cost % 200 != 0 {
        return None;
    }
    let unit = cost / 200;
    Some(Legs {
        rewards: if first { 0 } else { unit * 80 },
        jackpot: unit * if first { 160 } else { 80 },
        affiliate: unit * 10,
        team: unit * 10,
        piv1: unit * 9,
        piv_global: unit * 9,
        funding: unit * 2,
    })
}

pub type Limbs = [u64; 4];

fn wide_add(a: Limbs, b: Limbs) -> Option<Limbs> {
    let mut out = [0; 4];
    let mut carry = 0u128;
    for i in 0..4 {
        let v = a[i] as u128 + b[i] as u128 + carry;
        out[i] = v as u64;
        carry = v >> 64;
    }
    (carry == 0).then_some(out)
}

fn wide_sub(a: Limbs, b: Limbs) -> Option<Limbs> {
    let mut out = [0; 4];
    let mut borrow = false;
    for i in 0..4 {
        let (v, first) = a[i].overflowing_sub(b[i]);
        let (v, second) = v.overflowing_sub(borrow as u64);
        out[i] = v;
        borrow = first || second;
    }
    (!borrow).then_some(out)
}

fn wide_mul(a: Limbs, b: u64) -> Option<Limbs> {
    let mut out = [0; 4];
    let mut carry = 0u128;
    for i in 0..4 {
        let product = a[i] as u128 * b as u128 + carry;
        out[i] = product as u64;
        carry = product >> 64;
    }
    (carry == 0).then_some(out)
}

pub fn distribute(index: Limbs, rewards: u64, old_shares: u64) -> Option<(Limbs, u64)> {
    if old_shares == 0 {
        return (rewards == 0).then_some((index, 0));
    }
    let mut quotient = [0; 4];
    let numerator = [0, 0, rewards, 0]; // rewards × 2^128
    let mut remainder = 0u64;
    for i in (0..4).rev() {
        let limb = ((remainder as u128) << 64) | numerator[i] as u128;
        quotient[i] = (limb / old_shares as u128) as u64;
        remainder = (limb % old_shares as u128) as u64;
    }
    Some((wide_add(index, quotient)?, remainder))
}

pub fn earned(index: Limbs, checkpoint: Limbs, shares: u64, carry: u128) -> Option<(u64, u128)> {
    let delta = wide_sub(index, checkpoint)?;
    let credit = wide_mul(delta, shares)?;
    let value = wide_add(credit, [carry as u64, (carry >> 64) as u64, 0, 0])?;
    if value[3] != 0 {
        return None;
    }
    Some((value[2], ((value[1] as u128) << 64) | value[0] as u128))
}

/// Equal division among compartments with room. A persistent cursor rotates the indivisible
/// lamports. At most two finite caps can change the active set during a single deposit.
pub fn deposit(mut balances: [u64; 3], mut cursor: u8, amount: u64) -> Option<([u64; 3], u8)> {
    if cursor > 2 || balances[0] > CAPS[0] || balances[1] > CAPS[1] {
        return None;
    }
    balances
        .iter()
        .try_fold(amount, |total, v| total.checked_add(*v))?;
    let mut remaining = amount;
    while remaining > 0 {
        let mut open = [0; 3];
        let mut count = 0;
        let mut min_room = u64::MAX;
        for offset in 0..3 {
            let i = (cursor as usize + offset) % 3;
            let room = CAPS[i] - balances[i];
            if room > 0 {
                open[count] = i;
                count += 1;
                min_room = min_room.min(room);
            }
        }
        if count == 0 {
            return None;
        }
        let cycles = (remaining / count as u64).min(min_room);
        if cycles > 0 {
            for i in &open[..count] {
                balances[*i] += cycles;
            }
            remaining -= cycles * count as u64;
            cursor = ((open[count - 1] + 1) % 3) as u8;
        } else {
            for i in &open[..remaining as usize] {
                balances[*i] += 1;
                cursor = ((*i + 1) % 3) as u8;
            }
            remaining = 0;
        }
    }
    Some((balances, cursor))
}

#[cfg(test)]
mod tests {
    use super::*;
    use num_bigint::BigUint;

    // The generated sequences and their seeds are stable across toolchains.
    fn next(seed: &mut u64) -> u64 {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 7;
        *seed ^= *seed << 17;
        *seed
    }

    fn big(value: Limbs) -> BigUint {
        value
            .iter()
            .rev()
            .fold(BigUint::default(), |n, limb| (n << 64) + *limb)
    }

    #[test]
    fn wide_division_and_checkpoint_match_unbounded_integer_oracle() {
        let mut random = 0x4d54_5401;
        let scale = BigUint::from(1u8) << 128;
        for _ in 0..4096 {
            let denominator = next(&mut random).max(1);
            let reward = next(&mut random);
            let owned = next(&mut random) % denominator;
            let fraction = (u128::from(next(&mut random)) << 64) | u128::from(next(&mut random));
            let initial = [next(&mut random), next(&mut random), next(&mut random), 0];
            let (after, residue) = distribute(initial, reward, denominator).unwrap();
            let delta = big(after) - big(initial);
            assert_eq!(&delta * denominator + residue, &scale * reward);
            assert!(residue < denominator);
            let exact = &delta * owned + fraction;
            let (lamports, remainder) = earned(after, initial, owned, fraction).unwrap();
            assert_eq!(&scale * lamports + remainder, exact);
        }
    }

    #[test]
    fn lazy_wallet_claims_match_eager_distribution_through_buy_and_claim_sequences() {
        #[derive(Clone, Default)]
        struct Wallet {
            shares: u64,
            checkpoint: Limbs,
            carry: u128,
            withheld: u64,
            paid: u64,
            eager_credit: BigUint,
        }
        let scale = BigUint::from(1u8) << 128;
        let mut random = 0x4d54_5402;
        for _ in 0..32 {
            let mut players = vec![Wallet::default(); 5];
            let mut index = [0; 4];
            let mut dust = 0u128;
            let mut pooled = 0u64;
            let mut sold = 0u64;
            for _ in 0..64 {
                let buyer = (next(&mut random) % players.len() as u64) as usize;
                let quantity = 1 + next(&mut random) % 100_000_000;
                let q = quote(sold, quantity).unwrap();
                let legs = split(q.cost, sold == 0).unwrap();
                assert_eq!(
                    q.cost,
                    legs.jackpot
                        + legs.rewards
                        + legs.affiliate
                        + legs.team
                        + legs.piv1
                        + legs.piv_global
                        + legs.funding
                );
                if sold > 0 {
                    let increment = (&scale * legs.rewards) / sold;
                    for p in &mut players {
                        p.eager_credit += &increment * p.shares;
                    }
                }
                let (new_index, remainder) = distribute(index, legs.rewards, sold).unwrap();
                index = new_index;
                dust += remainder as u128;
                pooled += legs.rewards;
                let p = &mut players[buyer];
                let (amount, carry) = earned(index, p.checkpoint, p.shares, p.carry).unwrap();
                p.withheld += amount;
                p.checkpoint = index;
                p.carry = carry;
                p.shares += quantity;
                sold += quantity;
                if next(&mut random) % 3 == 0 {
                    let claimant = (next(&mut random) % players.len() as u64) as usize;
                    let p = &mut players[claimant];
                    let (amount, carry) = earned(index, p.checkpoint, p.shares, p.carry).unwrap();
                    p.paid += p.withheld + amount;
                    p.withheld = 0;
                    p.carry = carry;
                    p.checkpoint = index;
                }
                let mut assigned = BigUint::from(dust);
                for p in &players {
                    let (amount, carry) = earned(index, p.checkpoint, p.shares, p.carry).unwrap();
                    let credit = &scale * (amount + p.withheld + p.paid) + carry;
                    assert_eq!(credit, p.eager_credit);
                    assigned += credit;
                }
                assert_eq!(assigned, &scale * pooled);
            }
        }
    }

    #[test]
    fn quote_calibration_and_all_boundaries() {
        let mut before = 0;
        for (i, quota) in QUOTAS.iter().enumerate() {
            let end = quote(before, *quota).unwrap();
            assert_eq!(
                (end.last_step, end.next_step, end.duration),
                (i as u8 + 1, i as u8 + 2, DURATIONS[i])
            );
            assert_eq!(end.cost, PRICES[i] * quota);
            let cross = quote(end.shares_after - 1, 2).unwrap();
            assert_eq!(
                (cross.cost, cross.duration),
                (PRICES[i] + PRICES[i + 1], DURATIONS[i + 1])
            );
            before = end.shares_after;
        }
        assert_eq!(before, 23_732_291_661);
        for (qty, cost, jackpot, duration) in [
            (
                6_249_999 + 1_250_000,
                999_999_900_000,
                799_999_920_000,
                43_200,
            ),
            (
                8_333_332 + 10_416_666 + 5_208_334,
                9_999_999_960_000,
                7_999_999_968_000,
                21_600,
            ),
        ] {
            let q = quote(0, qty).unwrap();
            assert_eq!(
                (q.cost, split(q.cost, true).unwrap().jackpot, q.duration),
                (cost, jackpot, duration)
            );
        }
        assert!(quote(0, 0).is_none());
        assert!(quote(u64::MAX, 1).is_none());
        assert!(quote(0, u64::MAX).is_none());
        assert_eq!(quote(u64::MAX - 1, 1).unwrap().cost, 6_000_000);
    }

    #[test]
    fn dividends_preserve_old_shares_and_sub_lamports() {
        let zero = [0; 4];
        let (first, _) = distribute(zero, 48_000, 1).unwrap();
        let (second, _) = distribute(first, 24_000, 3).unwrap();
        assert_eq!(earned(second, zero, 1, 0), Some((56_000, 0)));
        assert_eq!(earned(second, first, 2, 0), Some((16_000, 0)));
        let (initial, residue) = distribute(zero, 1, 3).unwrap();
        assert_eq!(residue, 1);
        let (whole, carry) = earned(initial, zero, 2, 0).unwrap();
        assert_eq!(whole, 0);
        let (later, _) = distribute(initial, 1, 4).unwrap();
        assert_eq!(earned(later, initial, 2, carry).unwrap().0, 1);
        assert_eq!(earned(later, later, 2, 0), Some((0, 0)));
        assert_eq!(earned(initial, later, 1, 0), None);
        let (high, rem) = distribute(zero, u64::MAX, 1).unwrap();
        assert_eq!((earned(high, zero, 1, 0), rem), (Some((u64::MAX, 0)), 0));
    }

    #[test]
    fn indivisible_deposits_and_caps() {
        for cursor in 0..3 {
            for a in 0..5 {
                for b in 0..5 {
                    let initial = [CAPS[0] - a, CAPS[1] - b, 17];
                    for amount in 0..30 {
                        let bulk = deposit(initial, cursor, amount).unwrap();
                        let mut slow = (initial, cursor);
                        for _ in 0..amount {
                            slow = deposit(slow.0, slow.1, 1).unwrap();
                        }
                        assert_eq!(bulk, slow);
                    }
                }
            }
        }
        assert_eq!(
            deposit([0; 3], 0, 350_000_000_000).unwrap().0,
            [CAPS[0], CAPS[1], 233_000_000_000]
        );
        assert_eq!(
            deposit([CAPS[0] - 1, CAPS[1], 0], 0, 9).unwrap().0,
            [CAPS[0], CAPS[1], 8]
        );
    }
}
