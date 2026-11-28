"""Local transactions against the shipping ELFs using their public Anchor IDLs."""
from __future__ import annotations
import hashlib
import json
from pathlib import Path
from struct import pack
from solders.account import Account
from solders.clock import Clock
from solders.instruction import AccountMeta, Instruction
from solders.keypair import Keypair
from solders.litesvm import LiteSVM
from solders.message import Message
from solders.null_signer import NullSigner
from solders.pubkey import Pubkey
from solders.transaction import Transaction
from solders.transaction_metadata import FailedTransactionMetadata

ROOT = Path(__file__).resolve().parents[1]
# Only public constants baked into the release programs and local successor fixture.
FOUNDER = Pubkey.from_string('8xavSWRWPUcbBYLfgWNSaW24QXqC7js8Vqb38sPeVVLh')
ADJUDICATOR = Pubkey.from_string('Gau2PpXzEh63fxbxZMwp8BE79ci2MByEDRw3BoUw4QWk')
SUCCESSOR_FIXTURE = Pubkey.from_string('8qPAyLDJNvDw2hU3qrSMJrvjTcSgUoPG51o8cYXLHedG')
ALPENCLOCK = Pubkey.from_string('GaGQ2vyb3xuUwjKiq9tQQWoqhzWYh7LbiLXvqG2sUzzG')
SYSTEM = Pubkey.default()
NS = 10**9
DAY = 86400 * NS

def pda(program, *seeds):
    def encoded(item):
        if isinstance(item,int): return item.to_bytes(8,'little')
        if isinstance(item,str): return item.encode()
        return bytes(item)
    return Pubkey.find_program_address([encoded(x) for x in seeds], program)[0]

def _width(typ):
    if typ[0] in 'ui' and typ[1:].isdigit(): return int(typ[1:])//8
    raise ValueError(typ)

def encode(typ, value):
    if isinstance(typ,dict):
        if 'option' in typ: return b'\0' if value is None else b'\1'+encode(typ['option'],value)
        subtype, length = typ['array']
        if len(value)!=length: raise ValueError('array length')
        return b''.join(encode(subtype,v) for v in value)
    if typ=='pubkey': return bytes(value)
    if typ=='bool': return bytes([int(value)])
    return int(value).to_bytes(_width(typ),'little',signed=typ.startswith('i'))

def decode(layout, typ, data, offset):
    if isinstance(typ,dict):
        if 'defined' in typ:
            name=typ['defined']['name']
            return decode_fields(layout, layout[name]['fields'], data, offset)
        subtype, size = typ['array']
        items=[]
        for _ in range(size):
            obj,offset=decode(layout,subtype,data,offset)
            items.append(obj)
        return items,offset
    width = 32 if typ=='pubkey' else 1 if typ=='bool' else _width(typ)
    raw=data[offset:offset+width]
    if len(raw)!=width: raise ValueError('truncated account')
    value=Pubkey.from_bytes(raw) if typ=='pubkey' else int.from_bytes(raw,'little',signed=typ.startswith('i'))
    return value,offset+width

def decode_fields(layout, fields, data, offset):
    values={}
    for field in fields:
        values[field['name']],offset=decode(layout,field['type'],data,offset)
    return values,offset

