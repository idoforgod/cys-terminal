#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""javis_step_odds.py - how often does a chain of steps finish right, and does it need gates?

Arithmetic only (no model call, no network): a chain of n steps, each right with probability p and NOT checked
in between, is right p ** n of the time. With a check after each step that catches a failed step with
probability c and retries it once, a step is right p + (1 - p) * c * p of the time.

  javis_step_odds.py --p 0.9 --steps 10 [--target 0.9] [--catch 0.9] [--json]

Verdict (thresholds are OURS - this tool's defaults, not a published figure):
  AGENT      the ungated chain meets the target
  ADD-GATES  only the gated chain meets the target - put a check after each step
  SPLIT      even the gated chain misses it - shorten the chain or raise p
Primary source (Anthropic, "Building effective agents", 2024-12-19): autonomy brings "the potential for compounding
errors"; "we recommend finding the simplest solution possible, and only increasing complexity when needed". It gives
no success numbers; the 90 %/35 % pair often quoted is an illustration of the arithmetic above.
Exit: 0 for valid input, 2 for bad input (no verdict is printed).
"""
import argparse
import json
import math
import sys

DEFAULT_TARGET = 0.9   # ours
DEFAULT_CATCH = 0.9    # ours
MAX_STEPS = 100000
REL = 1e-12            # S1 FIX 1 M6: ONE relative tolerance for every "meets the target" comparison

PRIMARY = ('primary: Anthropic, "Building effective agents" (2024-12-19) - "compounding errors"; '
           '"finding the simplest solution possible, and only increasing complexity when needed"')


def chain(p, n):
    return p ** n


def gated_step(p, catch):
    return p + (1.0 - p) * catch * p


def meets(value, target):
    """value meets target within a RELATIVE tolerance: binary round-off (.7 ** 2 = 0.48999999999999994 against .49)
    still meets, while 0 never meets a positive target however small (an absolute tolerance made 0 meet 1e-13)."""
    if target <= 0.0:
        return True
    return value >= target * (1.0 - REL)


def max_steps(p, target):
    """Longest ungated chain that still meets the target (None = unlimited)."""
    if p >= 1.0 or target <= 0.0:
        return None
    if p <= 0.0 or not meets(p, target):
        return 0
    # chain(p, n) never grows with n, so the answer is the last n that meets the target. S1 FIX 1 M6: a bounded
    # search (the old count-up loop never ended once the tolerance let 0 meet the target): lo meets, hi does not.
    lo = 1
    hi = max(2, int(math.log(target) / math.log(p)) + 2)
    for _ in range(128):                    # doubling: p ** (2 ** 128) is 0.0 for every p < 1
        if not meets(chain(p, hi), target):
            break
        lo, hi = hi, hi * 2
    else:
        return None                         # unreachable for 0 < p < 1 (see above); never a wrong count
    for _ in range(256):                    # bisection: at most log2(hi) steps, hi < 2 ** 200 here
        if hi - lo <= 1:
            break
        mid = (lo + hi) // 2
        if meets(chain(p, mid), target):
            lo = mid
        else:
            hi = mid
    return lo


def verdict(p, n, target, catch):
    if meets(chain(p, n), target):
        return "AGENT"
    if meets(chain(gated_step(p, catch), n), target):
        return "ADD-GATES"
    return "SPLIT"


def _unit(text):
    v = float(text)
    if math.isnan(v) or not (0.0 <= v <= 1.0):
        raise ValueError(text)
    return v


def main(argv=None):
    ap = argparse.ArgumentParser(prog="javis_step_odds.py", description=__doc__.split("\n")[0])
    ap.add_argument("--p", required=True, help="success probability of one step, 0..1")
    ap.add_argument("--steps", required=True, help="number of steps in the chain, 1..%d" % MAX_STEPS)
    ap.add_argument("--target", default=str(DEFAULT_TARGET), help="required end-to-end success (ours: 0.9)")
    ap.add_argument("--catch", default=str(DEFAULT_CATCH), help="chance a check catches a failed step (ours: 0.9)")
    ap.add_argument("--json", action="store_true")
    a = ap.parse_args(argv)
    try:
        p, target, catch = _unit(a.p), _unit(a.target), _unit(a.catch)
        n = int(a.steps)
        if str(n) != a.steps.strip() or not (1 <= n <= MAX_STEPS):
            raise ValueError(a.steps)
    except ValueError:
        print("bad input: --p, --target and --catch in 0..1; --steps a whole number 1..%d" % MAX_STEPS)
        return 2
    ungated, gs = chain(p, n), gated_step(p, catch)
    gated = chain(gs, n)
    ms = max_steps(p, target)
    v = verdict(p, n, target, catch)
    if a.json:
        print(json.dumps({"p": p, "steps": n, "target": target, "catch": catch, "ungated": ungated,
                          "gated_step": gs, "gated": gated, "max_ungated_steps": ms, "verdict": v,
                          "thresholds_source": "ours", "primary": PRIMARY}, ensure_ascii=False))
        return 0
    print("ungated  %.1f %%  (%g ^ %d, no check between steps)" % (100 * ungated, p, n))
    print("gated    %.1f %%  (per step %.4g: a check after each step catches %g %% of failures, one retry)"
          % (100 * gated, gs, 100 * catch))
    print("longest ungated chain that meets the target: %s" % ("unlimited" if ms is None else "%d steps" % ms))
    print("verdict  %s" % v)
    print("thresholds: target %g %% and catch %g %% are ours (this tool's defaults), not a published figure"
          % (100 * target, 100 * catch))
    print(PRIMARY)
    return 0


if __name__ == "__main__":
    sys.exit(main())
