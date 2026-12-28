#!/usr/bin/env python3
"""Reproducible verifier for Repomap pure-Silex PageRank/pack/hash kernel (120,000 live .so checks)."""

import ctypes, os, random, subprocess, tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
SRC = os.path.join(HERE, "rank_pack.sx")
SILEXC = os.environ.get("SILEXC", "silexc")
FNV_PRIME = 1099511628211
U64_MASK = (1 << 64) - 1


def main():
    rng = random.Random(0x2E90_449_2026)
    with tempfile.TemporaryDirectory() as td:
        lib_a = os.path.join(td, "librm.a")
        lib_so = os.path.join(td, "librm.so")
        wasm = os.path.join(td, "rm.wasm")
        bin_p = os.path.join(td, "rm.o")
        cert = os.path.join(td, "rm.sxcert")

        print(subprocess.run([SILEXC, "build", SRC, "--target", "x86_64-linux", "--emit", "staticlib", "--prove", "--tv", "-o", lib_a], text=True, capture_output=True, check=True).stdout.strip())
        print(subprocess.run([SILEXC, "build", SRC, "--emit=wasm", "--prove", "-o", wasm], text=True, capture_output=True, check=True).stdout.strip())
        subprocess.run([SILEXC, "wcet", SRC], check=True)
        subprocess.run([SILEXC, "build", SRC, "--emit=obj", "-o", bin_p], check=True)
        subprocess.run([SILEXC, "cert", "emit", SRC, "--artifact", bin_p, "-o", cert], check=True)
        verify = [SILEXC, "cert", "verify", cert, "--source", SRC, "--artifact", bin_p]
        subprocess.run(verify, check=True)
        with open(cert, "r+b") as f:
            f.seek(-1, os.SEEK_END)
            last = f.read(1)[0]
            f.seek(-1, os.SEEK_END)
            f.write(bytes([last ^ 1]))
        if subprocess.run(verify, capture_output=True).returncode == 0:
            raise AssertionError("accepted modified certificate")
        subprocess.run(["gcc", "-shared", "-nostdlib", "-Wl,--whole-archive", lib_a, "-Wl,--no-whole-archive", "-o", lib_so], check=True)

        lib = ctypes.CDLL(lib_so)
        u64 = ctypes.c_uint64
        b = lambda name, k: setattr(getattr(lib, name), "argtypes", [u64]*k) or setattr(getattr(lib, name), "restype", u64) or getattr(lib, name)
        f_tp, f_co, f_up, f_cv = b("rm_pr_teleport",2), b("rm_pr_contrib",3), b("rm_pr_update",3), b("rm_pr_converged",3)
        f_ss, f_tf, f_pa, f_br = b("rm_symbol_score",4), b("rm_tokens_fit",3), b("rm_pack_accept",5), b("rm_budget_remaining",2)
        f_et, f_pn, f_tr, f_fnv = b("rm_estimate_tokens",1), b("rm_path_sep_norm",1), b("rm_is_traversal_pair",2), b("rm_fnv1a_step",2)

        total = 0
        for _ in range(10_000):
            dm, nc = rng.randrange(0, 1_000_001), rng.randrange(1, 10_000_001)
            if not (f_tp(dm, nc) == (1_000_000 - dm) // nc):
                raise AssertionError
            rk, osum = rng.randrange(0, 1_000_000_001), rng.randrange(1, 100_000_001)
            ew = rng.randrange(0, osum + 1)
            if not (f_co(rk, ew, osum) == (rk * ew) // osum):
                raise AssertionError
            bm, inc = rng.randrange(0, 1_000_001), rng.randrange(0, 10_000_001)
            if not (f_up(bm, dm, inc) == bm + (dm * inc) // 1_000_000):
                raise AssertionError
            om, nm, ep = rng.randrange(0, 10_000_001), rng.randrange(0, 10_000_001), rng.randrange(0, 1000)
            if not (f_cv(om, nm, ep) == int(abs(nm - om) <= ep)):
                raise AssertionError
            pm, mm, it, pen = rng.randrange(0, 10_000_001), rng.randrange(0, 10_000_001), rng.randrange(0, 2), rng.randrange(0, 10_001)
            g = pm + mm
            if not (f_ss(pm, mm, it, pen) == (g - (g * pen) // 10_000 if it else g)):
                raise AssertionError
            u, tok, bud = rng.randrange(0, 100_000), rng.randrange(0, 10_000), rng.randrange(0, 100_000)
            if not (f_tf(u, tok, bud) == int(tok > 0 and u <= bud and tok <= bud - u)):
                raise AssertionError
            sc, ms = rng.randrange(0, 1000), rng.randrange(0, 1000)
            if not (f_pa(u, tok, bud, sc, ms) == int(sc >= ms and tok > 0 and u <= bud and tok <= bud - u)):
                raise AssertionError
            if not (f_br(bud, u) == max(0, bud - u)):
                raise AssertionError
            bl = rng.randrange(0, 1_000_000_001)
            if not (f_et(bl) == (0 if bl == 0 else ((bl - 1) // 4) + 1)):
                raise AssertionError
            bv = rng.randrange(0, 256)
            if not (f_pn(bv) == (47 if bv == 92 else bv)):
                raise AssertionError
            b0, b1 = rng.randrange(0, 256), rng.randrange(0, 256)
            if not (f_tr(b0, b1) == int((b0 == 46 and b1 == 46) or b0 == 0 or b1 == 0)):
                raise AssertionError
            h64 = rng.randrange(0, 1 << 64)
            norm = 47 if bv == 92 else bv
            if not (f_fnv(h64, bv) == (((h64 ^ norm) * FNV_PRIME) & U64_MASK)):
                raise AssertionError
            total += 12

        print(f"REPOMAP_SILEX_PARITY_OK checks={total} fns=12")


if __name__ == "__main__":
    main()
