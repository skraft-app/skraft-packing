# Experiments

Every idea tried on the solvers, kept or dropped, with what the bench measured and what was
decided. Newest last. A kept idea names its commit; a dropped one its `attempt/…` branch (one
commit, its message giving the measures) when its code was worth keeping. How to measure:
[CLAUDE.md](../CLAUDE.md#experiments); the solvers as they are: [the design](model/packing.md).

Measures: `excess` is the solutions' cost or bins over the reference (the best known value, else our
lower bound), in all or as a share; `=ref` the instances at the reference; on the real cut lists
(`ocl-sheets`), the largest offcut and the saw cuts against OpenCutList's (PackingSolver's)
solutions. Times are means per instance and were often taken on a loaded machine: trust their order,
not their digits.

## Open

What is left to do, with where it stands; an entry below says how it came to stand there.

- **New solvers: « Rectangle » and « Imbriqué »** (Skraft's
  [0067](https://github.com/skraft-app/skraft/blob/main/docs/decisions/0067-presets-and-action-boxes.md)):
  rectangles placed freely on a sheet, not cut through (a CNC, a laser), and the parts' true
  outlines nested, turned and mirrored as allowed. Here beside the bars' and the guillotine's,
  each with its decision before its solver ([0001](decisions/0001-our-own-solver-measured-against-packingsolver.md)'s
  step 3: « Imbriqué » on `jagua-rs` / `sparrow` until its decision says otherwise); Skraft
  offers a type only once its solver exists. « Rectangle »:
  [0003](decisions/0003-rectangle-guillotine-plans-first.md), accepted: the guillotine
  solutions, given as placements, meet 0001's thresholds on 185 real lists laid freely (182 at
  OpenCutList's cost; the offcuts, step 2, not measured yet). The search laying parts freely, for both (a skyline after PackingSolver's, extended to trapezoids, or
  `jagua-rs` / Sparrow), is 0004's, to decide by measure on nesting cut lists harvested from
  OpenCutList as `irregular`. « Imbriqué » in Skraft also needs the parts' outlines from it. The
  largest open work.
- **Dense sheets**: the search over strips (`sheet/guillotine/strips.rs`) takes one sheet fewer where it
  can; one real cut list of 210 still takes one too many (92 % full in OpenCutList's solution). At
  as many sheets, the waste is gathered on the last one, but the largest offcut is still smaller
  than OpenCutList's on 55 of 210 real lists (larger on 24, seed 1). The search has not been
  tried for one sheet's layout in the polish, nor with several formats.
- **Bars**: 4 of Falkenauer T's 80 stay one bar above, the triplets' search out of budget; bars
  to fill exactly other than by threes have no such search. The settings' race found nothing
  better, before the corpus grew from 2 real bar cut lists to 51, all at OpenCutList's cost.
- **Proofs**: 5 of the 47 real sheet cut lists stay unproven (bound one sheet below), searching
  to the stall, under a second each; an LP-type bound (column generation) would prove them —
  comfort more than gain. The exact one-sheet proof costs too much (`attempt/one-sheet-proof`).
- **The corpus**: 261 distinct real cut lists (210 sheet, 51 bar) from 51 projects. The 51 bar
  lists have one stock type each: several formats and offcuts on the shelf would judge what the
  literature cannot.
- **The bars' references**: Scholl, Schwerin and Wäscher are judged against our lower bound,
  their optima being known (BPPLIB): loaded as best known values, the bench would tell their true
  gap, smaller than it says.
- **Solution stability**: named among the workshop criteria at the start (a small change of the cut
  list should not reshuffle the whole solution), never defined nor measured.

## 2026-11-30 — Baseline

FFD/BFD on bars, Jylänki's guillotine greedy × 108 settings on sheets, no kerf
(448c5a4, 9d5fa88).

| set | n | ref | = ref | +1 | +2… | excess | mean ms |
|---|---|---|---|---|---|---|---|
| linear-falkenauer-u | 80 | bound | 6 | 25 | 49 | 1.30 % | 0.18 |
| linear-falkenauer-t | 80 | bound | 0 | 0 | 80 | 14.21 % | 0.06 |
| linear-scholl-1 | 720 | bound | 400 | 225 | 95 | 0.63 % | 0.06 |
| linear-scholl-2 | 480 | bound | 236 | 125 | 119 | 3.85 % | 0.02 |
| linear-scholl-3 | 10 | bound | 0 | 0 | 10 | 7.39 % | 0.02 |
| linear-schwerin-1 | 100 | bound | 0 | 100 | 0 | 5.56 % | 0.01 |
| linear-schwerin-2 | 100 | bound | 0 | 56 | 44 | 6.68 % | 0.01 |
| linear-wascher | 17 | bound | 0 | 17 | 0 | 5.78 % | 0.01 |
| linear-gschwind | 240 | best | 1 | 0 | 239 | 1.08 % | 7.50 |
| sheet-uo | 500 | best | 357 | 137 | 6 | 2.06 % | 2.05 |
| sheet-ur | 500 | best | 370 | 125 | 5 | 1.93 % | 3.69 |

## 2026-11-30 — Bars: sequential value correction and exchanges — kept

Belov and Scheithauer's SVC with a bounded knapsack, then exchanges emptying bars (c37c42e).
Excess: falkenauer-u 1.30 → 0.01 %, falkenauer-t 14.21 → 1.26 %, scholl-1 0.63 → 0.27 %,
scholl-2 3.85 → 0.16 %, scholl-3 7.39 → 1.44 %, schwerin-1 5.56 → 0.06 %, schwerin-2 6.68 →
1.72 %, wascher 5.78 → 2.38 %, gschwind 1.08 → 0.15 %. Falkenauer T (triplets filling a bar
exactly) stays one bar above on 78 of 80: the exchanges only fill a bar more or keep it as full.

## 2026-11-30 — Sheets: ruin and recreate — kept

Over the best greedy, a budget of 5 M pieces laid (0e6eb42). UO 357 → 436 at the best known,
2.06 → 0.88 %; UR 370 → 455, 1.93 → 0.64 %; every miss +1.

## 2026-11-30 — Sheets: lower bound — kept

Martello-Vigo projections, L2(p, q), Fekete-Schepers dual feasible functions (3fea086). The
bound reaches the best known on 390/500 (UO), 397/500 (UR); of the misses, 59/64 and 37/45 are
+1 over a proven optimum.

## 2026-11-30 — Sheets: stop after attempts without progress — kept

(b506550) With the 5 M budget binding first, a stall of 10 000 changes nothing (UO 436, UR
454); 2 000 loses 10 instances per set for ~10 % time, 500 ~30 for ~60 %. Kept at 10 000.

## 2026-11-30 — Sheets: anytime tree search — dropped

An iterated beam over solutions built piece by piece in the free rectangles (all fitting ones, both
splits), guided by dead waste per area laid, pruned by the bound. Zero instance gained on 1000,
time ×5-10; alone it never beat the greedy, even at 200 M children (Class_02 40_1: 895/900 area
on one sheet, it finds 2). A real gain needs Fontan's structure (canonical stage-by-stage
positions, dominance, his guide), not a generic beam. Branch `attempt/tree-search`.

## 2026-11-30 — Workshop criteria (decision 0002) — kept

Cut tree and one trim (0521174): UO 442, UR 460 at the best known (the free nodes' order
changed the ties); ~5-25 % more CPU than placements. Stages 2/3/unlimited, first cuts, recut
(9ac4998): 3NHO 416 / 84 +1, 1.16 %; 3NHR 423 / 77, 1.10 %. Stock at a cost (a810f14) and
offcuts kept (74448e9): literature unchanged (one format, nothing kept).

## 2026-11-30 — Several formats at a cost: Cintra's sets — measured

(e594f39) 12 gcut instances each, 3 formats priced at their area, 2 stages: 0/12 at the best
known, +13.7 % (2NHO), +12.5 % (2NHR) in cost. Unlimited stages still +10.8 %: not the stages.
Cutting-stock instances (10-50 kinds, 590-2751 pieces, hundreds of sheets): the ruin and
recreate re-lays one sheet at a time and its budget is gone before it moves.

## 2026-11-30 — Sheets: sequential value correction by patterns — kept

Strips → stacks → piles, a strip by best value per depth, the knapsack shared with the bars
(8e47aca): Cintra 2NHO +13.7 → +3.8 %, 2NHR +12.5 → +3.5 %; 200 passes and 5× budget only
reach +3.4 % for +45 % time. Strips chosen at once, a knapsack over the best strip per depth
(19c4c95): 2NHO +1.33 %, 2NHR +1.08 %, same time.

## 2026-11-30 — Mixed stacks — partly kept

Three-stage homogeneous sets with copies added to the bench (00fe7d2: 3HAO Cintra 12, Imahori
60; 3HVO Alvarez 20, others 30). A mixed stack per width (a knapsack across for every width):
Alvarez 15 → 19/20 at best, but Imahori 186 → 295 sheets in excess, its budget starved (152 at
5.2 s with 5×). Kept: a one-kind pile topped up with narrower pieces (f18b23d): 3h-cintra
65 → 55, Imahori 186 → 170, Alvarez 5 → 3, others 2 → 1; time +10-20 %.

## 2026-11-30 — Unlimited stages: refill the wastes — kept, small

The same sets in unlimited stages (bf7563d): barely better than three stages. The chosen
pattern's wastes refilled by strip layouts, two levels (66d1434): Imahori 167 → 165, Alvarez
2 → 1. Refilling every candidate starved the budget (Imahori 171); turning the top-up off was
worse (Cintra 68). On these sets unlimited ≈ three stages: the gap is in the pricing.

## 2026-11-30 — Pricing: the power charging a sheet to its pieces — kept

Diagnosis (gcut8d, +24 sheets): every pass ended with the largest kind in half-empty patterns
by the dozen (84 sheets at 54 %): a power of 1-1.15 left the large pieces for the end. Power
1.5: 3h-cintra 55 → 12 but Imahori 170 → 178; 2.0: 9 / 228; drawn 1-1.5: 24 / 119; 1-2:
8 / 149; 1-3: 15 / 210. Kept: swept 1 → 2 over 10 passes, then the best solution's ± 0.15
(e4f9793): 3h total 229 → 139 sheets in excess, Cintra 2N +0.85 / +0.86 %. Bars (afd0521):
top 2 was worse (Gschwind 416 → 453), top 1.3 kept: Gschwind 416 → 346, Falkenauer T 78 → 76.

## 2026-12-01 — The last sheets dealt again — kept

The m least filled sheets (2-6) dealt to m − 1 by a depth-first search, each laid out by the
greedy (165d12c): UO 442 → 448, UR 460 → 461, 3NHO 416 → 421, 3NHR 423 → 429. m ≤ 4: 447 /
418; 10× budget and shuffled orders: nothing.

## 2026-12-01 — Exact one-sheet check in the last sheets' search — dropped

A complete search over guillotine normal patterns (kinds counted, memo per rectangle, stages,
recut, kerf, turns; a pinwheel refused), called when the greedy fails a sheet: ≤ 12 pieces:
UO 448 → 450, UR 461 → 460, 3NHO 421 → 420, time ×2-7 (21 s at most); ≤ 8 pieces: nothing, ×2.
The greedy is not the limit, which sheets are dealt is (a5a3127). Branch
`attempt/exact-sheet-check`.

## 2026-12-01 — Groups drawn by their waste — kept, small

Once the least filled fail, groups drawn at random by their waste (7129c5b): 200 draws UO
448 → 449, Imahori 120 → 118, but the whole budget spent when nothing frees (36 s); 50 kept
(Imahori 118). Re-dealing a few sheets is exhausted.

## 2026-12-01 — Real cut lists from OpenCutList — kept

Harvested through OpenCutList's own packing worker (246ad04, 8dd6289): 49 cut lists from 11
of 18 client models (47 sheet, 2 bar; 1-176 pieces; one format each), kept out of the
repository. 49/49 equal to OpenCutList in sheets, 43 proven by the bound; ≤ 75 ms against up to
4 s. Equal in sheets, what tells solutions apart is the offcuts and the cuts (ce6906d, a87e0d2):
ours +10 % cuts, the largest offcut −18 %, smaller on 46 of 47.

## 2026-12-01 — Largest offcut — kept

The far trims joined to the offcuts touching them, as OpenCutList's (f496b17); every offcut
kept by default for a workshop's list (4b248a5); each sheet polished: re-laid by the greedy's
settings and squeezed into the shortest band the greedy fits, the rest one offcut (15a3f48).
Largest offcut −18 → −1.7 % (smaller on 12, larger on 6), cuts +6.1 %. Tried: transposing for
the polish (no effect: the split rules are symmetric); stopping at the bound with offcuts to
keep (largest −4.0 %: the search matters).

## 2026-12-01 — Fewer cuts — kept

The polish also offers the value correction's strips and stacks and takes the fewest cuts
within 3 % of the best offcut value (5bbe4aa): cuts +6.1 → +5.1 %. Cuts per stage, ours / OCL:
229 / 158, 736 / 501, 454 / 676, recut 92 / 89 (cc22157): PackingSolver's sheets pile pieces.
Shelves, strips of stacks piling pieces no wider, a strip deep enough for the pieces as wide
(a4f0822): in the search's sheet check, cuts +3.8 % but time ×5; in the polish only (kept):
cuts +3.7 %, largest offcut −1.1 %.

## 2026-12-01 — Speed — kept

At the bound with offcuts to keep, the search ran to the full stall: 9.3 of 10.4 s. A stall of
300 there (0: offcuts −1.3 %; 300-3000: as full) and none for one sheet at the bound
(811ebff): mean 221 → 73 ms, the same solutions. Pieces no two of which share a sheet as a bound
(6be297a): proves 6 large pieces where the others said 5; 62 ms; UO proven 390 → 396, 3NHO
380 → 386.

## 2026-12-01 — Unproven lists: lower stall, proof on one sheet — dropped

A lower stall loses solutions: of 862 runs, 61 needed ≥ 1000 attempts without progress before their
last cheaper solution, 16 ≥ 3000, at most 8632: 10 000 stays. Proving "not on one sheet" by the
exact search (10 pieces, bound 1, solution 2): unknown at 200 000 rectangles, impossible at 1 M in
5.7 s, against 0.3-0.8 s for the search. Branch `attempt/one-sheet-proof`.

## 2026-12-01 — Dense sheets by shelves — dropped

On a sheet 85 % full (80 pieces), the shelves lay it out in 89 cuts (OpenCutList 93) but keep
0.76 of the search's offcut value; OpenCutList has both (93 cuts, largest offcut 0.272 against
our 0.240 m²). Every shelf variant to the polish, a best-fit variant, shelves squeezed in a
band: only 3 of 32 variants succeed, none with good offcuts; totals identical to the unit.
Dense sheets need a search over strips. Branch `attempt/dense-shelves`.

