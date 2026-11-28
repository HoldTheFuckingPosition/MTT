import hashlib
import unittest
from solders.instruction import Instruction, AccountMeta
from solders.pubkey import Pubkey
from runtime import ALPENCLOCK, DAY, SUCCESSOR_FIXTURE, ROOT, SYSTEM, Runtime, pda

class OfficialRounds(unittest.TestCase):
    def test_initializer_requires_the_fixed_founder(self):
        r = Runtime(initialize=False)
        args = {name: r.pk[name] for name in ("team", "piv1", "piv_global")}
        r.call("core", "initialize", args, {"founder": r.pk["alice"]}, ["alice"], expect_ok=False)
        self.assertIsNone(r.vm.get_account(r.config))
        r.call("core", "initialize", args, {"founder": r.pk["founder"]}, ["founder"])
        self.assertTrue(r.vm.get_sigverify())
        self.assertEqual(r.state(r.config, "Config")["founder"], r.pk["founder"])

    def test_successor_requires_finality_and_keeps_legacy_positions_payable(self):
        r = Runtime()
        successor=SUCCESSOR_FIXTURE
        r.vm.add_program_from_file(successor,ROOT/'target/deploy/mtt_successor_fixture.so')
        r.start()
        r.buy('alice',1)
        r.buy('bob',2)
        select=lambda ok:r.call('core','select_next_version',{}, {'selected_program':successor}, ['founder'],ok)
        select(False)
        h=r.state(r.round(),'Round')['deadline']
        r.set_time(h+DAY)
        r.call('core','finalize_unchallenged',{}, {'round':r.round()},['keeper'])
        select(True)
        expected=r.state(r.funding,'Funding')['compartments'][2]
        new_round=pda(successor,'round',2)
        accounts=[AccountMeta(k,s,w) for k,s,w in [
            (r.pk['keeper'],True,True),(r.config,False,True),(r.funding,False,True),
            (pda(successor,'official'),False,False),(new_round,False,True),
            (ALPENCLOCK,False,False),(r.id['core'],False,False),(SYSTEM,False,False)]]
        start=Instruction(successor,hashlib.sha256(b'global:start').digest()[:8]+(2).to_bytes(8,'little'),accounts)
        r.submit(start,['keeper'],False)
        r.set_time(h+2*DAY)
        r.start(2,False)
        r.submit(start,['keeper'])
        r.submit(start,['keeper'],False)
        self.assertEqual(r.vm.get_account(new_round).owner,successor)
        self.assertEqual(int.from_bytes(r.vm.get_account(new_round).data[16:24],'little'),expected)
        self.assertEqual(r.state(r.funding,'Funding')['compartments'][2],0)
        cfg=r.state(r.config,'Config')
        self.assertEqual((cfg['current_round'],cfg['active_core']),(2,successor))
        r.call('core','claim_shares',{'round_id':1},{'player':r.pk['alice'],'round':r.round(),'position':r.position('alice'),'rewards':r.rewards()},['alice'])
        self.assertEqual(r.state(r.position('alice'),'Position')['claimed'],48_000)
        old_jackpot=r.state(r.round(),'Round')['jackpot']
        before=r.balance(r.pk['bob'])
        r.call('core','claim_jackpot',{}, {'recipient':r.pk['bob'],'round':r.round()}, ['keeper','bob'])
        self.assertEqual(r.balance(r.pk['bob'])-before,old_jackpot)

if __name__=='__main__': unittest.main()
