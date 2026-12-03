---
status: under way
code: [crates/packing/src/lib.rs, crates/packing/src/linear.rs, crates/packing/src/linear/group.rs, crates/packing/src/linear/stock.rs, crates/packing/src/linear/svc.rs, crates/packing/src/linear/local.rs, crates/packing/src/linear/triplets.rs, crates/packing/src/sheet.rs, crates/packing/src/sheet/guillotine.rs, crates/packing/src/sheet/guillotine/ruin.rs, crates/packing/src/sheet/guillotine/svc.rs, crates/packing/src/sheet/guillotine/last.rs, crates/packing/src/sheet/guillotine/polish.rs, crates/packing/src/sheet/guillotine/order.rs, crates/packing/src/sheet/guillotine/strips.rs, crates/packing/src/knapsack.rs, crates/packing/src/sheet/bound.rs, crates/packing/src/sheet/rectangle.rs, apps/packing-bench/src/main.rs, apps/packing-bench/src/ocl.rs, scripts/packing-data.sh, scripts/packing-ocl.sh]
---

# Cutting and packing

How lengths are laid on bars and parts on sheets, and how far the solutions are from the best
known ones. The solvers are written for [Skraft](https://github.com/skraft-app/skraft), their
first user, and measured against the literature and real cut lists.
Decision record: [Cutting plans: our own solver](../decisions/0001-our-own-solver-measured-against-packingsolver.md).
What was tried, kept or dropped, with its measures: [the experiments](../experiments.md).

## The crate

`crates/packing` (`skraft-packing`): no document, no GPU, no clock, no dependency. It builds for
the web target as it is. Its feature `serde` (the only dependency, optional) makes the
instances and solutions serialisable: Skraft sends them to a web worker and back. The model will build an instance from the cut list, and the solver
never reads the document.

- **Lengths are integers** (`Length = i64`), in the caller's unit (a tenth of a millimetre for
  the app). The solvers compare and add lengths and never divide them, so a solution is exact.