## 2026-12-01 — Automatic tuning of the sheets' settings — kept (the tool)

Eleven constants made settings, the same defaults and solutions (8d37890); the bench on half a set
(add2173); successive halving over 24 configurations × 2 seeds (cd8a83a). No configuration
beats the hand-tuned defaults: training 0.01129 against the best drawn's 0.01141, test 0.00879
against 0.00890. The defaults had been eliminated in the first round by four instances' noise.

## 2026-12-01 — Adaptive choice of moves (ALNS) — dropped

Ropke and Pisinger's roulette over four ruins (random pieces, pieces sized alike, another
sheet, the next least filled) and three recreates (largest, longest first, any order), scores
33 / 9 / 3. Whole training half, two seeds: fixed 0.01129, uniform 0.01202, adaptive 0.01195,
+6-7 % time. On 36 instances per set, random ruins with every recreate looked better (0.00588
against 0.00600); on the whole half 0.01148. The whole-sheet ruins hurt; varied recreates give
slightly better offcuts and cuts but lose sheets. Branch `attempt/alns`.

## 2026-12-01 — Automatic tuning of the bars' settings — kept (the tool), defaults unchanged

The power's sweep, top and jitter, the bars emptied and the sideways exchanges made settings
(85f763c), the same defaults: the same bars or cost on all 1829 instances. `packing-tune.py --problem bars`
(ee8d93c): 32 configurations × 2 seeds, 36 instances per set, then 16 on the whole training half (two
rounds only: small ones put the sheets' defaults out by luck). None beats the defaults:
0.0022302 against the best drawn's 0.0022330 (equal once rounded as the tool ranks them, its
tie then broken by time) — 553 passes, top 1.84, 6 bars emptied: Falkenauer T 77 → 75 bars in
excess but Gschwind 389 → 461, both seeds together. Nothing went to the test half. Raced
before the triplets below. Half the score is one real cut list, at the reference throughout.

