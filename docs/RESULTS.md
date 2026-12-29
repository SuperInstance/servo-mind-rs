# Simulation results

The theory in [servo-mind-theory](https://github.com/SuperInstance/servo-mind-theory)
makes empirical claims. The fleet's own audit,
[dog-food-audit](https://github.com/SuperInstance/dog-food-audit), lists ten
of them as testable and records every one as *pending*. This crate ships four
deterministic simulations that test the four claims a single library can
test, and this page reports what they found, whether or not it supports the
theory.

Everything here is reproducible: each simulation is seeded, so it prints the
same numbers on every machine. Run them from the repository root with
`cargo run --release --example <name>`.

The numbers below were produced with `servo-mind` 0.2.0. They differ from the
0.1.0 numbers because 0.2.0 fixed the evaporation model, a defect found by
building the model router in `examples/router.rs`: **evidence now evaporates
on every tick, whether or not the tile is in use.** In 0.1.0 a tile's record
only faded while it sat unused, so a tile in constant use never forgot
anything and needed one failure for every past success before it lost rank.

## How to read the experiments

All four use the same toy world. An **arm** is an action with a hidden
success rate. A policy picks an arm through a store, uses it, and (usually)
records whether it worked. The policy chooses the arm whose tile is most
trusted, except that with some probability it tries an arm at random. Every
50 uses it runs its housekeeping (a sweep, or a servo cycle), and the clock
advances once per use.

A toy world is not a fleet of language models. It is a place where the
comparison is exact. A result here is a fact about these policies on this
world; it is evidence about the theory, not proof of it. Each simulation
runs one seed: differences of a few percentage points between neighbouring
rows are within what another seed would move, and only differences of ten
points or more, or ones that repeat across experiments, should be read as
findings.

## 1. Does measuring outcomes make a system correct itself?

**Claim audited:** "the gap is self-knowledge" (rooms that measure the gap
between a claim and its outcome learn more, and correct faster when old
truths become false).

**Setup** (`sim_feedback`): six arms with rates from 5% to 90%. At use 1200
the rates are inverted, so the best arm becomes the worst. Four policies,
each with 10% random exploration.

| Policy | Overall | Before the change | First 400 uses after | Stale tiles |
|---|---|---|---|---|
| never records an outcome | 47% | 86% | 9% | 3 |
| records outcomes, never sweeps | **85%** | 86% | **78%** | 3 |
| records outcomes and sweeps | **85%** | 86% | **78%** | 1 |
| records outcomes, sweeps, servo | 80% | 86% | 47% | 2 |

"Stale" counts active tiles for arms whose true rate is now below 35%.

**What it shows.** A store that never records outcomes never corrects
itself: it keeps choosing the arm that used to be best, and its success rate
falls from 86% to 9% and stays there. That part of the claim holds
completely.

Recording outcomes is enough to correct, even without a sweep. Each outcome
deposits evidence and every tick evaporates some of it, so the old
favourite's thousand wins weigh less with every use and it loses rank within
about a hundred uses. In 0.1.0, when evidence only faded while unused, the
favourite was in constant use and never faded, and this row recovered no
better than the blind one (9%).

The sweep's contribution shows in the last column. Without it, the store
still holds three tiles for arms that are now bad; with it, one. Removing
them is what lets the gate treat a later retry as a rediscovery with a clean
record.

**Where the theory's own mechanism is slow.** The servo row recovered least
among the policies that record outcomes. While the store is healthy it moves
retention toward the top of its range, so the record of the arm in use grows
deeper than the default; when the world inverts, that deeper record takes
longer to turn. A deployment that expects sudden change should cap the
servo's retention range, as the router example does with
`with_retention_range([0.95, 0.99])`.

## 2. Is 1% evaporation the right default?

**Claim audited:** "evaporation at about 0.01 per tick is the right default"
(and the auditor's challenge: should the rate be dynamic?).

**Setup** (`sim_evaporation`): eight arms with rates from 20% to 90%,
inverted at use 1500. Seven fixed retention rates and the servo, which starts
at the default and adapts. "Recovery" is the success rate over the 400 uses
after the inversion.

| Policy | Overall | Before the change | Recovery | Arms still active |
|---|---|---|---|---|
| retention 1.000 (never forget) | 58% | 85% | 24% | 8 |
| retention 0.999 | 73% | 84% | 24% | 8 |
| retention 0.995 | 79% | 84% | 56% | 8 |
| retention 0.990 (default) | 78% | 77% | 70% | 8 |
| retention 0.970 | **82%** | **85%** | **73%** | 4 |
| retention 0.950 | 81% | 82% | 74% | 2 |
| retention 0.900 | 85% | 85% | 78% | 1 |
| servo, adaptive | 74% | 83% | 29% | 8 |

**What it shows.** The 1% default is not shown to be special. On this
world, 3% evaporation had the best overall success rate among the policies
that kept more than one arm, and it recovered from the change better than the
default (73% against 70%) while keeping half its arms. Both gaps are a few
points, below the ten-point band this page sets for reading a difference as
a finding, so the honest reading is that 1% is not *established* as the
right default — not that 3% is better. Faster forgetting also
removes arms: retention of 0.97 ended with four of eight arms, 0.95 with
two, and 0.90 with one. The 0.90 row looks best on paper, but a policy with
one arm is not choosing: it kept the arm that happened to be the best after
the inversion, and the same policy would have been stuck on the worst one if
the world had settled differently.

Never forgetting is the worst policy by far. Its recovery (24%) was as poor
as retention 0.999's: with a thousand-use memory, the 400 uses after the
change barely dent the old favourite's record.

**The servo did not beat the default.** It spent the healthy first half of
the run pushing retention toward 0.999, and after the inversion its recovery
(29%) matched the never-forget policies, for the same reason. It ended near
the default, but the change came too late to help. Experiment 1 shows the
same mechanism: the servo's healthy target is the slowest setting to recover
from. Capping the range is a deployment's lever, not a fix: on the
experiment 1 world, capping it at 0.995 changed the servo's overall rate by
a few points either way depending on the cap. The servo is a reasonable way
to keep a store inside a range it was already in; it is not a way to find a
better range, and the auditor's challenge stands: the best rate depends on
how fast the world changes.

## 3. Does replicability across rooms inflate confidence in false signals?

**Claim audited:** "if the same path works in several rooms it is real
structure", with the falsification test "plant known-false paths across many
rooms and measure whether replicability inflates confidence in them".

**Setup** (`sim_convergence`): a false claim is copied to N agents from one
source. A true claim is found independently by k agents. A majority vote and
the crate's `Convergence` tracker (three lineages, 60% agreement) each
report what they conclude.

| Copies of the false claim | Independent finds of the true one | Vote picks | Vote share | Convergence says |
|---|---|---|---|---|
| 100 | 2 | false | 98.0% | true, converged |
| 1,000 | 2 | false | 99.8% | true, converged |
| 1,000 | 3 | false | 99.7% | true, converged |
| 100 | 1 | false | 99.0% | not converged |
| any | 0 | false | 100% | not converged |

**What it shows.** Yes, replicability inflates a vote's confidence, and by
any amount: a thousand copies of a false claim beat two independent true
discoveries 99.8% to 0.2%. Convergence is immune to it because a copy shares
its source's lineage and does not count as independent. The two independent
discoveries are enough for convergence to prefer the true claim.

The last two rows are the honest cost. One independent discovery is not
convergence, and no amount of copying makes it so: the tracker reports "not
converged" where a vote reports certainty. An application that needs an
answer from a single source will not get it from this tracker, by design.

## 4. Is a 5:95 explorer-to-follower ratio optimal?

**Claim audited:** "the optimal explorer-to-follower ratio in the fleet is
about 5:95; any deviation reduces throughput".

**Setup** (`sim_explorer_ratio`): eight arms, outcomes recorded, sweep every
50 uses. Exploration rate is the probability of trying a random arm instead
of the most trusted one. The still world never changes; the changing world
inverts its rates at use 1500. The best possible rate is 90%.

| Explore rate | Still world | Changing world | Changing world, first 400 uses after |
|---|---|---|---|
| 0% | 81% | 76% | 43% |
| 1% | 81% | **84%** | **83%** |
| **5%** | 80% | 82% | 72% |
| 10% | **82%** | 78% | 70% |
| 20% | **83%** | 81% | 65% |
| 50% | 73% | 72% | 66% |

**What it shows.** On this world the claim holds. Every share from 0% to
20% scored within three points of the best in the still world, and 50% cost
ten: exploration is only worth a little. In the changing world the small
shares won: 1% and 5% were the best two rows. Exploring not at all cost
eight points there: a fleet that only follows finds out that the trail moved
late, through the sweep rather than through trying.

The share that did best right after the change was the smallest non-zero
one. With no exploration at all, a policy that has removed an arm can only
get it back through the sweep and the gate; with even 1%, the explorers
re-find the new best arm almost as fast as a 20% share does. The right share
depends on how expensive a wrong answer is compared with an exploration. The
crate's default is 5% because of this result, and it is a default, not a
law: on this world 1% would have done as well.

## 5. What building a real example found

The four experiments are toy worlds. `examples/router.rs` is an attempt at
the kind of thing the crate is for: a model router that learns which model
to use for each kind of task, with a provider that degrades for 2,000 of
6,000 requests. Building it found three problems the toy worlds had hidden,
and each one changed the crate.

| Router | Accepted | Before | During the outage | After | Cost per 1,000 requests |
|---|---|---|---|---|---|
| always the frontier model | 65% | 91% | 14% | 91% | $90.00 |
| servo-mind | **80%** | 80% | **78%** | 81% | **$26.91** |

1. **A tile in constant use never forgot.** The first version of the router
   served the failing model for the whole outage, exactly like the fixed
   router. The cause was evaporation that only ran while a tile was unused:
   the frontier model's tile was in use on nearly every request, so its
   record never faded and its 475 earlier wins still outweighed 400 fresh
   failures. Evidence now evaporates on every tick, and every event is a
   tick, so the frontier model lost rank within about a hundred requests.
2. **A job with one tile has nothing to fall back on.** Models that were not
   being used went stale and were swept, so when the frontier model failed
   its job had no alternative, and the router kept serving it until the
   sweep discredited it. The store now reports such a job as an
   `Uncontested` blind spot, which the router answers from its catalog of
   models. The router also keeps a model the sweep just discredited out of
   its catalog for 500 requests: re-admitting it at once is a rediscovery
   with a clean record, and the router handed it the traffic straight back.
3. **A lucky start can outrank a stale record, and the crate keeps that
   property on purpose.** Ranked by its faded success rate, a fresh model
   with four wins from four uses can go ahead of a 180-and-20 model nobody
   has consulted in a while, because each record fades with its own age.
   (At equal fade the long record wins: 181/202 against 5/6.)
   That cost the router eleven points before the outage, most of it while
   the records were still shallow: the small model, the cheapest and the
   worst, kept winning its early explorations. The obvious fix,
   ranking by the lower bound of each tile's credible interval, was tried
   and reverted: with it, a good model that failed its first try was never
   tried again unless exploration happened to pick it, and on the
   experiment 1 world that cost more than the lucky starts did. Evaporation
   bounds the damage instead: a streak fades like any other evidence.
   [`Tile::lower_bound`] is public for applications that want the
   conservative order and are willing to explore enough to pay for it.

The last column is the other side of the same coin. The router sends work
to the cheap models whenever they have earned it, and paid less than a third
of what the fixed router did. The cost is after the provider recovered: the
router took a while to trust the frontier model again, because it only
retries a cooled-down model through exploration, and it accepted 81% of
requests in that phase against the fixed router's 91%.

## Summary

| Claim | Verdict on this evidence |
|---|---|
| Measuring outcomes is what lets a system correct itself | Supported. Never measuring outcomes means never correcting. With per-tick evaporation, measuring alone corrects; the sweep clears the remains. |
| The sweep matters | Supported, for a different reason than before: it removes tiles the evidence has turned against, so a retry starts clean. |
| 1% evaporation is the right default | Not established. 3% scored four points higher here, which is inside this page's own noise band, and never forgetting was clearly worst. The servo did not beat the default. |
| Replicability across rooms inflates confidence in false signals | Supported for voting, and convergence avoids it. |
| A 5:95 explorer ratio is optimal | Consistent with this world: small shares beat large ones, and 1% to 5% were best in the changing world. |

## What was not tested

The audit's other claims need infrastructure this crate does not have: real
agents, real rooms, and a running fleet. They are "room gentrification"
(agent density), "sequential attractor locking", "a conservation law across
ecosystem boundaries", "desire overlap as kin identity", "Belyaev's single
criterion", and "purposeless room atrophy". They remain open.

All four worlds here are small, stationary between changes, and invert all
at once. Worlds that drift gradually, or in which only some arms change,
may rank the policies differently.
