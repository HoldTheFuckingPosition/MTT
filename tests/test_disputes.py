"""Real ELF transactions with controlled native time and restart observations."""
import unittest

from solders.account import Account
from solders.system_program import transfer, TransferParams
from runtime import DAY, NS, Runtime

SOL = 10**9
BOND = 10 * SOL


class Disputes(unittest.TestCase):
    def setUp(self):
        self.r = Runtime()
        self.r.start()
        self.r.buy("alice", 2)
        self.r.buy("bob", 1)
        self.attempt = self.round()["attempt"]
        self.h = self.round()["deadline"]

    def round(self):
        return self.r.state(self.r.round(), "Round")

    def case(self):
        return self.r.state(self.r.case(self.attempt), "Case")

    def call(self, name, extra=None, args=None, signers=None, ok=True):
        accounts = {"round": self.r.round(), "case": self.r.case(self.attempt),
                    "verdict": self.r.verdict(self.attempt)}
        accounts.update(extra or {})
        return self.r.call("core", name, args or {}, accounts, signers or ["keeper"], ok)

    def file(self, ground=1, digest=None, ok=True):
        return self.call("file_challenge", args={"ground": ground, "evidence": digest or bytes(range(32))},
                         signers=["challenger"], ok=ok)

    def publish(self, outcome, *, ok=True, role="adjudicator"):
        r = self.r
        return r.call("verifier", "publish_verdict",
                      {"round": r.round(), "attempt": self.attempt, "outcome": outcome},
                      {"case": r.case(self.attempt), "verdict": r.verdict(self.attempt),
                       "adjudicator": r.pk[role]}, [role], ok)

    def claim(self, name, role, ok=True):
        # A separate fee payer keeps the winner's observed credit exact.
        return self.call(name, {"recipient": self.r.pk[role]}, signers=["keeper", role], ok=ok)

    def test_round_opened_in_first_post_restart_bank_keeps_filing_recovery(self):
        from solders.hash import Hash
        r=Runtime()
        marker=r.slot-10
        r.vm.set_last_restart_slot(marker)
        r.vm.set_slot_hashes([(marker-4,Hash.new_unique())])
        r.start()
        r.buy("alice",1)
        rd=r.state(r.round(),"Round")
        self.assertEqual(rd["observed_restart"],marker)
        self.assertLess(rd["restart_handled"],marker)
        r.set_time(rd["filing_until"]+3*DAY)
        accounts={"round":r.round()}
        r.call("core","finalize_unchallenged",{},accounts,["keeper"],False)
        r.call("core","recover_filing",{},accounts,["keeper"])
        self.assertEqual(r.state(r.round(),"Round")["filing_until"],r.now+DAY)
        # A normal opening well after a historical registered restart needs no extension.
        fresh=Runtime()
        fresh.vm.set_last_restart_slot(marker)
        fresh.vm.set_slot_hashes([(marker+1,Hash.new_unique())])
        fresh.start()
        self.assertEqual(fresh.state(fresh.round(),"Round")["restart_handled"],marker)
        self.assertEqual(fresh.state(fresh.round(),"Round")["observed_restart"],0)

    def test_buy_in_first_resumed_slot_cannot_consume_restart_marker(self):
        r = self.r
        r.vm.set_last_restart_slot(r.slot)
        r.buy("bob", 1)
        after_buy = self.round()
        self.assertLess(after_buy["restart_handled"], r.vm.get_last_restart_slot())
        r.set_time(after_buy["filing_until"] + 2*DAY)
        self.call("finalize_unchallenged", ok=False)
        self.call("recover_filing")
        self.call("finalize_unchallenged", ok=False)
        r.set_time(r.now + NS)
        self.call("recover_filing")
        self.assertEqual(self.round()["filing_until"], r.now + DAY)
        self.call("finalize_unchallenged", ok=False)

    def test_unchallenged_cutoffs_and_historical_winner(self):
        r = self.r
        r.set_time(self.h - 1)
        self.file(ok=False)
        r.set_time(self.h)
        self.call("finalize_unchallenged", ok=False)
        self.file(ground=2, ok=False)
        self.file(digest=bytes([0] * 32), ok=False)
        r.set_time(self.h + DAY - 1)
        self.call("finalize_unchallenged", ok=False)
        r.set_time(self.h + DAY)
        self.file(ok=False)
        self.call("finalize_unchallenged")
        self.call("finalize_unchallenged", ok=False)
        jackpot = self.round()["jackpot"]
        self.assertEqual(self.round()["winner"], r.pk["bob"])
        self.assertEqual(self.round()["next_open_at"], self.h + 2*DAY)
        r.set_time(self.h + 2*DAY)
        r.start(2)
        self.claim("claim_jackpot", "alice", ok=False)
        balance = r.balance(r.pk["bob"])
        self.claim("claim_jackpot", "bob")
        self.assertEqual(r.balance(r.pk["bob"]) - balance, jackpot)
        self.claim("claim_jackpot", "bob", ok=False)

    def test_rejected_indeterminate_timeout(self):
        for outcome in (0, 2, 3):
            with self.subTest(outcome=outcome):
                if outcome != 0:
                    self.setUp()
                r = self.r
                r.set_time(self.h)
                self.file()
                self.file(ok=False)
                self.call("finalize_unchallenged", ok=False)
                self.call("post_evidence", {"contributor": r.pk["alice"]},
                          {"digest": bytes([1]*32)}, ["alice"])
                self.assertEqual(self.case()["header"]["review_until"], self.h + 8*DAY)
                # Shares remain payable while the case is pending.
                self.call("claim_shares", {"player": r.pk["alice"], "position": r.position("alice"),
                          "rewards": r.rewards()}, {"round_id": 1}, ["alice"])
                if outcome != 3:
                    self.publish(outcome, role="alice", ok=False)
                    self.publish(8, ok=False)
                    r.set_time(self.h + 8*DAY - 1)
                    self.publish(outcome)
                    self.publish(outcome, ok=False)
                r.set_time(self.h + 8*DAY - 1)
                self.call("resolve_case", ok=False)
                r.set_time(self.h + 8*DAY)
                self.publish(outcome % 3, ok=False)
                self.call("resolve_case")
                self.call("resolve_case", ok=False)
                self.assertEqual(self.case()["outcome"], outcome)
                self.assertEqual(self.case()["award_amount"], BOND)
                self.assertEqual(self.round()["jackpot_unlock"], self.h + 9*DAY)
                self.claim("claim_jackpot", "bob", ok=False)
                if outcome == 0:
                    self.claim("claim_case", "bob", ok=False)
                    r.set_time(self.h + 9*DAY)
                    role = "bob"
                else:
                    role = "challenger"
                before = r.balance(r.pk[role])
                self.claim("claim_case", role)
                self.assertEqual(r.balance(r.pk[role]) - before, BOND)
                self.claim("claim_case", role, ok=False)
                r.set_time(self.h + 10*DAY)
                self.assertEqual(self.round()["next_open_at"], self.h + 9*DAY)
                self.claim("claim_jackpot", "bob")
                r.start(2)

    def test_upheld_reserves_bonus_and_resumes_same_round(self):
        r = self.r
        r.set_time(self.h)
        self.file()
        self.publish(1)
        before = self.round()
        funding = r.state(r.funding, "Funding")["compartments"]
        # Plain SOL arrives after filing. Resolution reconciles it before reserving the bonus.
        r.submit(transfer(TransferParams(from_pubkey=r.pk["alice"], to_pubkey=r.funding,
                                         lamports=18*SOL)), ["alice"])
        r.set_time(self.h + 8*DAY)
        self.call("resolve_case")
        c = self.case()
        self.assertEqual(c["outcome"], 1)
        self.assertEqual(c["award_amount"], BOND + 5*SOL)
        self.assertEqual(r.state(r.funding, "Funding")["compartments"],
                         [funding[0] + SOL, funding[1] + 6*SOL, funding[2] + 6*SOL])
        self.claim("claim_case", "challenger", ok=False)
        self.call("resume_round", ok=False)
        r.set_time(self.h + 9*DAY)
        self.call("resume_round")
        resumed = self.round()
        self.assertEqual(resumed["phase"], 4)
        self.assertEqual(resumed["deadline"], 0)
        for field in ("id", "total_shares", "jackpot", "reward_index", "last_step", "next_step"):
            self.assertEqual(resumed[field], before[field])
        self.call("finalize_unchallenged", ok=False)
        r.buy("alice", 1)
        after = self.round()
        self.assertEqual(after["attempt"], self.attempt + 1)
        self.assertEqual(after["throne"], r.pk["alice"])
        self.assertEqual(after["deadline"], r.now + 18*3600*NS)
        self.assertEqual(after["jackpot"] - resumed["jackpot"], 24_000)
        self.call("resolve_case", ok=False)
        balance = r.balance(r.pk["challenger"])
        self.claim("claim_case", "challenger")
        self.assertEqual(r.balance(r.pk["challenger"]) - balance, BOND + 5*SOL)

    def test_empty_and_low_bonus_reserves(self):
        for empty in (False, True):
            with self.subTest(empty=empty):
                if empty:
                    self.setUp()
                r = self.r
                available = r.state(r.funding, "Funding")["compartments"][0]
                self.assertGreater(available, 0)
                if empty:
                    # Controlled initial state for a completely exhausted bonus compartment.
                    account = r.vm.get_account(r.funding)
                    data = bytearray(account.data)
                    balances = r.state(r.funding, "Funding")["compartments"]
                    data[8:16] = (0).to_bytes(8, "little")
                    data[24:32] = (balances[2]+available).to_bytes(8, "little")
                    r.vm.set_account(r.funding, Account(account.lamports, bytes(data), account.owner))
                    available = 0
                r.set_time(self.h)
                self.file()
                self.publish(1)
                r.set_time(self.h + 8*DAY)
                self.call("resolve_case")
                self.assertEqual(self.case()["award_amount"], BOND + available)
                self.assertEqual(r.state(r.funding, "Funding")["compartments"][0], 0)

    def test_restart_needs_later_slot_and_only_extends_once(self):
        r = self.r
        r.set_time(self.h + DAY)
        r.vm.set_last_restart_slot(r.slot)
        self.call("finalize_unchallenged", ok=False)
        self.call("recover_filing")
        slot = r.slot
        self.call("recover_filing")
        self.assertEqual(self.round()["observed_slot"], slot)
        self.assertEqual(self.round()["filing_until"], self.h+DAY)
        self.call("finalize_unchallenged", ok=False)
        r.set_time(self.h + 3*DAY)
        self.call("recover_filing")
        extended = self.h + 4*DAY
        self.assertEqual(self.round()["filing_until"], extended)
        self.assertEqual(self.round()["restart_handled"], slot)
        r.set_time(extended - 1)
        self.call("recover_filing")
        self.assertEqual(self.round()["filing_until"], extended)
        self.file()

    def test_upgrade_preserves_open_case_and_serves_next_attempt(self):
        r = self.r
        r.set_time(self.h)
        self.file()
        self.assertEqual(self.case()["header"]["route"], 1)
        r.load_program("verifier", v2=True)
        r.set_time(r.now + 1)
        r.call("core", "activate_route", {}, {}, ["founder"])
        self.publish(1)
        self.assertEqual(r.state(r.verdict(self.attempt), "Verdict", "verifier")["route"], 1)
        r.set_time(self.h + 9*DAY)
        self.call("resolve_case")
        self.call("resume_round")
        r.buy("alice", 1)
        self.attempt = self.round()["attempt"]
        r.set_time(self.round()["deadline"])
        self.file()
        self.assertEqual(self.case()["header"]["route"], 2)
        self.publish(0)
        self.assertEqual(r.state(r.verdict(self.attempt), "Verdict", "verifier")["route"], 2)
        r.set_time(r.now + 8*DAY)
        self.call("resolve_case")
        self.assertEqual(self.case()["outcome"], 0)

    def test_route_activates_after_an_unfiled_window_opens(self):
        r = self.r
        r.set_time(self.h)
        r.call("core", "activate_route", {}, {}, ["founder"])
        r.set_time(self.h + 1)
        self.file()
        self.assertEqual(self.case()["header"]["route"], 1)
        self.publish(2)

    def test_fast_step_congestion_ground_and_late_permissionless_settlement(self):
        r = self.r
        # Supply a local-only balance sufficient to reach the public schedule's step 14.
        buyer = r.pk["alice"]
        account = r.vm.get_account(buyer)
        r.vm.set_account(buyer, Account(200_000_000 * SOL, account.data, account.owner))
        finite = (2_083_333, 4_166_666, 2_083_333, 10_416_666, 8_680_555, 55_555_555,
                  52_083_333, 333_333_333, 347_222_222, 2_083_333_333, 2_083_333_333,
                  8_333_333_333, 10_416_666_666)
        r.buy("alice", sum(finite) + 1 - self.round()["total_shares"])
        self.attempt = self.round()["attempt"]
        self.h = self.round()["deadline"]
        self.assertEqual(self.round()["last_step"], 14)
        self.assertEqual(self.h - r.now, 12 * NS)
        r.set_time(self.h)
        r.buy("bob", 1, expect_ok=False)
        self.file(ground=2)
        self.publish(2)
        r.set_time(self.h + 18*DAY)
        self.call("resolve_case")
        self.assertEqual(self.case()["award_unlock"], self.h+8*DAY)
        self.assertEqual(self.round()["next_open_at"], self.h+9*DAY)
        self.claim("claim_case", "challenger")
        r.start(2)


if __name__ == "__main__":
    unittest.main()