## 2026-12-01 — Bars: triplets filling bars exactly — kept

(91838f8) A depth-first exact cover by triplets, when three pieces a bar leave no waste: the piece
with the fewest pairs completing it first, the pairs with the rarest piece first, restarts every
1000 nodes, 200 M groups looked at. Falkenauer T, at the bound: training 2 → 38 of 40 (both
seeds), test 2 → 38 of 40, so 4 → 76 of 80; about 6-8 times faster (loaded machine). Every other
set has the same bars or cost on each instance, training and test (default seed). In a prototype,
the longest piece first found 45 of 80, the most constrained one 56; on the 20 of 501 pieces,
the pairs by the longest second piece found 0-2, by the rarest 11-20. Its settings barely
differ (a few instances) and were not tuned further. The prototype ran on all 80 instances: on
this set, the test half is no independent confirmation. It only applies to one format without
limit and no waste at all: little is expected on real cut lists.

## 2026-12-01 — More real cut lists, bars among them — kept

99 models with a dimensional material, found in their files without opening them; backups among
them. 405 files written (307 sheet, 98 bar), 454 with the 49 there were; 9 groups had no stock
size. By identical input, 261 are distinct (210 sheet, 51 bar; the 49 were 44). Distinct lists,
the whole corpus (no split): bars 51/51 at OpenCutList's cost, 43 proven, with the triplets or
without; only 13 have 20 pieces or more, 18 have 5 or fewer: they hardly tell solvers apart.
Sheets 207/210 at OpenCutList's cost, 198 of its costs proven; the 3 others take one sheet more,
OpenCutList's solutions proven optimal there. Cuts +1.4 %, sum of the largest offcuts −1.3 %.
A cut list none of whose pieces fits a sheet made the sheets' solver panic, before this work
too: without pieces and with offcuts to keep, the ruin and recreate looked for a sheet to empty.
`solve_with` now returns the empty solution (573b17c); the 49 lists keep the same costs and workshop
figures.