class Runtime:
    def __init__(self, initialize=True):
        self.vm=LiteSVM()
        self.idl={p:json.loads((ROOT/f'idl/mtt_{p}.json').read_text()) for p in ('core','verifier')}
        self.id={p:Pubkey.from_string(idl['address']) for p,idl in self.idl.items()}
        self.keys={'founder':NullSigner(FOUNDER),'adjudicator':NullSigner(ADJUDICATOR)}
        self.pk={}
        self.local_fee_payer=Keypair()
        self.vm.set_account(self.local_fee_payer.pubkey(),Account(1000*10**9,b'',SYSTEM))
        for role in ('alice','bob','challenger','team','piv1','piv_global','interface','keeper'):
            self.keys[role]=Keypair()
        for role,key in self.keys.items():
            self.pk[role]=key.pubkey()
            self.vm.set_account(key.pubkey(),Account(1000*10**9,b'',SYSTEM))
        for p in self.id:
            self.load_program(p)
        self.config=pda(self.id['core'],'config')
        self.funding=pda(self.id['core'],'funding')
        self.now=1_795_870_000*NS
        self.slot=self.vm.get_clock().slot
        self.set_time(self.now)
        self.vm.set_last_restart_slot(0)
        if initialize:
            self.call('core','initialize',{k:self.pk[k] for k in ('team','piv1','piv_global')},
                      {'founder':self.pk['founder']},['founder'])
    def load_program(self,program,v2=False):
        suffix='_v2' if v2 else ''
        self.vm.add_program_from_file(self.id[program],ROOT/f'target/deploy/mtt_{program}{suffix}.so')
    def set_time(self, ns, slot=None):
        self.now=ns
        self.slot=self.slot+1 if slot is None else slot
        old=self.vm.get_clock()
        self.vm.set_clock(Clock(self.slot,old.epoch_start_timestamp,old.epoch,old.leader_schedule_epoch,ns//NS))
        self.vm.set_account(ALPENCLOCK,Account(946560,pack('<q',ns),SYSTEM))
    def round(self,n=1): return pda(self.id['core'],'round',n)
    def rewards(self,n=1): return pda(self.id['core'],'rewards',self.round(n))
    def position(self,role,n=1): return pda(self.id['core'],'position',self.round(n),self.pk[role])
    def case(self,attempt,n=1): return pda(self.id['core'],'case',self.round(n),attempt)
    def verdict(self,attempt,n=1): return pda(self.id['verifier'],'verdict',self.id['core'],self.round(n),attempt)
    def state(self,addr,account,program='core'):
        idl=self.idl[program]
        item=next(a for a in idl['accounts'] if a['name']==account)
        acc=self.vm.get_account(addr)
        assert acc.owner==self.id[program] and acc.data[:8]==bytes(item['discriminator'])
        types={t['name']:t['type'] for t in idl['types']}
        return decode_fields(types,types[account]['fields'],acc.data,8)[0]
    def balance(self,k):
        acc=self.vm.get_account(k)
        return acc.lamports if acc else 0
    def call(self,program,name,args,accounts,signers,expect_ok=True,extra=()):
        idl=self.idl[program]
        ix=next(i for i in idl['instructions'] if i['name']==name)
        defaults={'config':self.config,'funding':self.funding,'system_program':SYSTEM,'alpenclock':ALPENCLOCK,
                  'slot_hashes':Pubkey.from_string('SysvarS1otHashes111111111111111111111111111'),
                  **{k:v for k,v in self.pk.items()}}
        chosen=defaults|accounts
        metas=[AccountMeta(chosen[a['name']],a.get('signer',False),a.get('writable',False)) for a in ix['accounts']]
        data=bytes(ix['discriminator'])+b''.join(encode(a['type'],args[a['name']]) for a in ix['args'])
        return self.submit(Instruction(self.id[program],data,metas+list(extra)),signers,expect_ok)
    def submit(self,ix,signers,expect_ok=True):
        self.vm.expire_blockhash()
        keys=[self.keys[k] if isinstance(k,str) else k for k in signers]
        blockhash = self.vm.latest_blockhash()
        modeled = {key.pubkey() for key in keys if isinstance(key, NullSigner)}
        if modeled:
            # These private keys are unavailable to reviewers. Model only their
            # signer flags inside the private process, on the unchanged release
            # ELFs. A real local fee payer makes each transaction ID distinct.
            assert modeled <= {FOUNDER, ADJUDICATOR}
            keys.insert(0, self.local_fee_payer)
            message = Message.new_with_blockhash([ix], keys[0].pubkey(), blockhash)
            tx = Transaction.new_unsigned(message)
            tx.partial_sign(keys, blockhash)
            required = message.account_keys[:message.header.num_required_signatures]
            assert tx.verify_with_results() == [key not in modeled for key in required]
            self.vm.with_sigverify(False)
            try:
                result = self.vm.send_transaction(tx)
            finally:
                self.vm.with_sigverify(True)
        else:
            assert self.vm.get_sigverify()
            tx = Transaction.new_signed_with_payer([ix], keys[0].pubkey(), keys, blockhash)
            result = self.vm.send_transaction(tx)
        self.last_wire_bytes = len(bytes(tx))
        failed=isinstance(result,FailedTransactionMetadata)
        if expect_ok==failed:
            raise AssertionError(f'expected success={expect_ok}, result={result}')
        return result
    def start(self,n=1,expect_ok=True):
        return self.call('core','start_round',{'round_id':n},
                         {'payer':self.pk['keeper'],'round':self.round(n),'rewards':self.rewards(n)},['keeper'],expect_ok)
    def buy(self,role='alice',quantity=1,n=1,expect_ok=True,max_cost=2**64-1,beneficiary=None,extra=()):
        return self.call('core','buy',{'round_id':n,'quantity':quantity,'max_cost':max_cost,'beneficiary':beneficiary},
                         {'buyer':self.pk[role],'round':self.round(n),'rewards':self.rewards(n),'position':self.position(role,n)},
                         [role],expect_ok,extra)
