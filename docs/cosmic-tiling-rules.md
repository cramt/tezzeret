<!--
SPDX-FileCopyrightText: 2026 Tessellate contributors
SPDX-License-Identifier: GPL-2.0-or-later
-->

# COSMIC tiling rules, as test cases

This file records what cosmic-comp's tiling layout actually does, so the Tessellate engine (`src/engine`) can copy it exactly. Every rule cites the source it came from, and every rule has test cases written so that an engine unit test can be translated from each line directly.

**Source read:** [pop-os/cosmic-comp](https://github.com/pop-os/cosmic-comp) at commit `6f95d214e706df341bf3a056ad837a3301b8711e` (master, 2026-12-01). All links below are permalinks to that commit. Most rules live in `src/shell/layout/tiling/mod.rs` (called `mod.rs` below); stack behaviour is in `src/shell/element/stack.rs` (`stack.rs`), and the glue that runs at the edge of the tree is in `src/shell/mod.rs` (`shell/mod.rs`) and `src/input/actions.rs` (`actions.rs`).

Where the code is ambiguous, or something wasn't traced to the end, the text says **Unconfirmed**. The last section lists every place where COSMIC differs from PLAN.md, with a recommendation for each.

## Notation

```
row[a, b]          group, children left → right   (COSMIC Orientation::Vertical,   KWin Horizontal)
column[a, b]       group, children top → bottom   (COSMIC Orientation::Horizontal, KWin Vertical)
a, b, x, n         windows (leaves); n is a newly mapped window
stack[a, +b]       stack; + marks the active member
a*                 keyboard focus is on window a
stack[a, b*]       the stack has focus and b is its active member
column[a, b]*      a * after a closing bracket: that node is the selection
                   (COSMIC KeyboardFocusTarget::Group; for a stack, "group_focused")
a:0.3              weight of a within its parent (fraction of the parent's length);
                   omitted means "all equal" or "not relevant to this case"
⇒ MoveFurther(R)   the tiling layer gives up; the shell takes over (see "Edge of the tree")
```

Test-case lines read `before  —Action→  after`. Actions: `Move R/L/U/D` (Super+Shift+arrow), `Focus R/L/U/D` (Super+arrow), `Out` (Super+U), `In` (Super+I), `Flip` (Super+O), `Stack` (Super+S), `Map n`, `Close a`. Each case has an id (`P3`, `M4c-2`, …) for reference in test names.

**Defaults for every case**, unless the case says otherwise: one output of 1920×1080 logical px, no panels, gaps 0 (inner and outer), default `WorkspaceLayout::Vertical`. Trees shown "after" are already normalised: COSMIC flattens single-child groups in `update_positions` before anything is drawn, so intermediate one-child groups never appear.

**Sizes are pixels in COSMIC.** A group stores `sizes: Vec<i32>` along its axis, not weights; every rescale rounds to whole pixels and puts the rounding error on the last child. The weights in this file are the exact proportional results. Engine tests should compare with a tolerance of about 2 px divided by the group's length, not with exact equality.

## Building blocks

These three helpers are used by almost every operation, so their maths is given once here.

### New group (`new_group`, `Data::new_group`)

[mod.rs L2889–L2928](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/shell/layout/tiling/mod.rs#L2889-L2928), [mod.rs L177–L191](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/shell/layout/tiling/mod.rs#L177-L191)

`new_group(old, new, orientation)` wraps node `old` in a new two-child group that takes `old`'s place: same parent, same index, and the parent's size entry for that index is untouched, so **the new group inherits `old`'s weight**. Children are `[old, new]`; callers then reorder with `make_nth_sibling`. The two children always start at **0.5 / 0.5** (`sizes = [len/2, len/2]`, rescaled to the real length on the next layout).

### Add a child (`Data::add_window(idx)`)

[mod.rs L219–L244](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/shell/layout/tiling/mod.rs#L219-L244)

For a group of `n` children and length `L`: `equal = L / (n + 1)` (integer division), `remainder = L - equal`; each existing size becomes `round(size / L * remainder)`; the new entry is `L - sum(existing)` and is inserted at `idx`. In weights: **the new child gets `1/(n+1)`, every existing child is scaled by `n/(n+1)`**.

### Remove a child (`Data::remove_window(idx)`)

[mod.rs L255–L282](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/shell/layout/tiling/mod.rs#L255-L282)

`old = sizes.remove(idx)`; each remaining size gets `+= round(size / remaining_sum * old)`; any rounding overflow goes to the last child. In weights: **`w_i' = w_i / (1 - w_removed)`** (proportional redistribution).

### Normalisation (`update_positions`, "flatten tree")

[mod.rs L3013–L3041](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/shell/layout/tiling/mod.rs#L3013-L3041)

Condition, as written: `data.is_group() && data.len() == 1` (`len` is the number of size entries). Such a group is removed and its only child is put at the group's index in the grandparent (or made root). The grandparent's sizes are not touched, so **the survivor inherits the group's weight**.

**COSMIC never merges a group into a parent with the same orientation.** Nested `row[row[…]]` and `column[column[…]]` are legal, stable trees; several move rules create them on purpose. The engine must not "simplify" them.

### Rescale on layout (`Data::update_geometry`)

[mod.rs L292–L326](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/shell/layout/tiling/mod.rs#L292-L326)

When a group's length changes, every size is scaled by `new / old` and rounded; the difference goes to the last child. Weights are unchanged.

## 1. Placement of a new window

Sources: `map_to_tree` [mod.rs L551–L619](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/shell/layout/tiling/mod.rs#L551-L619), `map_internal` [mod.rs L407–L436](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/shell/layout/tiling/mod.rs#L407-L436), `last_active_window` [mod.rs L2817–L2836](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/shell/layout/tiling/mod.rs#L2817-L2836), the shell's map path (stack join and unmaximise) [shell/mod.rs L3111–L3160](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/shell/mod.rs#L3111-L3160), focus-stack order [focus/mod.rs L135–L166](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/shell/focus/mod.rs#L135-L166).

Rules, in the order the code checks them:

1. **Join the focused stack.** In the shell, before the tiling layer is asked: if the *most recent* entry of the workspace's focus stack (`focus_stack.iter().next()`) is a stack (tiled **or floating**), and the new window is not a dialog, not to be minimised, not to be maximised, and not `(workspace.is_tiled(stack) && floating_exception)`, the window is appended to that stack (`add_window(window, None, None)`: last position, becomes the active member). The tree does not change. There is no setting for this; it is always on.
2. Otherwise, every maximised window on the workspace is unmaximised, then the tiling layer places the window.
3. **Direction given** (only when a window arrives from another output or workspace by a directional move; see §3 "Arriving on the other side"): wrap the root in a new group whose axis is the direction's axis (Left/Right → `row`, Up/Down → `column`). The new window goes at index `1` for Left/Up and index `0` for Right/Down, i.e. **on the side facing where it came from**. Weights 0.5/0.5. Empty tree: the window becomes root.
4. **Target window.** Walk the focus stack from most recent to oldest and take the first entry that is a `Data::Mapped` node in this tree (a window or a stack). Floating windows are skipped, so a floating window focused after a tiled one does not stop the tiled one from being the target. Wrap the target with `new_group(target, n, o)` where `o` is `row` if `target.width > target.height` (strict), else `column`. The new window is **second** (right or below), weights 0.5/0.5, and the pair inherits the target's weight. The size used is the target's last laid-out geometry (after gaps).
5. **No target** (nothing in the focus history is in this tree) and a non-empty tree: wrap the **root**, `row` if the *output's* full geometry (`output.geometry()`, not the work area) is wider than tall, else `column`; new window second.
6. Empty tree: the window becomes the root.

A selection does not change placement: a selected group (`KeyboardFocusTarget::Group`) is never an entry of the focus stack (only `FocusTarget::Window` and `Fullscreen` exist), so the target is still the last focused window.

Placement never appends to an existing group: every new window nests.

```
P1   (empty)                          —Map n→   n
P2   a*                               —Map n→   row[a, n]                       a is 1920×1080
P3   row[a, b*]                       —Map n→   row[a, column[b, n]]            b is 960×1080
P4   row[a, column[b, c*]]            —Map n→   row[a, column[b, row[c, n]]]    c is 960×540
P5   a* (on a 1000×1000 output)       —Map n→   column[a, n]                    w > h is strict
P6   row[a:0.7, b*:0.3]               —Map n→   row[a:0.7, column[b:0.5, n:0.5]:0.3]
P7   row[a, b], focus history f, b, a  (f floating)
                                      —Map n→   row[a, column[b, n]]            f skipped; b is the target
P8   row[a, b], no tiled window in focus history
                                      —Map n→   row[row[a, b], n]               output is landscape
P9   P8 on a 1080×1920 output         —Map n→   column[row[a, b], n]
P10  row[a, stack[b*, c]]             —Map n→   row[a, stack[b, c, n*]]         joins, appended, active
P11  row[a, stack[+b, c]], focus history a, stack
                                      —Map n→   row[column[a, n], stack[+b, c]] top of focus stack is a
P12  row[a, column[b, c*]]* … i.e. the root row selected, grown from c
                                      —Map n→   row[a, column[b, row[c, n]]]    selection ignored; c is target
P13  row[x, y]   n arrives with Move R from the output to the left
                                      —Map n→   row[n, row[x, y]]               no n-ary append
P14  x           n arrives with Move L / Move U / Move D
                                      —Map n→   row[x, n] / column[x, n] / column[n, x]
```

## 2. Removal

Sources: `unmap` [mod.rs L1308–L1381](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/shell/layout/tiling/mod.rs#L1308-L1381), `unmap_internal` [mod.rs L1448–L1494](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/shell/layout/tiling/mod.rs#L1448-L1494), stack members: `Workspace::unmap_surface` [workspace.rs L733–L750](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/shell/workspace.rs#L733-L750), `CosmicStack::remove_idx` [stack.rs L286–L312](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/shell/element/stack.rs#L286-L312).

- Remove the node. If its parent had `len() > 2` children, the parent runs `remove_window(position)`: **proportional redistribution**, `w_i' = w_i / (1 - w_removed)`.
- If the parent had exactly 2 children, the parent group is removed and the other child is moved to the parent's index in the grandparent (or becomes the root). The grandparent's sizes are untouched: **the survivor takes the group's weight**. The survivor's own children keep their weights. It is not merged into the grandparent even when both have the same orientation.
- Removing the root window empties the tree.
- **Stacks:** closing a member of a stack with more than one member only removes it from the stack; the tree is unchanged. The new active index is `min(active, len - 1)`: the index is kept, not the window, so closing a member *before* the active one makes the next member active. A stack left with one member stays a stack. Closing the last member removes the stack's node exactly like a leaf.

```
X1   a                                   —Close a→  (empty)
X2   row[a, b]                           —Close a→  b
X3   row[a:0.2, b:0.3, c:0.5]            —Close a→  row[b:0.375, c:0.625]
X4   row[x:0.4, column[a, b]:0.6]        —Close a→  row[x:0.4, b:0.6]
X5   row[x, column[a, row[b:0.3, c:0.7]]] —Close a→ row[x, row[b:0.3, c:0.7]]   nested row kept
X6   column[row[a, b], c]                —Close c→  row[a, b]                     survivor becomes root
X7   row[stack[a, +b, c], x]             —Close a→  row[stack[b, +c], x]          active index stays 1
X8   row[stack[a, b, +c], x]             —Close c→  row[stack[a, +b], x]
X9   row[stack[+a, b], x]                —Close b→  row[stack[+a], x]             still a stack
X10  row[stack[+a], x:0.7]               —Close a→  x
```

## 3. Directional move (Super+Shift+arrow)

Sources: `move_current_node` [mod.rs L1509–L1835](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/shell/layout/tiling/mod.rs#L1509-L1835), stack-internal moves `CosmicStack::handle_move` [stack.rs L422–L470](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/shell/element/stack.rs#L422-L470), the edge of the tree `Action::Move` [actions.rs L813–L880](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/input/actions.rs#L813-L880), moving a group to another tree `move_tree` [mod.rs L648–L838](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/shell/layout/tiling/mod.rs#L648-L838).

`N` is the node being moved: the focused window (`Data::Mapped`, which may be a stack) or the selected group. "Direction axis" is `row` for Left/Right and `column` for Up/Down. "Forward" means Right/Down (towards higher indices); "backward" means Left/Up.

**The move is purely tree-based.** No geometry is consulted.

### Algorithm

**S. Inside a stack first.** If `N` is a window element (not a selected group) and it is a stack, `handle_move` runs first. If the whole stack is selected (`group_focused`) it returns `Default` and the stack moves as a node (below). Otherwise:

- **S1** Left with `active > 0`, or Right with `active < len - 1`: swap the active member with its neighbour in the tab list; it stays active. The tree does not change. Up/Down never do this.
- **S2** Otherwise (Left at the first tab, Right at the last tab, or any Up/Down) and the stack has more than one member: the active window leaves the stack. New active index: `previous_index` (the active index recorded when the current modifier press began) if it is still valid; else, if the removed member was last, `active - 1`; else unchanged. The window then wraps the **stack's own node**: `new_group(stack, w, direction axis)`, `w` at index 0 for Left/Up and 1 for Right/Down (on the side it moved towards), 0.5/0.5, inheriting the stack's weight. Focus moves to `w`.
- **S3** The stack has one member: `Default`; the stack moves as a node.

**M0. No parent.** If `N` is the root: `MoveFurther`.

Otherwise let `C = N`, `P = parent(N)`, and loop:

**M1. Across the axis.** If `P`'s axis is *not* the direction axis (the condition is `(Horizontal, Right|Left) | (Vertical, Up|Down)`): wrap **`P`** (not a neighbour) with `new_group(P, N, direction axis)`. `N` goes first for Left/Up and second for Right/Down. The new group takes `P`'s slot and weight; inside it `P` and `N` are 0.5/0.5. `N`'s original parent drops `N`'s weight (`remove_window`), and collapses if it is left with one child. Done.

The axis matches from here on.

**M2. Climbed into an ancestor.** If `C != N` (we got here by climbing): move `N` into `P` right before `C` (Left/Up) or right after `C` (Right/Down). `P` runs `add_window(idx)` where `idx` is `C`'s index, so `N` gets a fresh `1/(n+1)` share. **Quirk:** the size is inserted at `idx` for every direction, but for Right/Down `N` lands at `idx + 1`. So for Right/Down the fresh share goes to `C` and `N` takes `C`'s scaled share. `N`'s original parent drops `N`'s weight and collapses if needed. Done.

**Neighbour inside `P`.** Otherwise (`C == N`), if `N` has a neighbour `D` in `P` in the move direction (`idx + 1 < len` forward, `idx > 0` backward):

- **M3. Join a stack.** If `D` is a stack **and** `N` is a plain window (mapped, not a stack) **and** `P` has exactly 2 children: `N`'s window is added to `D` at index 0 when moving Right, otherwise appended (Left, Up, Down). It becomes the active member, `N`'s node is removed, `P` collapses (so the stack takes `P`'s weight), and focus moves to the stack.
- **M4. Enter a group.** Else if `D` is a group **and** `P` has exactly 2 children: `N` moves into `D`. Where:
  - **M4a** `D`'s axis is the direction axis and the move is forward: first child of `D`, `add_window(0)`.
  - **M4b** `D`'s axis is the direction axis and the move is backward: last child of `D`, `add_window(len)`.
  - **M4c** `D` is perpendicular and has an even number `k` of children: index `k/2`, `add_window(k/2)`.
  - **M4d** `D` is perpendicular and has an odd number `k` of children: the middle child `M = D[k/2]` (integer division) is wrapped with `new_group(M, N, direction axis)`; `N` is placed on the side it came from (first for Right/Down, second for Left/Up); 0.5/0.5 of `M`'s slot. `D`'s other weights are unchanged.

  Then `P` drops `N` and collapses, so `D` takes `P`'s place and weight.
- **M5. Swap.** Else if `P` has exactly 2 children: swap `N` and `D`. The sizes are swapped too, so each node keeps its own weight. This covers: `D` a window; `D` a stack while `N` is a stack or a selected group.
- **M6. Fork with the neighbour.** Else (`P` has 3 or more children, whatever `D` is): `new_group(D, N, P's axis)`, i.e. a new group **with the same axis as `P`**, in `D`'s slot, holding `N` and `D` 0.5/0.5, with `N` on the side it came from (`[N, D]` for Right/Down, `[D, N]` for Left/Up). `P` drops `N`'s weight proportionally. The result is a nested same-axis group, which is intended: on screen `N` and `D` now share `D`'s old slot.

**M7. At the edge of `P`.** No neighbour in that direction: climb, `C = P`, `P = parent(P)`, and repeat from M1. If `P` has no parent: **MoveFurther** (M8).

**The climb is at most one level.** Once climbed, the next ancestor always ends the move: across the direction it is wrapped (M1), along it `N` goes in beside `C` (M2), whether or not `C` has a neighbour there ([mod.rs L1586–L1661](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/shell/layout/tiling/mod.rs#L1586-L1661): the orientation check returns, then `child_id != node_id` returns, before any neighbour is looked at; the climb itself is [L1819–L1821](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/shell/layout/tiling/mod.rs#L1819-L1821)). So M1 wraps `N`'s parent or grandparent, and **a move leaves the tree (MoveFurther, [L1824–L1834](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/shell/layout/tiling/mod.rs#L1824-L1834)) only when `N` is the root, or `N`'s parent is the root, runs along the direction, and `N` is at its edge.**

### Edge of the tree (MoveFurther)

`Action::Move` turns `MoveFurther` into another action ([actions.rs L820–L866](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/input/actions.rs#L820-L866)). With the default `WorkspaceLayout::Vertical`, **Up/Down move to the previous/next workspace on the same output**, and **Left/Right move to the output in that direction** (`MoveToOutput`). With `WorkspaceLayout::Horizontal` it is the other way round. **Unconfirmed:** what happens when there is no output (or workspace) in that direction; the code was not traced past `handle_shortcut_action`.

### Arriving on the other side

A window is moved with `move_window`, which calls `TilingLayout::map` with the direction (placement rule 3, §1). A selected group is moved with `move_tree` ([mod.rs L699–L838](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/shell/layout/tiling/mod.rs#L699-L838)), which copies the subtree (structure, orientations and sizes kept) and wraps the target tree's *focused node* (`currently_focused_node` on the target tree, falling back to the root) with it, axis from the direction, index 0 for Right/Down and 1 otherwise. Since keyboard focus is still on the moved node, the target's focused node is normally not found and **the root is wrapped**, the same as for a window. **Unconfirmed:** that keyboard focus can never be inside the target tree at that moment. On the source side the subtree is removed with the normal removal rules.

**Tessellate** moves a focused tab alone, out of its stack (as S2 within the screen), unless the whole stack is selected or has one member.

### Test cases

```
M0-1  a*                              —Move R→  ⇒ MoveFurther(R) ⇒ MoveToOutput(R)
M0-2  a*                              —Move U→  ⇒ MoveFurther(U) ⇒ previous workspace

M1-1  column[a*, b]                   —Move R→  row[b, a*]
M1-2  column[a*, b]                   —Move L→  row[a*, b]
M1-3  column[a*, b, c]                —Move R→  row[column[b, c], a*]                   b, c 0.5/0.5
M1-4  row[a*, b]                      —Move U→  column[a*, b]
M1-5  row[x:0.4, column[a*:0.25, b:0.75]:0.6]
                                      —Move R→  row[x:0.4, row[b:0.5, a*:0.5]:0.6]      nested row kept
M1-6  row[x, column[a*, b]]           —Move L→  row[x, row[a*, b]]                      a does NOT go next to x
M1-7  column[row[b, row[c, a*]], d]   —Move R→  column[row[b, c, a*], d]                 climbs one row, M2 there
M1-8  row[b, column[c, a*]]           —Move D→  column[row[b, c], a*]                   climbs column, wraps root row

M2-1  row[row[b, a*]:0.75, c:0.25]    —Move R→  row[b:1/3, a*:1/2, c:1/6]               quirk: a gets b's share
M2-2  row[c:0.25, row[a*, b]:0.75]    —Move L→  row[c:1/6, a*:1/3, b:1/2]               no quirk backward
M2-3  row[row[b, c, a*], d]           —Move R→  row[row[b, c], a*, d]                   all 1/3

M3-1  row[a*, stack[+b, c]]           —Move R→  stack[a*, b, c]                          inserted first
M3-2  row[stack[b, +c], a*]           —Move L→  stack[b, c, a*]                          appended
M3-3  column[stack[+b], a*]           —Move U→  stack[b, a*]
M3-4  row[x:0.3, column[a*, stack[+b]]:0.7]
                                      —Move D→  row[x:0.3, stack[b, a*]:0.7]
M3-5  row[a*, stack[+b], c]           —Move R→  row[row[a*, stack[+b]], c]               3 children: M6, no join
M3-6  row[stack[a*], stack[+b]]       —Move R→  row[stack[+b], stack[a*]]                N is a stack: M5 swap
M3-7  row[column[a, c]*, stack[+b]]   —Move R→  row[stack[+b], column[a, c]*]            selected group: M5 swap

M4a-1 row[a*, row[b, c]]              —Move R→  row[a*, b, c]                            all 1/3
M4a-2 column[a*, column[b, c]]        —Move D→  column[a*, b, c]
M4b-1 row[row[b, c], a*]              —Move L→  row[b, c, a*]
M4c-1 row[a*, column[b, c]]           —Move R→  column[b, a*, c]                         all 1/3; root is now the column
M4c-2 column[a*, row[b, c]]           —Move D→  row[b, a*, c]
M4c-3 row[a*, column[b:0.2, c:0.8]]   —Move R→  column[b:2/15, a*:1/3, c:8/15]
M4c-4 column[x:0.3, row[a*, column[b, c]]:0.7]
                                      —Move R→  column[x:0.3, column[b, a*, c]:0.7]      nested column kept
M4c-5 row[column[a, b]*, column[c, d]] —Move R→ column[c, column[a, b]*, d]              a group enters a group
M4d-1 row[a*, column[b, c, d]]        —Move R→  column[b, row[a*, c], d]
M4d-2 row[column[b, c, d], a*]        —Move L→  column[b, row[c, a*], d]
M4d-3 column[a*, row[b, c, d]]        —Move D→  row[b, column[a*, c], d]

M5-1  row[a*:0.3, b:0.7]              —Move R→  row[b:0.7, a*:0.3]
M5-2  column[x, row[b, a*]]           —Move L→  column[x, row[a*, b]]

M6-1  row[a*, b, c]                   —Move R→  row[row[a*, b]:0.5, c:0.5]
M6-2  row[a*:0.2, b:0.3, c:0.5]       —Move R→  row[row[a*:0.5, b:0.5]:0.375, c:0.625]
M6-3  row[a, b, c*]                   —Move L→  row[a, row[b, c*]]
M6-4  row[a, b*, c]                   —Move R→  row[a, row[b*, c]]
M6-5  row[a*, column[b, c], d]        —Move R→  row[row[a*, column[b, c]], d]            group neighbour, 3 children
M6-6  row[a*, b, c]  —Move R→ row[row[a*, b], c]  —Move R→ row[row[b, a*], c]  —Move R→ row[b, a*, c]
                                                                                         M6, M5, M2; all 1/3 at the end

M7-1  row[b, a*]                      —Move R→  ⇒ MoveFurther(R)
M7-2  row[b, row[c, a*]]              —Move R→  row[b, c, a*]                           M2 at the root row, no MoveFurther
M7-3  column[b, a*]                   —Move D→  ⇒ MoveFurther(D) ⇒ next workspace
M7-4  column[b, a*]                   —Move R→  row[b, a*]                               M1, not MoveFurther
M7-5  row[b, a*]                      —Move L→  row[a*, b]                               M5
M7-6  row[b, row[x, row[c, a*]]]      —Move R→  row[b, row[x, c, a*]]                    climbs one level only

Arrival (target tree shown; a or the group comes from the named side):
A-1   x               a moved R onto it      →  row[a*, x]
A-2   x               a moved L onto it      →  row[x, a*]
A-3   row[x, y]       a moved R onto it      →  row[a*, row[x, y]]                       0.5/0.5
A-4   x               column[a, b]* moved R  →  row[column[a, b], x]                     inner weights kept
A-5   (empty)         a moved R onto it      →  a*

Stacks:
S1-1  row[stack[a*, b, c], x]         —Move R→  row[stack[b, a*, c], x]
S1-2  row[stack[a, b*, c], x]         —Move L→  row[stack[b*, a, c], x]
S2-1  row[stack[a, b, c*], x]         —Move R→  row[row[stack[a, +b], c*], x]            no previous_index
S2-2  row[stack[a*, b], x]            —Move L→  row[row[a*, stack[+b]], x]
S2-3  row[stack[a, b*], x]            —Move U→  row[column[b*, stack[+a]], x]
S2-4  row[stack[a*, b, c], x]         —Move D→  row[column[stack[+b, c], a*], x]         active stays index 0
S3-1  row[stack[a*], x]               —Move R→  row[x, stack[a*]]                        single member: M5
S3-2  row[stack[a, b]*, x]            —Move R→  row[x, stack[a, b]*]                     whole stack selected: M5
```

## 4. Focus by direction (Super+arrow)

Sources: `TilingLayout::next_focus` [mod.rs L1837–L2078](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/shell/layout/tiling/mod.rs#L1837-L2078), `Shell::next_focus` [shell/mod.rs L4248–L4377](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/shell/mod.rs#L4248-L4377), stack tabs `CosmicStack::handle_focus` [stack.rs L318–L419](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/shell/element/stack.rs#L318-L419), the edge of the tree `Action::Focus` [actions.rs L746–L811](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/input/actions.rs#L746-L811), switching output `Action::SwitchOutput` [actions.rs L536–L600](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/input/actions.rs#L536-L600).

**Focus is a tree walk, not a rectangle search.** Geometry is used only to choose among the children of a perpendicular group, and there is **no most-recently-focused tie-break**.

1. **Stack first.** If the focused element is a stack and the stack is not selected as a whole: Left with `active > 0` / Right with `active < len - 1` just changes the active tab (handled; no tree walk). Otherwise (Left at the first tab, Right at the last, or Up/Down), the active tab is reset to `previous_index` (the tab active when the current modifier press began) and the tree walk runs from the stack's node.
2. **Climb.** From the focused node `F` (a window, a stack, or a selected group), go up: at each ancestor `G`, if `G`'s axis is the direction axis and the child we came from has a sibling in that direction, that sibling `S` is the subtree to enter. Otherwise keep climbing. If the root is passed with nothing found: `FocusResult::None` (rule 5).
3. **Descend into `S`.** Let `main` be `G`'s orientation. Repeat until a window or stack is reached:
   - `S` is a group with orientation `main`: take its **first** child for Right/Down and its **last** child for Left/Up.
   - `S` is a group with the other orientation: take the child whose reference point is closest (Euclidean) to `F`'s reference point. `F` is always the originally focused node, even several levels down. Ties: `min_by` keeps the **first** child in tree order.
   - `S` is a window or a stack: focus it.
4. **Reference points**, exactly as coded (`geo` is the node's last laid-out rectangle, integer division):

   | Direction | `F` point | candidate point |
   | --- | --- | --- |
   | Right | `(x + w, y + h/2 - 1)` | `(x, y + h/2)` |
   | Left | `(x, y + h/2 - 1)` | `(x + w, y + h/2)` |
   | Up | `(x + w/2 - 1, y)` | `(x + w/2, y + h)` |
   | Down | `(x + w/2 - 1, y + h)` | `(x + w, y)` |

   The `- 1` on `F`'s side makes an exact tie between two candidates symmetric around `F` go to the upper (Right/Left) or left (Up/Down) one. **Quirk:** for Down the candidate point is the candidate's **top-right corner** (`point.x += geo.size.w`), not its top centre as for the other three directions. This looks like a bug; see case F7.
5. **Edge of the tree** (`FocusResult::None` with a direction): with the default `WorkspaceLayout::Vertical`, Up/Down switch to the previous/next workspace and Left/Right switch output (`SwitchOutput`). On the new output, focus goes to **the last-focused window of that output's active workspace** (`focus_stack.last()`), not to a geometric neighbour.
6. A selection is replaced by whatever is focused.

```
F1   row[a*, b]                       —Focus R→  row[a, b*]
F2   row[a*, b]                       —Focus L→  ⇒ None ⇒ SwitchOutput(L)
F3   row[a*, b]                       —Focus U→  ⇒ None ⇒ previous workspace
F4   row[a*, column[b, c]]            —Focus R→  b       a(960,539) vs b(960,270)=269, c(960,810)=271
F5   row[a*, column[b, c, d]]         —Focus R→  c       c(960,540) is 1 px away
F6   row[column[b, c], a*]            —Focus L→  b
F7   column[row[x, a*], row[b, c]]    —Focus D→  b       quirk: a(1439,540) vs b(960,540)=479, c(1920,540)=481
F8   column[row[b, c], row[x, a*]]    —Focus U→  c       a(1439,540) vs b(480,540)=959, c(1440,540)=1
F9   column[a*, row[b, c]]            —Focus D→  b
F10  row[a*, row[b, c]]               —Focus R→  b       same orientation: first child
F11  row[row[b, c], a*]               —Focus L→  c       same orientation: last child
F12  row[a*, column[row[b, c], d]]    —Focus R→  b       column: row[b, c] closest; then row: first
F13  column[row[x, a*], y]            —Focus R→  ⇒ None ⇒ SwitchOutput(R)
F14  column[row[a*, x], y]            —Focus D→  y
F15  row[column[a, b]*, c]            —Focus R→  c*      selection dropped
F16  row[stack[a*, b], c]             —Focus R→  row[stack[a, b*], c]                    tab change only
F17  F16 continued, same Super press  —Focus R→  row[stack[+a, b], c*]                   tab reset to previous_index (a)
F18  F16, Super released and pressed again
                                      —Focus R→  row[stack[a, +b], c*]                   previous_index is now b
F19  row[stack[a, b*], c]             —Focus U→  ⇒ None ⇒ previous workspace           tab reset first
```

## 5. Toggle orientation (Super+O)

Source: `update_orientation` [mod.rs L2080–L2121](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/shell/layout/tiling/mod.rs#L2080-L2121).

- The group that flips is **the parent of the focused node** (`tree.get(&last_active).parent()`). When a group is selected, the focused node is that group, so **its parent flips, not the selected group itself**. A root window (no parent) does nothing.
- Sizes are rescaled from the old axis length to the new one, so **weights are unchanged**. Rounding: the remainder is added to the last child only `if sum < new_length` (a sum that overshoots is left as is).
- No merging with a same-axis parent or child afterwards.

```
O1   row[a*:0.3, b:0.7]               —Flip→  column[a*:0.3, b:0.7]
O2   row[x, column[a*, b]]            —Flip→  row[x, row[a*, b]]                         nested row kept
O3   a*                               —Flip→  a*
O4   row[column[a, b]*, c]            —Flip→  column[column[a, b]*, c]                   the selected group's parent flips
O5   row[x, column[a*, b]]  —Flip→  row[x, row[a*, b]]  —Flip→  row[x, column[a*, b]]
```

**Tessellate** turns the group a quarter instead, Meta+O clockwise and Meta+Shift+O counterclockwise, so a column becomes a row in reverse (O2, O5 differ; O1, O3 and O4 hold for Meta+O): PLAN.md D18.

## 6. Resize

Sources: keyboard `TilingLayout::resize` [mod.rs L2505–L2611](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/shell/layout/tiling/mod.rs#L2505-L2611), key mapping [input/mod.rs L2470–L2490](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/input/mod.rs#L2470-L2490), step size `Shell::resize` [shell/mod.rs L4810–L4840](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/shell/mod.rs#L4810-L4840), edge drag `resize_request` [mod.rs L2468–L2503](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/shell/layout/tiling/mod.rs#L2468-L2503) and `ResizeForkGrab::update_location` [grabs/resize.rs L330–L459](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/shell/layout/tiling/grabs/resize.rs#L330-L459), gap drag hit-test [mod.rs L3264–L3290](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/shell/layout/tiling/mod.rs#L3264-L3290), default bindings [data/keybindings.ron L91–L92](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/data/keybindings.ron#L91-L92).

**Keyboard.** Super+R enters "Outwards" resize mode, Super+Shift+R "Inwards". While the mode is on, arrows/HJKL pick an edge: Left → LEFT, Right → RIGHT, Up → TOP, Down → BOTTOM; in Inwards mode the edge is flipped (Right → LEFT, …).

1. Start at the focused node (window, stack, or selected group). Climb to the first ancestor `G` whose axis matches the edge (`row` for LEFT/RIGHT, `column` for TOP/BOTTOM) **and** in which the child we came from has a neighbour on that edge (`idx - 1` for TOP/LEFT, `idx + 1` for BOTTOM/RIGHT). If none: nothing changes.
2. Outwards: the node (the child of `G` on our path) grows and the neighbour shrinks. Inwards: the node shrinks and the neighbour grows. **Only these two children of `G` change**; everything else keeps its size.
3. Amount: 12 px on the first key event, +2 px for each further press event of the same key before release (`(previous + 2).min(20)`), capped at 20 px; `finish_resize` resets it on release. **Unconfirmed:** that key repeat delivers repeated press events here (R8 assumes it does).
4. Limits: if the two sizes add up to less than 720 px (`row`) / 480 px (`column`), nothing changes. The shrinking child never goes below 360 px (`row`) / 240 px (`column`); the growing child gets exactly what the other lost.

**Edge drag** (a window border, or a client resize request): the same climb picks the group and the split (`left_up_idx`); with several edges (a corner) the first match wins, checked LEFT before RIGHT (or TOP before BOTTOM) at each level, so **a corner drag resizes along one axis only**. **Gap drag:** the deepest group containing the pointer whose split line is within `inner / 2` px of it. During the drag, `sizes[i] = start + accumulated delta`, clamped to the same 360/240 px minimum, then `sizes[i+1]` absorbs the difference with the same minimum (and any clamp is pushed back onto `sizes[i]`). Only the two children on either side of the split change. Same 720/480 px pair limit.

```
R1   row[a*:960px, b:960px]           —Outwards R→  row[a*:972px, b:948px]
R2   row[a*, b]                       —Inwards R (edge LEFT)→  unchanged                 no left neighbour
R3   row[b:960px, a*:960px]           —Inwards R (edge LEFT)→  row[b:972px, a*:948px]
R4   row[x:960px, column[a*, b]:960px] —Outwards L→  row[x:948px, column[a*, b]:972px]   climbs past the column
R5   row[x, column[a*:540px, b:540px]] —Outwards D→  row[x, column[a*:552px, b:528px]]
R6   row[a*:1555px, b:365px]          —Outwards R→  row[a*:1560px, b:360px]             clamped at 360
R7   row[a*, column[b, c]]            —Outwards U→  unchanged                            no TOP neighbour anywhere
R8   holding Outwards R from R1       —×5→  a* grows 12+14+16+18+20 = 80 px
Rd1  row[a:960px, column[b, c]:960px], drag b's left border by −100 px
                                      →  row[a:860px, column[b, c]:1060px]
Rd2  row[a, column[b:540px, c:540px]], drag b's bottom border by +60 px
                                      →  row[a, column[b:600px, c:480px]]
Rd3  row[a, column[b, c]], drag b's right border  →  no resize (no right neighbour on any level)
```

## 7. Selection (Super+U / Super+I)

Sources: `next_focus` with `FocusDirection::Out` / `In` [mod.rs L1858–L1932](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/shell/layout/tiling/mod.rs#L1858-L1932), stack level `CosmicStack::handle_focus` [stack.rs L375–L397](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/shell/element/stack.rs#L375-L397), default bindings [data/keybindings.ron L17–L18](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/data/keybindings.ron#L17-L18).

In COSMIC, Super+U is `Focus(Out)` and Super+I is `Focus(In)`. The selection *is* the keyboard focus: a `KeyboardFocusTarget::Group { node, focus_stack }`. `focus_stack` is the path of children walked through (oldest first).

- **Out** from a window inside a stack, when the stack is not yet selected as a whole: selects the whole stack (`group_focused = true`; the stack's windows are deactivated). The tree is unchanged.
- **Out** otherwise: select the parent group of the focused node; the child we came from is pushed onto `focus_stack`. At the root: nothing happens.
- **In** from a selected group: pop the last `focus_stack` entry; if it is still a direct child, go to it, else go to the group's **first child**. If that child is a group it becomes the selection (with the rest of the path); if it is a stack, the stack is selected as a whole; if it is a window it gets focus.
- **In** from a whole-selected stack: back to its active window. **In** from a window: nothing.
- Any other focus change (directional focus, click, new window) ends the selection. Move, Stack, resize and Flip accept the selected group (see their sections; Flip acts on the group's parent).

```
U1   row[a, column[b*, c]]            —Out→  row[a, column[b, c]*]                     path [b]
U2   U1                               —Out→  row[a, column[b, c]]*                     path [b, column]
U3   U2                               —Out→  unchanged                                  root
U4   U2                               —In→   row[a, column[b, c]*]                     path [b]
U5   U4                               —In→   row[a, column[b*, c]]
U6   row[a, column[b, c]]* with an empty path, or the recorded child gone
                                      —In→   row[a*, column[b, c]]                     first child
U7   row[a, stack[b*, c]]             —Out→  row[a, stack[b, c]*]                      stack level first
U8   U7                               —Out→  row[a, stack[b, c]]*                      path [stack]
U9   U8                               —In→   row[a, stack[b, c]*]
U10  U9                               —In→   row[a, stack[b*, c]]
U11  a*                               —In→   unchanged
```

## 8. Stacks

Sources: `toggle_stacking` [mod.rs L2123–L2242](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/shell/layout/tiling/mod.rs#L2123-L2242), `toggle_stacking_focused` [mod.rs L2244–L2324](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/shell/layout/tiling/mod.rs#L2244-L2324), `CosmicStack::new` / `add_window` [stack.rs L179–L258](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/shell/element/stack.rs#L179-L258).

- **Window → stack** (Super+S on a window): the node is converted in place into a one-member stack. Same slot and weight; focus stays.
- **Stack → windows** (Super+S on a stack): the first member stays in the node as a plain window. Each further member `m_i` is placed with `map_to_tree(target = the previously placed member)`, i.e. placement rule 4 with an explicit target: each one nests into the previous one. **Quirk:** layout is not recomputed between these steps, so every member after the second sees its target's placeholder geometry of 100×100, and `w > h` is false: the first split follows the stack's shape, **every later split is a `column`**. Afterwards, with more than one member, the selection is the group that now holds them all (`parent(original node)`), with `focus_stack = [node of the previously active member]` (so Super+I goes there if it is a direct child, else to the first child). With one member, focus is on the window.
- **Selection → stack** (Super+S with a group selected): every window in the group's subtree, in pre-order (members of nested stacks included, in their tab order), becomes one new stack that replaces the group node in place (same slot and weight). The active member is **the first window** (`CosmicStack::new` sets `active: 0`), not the previously focused one. Focus goes to the stack.
- **Adding:** a move into a stack (M3: only when the parent has exactly two children and the mover is a plain window; first tab for Right, last otherwise); a new window while a stack is the most recent focus (§1 rule 1; last tab). Either way the added window becomes active.
- **Leaving:** S2 in §3 (move out at the end of the tab list, or Up/Down); closing (§2).

```
T1   row[a*, b]                       —Stack→  row[stack[a*], b]
T2   row[stack[a*], b]                —Stack→  row[a*, b]
T3   row[stack[a*, b, c], x]          —Stack→  row[column[a, column[b, c]]*, x]        slot is 960×1080: column first
T4   stack[a*, b, c]   (root, 1920×1080)
                                      —Stack→  row[a, column[b, c]]*                    first split row, then column
T5   stack[a*, b, c, d] (root)        —Stack→  row[a, column[b, column[c, d]]]*
T6   row[column[a, stack[b, c]]*:0.4, x:0.6]
                                      —Stack→  row[stack[a*, b, c]:0.4, x:0.6]
T7   row[column[a, b*], x] then Out   —Stack→  row[stack[a*, b], x]                     a active, not b
```

**Tessellate** leaves a stack made this way selected whole (T1, T6 and T7 differ only in that): PLAN.md D19.

## 9. Parking (minimise and restore), for reference

Sources: `unmap` [mod.rs L1308–L1381](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/shell/layout/tiling/mod.rs#L1308-L1381), `remap` [mod.rs L438–L549](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/shell/layout/tiling/mod.rs#L438-L549), `maximize_request` [shell/mod.rs L4637–L4681](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/shell/mod.rs#L4637-L4681).

`RestoreTilingState { parent, sibling, orientation, idx, sizes }` is recorded when a window leaves the tree:

- If its parent had exactly 2 children (the parent will collapse): `parent = None`, `sibling = the other child`.
- Otherwise: `parent = Some(parent)`, `sibling = None`.
- `orientation`, `idx` and `sizes` are the parent's, taken before removal.

On restore: if `parent` still exists, the window goes back at `idx`. If the parent's orientation is unchanged and it has exactly one child fewer than `sizes`, the stored sizes are restored (rescaled to the current length); otherwise `add_window(min(idx, len))`. Else, if `sibling` still exists, it is wrapped with the window in a new group with the stored orientation and sizes, the window at `idx`. Otherwise the window is placed like a new one.

Maximise does not use this: a tiled window is mapped maximised into the floating layer and, as far as could be seen, **keeps its tiling node** (layout just skips configuring maximised windows, [mod.rs L3110–L3120](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/shell/layout/tiling/mod.rs#L3110-L3120)). **Unconfirmed:** the full maximise path was not traced.

## 10. Drop zones (dragging a tiled window)

Sources: `TargetZone` [mod.rs L96–L112](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/shell/layout/tiling/mod.rs#L96-L112), the zone under the pointer `update_pointer_position` [mod.rs L3377–L3777](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/shell/layout/tiling/mod.rs#L3377-L3777), the drop `drop_window` [mod.rs L2657–L2815](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/shell/layout/tiling/mod.rs#L2657-L2815), the drag's geometry `geometries_for_groupview` [mod.rs L4242–L4545](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/shell/layout/tiling/mod.rs#L4242-L4545) with `GAP_MOUSE` [mod.rs L4209–L4211](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/shell/layout/tiling/mod.rs#L4209-L4211), the grabbed window's placeholder `unmap_as_placeholder` [mod.rs L1383–L1414](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/shell/layout/tiling/mod.rs#L1383-L1414), the start of a move `Shell::move_request` [shell/mod.rs L4003–L4036](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/shell/mod.rs#L4003-L4036), [L4083–L4090](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/shell/mod.rs#L4083-L4090), [L4171–L4197](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/shell/mod.rs#L4171-L4197), and the grab `MoveGrab::update_location` and its drop [grabs/moving.rs L386–L410](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/shell/grabs/moving.rs#L386-L410), [L902–L960](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/shell/grabs/moving.rs#L902-L960).

**During the drag.** Moving a tiled window starts the tiling overview with a pointer trigger. The window's node becomes a *grabbed placeholder* that keeps its slot. A tab dragged out of a stack instead leaves the stack at once and gets no placeholder; the stack keeps its other members. A floating window never gets tiling zones (it uses the floating snap zones). In the overview, the tree is laid out as a *group view*, computed fresh from the work area:

- each group keeps a **32 px band inside its edges** (`GAP_MOUSE`), and its children share what is left by their sizes;
- a child with a sibling on a side loses **16 px on that side**, so siblings are 32 px apart (8 px apart beside a placeholder, which is not traced further here);
- the root has no siblings, so it is the whole work area.

Windows are drawn in that layout, so the bands are visible gaps.

**Z-1. The node under the pointer.** Start at the root; while the node under the pointer is a group, go to the child whose group-view rectangle contains the pointer. The walk stops at a window or stack, at a placeholder, or at a group where no child contains the pointer (its band or a gap between children). Outside the root: nothing changes.

**Z-2. At a group** (the pointer is in its band or between children):

- the four bands are tested **Left, Up, Right, Down**, each 32 px thick and each taking its strip off the rectangle before the next is tested, so a corner goes to Left (top-left, bottom-left), Up (top-right) or Right (bottom-right): **`GroupEdge(group, dir)`**;
- otherwise the pointer is between two children: **`GroupInterior(group, i)`**, where child `i` is the one before the gap (the last child starting before the pointer, along the group's axis).
- A band that is already the zone is **80 px** thick instead of 32 (a little hysteresis). The walk only stops at a group when the pointer is outside every child, so this only widens the zone over the gaps between children.

**Z-3. At a window or stack** with group-view rectangle `r`:

- the **middle third in both axes** joins it: **`WindowStack(node)`**. The thirds are `round(w / 3)` and `round(h / 3)` px, and the region is half-open, from `r.x + w3` to `r.x + 2·w3`;
- otherwise the **nearest edge, as a fraction of the size**, not in pixels: `min(dx / w, 1 - dx / w)` against `min(dy / h, 1 - dy / h)`; a tie goes to Up or Down: **`WindowSplit(node, dir)`**.

**Z-4. The own slot.** Over the grabbed placeholder the zone is **`InitialPlaceholder`**: it is also the zone when the drag starts, so a drop without leaving it puts the window back. An empty workspace gets a placeholder as its root on the first motion over it, and the zone over it is `InitialPlaceholder` too.

**Z-5. Timing.** A new zone takes effect on a motion event at least **150 ms** after the pointer first left the current zone (**500 ms** when leaving the own slot); the drop uses the last zone that took effect. When the zone leaves the own slot, **the placeholder is removed and the tree closes up** as after a removal, so from then on the zones are those of the tree without the window. Moving the pointer to another output also removes it (`cleanup_drag`), and the zones there start from `Initial`.

**Z-6. Preview.** A `WindowSplit` inserts a placeholder into the tree, so the layout makes room where the window will go; a `WindowStack` draws a stacking indicator over the target; group zones draw a pill on the edge or between the children.

**Z-7. The drop** goes to the active workspace of the output under the pointer, with the last zone that took effect there. A zone whose node no longer exists counts as no zone. A workspace with tiling off gets a floating drop.

- `WindowStack(node)`: a window becomes a stack in place (same slot and weight); the dragged windows (every member, if a stack was dragged) are appended, and the last one is active.
- `WindowSplit(node, dir)`: `new_group(node, dragged, axis of dir)`, 0.5/0.5 in the node's slot, the dragged window first for Left and Up. It always nests, even inside a group along the same axis.
- `GroupEdge(group, dir)`: along the group's axis, `add_window` at the start (Left, Up) or the end, a `1/(n+1)` share; across it, `new_group(group, dragged, axis of dir)` wraps the whole group, 0.5/0.5, the dragged window first for Left and Up.
- `GroupInterior(group, i)`: `add_window(min(i + 1, n))`, between children `i` and `i + 1`, a `1/(n+1)` share.
- `InitialPlaceholder(p)`: the window takes the placeholder's slot (back in place, or the root of an empty workspace).
- `Initial`, or no zone: placed like a new window (§1).

The cases use the defaults (1920×1080 work area). Positions are in the group view; "x from another screen" means the dragged window comes from another output, so the tree below is not changed by its leaving.

```
Z1   row[a, b], x from another screen over the middle third of b   →  row[a, stack[b, +x]]
Z2   row[a, stack[+b, c]], x over the middle third of the stack     →  row[a, stack[b, c, +x]]
Z3   row[a, b], x over b nearer its right edge                       →  row[a, row[b, x]]          nests
Z4   row[a, b], x over b nearer its top edge                         →  row[a, column[x, b]]
Z5   x over a 1920×1080 window y at (100, 80) from its top-left     →  row[x, y]                  0.052 < 0.074: Left, though Up is nearer in px
Z6   x over a 1920×1080 window y at (480, 270): a tie               →  column[x, y]               Up
Z7   row[a:0.6, b:0.4], x in the root's right band                   →  row[a:0.4, b:4/15, x:1/3]
Z8   row[a:0.6, b:0.4], x in the root's left band                    →  row[x:1/3, a:0.4, b:4/15]
Z9   row[a, b], x in the root's top band                             →  column[x, row[a, b]]
Z10  row[a, b], x in the root's top-left / top-right / bottom-right / bottom-left corner
                                                                      →  Left / Up / Right / Left
Z11  row[a, b, c], x between b and c                                  →  row[a, b, x, c]            1/4 each
Z12  row[a, column[b, c]], x 0–32 px from the screen's right edge    →  row[a, column[b, c], x]    the root's band
Z13  Z12, x 32–64 px from the screen's right edge                    →  row[a, row[column[b, c], x]]  the column's band
Z14  row[a, column[b, c]], x in the column's top band                →  row[a, column[x, b, c]]
Z15  row[a, column[b, c]], x between a and the column                →  row[a, x, column[b, c]]
Z16  row[a, x], x dragged and dropped over its own slot              →  row[a, x]                  unchanged
Z17  (empty), x from another screen                                   →  x
Z18  row[a, x, b], x dragged; after the slot closed, over a's middle →  row[stack[a, +x], b]       0.5/0.5
Z19  row[a, stack[b, +c]], tab c dragged out over its stack's middle →  row[a, stack[b, +c]]       rejoins as the last tab
Z20  row[a, stack[b, +c]], tab c dragged out over a's left part     →  row[row[c, a], stack[b]]
Z21  the zone's node is gone by the drop                              →  placed as a new window (§1)
Z22  x dragged within 150 ms of entering a new zone, then dropped    →  the previous zone applies
```

**Unconfirmed:** Z22 and the 500 ms delay are read from the code, not run; the 80 px band was not traced past `update_pointer_position`.

**Tessellate departs from Z22** (difference 21): a release takes the zone under the pointer at once, its delay passed or not, so a quick drag lands where it is released; the delays only keep the layout still while the pointer moves.

## 11. Swap mode (Super+X)

Sources: the default binding [keybindings.ron L87](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/data/keybindings.ron#L87), the action [actions.rs L884–L902](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/input/actions.rs#L884-L902), the keyboard grab [grabs/swap.rs L32–L92](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/shell/layout/tiling/grabs/swap.rs#L32-L92), the end of the mode [input/mod.rs L2409–L2427](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/input/mod.rs#L2409-L2427) and `keyboard_swap` [input/mod.rs L2701–L2810](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/input/mod.rs#L2701-L2810), `swap_trees` [mod.rs L840–L1286](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/shell/layout/tiling/mod.rs#L840-L1286), `next_focus` with a swap descriptor [mod.rs L1837–L2082](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/shell/layout/tiling/mod.rs#L1837-L2082), the indicator [swap_indicator.rs L87–L105](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/shell/element/swap_indicator.rs#L87-L105), drawn over the focused node [mod.rs L5415–L5445](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/shell/layout/tiling/mod.rs#L5415-L5445).

**How it is driven.** Pressing Super+X records the focused node (a window, a stack's focused tab, or a selected group) as the *source*, grabs the keyboard and starts the tiling overview with a `KeyboardSwap` trigger. While the keys are held, the grab ignores releases and turns every press of a key bound to a Focus action (the arrows, HJKL; matched by key alone, whatever the modifiers) into that Focus action: focus moves as Super+arrow moves it (§4), across outputs too, except that it never enters the source's own subtree (Focus In on the source and Focus Out to one of its ancestors do nothing). A "Swap windows" indicator (icon `window-swap-symbolic`) covers the focused node while it isn't the source. Releasing any modifier of the binding, or the X key itself, ends the mode and swaps the source with whatever has focus then. Escape cancels grabs only with no modifier held, so it doesn't end swap mode while Super is down; moving focus back to the source and releasing swaps nothing.

**What the swap does** (`swap_trees`):

- **W1. Two nodes of one tree.** `swap_nodes(…, TakeChildren)`: the two nodes exchange places, each with its whole subtree. A group's sizes are kept by index and not touched, so **each slot keeps its size** and the nodes take the other's (unlike Move's M5, where the sizes go with the nodes). Nothing else in the tree changes, and focus stays on the source, now in its new place.
- **W2. Nodes on another output or workspace** (focus moved there): the nodes' data and children are exchanged between the two trees, again leaving both slots' sizes; focus follows the source. With focus on an empty workspace of another output, the source moves there (`move_tree`).
- **W3. A stack's tab** (the source, or the target, is a stack with a focused tab): only that tab is swapped. The other node's windows are put into the stack at the tab's index, and the tab becomes a window of its own in the other node's place. Two tabs of two stacks trade places, each stack keeping which index is active.

### Test cases

```
W1-1  row[a*:0.3, b:0.7]                 —Swap R→  row[b:0.3, a*:0.7]                slots keep their sizes
W1-2  column[row[a*, b], c]              —Swap D→  column[row[c, b], a*]             any two windows; the tree's shape stays
W1-3  row[a*, column[b, c]]              —Swap R→  row[b, column[a*, c]]             the target is Focus R's window (§4)
W1-4  row[a*, b, c]   X held, R, R       —Swap→    row[c, b, a*]                     focus walks; one swap on release
W1-5  row[column[a, b]*:0.6, c:0.4]      —Swap R→  row[c:0.6, column[a, b]*:0.4]     a selected group swaps whole
W3-1  row[stack[a*, b], c]               —Swap R→  row[stack[c, b], a*]              a tab swaps alone
W-edge row[a*, b]                        —Swap L→  Focus L leaves the output: W2 with that output's focused window
```

## 12. The floating layer: stacking and Super+arrow

Sources: the stages drawn, front to back, sticky windows over the workspace's [focus/order.rs L418–L429](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/shell/focus/order.rs#L418-L429), and in a workspace the floating layer pushed before the tiling layer [workspace.rs L1773–L1827](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/shell/workspace.rs#L1773-L1827), the pointer looking in the floating layer first [workspace.rs L965–L979](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/shell/workspace.rs#L965-L979), maximising into the floating layer `Shell::maximize_request` [shell/mod.rs L4638–L4681](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/shell/mod.rs#L4638-L4681), focus `Shell::next_focus` [shell/mod.rs L4247–L4377](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/shell/mod.rs#L4247-L4377).

1. **Two layers per workspace.** Floating windows are drawn over the tiling layer, always: the workspace pushes its floating elements first, and elements go front to back, so no tiled window is ever drawn over a floating one, whichever was focused last; the pointer finds a floating window first too. Sticky windows (on every workspace) have a layer of their own over both. A maximised window, tiled or not, is mapped into the floating layer while it is maximised, so it covers the tiles. Within the floating layer, focusing a window raises it with its transients, and a modal dialog with its parents ([focus/mod.rs L519–L571](https://github.com/pop-os/cosmic-comp/blob/6f95d214e706df341bf3a056ad837a3301b8711e/src/shell/focus/mod.rs#L519-L571)); dialogs float, so a tiled window's dialog is above every tile too.
2. **From a tiled window, Super+arrow walks the tree only** (§4): a floating window is never a target, however near. Past the edge of the tree, focus goes on as in §4 rule 5. From a maximised window: the edge.
3. **From a floating (or sticky) window, only the other floating and sticky windows of the output's active workspace are candidates**, never a tiled one. Only the top-left corners count, along the direction's axis, and nothing across it:
   - Left: candidates whose `x` is at most the focused window's, the nearest `x` first; one at the same `x` only if no other is left of it (its distance counts as `i32::MAX`). Up: the same with `y`.
   - Right: candidates whose `x` is greater, the nearest first. Down: the same with `y`.
   - Ties: `min_by_key` keeps the first (Left, Up) and `max_by_key` the last (Right, Down) in the floating space's element order.
   - None: the edge (§4 rule 5): another output or workspace, even with a tiled window that way on this one.
4. So **Super+arrows never cross between the layers**: a floating window is reached with the pointer, the window switcher or another shortcut, and from it the arrows reach only floating windows.

```
FL1  row[a*, b], f floating over a|b       —Focus R→  b               the tree walk; f is never a target
FL2  f*(x 100), g(x 500), h(x 300) floating —Focus R→  h               the nearest left edge to the right
FL3  f*(x 100, y 0), g(x 120, y 800)       —Focus R→  g               nothing across the axis counts
FL4  f*(x 100), g(x 100) floating          —Focus L→  g               the same x: only as a last resort
FL5  f* floating, only tiled windows to its right  —Focus R→  ⇒ None ⇒ SwitchOutput(R)
```

**Tessellate** keeps the first point (floating windows are kept above their desktop's tiled ones, `KWIN-NOTES.md` 140) but, as asked after dogfooding, lets the arrows cross the layers: PLAN.md D15, and docs/questions.md Q9 for the alternatives.

## Not covered

Move to another workspace with Super+Ctrl+Shift+arrows was not read in detail. Swap mode was read for §11, but its rendering in the overview (how the other windows look while it lasts) was not traced.

## Differences from PLAN.md

Each item: what PLAN.md says, what COSMIC does, and a recommendation that keeps to the plan's goals (COSMIC parity, plus monocle and multi-window selection).

1. **Directional focus is a tree walk, not a rectangle search, and has no MRU tie-break.** PLAN.md ("Directional queries") says focus, move and swap use computed rectangles, with ties broken by most-recently-focused "as in COSMIC". COSMIC climbs the tree to the first ancestor with the right axis and a sibling in that direction, then descends: first/last child in same-axis groups, nearest reference point in perpendicular groups, ties to the first child (§4). *Recommendation:* implement COSMIC's walk in the engine (it is pure tree logic plus `rects`), and drop the MRU tie-break from the plan. For the Down reference point (top-right corner, F7), fix it to the top centre and record it as a deliberate deviation, since it is asymmetric with Up and picks a window that is not below the focused one; the lead may prefer exact parity instead.

2. **Move is tree-based, with nine distinct branches.** PLAN.md's one-line rule ("detach the subtree and reinsert it next to the neighbour in that direction") does not match: COSMIC wraps the nearest perpendicular ancestor (M1), enters a neighbouring group or stack only when the parent has exactly two children (M3, M4), swaps in two-child groups (M5), and forks a same-axis subgroup with the neighbour in groups of three or more (M6). *Recommendation:* implement §3 exactly, using the test cases as the first engine move tests, and replace the plan's line with a pointer to this file.

3. **Move out of a climbed group gives the wrong share for Right/Down (M2 quirk).** *Recommendation:* give the fresh `1/(n+1)` share to the moved node in all directions (what the code clearly intends), and mark M2-1 as a deliberate deviation. Tree shape stays identical to COSMIC.

4. **The edge of the tree goes to a workspace for one axis.** PLAN.md says moving (and focusing) past the screen edge goes to the next screen. COSMIC, with its default vertical workspace layout, sends Up/Down to the previous/next workspace and only Left/Right to another output. Also, a move leaves the tree only from the root's edge: once it climbs one level it always lands in that ancestor (M1 or M2; M7-2, M7-4). *Recommendation:* keep the plan's "next screen" for all four directions (Plasma's desktop grid has no single workspace axis, and Meta+Ctrl+Shift+arrows already moves between desktops), but copy COSMIC's rule for *when* a move leaves the tree (only after MoveFurther). Optionally fall through to the adjacent desktop when there is no screen in that direction.

5. **Focus onto another screen lands on that screen's last-focused window**, not on the geometric neighbour. *Recommendation:* copy COSMIC: on SwitchOutput-like focus, activate the most recently focused window of the target screen's current desktop.

6. **Arrival on another screen wraps the root.** PLAN.md: "insert the subtree on the target screen's tree on the side facing the source". COSMIC does exactly that, specifically by wrapping the whole target root in a new two-child group along the move axis (0.5/0.5), never appending to an existing same-axis root (A-3). *Recommendation:* adopt as written; make PLAN.md say "wraps the root".

7. **Same-axis nesting is never merged, and moves create it on purpose.** PLAN.md's feature table (n-ary groups row) says "splitting a child along its parent's direction adds a sibling", which COSMIC never does: placement always nests (P3, P4), and M1, M6, S2 and toggle create `row[row[…]]`. *Recommendation:* keep the engine design (nesting, as decided) and fix the feature-table wording. The driver must render nested same-direction KWin tiles; add that to the spikes if it is not already covered.

8. **Placement details.** PLAN.md's placement steps match on shape, with these refinements: (a) the target is the most recent focus-history entry that is in this tree, so a floating window focused later does not prevent splitting the last tiled one (P7); (b) with no target, the root is split by the *output's full size*, not the work area (P8); (c) square targets split as `column` (`w > h` is strict, P5); (d) joining the focused stack has no setting in COSMIC and also applies when the focused stack is floating; it is skipped for dialogs, windows that open minimised or maximised, and floating-exception windows when the stack is tiled; (e) a new tiled window unmaximises every maximised window on the workspace. *Recommendation:* adopt (a)–(c) and (e) exactly; for (d) keep the plan's setting, default on, with COSMIC's exclusions (floating stacks are out of scope for v1).

9. **Removal matches PLAN.md and INVARIANTS.md 10–12**, with the exact formula `w_i / (1 - w_removed)` for groups of three or more. One extra rule for stacks: closing a member keeps the active *index* (`min(active, len - 1)`), so closing a member before the active one activates the next member (X7). *Recommendation:* copy, and add X7 to the engine tests; it is the visible COSMIC behaviour.

10. **Toggle orientation flips the parent of the selection, not the selection.** PLAN.md: "flip the focused group", and flip "applies to the selection". In COSMIC the flipped group is always `parent(focused node)`, so with a group selected, that group's parent flips (O4). *Recommendation:* copy COSMIC (a selection exists in COSMIC, so this is a parity question, not a plan extension), and reword the plan. Weights are kept as fractions, which matches the plan's "driver rebuilds that subtree".

11. **Selection steps through the stack level, and In falls back to the first child.** PLAN.md's Selection is a pure ancestor path. COSMIC adds a step: Out from a stack member first selects the whole stack (U7), and In from a group whose recorded child is gone goes to its first child (U6). COSMIC also has no "shrink" past the original window: In on a window does nothing. *Recommendation:* represent "whole stack selected" as `path = [stack]` with a flag (or as the stack being the selected node with focus still on its active member), and implement the first-child fallback; key bindings stay as the plan decided (Meta+U / Meta+Shift+U).

12. **Unstacking re-places members as a chain of nested splits, and leaves the result selected.** PLAN.md does not specify unstacking. COSMIC nests each member into the previous one; the first split follows the stack's shape, every later one is a `column` (a placeholder-geometry quirk), and the new group becomes the selection (T3–T5). *Recommendation:* copy it exactly, including the column chain: it is deterministic, visible, and simple to test. Revisit only if users find it odd.

13. **Stacking a selection activates the first window**, not the one that was focused (T6, T7). *Recommendation:* keep the previously focused window active (a small deviation in favour of the plan's "activation is tab selection" rule), and record it as a deviation; or copy COSMIC if exact parity is preferred.

14. **Moving into a stack is narrower than the plan assumes.** PLAN.md ("Keyboard" under Window stacks) asks whether Meta+Shift+arrow into a stack adds the window to it. Answer: only when the window's parent group has exactly two children and the mover is a plain window (not a stack, not a selected group); it joins as the first tab when moving Right and the last tab otherwise. With three or more siblings the window forks with the stack instead (M3-5). Inside a stack, Left/Right reorder tabs, and moving past the end (or Up/Down) takes the window out and splits the stack's own slot (S1, S2). *Recommendation:* copy §3 M3 and S1–S3 exactly; close the open question in PLAN.md.

15. **Keyboard resize is modal, and its limits are in pixels.** PLAN.md uses Meta+Shift+Alt+arrows through `Tile.resizeByPixels()`. COSMIC uses a resize mode (Super+R outwards, Super+Shift+R inwards, then arrows), steps of 12–20 px, a 360 px (row) / 240 px (column) minimum, and only ever changes the two children on either side of one split (§6). *Recommendation:* keep the plan's bindings, but compute keyboard resizes in the engine with COSMIC's edge choice, step sizes and limits (as weights from `setArea`), instead of `Tile.resizeByPixels()`, whose effect on other siblings is KWin's rather than COSMIC's. Check in the spike that KWin's own edge drag also changes only the two neighbours; if not, note it in KWIN-NOTES.md.

16. **Parking needs a sibling, and COSMIC does not park on maximise.** PLAN.md's `RestoreHint` has `parent, index, axis, weights`. COSMIC also stores `sibling` for the case where the parent collapses on removal, and rebuilds the pair around that sibling on restore (§9). COSMIC also seems to keep a maximised tiled window's node in the tree (unconfirmed). *Recommendation:* add `sibling?: NodeId` to `RestoreHint` and implement §9's restore order; keep parking on maximise as the plan decided (KWin has no equivalent of COSMIC's floating-layer maximise), but note it as a deviation.

17. **Sizes are integer pixels in COSMIC.** The engine's float weights will not reproduce COSMIC's rounding (remainders go to the last child). *Recommendation:* keep weights; test with a tolerance (see Notation).

18. **Drop zones: what PLAN.md's summary gets right and wrong** (§10). The middle third joins or makes a stack (Z1, Z2), as the plan says, and the rest of a window splits it (Z3, Z4), but by the nearest edge *as a fraction of the size*, ties going Up or Down (Z5, Z6), and a split always nests. "Within a few pixels of a group's outer edge → insert into the group" is two zones in COSMIC: a 32 px band inside each group's edges (nested groups' bands lie inside their parents', Z12, Z13), which inserts at the start or end along the group's axis (Z7, Z8, Z14) but *wraps the whole group* across it (Z9, Z13); and the gaps between children, which insert at that index (Z11, Z15). "Another output → initial placement" is not what COSMIC does: the zones work on every output's tree, and initial placement is only for an empty workspace (Z17), a drop before any zone took effect, or a stale zone (Z21). *Recommendation:* copy every zone and drop rule exactly, and reword the plan's summary.

19. **COSMIC draws the drag in a group view; Tessellate draws the layout.** COSMIC lays the windows out with 32 px bands and gaps while dragging, so the group zones are visible gaps. KWin can't do that cheaply, and PLAN.md shows the layout as it will be instead. *Recommendation (done in the engine):* carve the same bands out of the on-screen rectangles instead: each group's band is the 32 px inside its rectangle that its ancestors' bands left, and siblings lose 16 px each side of the edge between them. The zone rules are COSMIC's applied to those rectangles, on the layout as the drag shows it (difference 20). COSMIC previews only a split with a placeholder (Z-6); Tessellate shows the layout after the drop for every split and group zone, with an empty tile (the placeholder) where the window will go, so the other windows make room, and for a stack zone the layout without the window. The dragged window shows where it will end up (the drop run on a copy) by taking that place's size, for every zone: the placeholder's, or a stack member's; KWin's outline isn't shown for it (it still marks a tab dragged out of its bar, which has no frame under the pointer).

20. **The dragged window's slot closes up, as in COSMIC.** PLAN.md first kept the slot for the whole drag, so the layout never moved under the pointer; spike S10 showed KWin copes with the tiles rewritten mid-move (`KWIN-NOTES.md` 175, 176), so Tessellate now follows COSMIC. *Done (the engine's `Engine.dragPreview` and `dropTarget`, which the controller and driver apply, PLAN.md, Mouse interaction):* once a zone other than its own slot takes effect, or the pointer goes to another workspace, the slot closes up as after a removal (Z-5), and the zones are found on the layout as shown: without the window, or with the zone in effect's placeholder. Before that, its own slot and the gaps beside it cancel (Z16; in COSMIC the gaps go with the slot). Over the placeholder, the gaps beside it and any node only the preview has (the group a split or a wrap makes around its target), the zone in effect holds, so no zone comes from the preview alone. Every other zone names nodes of the tree, and the drop checks it against the tree once the window has left it, so it gives the tree the preview showed, node ids included (Z18). A tab dragged out of a bigger stack has no own slot, as in COSMIC; once the slot has closed it has left its stack (Z19, Z20). In monocle nothing reflows (difference 23).

21. **Timing and hysteresis as in COSMIC, but not at the release.** A new zone takes effect only after 150 ms, 500 ms when leaving the own slot, and a group band that is the zone in effect is 80 px thick instead of 32 (Z-2). A stack zone in effect holds while the pointer is in the middle third of its target that gave it, on the layout shown when it was found: once it takes effect the dragged window's slot closes and the target grows under the pointer, which is then over another of its zones (COSMIC, which shows no stack zone's layout, has no such case). Outside that area zones are found as usual on the layout shown, and the area goes with the zone. In COSMIC a release within the delay drops into the zone in effect, not the one under the pointer (Z22); in Tessellate the release takes the zone under the pointer at once (over the own slot before it has closed, a cancel), except that a release inside the zone in effect's rectangle lands there, where the window shows it (the placeholder, or a stack zone's stack). A quick drag, released before any zone has taken effect, then lands where it is released, as it did before live reflow, rather than back in its slot or wherever the layout last showed; the delays only stop the layout flickering while the pointer moves (the maintainer's choice, PLAN.md decisions log, Q27). *Done:* the controller keeps the delays (`src/controller/drag.ts`) and tells the engine the zone in effect. The engine widens the band in effect over the gaps between children, where COSMIC's walk stops at the group; elsewhere the children's tiles fill the group, as the bands are carved out of them (difference 19), so the band stays 32 px there (done in the engine).

22. **Only one window is dragged.** COSMIC can drag a whole stack by its tab bar and drops every member (§10 Z-7); KWin moves one window, and PLAN.md's tab drag-out is one window too. *Recommendation:* drag one window in v1 (a one-window stack moves as a stack), and drag whole stacks with the tab-bar work in phase 4 if wanted.

23. **Monocle has no COSMIC counterpart.** *Recommendation:* in monocle the work area is one slot: a window from another workspace is placed as a new one, and the workspace's own windows cancel.

24. **A drop on a workspace with tiling off floats** (Z-7). The engine doesn't read the tiling flag, so this is the controller's check before it asks for a zone.

25. **Floating windows and Super+arrows** (§12). COSMIC draws the floating layer over the tiling layer and never lets the arrows cross between them. *Recommendation (after dogfooding):* keep floating windows above their desktop's tiled ones with KWin stacking constraints, and let the arrows cross by geometry (PLAN.md D15).

Monocle has no COSMIC counterpart, so nothing here constrains it.