The bench now skips the copies and splits the real cut lists by project (129ca83): 98 models make 51
projects; training 135 sheet and 25 bar lists, test 75 and 26. Earlier training and test
measures on real cut lists (the sheets' tuning and the ALNS trials among them) used the former
halves, copies included: not directly comparable. Of the 3 lists missed, 1 is in training, 2 in
test.

## 2026-12-01 — Sheets: a search over strips for one sheet fewer — kept

(243392d) An iterated beam over the pieces laid in strips, stacks and piles, after PackingSolver's
tree search (not the generic beam dropped above): a node wasting more behind its front than the
sheets aimed at can spare is dropped, twins are kept once, two guides in turn (the share wasted
over the mean piece area, the share alone), beam 32 doubling, 20 M children per sheet tried.
Run last, with one format, above the bound. Half the whole, two seeds, sheets saved (seed 1 /
2), none worse anywhere:

| set | training | test |
|---|---|---|
| UO | 3 / 5 | 7 / 8 |
| UR | 3 / 4 | 5 / 3 |
| 3NHO | 14 / 10 | 14 / 15 |
| 3NHR | 19 / 18 | 13 / 13 |
| Imahori | 0 / 1 | 1 / 1 |
| Alvarez | 0 / 0 | 1 / 1 |
| others | 0 / 0 | 2 / 2 |
| real cut lists | 1 / 1 | 1 / 2 |

3h-cintra does not move, nor do the sets of several formats, which it leaves alone. Mean excess
(literature and real lists weighing the same), both seeds: training 0.01252 → 0.00593, test
0.01990 → 0.00778. Of the 3 real lists one sheet above OpenCutList's, all seen while the search
was written, 2 are now at its cost: 1 of training, 1 of test; the third, of test, is not. Without
those 2 of test, test goes 0.00993 → 0.00445, its real lists 0.00228 → 0 (one saved with the
second seed only). Cuts and offcuts change only on lists that save a sheet, whose largest offcut
shrinks: in all, against OpenCutList's (seed 1), training −3.1 → −4.4 %, test +1.4 → −0.9 %.
Time, whole runs, two at once on a lightly loaded machine: training 676 → 974 s, test
649 → 997 s (both seeds); per set up to 2.5 times (the others' 15 test instances).

On training (seed 1, without the sets of several formats, time for the whole run): last, 20 M
0.00593, none worse, ×1.5; last, 5 M 0.00710, ×1.2; before the ruin and recreate, 20 M 0.00595
and 5 M 0.00712, each with one 3NHR instance worse. The first was kept before the test half ran.

## 2026-12-01 — Sheets: the waste gathered on the last sheet — kept

(e8b68af) On training (seed 1), 18.0 of the 19.4 m² of largest offcut lost to OpenCutList's
solutions were on solutions of two sheets or more: which pieces go together, more than how a sheet
is laid out. The search over strips, on as many sheets, with the last one's strips limited to an ever smaller
area, run after the polish; its last solution polished and kept if its offcuts are worth more.
Real cut lists only: the literature keeps no offcut, and its 1073 training instances have the
same results (both seeds). Against OpenCutList, training, seed 1 / 2:

| children | largest offcuts, sum | saw cuts | time |
|---|---|---|---|
| 0 | −4.4 / −4.5 % | +1.3 / +1.1 % | 1 |
| 2 M | −1.4 / −1.3 % | +0.3 / +0.1 % | 1.3 |
| 5 M | −1.2 / −1.0 % | −0.1 / 0.0 % | 1.8-1.9 |

0.5 M (seed 1): −1.8 %, 0.0 %; 10 M (seed 1): −1.1 %, −0.4 %, 2.6 times the time, out. 2 M kept,
before the test half ran: about 90 % of the offcuts' gain of 5 M, the search over strips having
already cost about 1.4 times on these lists. With 2 M, the largest offcut is larger than before
on 30 / 29 lists of 135, smaller on none. Test: −0.9 / −0.9 → +1.4 / +1.1 %, cuts +1.7 / +1.7 →
−0.5 / −0.5 %, 16 / 16 lists of 75 larger, none smaller; time 1.3-1.4 times. The same costs on
every list, both halves. The search now also takes a solution whose last piece uses up its budget.

## 2026-12-01 — Sheets: the search over strips made faster — kept

(55e3f5f) The profile: sorting the children (about 20 % of the whole run on the real
cut lists), hashing the nodes seen, allocating. Compact keys (guide, rank) sorted only as far as
the beam takes, in a stable sort's order; a quicker hash; the pieces left in one table, the
tables reused, the pieces' sizes worked out once. Neutral: on every sheet set, both halves, two
seeds, the same cost on all 2478 instances and the same workshop figures on the real cut lists.
Training, instructions then cycles, the new code's median of 4 runs against one run of the
old: 60 instances of 3NHO −31 %, −37 %; real cut lists −21 %, −25 %. CPU time of every sheet set,
both versions at once on a loaded machine: 1410 → 1153 s and 1413 → 1169 s (−18, −17 %), with
the conversion below.

Dropped: converting the areas to floats through 64 bits. Four alternated runs each: +0.8 % and
+0.5 % instructions (3NHO, real lists), +0.3 % and −1.0 % cycles, within the noise. Counting
instructions (`/usr/bin/time -l`) told versions apart on a loaded machine where times did not.

## 2026-12-01 — Sheets: the greedy's runs — kept

Counted in an instrumented copy, on samples of training: 69 (3NHR) to 95 % (Cintra 2NHR) of the
greedy's runs from `lay_out` repeated a failure of the same solve. Two changes:

- The failures remembered (c14770c), each whole, with its stock, counting its work again.
  Instructions: real cut lists −36 %, 60 instances of UO −43 %, 3NHO −44 %, 3NHR −45 %, 4 of
  Cintra 2NHR −30 %, 6 of Imahori −12 %.
- The sheets too full for a piece passed over, each slot's rectangle at hand (b77adaf), on top:
  Imahori −39 %, in unlimited stages −38 %, Cintra 2NHR −28 %, UO and real cut lists −1 %.

Neutral, both together: on every sheet set, both halves, two seeds, the same cost on all 2478
instances and the same workshop figures as before 55e3f5f. CPU time per seed, 55e3f5f included:
1410 / 1413 → 743 / 745 s, not run side by side, on a machine whose load varied: an order.

Peak memory (`peak memory footprint`), whole sets, one run each, before 55e3f5f / since / with
these: UO 338 / 696 / 700 MB, 3NHO 367 / 660 / 700, real cut lists 236 / 209 / 214, the others'
three stages 122 / 156 / 156. The failures add little (3NHR's first 60 of training, three runs
each: about 43 → 45 MB); the rise is 55e3f5f's, which was checked for its solutions and
instructions, not its memory. It varies between runs of one binary, up to 100 MB on UO.

**Corrected since**: the rise was not 55e3f5f's. These are the bench's whole process, hundreds
of solves in a row, and grow with their number; the version before it, run again on UO, gave
338, 400 and 1101 MB. What a solve holds, counted in the allocator, peaks at about 100 MB; from
before 55e3f5f to with these changes it rose 7 to 16 % (the memory entry below).

Not tried: skipping the second order when it gives the first's sequence (7 to 34 % of the runs,
likely mostly the failures above). Counted and left: a check of the areas before the first run
(0 to 5 %).

## 2026-12-01 — Sheets: less memory for the search over strips — kept

(bee9c8f) Looked into for a rise that was not there: the process's footprint on the
bench, which grows with the solves and varies threefold between runs of one binary (the
correction above). Counted instead in an allocator wrapped for the bench: the bytes in use, their
peak during each solve, a block being moved counted twice. It does not depend on what the
system keeps. The search's buffers made most of the peak, its children first: up to 60 MB of
the 88 they took at once on UO.

A child keeps its guide, rank, parent and how it is laid (120 → 24 bytes), its front worked out
again when the beam looks at it; a step takes 12 bytes instead of 24. Peak bytes of a solve,
greatest over the set, before 55e3f5f / at 3e64dc9 / with this: UO 95 / 101 / 30 MB, 3NHO
95 / 104 / 26, the others' three stages 56 / 65 / 30, real cut lists 62 / 68 / 29; mean over
UO 7.6 / 8.0 / 2.4, the real lists 4.3 / 4.5 / 1.7. Training, one run each: 2 to 3 % more
instructions, cycles 0 to −3 %. Neutral: every sheet set, both halves, two seeds, against
3e64dc9: the same cost on all 2478 instances, the same workshop figures; CPU time, all four
runs at once, 737 → 734 and 739 → 737 s.

## 2026-12-02 — Rectangle: the guillotine solutions as free ones — kept

Decision 0003's step 1 (9c9adbe, c490b62): `rectangle` lays the guillotine solver's solutions, no
limit of stages, as placements, and checks them as free ones. Against PackingSolver's best known
values without guillotine, Berkey and Wang, Martello and Vigo (seed 1, a loaded machine):
`rectangle-o` 450 of 500 at the reference, 50 one sheet above; `rectangle-r` 459, 41; none two
above. The bound reaches 404 and 407 of those values, against 396 and 397 of the guillotine's.

The real sheet cut lists harvested again by OpenCutList as `rectangle`, from the 45 models that
hold all the distinct sheet lists but backups and PackingSolver's bug models (196 files, 185
distinct; 5 mm spacing and 15 mm margin in most): 182 at OpenCutList's cost, both seeds, 3 one
sheet above, OpenCutList's solution at our bound on all three. Two are where free placement saves a
sheet (OpenCutList's guillotine 5 and 11 sheets, its rectangle 4 and 10); the third is the one
real list our guillotine misses already (92 % full). Of the 194 files matched to their guillotine
twin, OpenCutList's rectangle takes as many sheets as its guillotine on 192, one fewer on 2.
Mean 0.10 s, at most 1.36 s.

[0001](decisions/0001-our-own-solver-measured-against-packingsolver.md)'s thresholds are met,
narrowly: 98.4 % at PackingSolver's cost, never two above, under 2 s. Skraft can offer the type;
a free search would win the two sheets left, the question of 0004.

## 2026-12-02 — Sheets: the first cuts strictly the way set — kept

Skraft's issue #25: asked for first cuts across the width, a solution cut the sheet in columns
first, valid only by counting a first stage without a cut (the literature's convention). With a
way set, a sheet's root split now runs that way, unless one of its parts is a piece — spanning
the sheet across the first cuts, it leaves no room for one; `skip_first_stage` keeps the old
rule, and the bench keeps it for its references.

Neutral where kept: training half, seed 1, 3NHO, 3NHR, the four 3H sets and the real sheet cut
lists against the previous commit: the same cost on all 696 instances, the same workshop
figures. The price of the strict rule, the same runs with it on: 3NHO 26 → 33 sheets above the
best known values (8 instances one sheet worse, 1 better), 3NHR 21 → 24 (3 worse), the 3H sets
and the real cut lists unchanged — but only 4 of the 354 real lists set a way.

## 2026-12-03 — Sheets: pieces moved into their sheet's offcuts — dropped

Skraft's issue #25, its solution once the first cuts ran the way set: parts of a kind left alone
beside others while their kind's column had room. After the polish, each piece moved into an
offcut of its sheet, the offcuts it left merged, while a move kept no less offcut value and no
more cuts, one of them strictly.

Training half, real cut lists (`ocl-sheets`, `ocl-rectangle`), against 9c5d4cb: the same cost on
all 254 instances, both seeds; saw cuts 5562 → 5550 (seed 1, 7 lists with fewer, none more) and
5562 → 5552 (seed 2, 5 fewer); offcuts 1912 → 1899 and 1880 → 1867; the largest offcut the same
on all 135; median time per instance +5 to +23 %, a loaded machine. On the issue's list, 27 → 25
cuts, 10 → 8 offcuts of the same area.

Dropped: seen in the app, the solution reads worse than before — the waste left in pockets inside
the columns —, which the bench's figures do not see. A solution's readability is not measured; the
pieces of a kind grouped would need a measure of their own before another try
(`attempt/pieces-into-offcuts`).
