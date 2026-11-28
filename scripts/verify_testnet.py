#!/usr/bin/env python3
"""Verify MTT V1's original Testnet installations and the currently active bytes."""
import argparse
import base64
import hashlib
import json
import struct
import sys
import time
from datetime import datetime, timezone
from pathlib import Path
from urllib.error import HTTPError, URLError
from urllib.request import Request, urlopen

from solders.pubkey import Pubkey
from solders.transaction import VersionedTransaction

ROOT = Path(__file__).resolve().parents[1]
RPC = "https://api.testnet.solana.com"
GENESIS = "4uhcVJyU9pJkvQyS88uRDiswHXSCkY3zQawwpjk2NsNY"
LOADER = Pubkey.from_string("BPFLoaderUpgradeab1e11111111111111111111111")


def require(condition, message):
    if not condition:
        raise ValueError(message)


def rpc(method, params):
    payload = json.dumps({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}).encode()
    request = Request(RPC, data=payload, headers={"Content-Type": "application/json"})
    for attempt in range(4):
        try:
            with urlopen(request, timeout=20) as response:
                obj = json.load(response)
        except HTTPError as err:
            if attempt == 3 or err.code not in (429, 502, 503, 504):
                raise
            retry = err.headers.get("Retry-After", "")
            time.sleep(min(20, int(retry)) if retry.isdigit() else 2 ** attempt)
            continue
        if "error" in obj:
            raise ValueError(f"{method}: {obj['error']}")
        return obj["result"]


def binary(field):
    require(isinstance(field, list) and len(field) == 2 and field[1] == "base64", "Expected base64 encoding")
    return base64.b64decode(field[0], validate=True)


def verify_installation(record):
    signature = record["signature"]
    receipt = rpc("getTransaction", [signature, {
        "encoding": "base64", "commitment": "finalized", "maxSupportedTransactionVersion": 0
    }])
    require(receipt is not None, f"Historical finalized transaction unavailable: {signature}")
    require(receipt["meta"]["err"] is None and receipt["slot"] == record["deployment_slot"],
            "Installation transaction failed or landed in a different slot")
    tx = VersionedTransaction.from_bytes(binary(receipt["transaction"]))
    require(str(tx.signatures[0]) == signature and all(tx.verify_with_results()), "Invalid deployment signatures")
    keys = tx.message.account_keys
    deploy = [ix for ix in tx.message.instructions
              if keys[ix.program_id_index] == LOADER and ix.data[:4] == struct.pack("<I", 2)]
    require(len(deploy) == 1, "Expected one DeployWithMaxDataLen instruction")
    ix = deploy[0]
    require(len(ix.accounts) == 8 and ix.data[4:] == struct.pack("<Q", record["allocated_payload_bytes"]),
            "Wrong install account count or ProgramData allocation")
    accounts = [str(keys[i]) for i in ix.accounts]
    require([accounts[1], accounts[2], accounts[7]] == [
        record["programdata"], record["program"], record["authority"]
    ], "Install instruction targeted a different ProgramData, program, or authority")
    return {
        "signature": signature, "slot": receipt["slot"],
        "block_time_utc": datetime.fromtimestamp(receipt["blockTime"], timezone.utc).isoformat(),
        "signatures_verified": len(tx.signatures),
    }


def verify_active(record, program, programdata, elf_dir):
    require(program is not None and programdata is not None, "Missing program or ProgramData account")
    require(program["executable"] and not programdata["executable"]
            and program["owner"] == programdata["owner"] == str(LOADER),
            "Program or ProgramData has the wrong owner or executable flag")
    program_id = Pubkey.from_string(record["program"])
    canonical, _ = Pubkey.find_program_address([bytes(program_id)], LOADER)
    require(str(canonical) == record["programdata"]
            and binary(program["data"]) == struct.pack("<I", 2) + bytes(canonical),
            "Program does not point to its canonical ProgramData")
    data = binary(programdata["data"])
    require(len(data) >= 45 and data[:4] == struct.pack("<I", 3), "Invalid ProgramData header")
    slot = int.from_bytes(data[4:12], "little")
    require(slot == record["deployment_slot"], f"Active deployment slot {slot} differs from the original installation")
    require(data[12:45] == bytes([1]) + bytes(Pubkey.from_string(record["authority"])),
            "Upgrade authority differs from the retained Testnet authority")
    size = record["elf_bytes"]
    payload = data[45:]
    require(len(payload) == record["allocated_payload_bytes"] and 0 < size <= len(payload),
            "ProgramData allocation or ELF length differs")
    elf, padding = payload[:size], payload[size:]
    digest = hashlib.sha256(elf).hexdigest()
    require(elf.startswith(b"\x7fELF") and digest == record["elf_sha256"] and not any(padding),
            "Active ELF or trailing zero padding differs from the recorded artifact")
    result = {
        "programdata": str(canonical), "authority": record["authority"], "slot": slot,
        "elf_bytes": size, "elf_sha256": digest, "zero_padding_bytes": len(padding),
        "allocated_payload_sha256": hashlib.sha256(payload).hexdigest(),
    }
    if elf_dir is not None:
        name = f"mtt_{record['artifact']}.so"
        require((elf_dir / name).read_bytes() == elf, f"Local {name} differs from the on-chain ELF")
        result["local_elf_matches"] = True
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--elf-dir", type=Path, help="also compare local mtt_core.so and mtt_verifier.so")
    args = parser.parse_args()
    records = json.loads((ROOT / "evidence/testnet-deployments.json").read_text())
    require(rpc("getGenesisHash", []) == GENESIS, "Unexpected cluster genesis hash")
    addresses = [r[k] for r in records for k in ("program", "programdata")]
    snapshot = rpc("getMultipleAccounts", [addresses, {"encoding": "base64", "commitment": "finalized"}])
    result = {"cluster": "testnet", "genesis": GENESIS, "commitment": "finalized",
              "observed_slot": snapshot["context"]["slot"], "programs": {}}
    success = True
    for i, r in enumerate(records):
        out = {"program": r["program"]}
        result["programs"][r["artifact"]] = out
        for name, check in (
            ("installation", lambda: verify_installation(r)),
            ("active", lambda: verify_active(r, snapshot["value"][2*i], snapshot["value"][2*i+1], args.elf_dir)),
        ):
            try:
                out[name] = check()
            except (OSError, ValueError, KeyError, IndexError, URLError) as err:
                success = False
                out[name] = {"error": str(err)}
    print(json.dumps(result, indent=2))
    return 0 if success else 1


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (OSError, ValueError, KeyError, IndexError, URLError) as err:
        sys.exit(f"Testnet verification failed: {err}")
