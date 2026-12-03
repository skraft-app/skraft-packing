# Short stock: the solution places what it can and says what is left

- Status: accepted (2026-12-03: step 1 built, the bench's solutions unchanged); proposed 2026-12-03
- Design: [Cutting plans, the crate](../model/packing.md#the-crate)
- Follows [0005](0005-one-instance-for-every-problem.md)

## Context

When the stock is limited and runs short, `solve` fails: `Err(PackingError::NotEnoughStock)`,
and the caller gets no solution at all. Two sheets of 2440 × 1220 for a cut list that takes three
give nothing, and Skraft shows « no solution: NotEnoughStock ». A part larger than every stock
fails the same way, earlier (`ItemTooLarge`, from `validate`), however many other parts would
fit. OpenCutList does otherwise: it lays what the stock holds and lists the parts left out, those
no stock holds and those for which it ran short.

The searches all assume every piece placed: the greedies fail when no stock is left
(`pack`, `Stocks::open`), the cost bound counts every piece, the checker wants each item exactly
as many times as its copies. Nothing in the bench is short: the literature's instances have
stock enough, and the real cut lists from OpenCutList never ran short (`ocl.rs` checks that OCL
leaves parts out only when no stock holds them, and leaves those out of the instance).

## Decision

**A short stock is no error: the solution places what it can, and `unplaced` tells what is left,
item by item, and why.**

- **The solution keeps its shape**: `Solution { bins }`. What is left out follows from it, the
  copies wanted less those placed: `unplaced(instance, solution) -> Vec<Unplaced { item, copies,
  reason }>`, the reason `TooLarge` when no stock holds the item, else `OutOfStock`.
- **The most placed first, then the cheapest**: of two solutions, the better places the larger
  area (sheets) or length (bars); at equal area, the cheaper, then as before (kept offcuts,
  the largest). A solution placing everything is better than any that does not.
- **`NotEnoughStock` and `ItemTooLarge` go**: an instance with no stock at all is already
  `InvalidStock`; a part too large is left out with its reason.
- **The checker allows a piece left out only when every stock that holds it is used up**
  (`check_counts`, shared by every problem): an empty solution with a stock left is no solution.
  More than the copies is refused as before (`WrongCount`).
- **Common to every problem**: `Item` (an item's copies) and `Problem::pieces`, `Problem::holds`
  (whether a stock holds an item) give `unplaced`, the checker's rule and the instance reduced to
  the pieces placed, once for all. Each solver lays out what it can its own way.

**In steps**:

1. **The greedies leave out what they cannot place**, the best of them chosen by the area placed
   first; the searches then improve that solution as one of the instance reduced to its pieces
   (each item wanted as many times as placed), with its own cost bound; last, the pieces left out
   are laid on the stock left, which the searches may have freed (on bars, first on the bars'
   room). `Rectangle` follows the guillotine.
2. **An experiment**: searches placing more, where the greedy's choice of pieces is not the best
   one (the value correction over a limited stock, a ruin and recreate inserting the pieces left
   out), on a set of its own: the literature's guillotine knapsacks where the value is the area,
   or instances of the bench with their stock cut below the bound.

**Why**:

- **The caller sees a solution**: what the stock holds is cut, and the parts to buy stock for are
  named. A workshop with two sheets for three sheets' parts still cuts two.
- **One truth**: a field `unplaced` beside the bins could disagree with them; derived, it cannot,
  and the format sent to Skraft's web worker does not change.
- **The area before the count**: leaving one large part out for ten small ones leaves a sheet to
  buy all the same; the area is what the stock is spent on, and what the solvers already weigh
  (`Problem::filled`).
- **Step 1 changes nothing where the stock suffices**: the greedy, the searches and the bounds are
  the same; the bench's solutions are identical, per instance.

## Alternatives considered

- **A field `unplaced` in `Solution`**: what a caller reads at once, but redundant with the bins,
  and the serialised solution changes.
- **The most pieces first**: simple to tell, but favours the small parts, and two solutions with
  the same count would be told apart by nothing that matters to the stock.
- **Keep `NotEnoughStock` for « no stock at all »**: already `InvalidStock`.
- **A setting choosing between the error and a partial solution**: no caller wants the error;
  OpenCutList offers none.
- **The searches on the whole instance**: each would have to weigh pieces left out against cost,
  its bound counting pieces no stock will take; step 2 measures what that would gain.

## Consequences

- The public API breaks: two variants of `PackingError` go, `solve` answers `Ok` where it failed,
  `check` accepts solutions it refused; `Item`, `Unplaced`, `Reason` and `unplaced` come, and
  `Problem` gains `pieces` and `holds`, `Stock` its `copies`. The version goes up one patch,
  0.0.5. Skraft reads `unplaced` (or its own count, which agrees), and moves its pin.
- `Instance::validate` no longer refuses a part too large; `lower_bound` and `cost_bound` still
  count every piece, as bounds of the instance placing them all.
- The bench's `ocl.rs` still leaves out of the instance the parts no stock holds: kept, so that
  its instances stay the same.
