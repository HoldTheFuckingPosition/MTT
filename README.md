# MTT · Mega Treasury Tussle

**One throne. A shit ton of ambition.**

MTT is a blockchain battle royale for one massive jackpot.

Buy one share with SOL or grab a whole damn stack. You take the throne. The clock resets.

**If you’re still sitting there when the clock hits zero, you claim the entire jackpot for yourself.**

Somebody kicks you off? **They pay you for the privilege.** You get a cut of their bet and every bet that follows. The more shares you hold, the bigger your cut.

## Bigger pot. Less time. Worse decisions.

At Step 1, the rest of the world has 18 hours to kick you off. At Step 14, they get 12 fucking seconds. You can win at any step.

![MTT jackpot pyramid. The timer drops from 18 hours to 12 seconds across 14 steps.](docs/mtt/steps.svg)

*Jackpots are estimates for a round starting from zero. Share sales set the pace. Donations and SOL from the funding vault can make the pot bigger without taking a second off the clock.*

<details>
<summary>All 14 steps in plain text</summary>

| Step | Price per share (SOL) | Jackpot (≈ SOL) | Time to dethrone you |
| ---: | ---: | ---: | ---: |
| 1 | 0.00006 | 0–50 | **18 h** |
| 2 | 0.00012 | 50–250 | **15 h** |
| 3 | 0.0003 | 250–500 | **12 h** |
| 4 | 0.00048 | 500–2,500 | **9 h** |
| 5 | 0.00072 | 2,500–5,000 | **6 h** |
| 6 | 0.0009 | 5,000–25,000 | **3 h** |
| 7 | 0.0012 | 25,000–50,000 | **1 h** |
| 8 | 0.0015 | 50,000–250,000 | **30 min** |
| 9 | 0.0018 | 250,000–500,000 | **15 min** |
| 10 | 0.0024 | 500,000–2,500,000 | **5 min** |
| 11 | 0.003 | 2,500,000–5,000,000 | **1 min** |
| 12 | 0.006 | 5,000,000–25,000,000 | **30 s** |
| 13 | 0.006 | 25,000,000–50,000,000 | **21 s** |
| 14 | 0.006 | 50,000,000+ | **12 s** |

</details>

## A perfectly reasonable game for completely unreasonable people.

Early on, you want a packed house. Shares are cheap. The longer everyone fights over that jackpot, the more your shares collect.

Then you’re on the throne with twelve seconds left, praying the entire fucking internet can sit still.

**You don’t have to be the richest bastard in the room. Just the last one to buy.**

<details>
<summary><strong>What could 100 shares earn?</strong></summary>

You buy **100 shares for 0.006 SOL** at Step 1. You never buy again. Somebody else wins the jackpot.

Once shares are in play, 40% of each buy goes into the jackpot. Another 40% is split across the shares already out there, including yours.

| In one simulated round | Your rewards so far (SOL) |
| --- | ---: |
| Step 1, one more buy | 0.0000024 |
| Step 2 | 0.0017645 |
| Step 3 | 0.0070382 |
| Step 7 | 0.0768704 |

If the round dies after just one more buy, you lose almost your entire stake. By Step 7 in this example, your shares alone have earned over 0.076 SOL. Subtract your 0.006 SOL stake, position cost and network fees to see where you stand.

You buy after 999,900 shares have sold. Later orders are 1,000 shares each, trimmed to fit at step boundaries. Each row shows your gross rewards after one such order in that step. Figures are rounded. Change the buys and you change the results.

Shares last one round. You can’t sell or transfer them. You can still claim the rewards after the round ends.

</details>

## Fuck cheaters.

**You bought last. The round was clean. You win the whole fucking jackpot.**

[We’ve seen this shit in other games.](https://shayan.es/assets/papers/2019-sok-transparent-dishonesty.pdf#page=8) Some cheating motherfucker grabs the throne, then spams the network so nobody else can buy before the clock runs out.

From **Step 7** on, you can challenge the result. We check the evidence. **Did the spam actually stop other players from buying?**

If it did, the round can reopen. Same jackpot. Empty throne.

**If it didn’t, the last buyer wins.**

<details>
<summary><strong>When the clock hits zero</strong></summary>

Your buy has to land on Solana before zero. The last share in your order sets the timer.

At zero, buying stops. You normally have **24 hours** to challenge the result. A network restart can extend that window. If nobody files a challenge, the last buyer can claim the jackpot once the round is finalized.

A network failure that blocked play qualifies at any step. From Step 7 onward, severe congestion that blocked play also qualifies. One failed transaction alone doesn’t prove the network was down.

You need evidence and a **10 SOL bond** to file. A human adjudicator reviews the evidence. We plan to use [UMA](https://docs.uma.xyz/protocol-overview/how-does-umas-oracle-work) for dispute resolution in a future version.

The review period lasts eight days, followed by a 24-hour cooldown.

- **Upheld.** The challenger gets the bond back and up to 5 SOL from the available bonus reserve. Everyone keeps their shares. The next buy after reopening takes the throne and restarts the clock.
- **Rejected.** The last buyer wins the jackpot and the challenger’s 10 SOL.
- **Inconclusive or no timely verdict.** The last buyer wins the jackpot. The challenger gets the bond back.

</details>

## Fuck referral links. Run the whole damn site.

Anyone can build a website for MTT. Same game. Same jackpot. Set up your commission wallet and you get **5% of every buy through your site**.

One player buys ten times? Ten commissions. Next round? Same deal. Ten years from now? If they’re still buying through your site under these rules, you’re still getting your cut.

Keep it. Give some back to your players. Your call.

MTT doesn’t tag players with a referral code. If they switch sites, the commission goes with them. **Give them a reason to come back.**

We plan to publish the tools and a step-by-step guide to building your own MTT site.

## Part of the HTFP ecosystem.

MTT is one of the games we’re building on Solana. Each bet sets aside SOL for [PIV1](https://github.com/HoldTheFuckingPosition/PIV1) and [PIV Global](https://github.com/HoldTheFuckingPosition/MTT/blob/84521d8efb146704ee730424836cd39cd646b447/programs/mtt-core/src/math.rs#L88-L103). These Perpetual Income Vaults are designed to fund the [HTFP Project](https://github.com/HoldTheFuckingPosition?tab=repositories) with staking rewards.

We’re building this to work both ways. **PIV Global will send part of its staking rewards back to MTT.**

## Don’t take our fucking word for it.

The code is public. [Read it on GitHub](https://github.com/HoldTheFuckingPosition/MTT/tree/main/programs) · [Follow the SOL](https://explorer.solana.com/address/3RBaUfNigZwCWmGd6TAbaXLn3dW9iGKdxNua9swTU2gh?cluster=testnet) · [Check the challenge rules](https://github.com/HoldTheFuckingPosition/MTT/blob/main/programs/mtt-core/src/dispute.rs)

## May the last motherfucker standing win.

MTT is gambling. You can lose your entire stake. Network fees and the cost of opening your position each round are extra.

**Keep your rent money out of this. Risk only what you can afford to lose.**
