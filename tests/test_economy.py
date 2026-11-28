"""Economic qualification on the shipping SBF binary in a private LiteSVM ledger."""

import base64
import json
import random
import unittest
from fractions import Fraction

from solders.account import Account
from solders.instruction import AccountMeta
from solders.keypair import Keypair
from solders.pubkey import Pubkey
from solders.system_program import TransferParams, transfer

from runtime import DAY, NS, ROOT, SYSTEM, Runtime, pda

SOL = 10**9
SCALE = 2**128
PRICES = [
    60_000,
    120_000,
    300_000,
    480_000,
    720_000,
    900_000,
    1_200_000,
    1_500_000,
    1_800_000,
    2_400_000,
    3_000_000,
    6_000_000,
    6_000_000,
    6_000_000,
]
QUOTAS = [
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
]
DURATIONS = [64_800, 54_000, 43_200, 32_400, 21_600, 10_800, 3_600, 1_800, 900, 300, 60, 30, 21, 12]


class MeasuredRuntime(Runtime):
    def submit(self, ix, signers, expect_ok=True):
        result = super().submit(ix, signers, expect_ok)
        if expect_ok:
            self.last = {
                "legacy_transaction_bytes": self.last_wire_bytes,
                "compute_units": result.compute_units_consumed(),
            }
        return result