- **Every problem has the same instance and solution, generic over the problem**
  ([0005](../decisions/0005-one-instance-for-every-problem.md)): `Instance<P>` (the stock, the
  spacing, the margin, the offcuts to keep, the items, and the problem's own `rules`) and
  `Solution<P>` (its bins, each its stock and its `layout`: pieces, a cut tree, placements). A
  problem type (`Problem`: `Linear`, `Guillotine`, `Rectangle`) brings its stock, its items, its
  offcuts kept, its layout and its settings, and implements the functions every problem has, at
  the crate's root: `solve`, `solve_with`, `check`, `lower_bound`, `cost_bound`.
  `Instance::validate` refuses an instance that cannot be solved: no stock, or a size that is not
  positive (`PackingError`). **Why**: a caller builds every instance the same way, and the
  compiler keeps each problem's types apart.
- **A short stock places what it can** ([0006](../decisions/0006-short-stock-places-what-it-can.md)):
  when the stock runs short, or a piece fits on none of it, the solution leaves pieces out, and
  `unplaced` lists them, item by item, with their reason (`TooLarge`, `OutOfStock`): the copies
  wanted less those placed, nothing stored beside the bins. A solution placing more area (or
  length) is better, then a cheaper one. The greedies leave out a piece no stock left holds; the
  searches improve the best greedy's solution as one of the instance reduced to the pieces it
  places (`Instance::reduced_to`), with that instance's cost bound; the pieces left out are then
  laid on the stock the searches left. **Why**: the workshop cuts what it has and learns what to
  buy, as with OpenCutList; derived, the list cannot disagree with the bins.
- **The stock** ([0002](../decisions/0002-workshop-criteria.md)): several bars or
  sheets (`LinearStock`, `SheetStock`), formats and offcuts. Each has its sizes, its copies
  (`None`: as many as needed) and its cost (`Cost = i64`, in the caller's unit). Without a cost,
  a format costs its length or area and an offcut nothing. **The solvers minimise the solution's
  cost**, and each bar or sheet of a solution names its stock.
- Each instance has a **spacing** and a **margin**, named alike for every problem type: the
  least length between two pieces (a saw's kerf, a tool's diameter), and between an end of a
  bar, or an edge of a sheet, and its pieces (what a saw trims off, its cut included). **Why**
  these names: one setting means the same for a saw, a CNC or a nesting, as OpenCutList's
  spacing and trimming do. A saw cuts the margin off as trims: on a sheet, an offcut touching an
  edge opposite the origin runs on to the sheet's edge (`Offcut`, `offcuts`), that trim being
  cut only where a piece reaches it, as in OpenCutList's solutions.
- **A new bar or sheet is cut from the cheapest stock per length or area** that has a copy left
  and takes the piece, the larger first on a tie. Once a solution is made, each bar or sheet moves
  to the cheapest stock with a copy left that still holds its pieces (`downsize`), the fullest
  first; a sheet's pieces are laid out again on the new stock.
- **The bins come in the workshop's order** (`solve_with`, every problem's): the offcuts kept
  from earlier solutions first, then by stock in the instance's order, each stock's the fullest
  first (`Problem::filled`: the pieces' lengths or areas); on a tie, the solver's order. **Why**:
  a cut list starts with the offcuts on the shelves, takes the formats as the user listed them,
  and leaves the emptiest bar or sheet last, the one whose waste the searches gather. Only the
  order changes: the cost, the cuts and the offcuts are the same.
- **Offcuts kept** (`keep`: a length for bars; a length and a width, either way, for sheets).
  An offcut at least that size is worth keeping: past a bar's last piece and the cut after it,
  or a sheet tree's offcut leaf. `kept_offcuts` lists a solution's. A workshop's cut list keeps
  every offcut, `Some((0, 0))`, so that at equal cost the largest is as large as can be, as
  OpenCutList's « bin packing with leftovers »; `None` counts sheets alone, as the literature
  (decision 0002, amended). **At equal cost only**, a solution
  is better when the sum of its kept offcuts' lengths or areas squared is larger: the waste
  gathered in few, large offcuts. A kept offcut never makes a solution dearer. With offcuts to
  keep, the searches do not stop at the cost bound, since a solution at the bound may still keep
  more.
- **The cost bound** (`cost_bound`): with one format alone, its cost times the fewest bars or
  sheets; else the cheapest stock per length or area first, the pieces split at will, which a
  free offcut weakens. The solvers stop when a solution reaches it.

### Lengths

`linear`: `Linear`, no rules of its own; its items are lengths with their copies, a bar of its
solution holds its pieces with their offsets, the first after the margin.

- **The spacing by transformation**: each piece takes its length plus the spacing, and the bar its
  usable length (within its margins) plus the spacing, since its last piece needs no cut after it.
- **Groups**: the searches see pieces of one length as one group, its demand their copies
  (`linear/group.rs`). The solution hands each group's pieces out item by item.
- **`solve`** chains its solvers, and stops as soon as a solution reaches the cost bound (with
  nothing to keep):
  1. **First fit and best fit decreasing** (`fit_decreasing`): the one placing the most length
     (all of it, unless the stock is short), then the better.
  2. **Triplets filling bars exactly** (`linear/triplets.rs`), with one format of unlimited
     copies, when the pieces are three per bar and their lengths fill that many bars to the
     unit: a depth-first search for their exact cover by triplets. Each bar takes the piece
     with the fewest pairs completing it; a piece none completes ends the branch. Its pairs
     are tried the one holding the rarest piece first (the fewest pairs complete it), a little
     shaken; after 1000 nodes the search restarts, shaken otherwise. A solution found is returned
     at once: no solution has fewer bars, and nothing is left of them to keep. Found nothing
     within its budget (200 million groups looked at), the solvers go on. **Why**: on such
     pieces (Falkenauer's triplets), the value correction and the exchanges end one bar above.
     The order of the pairs matters most: by the longest second piece first rather than the
     rarest, few of the solutions of 501 pieces are found.
  3. **Sequential value correction** (Belov and Scheithauer, `linear/svc.rs`). Each pass fills
     the bars one pattern at a time. A pattern is the most valuable that the pieces left allow
     (a bounded knapsack, by depth-first search with the fractional bound), used as many times
     as the demand allows. A piece's value starts at its length. Each pattern then charges its
     bar, waste included, to its pieces in proportion to their length raised to a power: the
     first ten passes sweep it from 1 to 1.3, the later ones draw it around the power of the
     best solution (± 0.15; `power.rs`, shared with the sheets, whose sweep goes up to 2). The
     pieces that leave waste wherever they go get dearer, so later passes place them first, while there is still something to combine them with. A pass
     that cannot beat the best solution so far is given up. With several stocks, each bar is cut
     from the stock whose best pattern gives the most value for its cost, a free offcut first;
     a free offcut's bar is charged at the cheapest paid rate per length, what it saves.
  4. **Exchanges emptying bars** (after Levine and Ducatelle, `linear/local.rs`), on every
     pass's solution, then on the best. The pieces of the 1 to 3 least filled bars are set free.
     Each other bar then trades up to two of its pieces for up to two free ones, as long as it
     ends fuller. Up to 200 times per descent, it may also stay as full and take in a free
     piece longer than any it gives out, which leaves shorter free pieces, easier to place.
     The least filled bars are the least filled for their length. The free pieces left then
     go on new bars, and the solution is kept if it costs less.
  5. **Gathering the offcuts** (`local::concentrate`), with offcuts to keep: a piece moved from
     one bar to another, or swapped with one of the other's, while the offcuts kept are worth
     more; a bar left empty is dropped.
- **The searches count their work rather than time it** (`LinearSettings`): passes, nodes per
  pattern, nodes in all, the exchanges' work and the triplets'. With no clock and a fixed seed,
  a run always gives the same solution.
- **Known weakness**: bars to fill exactly, or nearly, other than by three pieces each. The
  exchanges only fill a bar more or keep its fill, while emptying one needs several trades
  together.
- **Lower bound** on the bars (on the longest stock): the better of the continuous bound L1
  and Martello and Toth's L2. L2 counts the pieces too long to share a bar, then fills what
  they leave.

### Sheets

`sheet` holds what the problems on sheets share ([0005](../decisions/0005-one-instance-for-every-problem.md)):
the stock (`SheetStock`), the rectangles wanted (`RectItem`), their placements (`Placement`) and
their lower bound. Each problem is a module of its own: cut by guillotine cuts
(`sheet::guillotine`, below), laid freely (`sheet::rectangle`, [free placement](#free-placement)).
**Why**: the stock first, a bar or a sheet, then the way the parts are laid, as PackingSolver's
and Skraft's problem types.

`sheet::guillotine`: `Guillotine`, its rules the stages and the first cuts (each sheet's length
along `x` and width along `y`); a sheet of its solution holds its cut tree. An item may be turned a
quarter turn only when `rotate` allows it, which is how the grain is respected.

- **A solution is each sheet's cut tree** (`Cut`), its root the sheet within its trims. A node is a
  rectangle of the sheet, and its content (`Content`) is one of three things:
  - a **piece**, exactly the rectangle, turned or not;
  - an **offcut**, the rectangle left uncut;
  - a **split**: a series of parallel cuts across the rectangle, along `x` or `y`, into parts
    side by side. Each part spans the whole rectangle the other way, with the spacing between two
    parts. What lies past the last part, thinner than a part, is lost.

  The placements (`Cut::placements`: item, corner, turned) follow from the tree. **Why** a tree
  rather than placements: the workshop needs the cuts themselves, the stage limit is a
  constraint on the tree, and an offcut is a leaf.
- **Stages** (`stages`: 2, 3 or `None` for no limit; `first_cuts`: `Any`, `AcrossLength`,
  `AcrossWidth`: the cuts sever that side, running along the other — `AcrossWidth` cuts strips
  as long as the sheet). A series of cuts is one stage. A split at the root is stage 1 if it runs the
  way `first_cuts` sets. The other way, it is stage 2, the first stage then having no cut, only
  where a piece is one of its parts — spanning the whole sheet across the first cuts, it leaves
  no room for one — or with `skip_first_stage`, the literature's convention (PackingSolver's),
  which the bench keeps for its references. **Why** strict otherwise: a workshop asking for its
  first cuts one way got solutions cut the other way first, valid only by counting a first stage
  without a cut (Skraft's issue #25). A part split the
  other way starts the next stage, and split the same way carries on the same series. One stage
  past the last, only a **recut** is allowed: a piece freed from its waste, nothing cut from the
  waste again. The greedy keeps, with each free rectangle, the way and stage of the series that
  made it. A piece goes into it only by a layout that keeps within the stages: the one its
  `Split` prefers, else the other way. A recut's rest is not a free rectangle.
- **The order of the stages' parts** (`order`: `StageOrder`, OpenCutList's « levels sorting »;
  `sheet/guillotine/order.rs`): once the solution is found, the parts of every split — strips,
  stacks, pieces in a stack — as the solver laid them (`Solver`), or by PackingSolver's
  criteria (its `sort_subplates`), each the larger first, a stable sort: `Size` by their pieces'
  extent along the split, then across it (`l1,l2`); `Density` by the least waste over the
  part's area, then across, then along (`d,l2,l1`). A part's extent is its pieces', not its own:
  a piece's size; a split's, the sum of its parts' along it and the largest across; an offcut's,
  none. Its waste is its offcuts' areas and what its splits leave past their last part. The
  offcuts always last. The parts are laid again one after the other from the split's start: the
  cuts stay guillotine, at the same stages, as many, and a gap the solver left between two parts
  goes past the last. One exception to PackingSolver's: the last part of a split, when it holds an
  offcut along the sheet's far edge that way, stays last, where it is. **Why** PackingSolver's
  measures: a strip deep for the offcut it holds is as large as its pieces, as OpenCutList shows
  it. **Why** the exception: PackingSolver drops the offcuts and lays them past the last part,
  but our trees may hold one in a strip; moved off the far edge, it lost its run through the
  trim (on random instances, a third of `Size`'s solutions kept up to 4 % less offcut value)
  and the sheet's leftover left its end. Now no solution keeps less.

- **Guillotine solutions**: each cut runs straight across the piece it splits, as a panel saw does,
  with no limit on the number of stages.
- **The greedy** (`greedy`) is Jylänki's « guillotine » heuristic with a global best fit. The
  pieces are placed one by one, largest first by an `Order`. Each goes into the free rectangle,
  on any open sheet, that a `Choice` prefers (least area left, or the shorter or longer leftover
  side), and a new sheet is opened when none has room, from the stock `Opening` allows.
  A sheet none of whose free rectangles is long or wide enough for the piece is passed over
  at once (**why**: with many sheets, most are full). The rest of that rectangle is cut in two
  as a `Split` chooses, the spacing taken. Each free rectangle is cut across its whole length or
  width, so the solution is a guillotine one by construction. The greedy builds the tree as it goes:
  a free rectangle is a leaf, and laying a piece in it splits it twice, first the strip holding
  the piece, then the piece off the strip. A rest split again the same way joins the series of
  cuts of the split before it.
- **`solve`** chains its solvers, and stops as soon as a solution reaches the cost bound (with
  nothing to keep):
  1. **The best greedy** (`best_greedy`): the greedy with every combination of the 6 orders,
     3 choices and 6 splits (108 runs), each downsized. It keeps the solution placing the most
     area (all of it, unless the stock is short), then the cheapest, then the one keeping most,
     then the one that uses the least of its last sheet.
  2. **Sequential value correction over sheets** (`sheet/guillotine/svc.rs`), when the copies count: at
     least two pieces per kind on average (a kind: pieces of one size and grain). It is the
     bars' method with sheet patterns, for cut lists of few kinds and many pieces, where
     hundreds of sheets repeat a few layouts. A pattern is one sheet cut into strips across it
     (stage 1), then each strip into stacks (stage 2). From three stages, a stack is a pile of
     pieces of one kind (stage 3), topped up, in the depth it leaves, by the most valuable mix
     of narrower pieces (a knapsack across the strip), each freed from its waste by a recut; in
     two, it holds one piece, freed by a recut. A kind two stacks of a strip share is cut down
     to the pieces left.
     The first stage's cuts run the way `first_cuts` sets, or both are tried. A strip of a given
     depth is filled by the bounded knapsack of stacks (`knapsack`, shared with the bars), and
     is only as deep as its deepest stack. The strips are chosen two ways, the more valuable
     pattern kept: one at a time, the one giving the most value per depth; or at once, by a
     knapsack over the best strip of each depth, then laid the densest first, each filled again
     from the pieces still left, the room left filled one at a time. The pattern of the stock
     giving the most value for its cost (a free one first) is used as many times as the demand
     and the stock allow. In unlimited stages, that pattern's wastes — under a stack's piles,
     beside a piece narrower than its stack, past a strip's stacks, past the strips — are each
     filled again by strips either way, their own wastes in turn, two levels deep (only the
     pattern chosen: filling every candidate took the budget the passes need). The values are corrected
     as for bars, a sheet's cost charged to its pieces by area raised to a power. The first ten
     passes sweep the power from 1 to 2, the later ones draw it around the power of the best
     solution (± 0.15). **Why**: with pieces a few to a sheet, a power near 1 leaves the largest for
     the end, when the small ones that would fill around them have run out (sheets half empty
     by the dozen); a higher power lays them first. How high pays depends on the cut list: 2
     suits Cintra's, 1.25 Imahori's. A pass that
     cannot beat the best solution is given up (`fractional`). Settings: `svc_passes` (50),
     `svc_budget` (20 million knapsack nodes).
  3. **Ruin and recreate** (after Schrimpf et al. and Christiaens and Vanden Berghe,
     `sheet/guillotine/ruin.rs`). Each sheet keeps its pieces, and the greedy says whether it takes one
     more: it lays out its pieces and the new one under its 2 orders, 3 choices and 4 splits in
     turn, until one fits them all. A solve remembers the pieces and stocks that failed
     (`Failed`), the last sheets' search included: asked again, they fail at once, counting the
     same work, so that the searches stop where they would have. **Why**: 69 to 95 % of the
     greedy's runs there repeated a failure. Each attempt empties the least filled sheet and takes up to
     8 pieces off others at random. It then lays them back, largest first (give or take 30 %),
     each on the fullest sheet that takes it; a sheet is passed over 5 % of the time, and a new
     sheet is opened when none takes the piece, from the stock left. With several stocks, the
     attempt is downsized. An attempt is kept when it costs no more and leaves its least filled
     sheet no fuller. The waste gathers on one sheet until that
     sheet is freed. The best solution is the cheapest, then the one keeping most.
  4. **The last sheets dealt again** (`sheet/guillotine/last.rs`), with one format: the `m` least filled
     sheets' pieces (m from 2 to 6, when their area fits) dealt to `m − 1` sheets by a
     depth-first search, largest first, each sheet laid out by the greedy as in the ruin and
     recreate; pieces of a kind go to sheets in order, and empty sheets are alike. When the
     least filled sheets fail, 50 groups are drawn at random: the least filled sheet and 2 to
     5 others, drawn by their waste, each group searched within 20 000 pieces laid. Again while
     a sheet comes free, within `last_budget` (2 million pieces laid). **Why**: the ruin and
     recreate deals pieces at random; a solution one sheet above the best often only needs its
     emptiest sheets dealt the right way. Its limit is which sheets it deals, not how a sheet
     is laid out: a budget ten times larger, shuffled orders in the layouts, or an exact
     search for the sheets the greedy fails, freed next to nothing more.
  5. **A search over strips** (`sheet/guillotine/strips.rs`, after PackingSolver's tree search), with one
     format, while the solution is above the bound: every piece laid again on one sheet fewer,
     again while that succeeds. Pieces are laid one by one, sheet after sheet: piled on the
     current stack (from three stages, the widest first, then by kind), or beginning a stack,
     a strip, or — when no piece left goes on the sheet — a new sheet, its strips either way
     `first_cuts` allows. A piece narrower or shallower than its place is freed by a recut. In
     unlimited stages it only finds solutions of three. What is behind the front, where the next
     piece goes, takes no more pieces: a node wasting more there than the sheets aimed at can
     spare is dropped, so the denser the sheets, the fewer the nodes. An iterated beam: nodes
     with as many pieces laid are compared by the share wasted, over the mean area of the
     pieces laid then alone, twins (the same pieces left and the same front) kept once; the
     beam starts at 32 and doubles until a solution, or 20 million children looked at for each
     sheet tried (`strips_budget`). **Why**: where sheets must be nearly full, the searches
     above deal pieces to sheets the greedy lays out and stay one sheet above; the greedy
     never lays out a strip as a whole. Earlier, before the ruin and recreate, it found no more
     and lost a solution; with 5 million children it found fewer.
     Of a level's children, only as many as the beam takes are sorted, a part at a time, by
     their guide then their rank: the order of a stable sort of them all. A child is only how
     it is laid (24 bytes); its front is worked out again if the beam looks at it. The nodes'
     pieces left share one table, and the twins are found by a quick hash. **Why**: sorting
     the children, hashing and allocating took most of the search's time, and the children,
     each with its front, most of its memory: there are many more than nodes.
  6. **The offcuts polished** (`sheet/guillotine/polish.rs`), with offcuts to keep: each sheet's pieces
     laid out again under the greedy's 108 settings, and squeezed into the shortest band of the
     sheet along its length, then its width (by bisection, the band's first cuts its way), the
     rest one offcut from edge to edge; also by the value correction's strips and stacks
     (`svc::lay_out`), and by shelves (`svc::shelves`), when they hold them all. Shelves are
     strips across the sheet, each cut into stacks piling pieces no wider — as wide first —,
     the deepest (or largest) pieces first, lying or standing; a strip is as deep as its first
     piece, or as the pieces left as wide take piled over as many stacks as the strip holds, so
     that pieces share the stacks' cuts as PackingSolver's do; the fewest cuts of both ways
     and 8 variants. The layout keeping the most offcut value wins,
     the one with the fewest saw cuts among those within 3 % of it. **Why**:
     the searches choose the sheets; with few — one, often, in a workshop — the layout is all
     there is left, and the greedy's splits, deciding by the leftovers' sizes alone, never
     stack the pieces in a band across the sheet nor pile them; on the real cut lists, its
     sheets had 40-50 % more cuts of stages 1 and 2 than PackingSolver's, 30 % fewer of stage
     3. Shelves are not tried within the search: five times the time for a little offcut. PackingSolver's leftovers objective
     squeezes its last bin the same way.
  7. **The waste gathered on the last sheet** (`strips::gathered`), with one format and offcuts
     to keep: the search over strips again, on as many sheets, the last one's strips limited to
     an area — at first a little less than the polished solution's largest offcut leaves. The other
     sheets must then be fuller and can spare less. Each solution found, the one of its last beam
     whose last sheet takes the least, lowers the limit below what that sheet takes, until none
     is found or 2 million children are looked at in all (`gather_budget`). The last solution found
     is polished, and kept if it costs no more and its offcuts are worth more. **Why**: on the
     real cut lists, 93 % of the offcut area lost to OpenCutList was on solutions of two sheets or
     more, where its pieces are dealt to leave one sheet emptier; the polish lays each sheet
     out alone. 5 million children gain little more, for 1.8 to 1.9 times the time rather than
     1.3.
- **The search counts its work rather than time it** (`GuillotineSettings`): pieces laid in all
  (5 million; the last sheets' search and the one over strips have their own budgets), and
  attempts in a row without progress (10 000; 300 once at the cost bound with offcuts to keep, `stall_at_bound`, and
  none for a single sheet at the bound, which the polish lays out). Progress means a cheaper
  solution, or the least filled sheet emptier; an attempt accepted on a tie does not count. With no
  clock and a fixed seed, a run always gives the same solution. A solution already optimal but above
  the lower bound searches until one of these limits. **Why** fewer attempts at the bound: on the
  real cut lists, the search then only improves the offcuts, the polish does it better, and
  the attempts took most of the time (mean 221 → 73 ms, the same offcuts and cuts).
- **Lower bound** on the sheets (`sheet/bound.rs`, every rectangle problem's): the best of four classic bounds, all in
  integers, on the smallest sheet every stock fits in. Each is valid with the spacing, every size
  grown by it, the sheet's too. A piece that may turn counts in
  a class only if it belongs there either way.
  - **Projections** (Martello and Vigo's L1): pieces taller than half the sheet cannot be one
    above the other, so their lengths are bars to cut (the bars' L2); the same across.
  - **L2(p, q)** (Martello and Vigo), the best over `p` and `q` among the pieces' sizes. Pieces
    nearly as large as the sheet both ways take a sheet alone, and those larger than half both
    ways one each. The other pieces, at least `p` long and `q` wide, fill what the latter leave,
    then whole sheets.
  - **Dual feasible functions** (Fekete and Schepers): the area bound on the sizes mapped by one
    function per direction (the identity, `u^(k)` for `k` up to 20, `U^(ε)` for each piece size
    up to half the sheet), the best pair. These functions keep every feasible layout feasible.
  - **Incompatible pieces**: a set of pieces no two of which fit one sheet together, side by
    side or one above the other however turned, gathered greedily the largest first; each
    takes a sheet. It proves solutions of few large pieces the others leave unproven (a real cut
    list of six such pieces: the others said five), and with them the search stops at once.

### Free placement

`sheet::rectangle` ([0003](../decisions/0003-rectangle-guillotine-plans-first.md)): parts laid
freely on sheets and not cut through, as a CNC router or a laser does. `Rectangle` has no rules of
its own, the sheets' stock and items (`SheetStock`, `RectItem`); a sheet of its solution holds its
placements (`Placement`), no cut tree. Two pieces are at least the spacing apart along `x` or along
`y`, every piece at least the margin from the sheet's edges: what OpenCutList gives PackingSolver as
`fake_spacing` and `fake_trimming` (each part grown by the spacing, the sheet shrunk by twice the
margin and grown by the spacing).

- **The solution is the guillotine's** (`Instance<Rectangle>::guillotine`, its solution converted by
  `From`): the same stock, spacing, margin and items, no limit of stages. **Why**: a guillotine
  solution is a free solution, and the best known guillotine costs are the free ones on all but
  about 2 % of the literature's instances; which search would lay parts freely is decided with the nesting's, by
  measure. Its settings are its own (`RectangleSettings`), today the guillotine's search's alone: a
  caller does not depend on how « Rectangle » is solved
  ([0005](../decisions/0005-one-instance-for-every-problem.md)).
- **The lower bound is every rectangle problem's** (`sheet/bound.rs`): area, L2, the dual
  feasible functions and the pieces no two of which share a sheet assume no guillotine. The cost
  bound is the guillotine's, on the same stock and items.

### The checker

Every problem's `check` counts alike (`check_counts`): no stock used past its copies, no item
placed more than its copies, nor fewer unless every stock that holds it is used up, so that a
solution leaves a piece out only when no stock is left for it.
`check` accepts a solution of `Linear` only if it cuts each item as many times as its
copies, every piece within the bar's margins, with at least the spacing between pieces, and uses no more
copies of a stock than there are. Of `Guillotine`, it checks the copies too, then the tree:
- each root is its stock's sheet within its trims;
- each split's parts start at the rectangle's start, follow one another with at least the spacing
  between them, end within it, and span it the other way;
- each split is within the stages, or one past the last as a recut: a piece, and at most an
  offcut after it;
- each root split runs the way `first_cuts` sets, unless one of its parts is a piece or the
  first stage may be skipped;
- each piece is exactly its rectangle, turned only if its item may be;
- each item is cut as many times as its copies, as counted above.

Of `Rectangle`, it checks the copies, each piece within the margins and turned only if its item
may be, and every two pieces of a sheet at least the spacing apart along `x` or along `y`, so
that a layout no saw could cut is accepted.

The tests run the solvers on random instances and check every solution, and every solution the bench
makes is checked too.

## Bench

`apps/packing-bench` (`skraft-packing-bench`) runs the solvers on the literature's instances
and on real cut lists, and says, set by set, how far their solutions are from the reference.

```sh
scripts/packing-data.sh                      # once: the instances, in target/packing-data
scripts/packing-ocl.sh                       # per SketchUp model: its cut lists, in …/ocl
scripts/packing-ocl.sh --rectangle           # its sheet goods laid freely, in …/ocl-rectangle
cargo build --workspace
target/debug/skraft-packing-bench            # every set; or some: sheet-ur linear-scholl-1
```

- **The data** come from PackingSolver: its `data/` folder pinned to one commit (Berkey and
  Wang, Martello and Vigo, with the best known values for guillotine bin packing, oriented and
  turned, in unlimited stages or in three with a recut, the first stage across the width:
  PackingSolver's UO, UR, 3NHO and 3NHR; and Cintra et al.'s gcut instances, several formats at
  a cost in two stages, with their best known costs: 2NHO and 2NHR; and sets with many copies per kind, in three stages, the
  first stage's cuts either way or across the length, whose best known values are for stacks
  of one kind — homogeneous: PackingSolver's 3HAO and 3HVO, from Cintra et al., Imahori et
  al., Alvarez-Valdés et al. and others —, so a solution may beat them; the same sets run in
  unlimited stages, `sheet-u-*`, against the same values; and Berkey and Wang's, Martello and Vigo's laid freely, oriented or turned, with
  their best known values without guillotine: `rectangle-o`, `rectangle-r`) and its one-dimensional archive, whose SHA-256 is checked (Falkenauer, Scholl,
  Schwerin, Wäscher, Gschwind). They are not stored in Skraft's repository.
- **The reference** of an instance is its best known value when the literature gives one: the
  sheet sets and Gschwind's. Otherwise it is the solver's lower bound, and the gap is then an
  upper estimate of the true one. **Why** best known values rather than PackingSolver's
  results: on these sets they are at least as good as PackingSolver's, and they cost no C++
  build. PackingSolver itself is the reference for real cut lists, which have no known best.
- **Real cut lists** (`ocl-sheets`, `ocl-bars`, `ocl-rectangle`; `apps/packing-bench/src/ocl.rs`):
  `scripts/packing-ocl.sh` packs each group of sheet goods or dimensional lumber of the model
  open in SketchUp with OpenCutList's own worker and the model's own packing settings, through
  the Claude Bridge developer extension, and keeps the input OpenCutList gave PackingSolver,
  untouched, with the bins of each type it used and its time. The files hold sizes, counts,
  stocks and settings only, named after a hash of the model's path, and stay in
  `target/packing-data/ocl`, out of the repository. With `--rectangle`, the sheet goods alone,
  packed as `rectangle` whatever the model's settings, in `target/packing-data/ocl-rectangle`.
  The bench reads PackingSolver's input as PackingSolver does (inches times the truncation factor, 254 in a metric model: tenths of a
  millimetre) and measures solutions by their cost, each sheet's price where OpenCutList has one,
  else its area; pieces no stock holds are left out, as OpenCutList leaves them unplaced.
  **Why** OpenCutList's worker rather than a cut list export: the instance is then exactly
  what PackingSolver solves in the workshop, settings and grain groups included.
- **Copies and projects** (`ocl::distinct`): a cut list harvested several times runs once, by
  its input; the files stay. The models sharing a cut list, one through another, are a project,
  whole in one half of `--split`: the parity of the smallest of its models' hashes. **Why**: a
  model and its backup repeat their cut lists, which would count twice and be in both halves;
  by the files' rank, each harvest would move lists from one half to the other. Now a project
  moves only when a model joins it, with a smaller hash.
- **The workshop, against OpenCutList** (`ocl-sheets`): the harvest keeps OpenCutList's
  layouts too, and the bench sets ours against them: saw cuts (the trims' apart), their
  length, the offcuts and the largest one, in all and per cut list
  (`<out>-workshop.csv`, next to `--out`: `target/packing-bench/results-workshop.csv`).
- **Costed sets** (`sheet-cintra-*`, `ocl-*`): the solution's cost is measured against the best
  known cost and the cost bound, rather than its sheets; `=ref` then counts the solutions at or
  under the reference, and the « +1 » and « +2… » columns do not apply.
- **Per set, the bench prints** the number of instances, how many reach the reference, how many
  miss it by one bin and by two or more, the bins in excess (in all, and as a share of the
  reference's), how many references the lower bound reaches (`lb=ref`: there, a solution at the
  reference is proven optimal), and the mean and maximum time. It also writes one row per instance to
  `target/packing-bench/results.csv`. A solution that is not valid fails the run.
- **Options**: `--first <n>` runs only the first `n` instances of each set; `--split train`
  (or `test`) every other one, the even (or odd) ones; of the real cut lists, half the
  projects. `--jobs <n>` solves `n` instances at once, one per core by default: the solutions
  and the workshop figures are the same, the times are not, inflated by the load and, on a
  processor with efficiency cores, by where each instance ran; `--jobs 1` to measure them.
  `--passes`, `--pattern-nodes`, `--budget`
  and `--local-budget` set the bars' searches, `--linear name=value` any of their settings
  (`LinearSettings`); `--guillotine name=value` any of the guillotine's settings
  (`GuillotineSettings`: the budgets and stalls, and how the searches search — the ruin and
  recreate's blink, share, most and shake, the value correction's power sweep, the last sheets'
  groups, the polish's tolerance).
- **Tuning** (`scripts/packing-tune.py`, `--problem sheets` or `bars`): the settings raced by successive halving on
  the training half, random configurations around the defaults (the defaults among them), a few
  instances per set first, the better half going on to three times as many, then all; each
  configuration with two seeds pooled. Better means a smaller mean excess over the reference,
  the literature and the real cut lists weighing the same; then, on the real cut lists, larger
  offcuts, then fewer cuts; more than twice the defaults' time is out. The winner and the
  defaults then run on the test half, which tuning never saw: only a win there changes the
  defaults. **Why**: the settings were tuned by hand, one at a time, on the sets at hand. The
  first race (24 configurations, 2 seeds) found none better: on the whole training half the
  defaults' mean excess was 0.01129 against the best drawn's 0.01141, on the test half 0.00879
  against 0.00890 — the hand tuning had reached a good point of this space. The bars' (32
  configurations, 2 seeds, rounds of 36 instances per set, then all) found none either:
  0.0022302 on the training half against the best drawn's 0.0022330.
- `skraft-packing` is built at `opt-level = 3` in the dev profile as well, so the bench's times
  mean something without a release build.