class Economy(unittest.TestCase):
    metrics = {}

    def setUp(self):
        self.r = MeasuredRuntime()

    def state(self, n=1):
        return self.r.state(self.r.round(n), "Round")

    def funding(self):
        return self.r.state(self.r.funding, "Funding")["compartments"]

    def claim(self, role, n=1):
        r = self.r
        return r.call(
            "core",
            "claim_shares",
            {"round_id": n},
            {
                "player": r.pk[role],
                "round": r.round(n),
                "rewards": r.rewards(n),
                "position": r.position(role, n),
            },
            ["keeper", role],
        )

    def record(self, name):
        self.metrics[name] = self.r.last.copy()
        self.assertLessEqual(self.r.last["legacy_transaction_bytes"], 1232)
        self.assertLessEqual(self.r.last["compute_units"], 200_000)

    @classmethod
    def tearDownClass(cls):
        out = ROOT / "target" / "qualification" / "local-economy-metrics.json"
        out.parent.mkdir(parents=True, exist_ok=True)
        out.write_text(
            json.dumps(
                {"runtime": "Local LiteSVM, real SBF, legacy wire format", "transactions": cls.metrics},
                indent=2,
                sort_keys=True,
            )
            + "\n"
        )

    def send_sol(self, role, dest, amount):
        r = self.r
        return r.submit(
            transfer(TransferParams(from_pubkey=r.pk[role], to_pubkey=dest, lamports=amount)), [role]
        )

    def selected_commission(self, metadata):
        # Event prefix, round, buyer, quantity, principal, optional requested key, actual recipient.
        expected = bytes(
            next(e["discriminator"] for e in self.r.idl["core"]["events"] if e["name"] == "Purchased")
        )
        for log in metadata.logs():
            if log.startswith("Program data: "):
                raw = base64.b64decode(log.split()[-1])
                if raw.startswith(expected):
                    offset = 8 + 8 + 32 + 8 + 8
                    self.assertIn(raw[offset], (0, 1))
                    offset += 1 + 32 * raw[offset]
                    return Pubkey.from_bytes(raw[offset : offset + 32])
        self.fail("Missing Purchased receipt")

    def test_opening_returning_players_custody_and_historical_claims(self):
        r = self.r
        r.start()
        self.record("open_zero_seed")
        self.assertEqual(
            (self.state()["total_shares"], self.state()["deadline"], self.state()["throne"]), (0, 0, SYSTEM)
        )
        self.assertEqual((self.state()["jackpot"], self.state()["next_step"]), (0, 1))
        observed = {name: r.balance(key) for name, key in r.pk.items()}
        initial = [r.balance(key) for key in (r.round(), r.rewards(), r.funding)]
        a1 = r.buy(
            "alice", 1, beneficiary=r.pk["interface"], extra=[AccountMeta(r.pk["interface"], False, True)]
        )
        self.record("first_buy_valid_interface")
        position_rent = r.balance(r.position("alice"))
        self.assertEqual(
            position_rent,
            r.vm.minimum_balance_for_rent_exemption(len(r.vm.get_account(r.position("alice")).data)),
        )
        self.assertEqual(observed["alice"] - r.balance(r.pk["alice"]), a1.fee() + position_rent + 60_000)
        b = r.buy("bob", 2)
        a2 = r.buy("alice", 1)
        self.record("returning_buy_no_interface")
        self.assertEqual(
            observed["alice"] - r.balance(r.pk["alice"]), a1.fee() + a2.fee() + position_rent + 120_000
        )
        self.assertEqual(observed["bob"] - r.balance(r.pk["bob"]), b.fee() + position_rent + 120_000)
        paid = {
            role: r.balance(r.pk[role]) - observed[role]
            for role in ("piv1", "piv_global", "team", "interface")
        }
        self.assertEqual(paid, {"piv1": 10_800, "piv_global": 10_800, "team": 21_000, "interface": 3_000})
        self.assertEqual(
            [r.balance(key) - v for key, v in zip((r.round(), r.rewards(), r.funding), initial)],
            [120_000, 72_000, 2_400],
        )
        self.assertEqual(self.funding(), [800] * 3)
        self.assertEqual(self.state()["throne"], r.pk["alice"])
        self.assertEqual(self.state()["reward_reserve"], 72_000)
        t = self.state()["deadline"]
        r.call(
            "core",
            "donate_jackpot",
            {"round_id": 1, "amount": 100},
            {"donor": r.pk["bob"], "round": r.round()},
            ["bob"],
        )
        self.assertEqual(
            (self.state()["deadline"], self.state()["total_shares"], self.state()["jackpot"]), (t, 4, 120_100)
        )
        before = r.balance(r.pk["alice"])
        self.claim("alice")
        self.record("claim_shares")
        self.assertEqual(r.balance(r.pk["alice"]) - before, 56_000)
        self.claim("alice")
        self.assertEqual(r.balance(r.pk["alice"]) - before, 56_000)
        r.set_time(t + 2 * DAY)
        r.call("core", "finalize_unchallenged", {}, {"round": r.round()}, ["keeper"])
        r.start(2)
        before = r.balance(r.pk["bob"])
        self.claim("bob")
        self.assertEqual(r.balance(r.pk["bob"]) - before, 16_000)
        self.assertEqual(r.state(r.position("bob"), "Position")["shares"], 2)
        self.assertEqual(self.state()["reward_reserve"], 0)
        self.assertEqual(r.balance(r.rewards()), initial[1])

    def test_affiliates_fallback_missing_unusable_and_aliases(self):
        r = self.r
        r.start()
        unfunded = Keypair().pubkey()
        nonempty = Keypair().pubkey()
        wrong_owner = Keypair().pubkey()
        off_curve = pda(r.id["core"], "interface-fixture")
        r.vm.set_account(nonempty, Account(SOL, bytes(8), SYSTEM))
        r.vm.set_account(wrong_owner, Account(SOL, b"", r.id["core"]))
        r.vm.set_account(off_curve, Account(SOL, b"", SYSTEM))

        def writable(key):
            return [AccountMeta(key, False, True)]

        def readonly(key):
            return [AccountMeta(key, False, False)]

        for label, requested, accounts, actual in [
            ("none", None, [], r.pk["team"]),
            ("missing account", r.pk["interface"], [], r.pk["team"]),
            ("wrong address", r.pk["interface"], writable(r.pk["challenger"]), r.pk["team"]),
            ("read-only", r.pk["interface"], readonly(r.pk["interface"]), r.pk["team"]),
            ("unfunded", unfunded, writable(unfunded), r.pk["team"]),
            ("data-bearing", nonempty, writable(nonempty), r.pk["team"]),
            ("unsupported owner", wrong_owner, writable(wrong_owner), r.pk["team"]),
            ("off-curve wallet", off_curve, writable(off_curve), r.pk["team"]),
            ("plain wallet", r.pk["interface"], writable(r.pk["interface"]), r.pk["interface"]),
            ("self", r.pk["alice"], writable(r.pk["alice"]), r.pk["alice"]),
            ("team", r.pk["team"], writable(r.pk["team"]), r.pk["team"]),
            ("PIV1 as optional wallet", r.pk["piv1"], writable(r.pk["piv1"]), r.pk["piv1"]),
        ]:
            with self.subTest(route=label):
                initial = {k: r.balance(v) for k, v in r.pk.items()}
                position_rent = r.balance(r.position("alice"))
                result = r.buy("alice", 1, beneficiary=requested, extra=accounts)
                self.assertEqual(self.selected_commission(result), actual)
                expected = {
                    "team": 3000,
                    "piv1": 2700,
                    "piv_global": 2700,
                    "interface": 0,
                    "alice": -60_000 - result.fee() - (r.balance(r.position("alice")) - position_rent),
                }
                for role in expected:
                    if actual == r.pk[role]:
                        expected[role] += 3000
                    self.assertEqual(r.balance(r.pk[role]) - initial[role], expected[role])

    def test_plain_contribution_caps_reconciliation_and_seed_once(self):
        r = self.r
        self.send_sol("piv_global", r.funding, 350 * SOL)
        self.assertEqual(self.funding(), [0, 0, 0])
        r.call("core", "sync_funding", {}, {}, ["keeper"])
        self.assertEqual(self.funding(), [17 * SOL, 100 * SOL, 233 * SOL])
        r.call("core", "sync_funding", {}, {}, ["keeper"])
        r.call("core", "contribute", {"amount": 7}, {"donor": r.pk["alice"]}, ["alice"])
        self.send_sol("piv_global", r.funding, 1)
        r.start()
        self.assertEqual(self.state()["jackpot"], 233 * SOL + 8)
        self.assertEqual(self.funding(), [17 * SOL, 100 * SOL, 0])
        r.start(1, expect_ok=False)
        r.start(2, expect_ok=False)
        self.assertEqual(self.state()["jackpot"], 233 * SOL + 8)
        before = r.balance(r.round())
        r.buy()
        self.assertEqual(self.state()["deadline"], r.now + 18 * 3600 * NS)
        self.assertEqual(r.balance(r.round()) - before, 48_000)
        self.assertEqual(self.funding(), [17 * SOL, 100 * SOL, 600])

    def test_atomic_rejections_and_native_deadline_equality(self):
        r = self.r
        r.start()
        r.buy()
        before = self.state()
        initial = [r.balance(k) for k in (r.funding, r.rewards(), r.round(), r.pk["piv1"])]
        for qty, limit, n in [
            (0, 2**64 - 1, 1),
            (1, 59_999, 1),
            (2**64 - 1, 2**64 - 1, 1),
            (100_000_000, 2**64 - 1, 1),
            (1, 2**64 - 1, 2),
        ]:
            r.buy("bob", qty, n=n, max_cost=limit, expect_ok=False)
            self.assertEqual(self.state(), before)
            self.assertIsNone(r.vm.get_account(r.position("bob")))
            self.assertEqual(
                initial, [r.balance(k) for k in (r.funding, r.rewards(), r.round(), r.pk["piv1"])]
            )
        r.set_time(before["deadline"])
        r.buy("bob", 1, expect_ok=False)
        self.assertEqual(self.state(), before)

    def test_entire_schedule_and_largest_cross_step_buy(self):
        r = self.r
        r.vm.set_account(r.pk["alice"], Account(130_000_000 * SOL, b"", SYSTEM))
        r.start()
        for i, quantity in enumerate(QUOTAS):
            before = self.state()
            r.buy("alice", quantity, max_cost=quantity * PRICES[i])
            after = self.state()
            self.assertEqual(
                (after["last_step"], after["next_step"], after["deadline"]),
                (i + 1, i + 2, r.now + DURATIONS[i] * NS),
            )
            self.assertEqual(after["total_shares"], before["total_shares"] + quantity)
        r.buy("alice", 1)
        self.assertEqual((self.state()["last_step"], self.state()["deadline"]), (14, r.now + 12 * NS))
        self.setUp()
        r = self.r
        r.vm.set_account(r.pk["alice"], Account(130_000_000 * SOL, b"", SYSTEM))
        r.start()
        cost = sum(n * p for n, p in zip(QUOTAS, PRICES)) + PRICES[-1]
        self.assertEqual(cost, 124_999_999_995_480_000)
        r.buy(
            "alice",
            sum(QUOTAS) + 1,
            max_cost=cost,
            beneficiary=r.pk["interface"],
            extra=[AccountMeta(r.pk["interface"], False, True)],
        )
        self.record("all_fourteen_steps_in_one_first_buy")
        after = self.state()
        self.assertEqual(
            (after["last_step"], after["next_step"], after["jackpot"], after["reward_reserve"]),
            (14, 14, cost * 80 // 100, 0),
        )

    def test_randomized_sbf_claims_against_exact_rational_entitlements(self):
        r = self.r
        r.start()
        rng = random.Random(0x4D5454)
        roles = ["alice", "bob", "challenger"]
        shares = [0] * len(roles)
        exact = [Fraction(0)] * len(roles)
        scaled = [0] * len(roles)
        dust = 0
        for j in range(40):
            player = j if j < 3 else rng.randrange(3)
            qty = rng.randint(1, 127)
            cost = 60_000 * qty
            old = sum(shares)
            if old:
                reward = cost * 2 // 5
                increment, residue = divmod(SCALE * reward, old)
                dust += residue
                for i in range(3):
                    exact[i] += Fraction(reward * shares[i], old)
                    scaled[i] += increment * shares[i]
            r.buy(roles[player], qty)
            shares[player] += qty
            if j % 4 == 3:
                for i, role in enumerate(roles):
                    self.claim(role)
                    pos = r.state(r.position(role), "Position")
                    self.assertEqual(
                        (pos["shares"], pos["claimed"], pos["carry"], pos["earned_unclaimed"]),
                        (shares[i], scaled[i] // SCALE, scaled[i] % SCALE, 0),
                    )
                    deficit = exact[i] - Fraction(scaled[i], SCALE)
                    self.assertTrue(0 <= deficit < Fraction(1, 2))
        self.assertEqual(self.state()["reward_dust"], dust)


if __name__ == "__main__":
    unittest.main()
