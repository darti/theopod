#!/usr/bin/env python3
"""Bounds the stack depth of the firmware's tasks from the disassembly.

Frame sizes are only visible in the disassembly: the xtensa `entry a1, N`
immediate or, past 32 KiB, an `l32r` literal subtracted from a1
(`sub aX, a1, aY; movsp a1, aX`). From each task's poll function this walks
the direct calls (`call0`, `call8`) and the indirect calls whose target an `l32r`
loads (`callx0`, `callx8`), and sums the deepest simple chain of frames
(recursion counts once; see `deepest`). Calls through vtables are not
resolved: keep a margin below the real stack size. A 53 KB request frame on
core1's 48 KiB SD owner stack, then a 99 KB network chain on core0's 47 KB main
stack, both overflowed on the board (t-133).

Usage: frame-check.py DISASSEMBLY PATTERN=LIMIT [PATTERN=LIMIT ...]
DISASSEMBLY is `xtensa-esp32s3-elf-objdump -d -C` output of the firmware.
Each embassy task poll (`TaskStorage<...>::poll`) is bounded by the first
PATTERN its name contains. Exits 1 when a task's deepest chain exceeds its
LIMIT bytes, or when a PATTERN matches no task. Standard library only.
"""

import re
import sys

HEADER = re.compile(r"^([0-9a-f]+) <(.*)>:$")
ENTRY = re.compile(r"\bentry\s+a1, (0x[0-9a-f]+|\d+)")
# objdump appends `<symbol>` only when a symbol happens to be near the value.
LITERAL = re.compile(r"\bl32r\s+(a\d+), .*\(([0-9a-f]+)(?: <[^()]*>)?\)\s*$")
SUB_SP = re.compile(r"\bsub\s+(a\d+), a1, (a\d+)")
MOVSP = re.compile(r"\bmovsp\s+a1, (a\d+)")
# Rust and the C blobs use the windowed ABI's call8 only: a call4 or call12 is
# inline data (a jump table) objdump decodes as code. Checked on the t-314
# image: the only call4 landing on a function entry outside such data are
# xtensa-lx-rt's reset and exception vectors, which no task calls. Counting one linked the
# audio feeder to a Slint UI chain, 5,344 B on a 2,048 B bound (t-314).
CALL = re.compile(r"\bcall(?:0|8)\s+([0-9a-f]+)\b")
CALLX = re.compile(r"\bcallx(?:0|8)\s+(a\d+)")
ADDRESS = re.compile(r"^\s*([0-9a-f]+):")
# An `l32r` operand: the 4-byte literal slot it loads.
SLOT = re.compile(r"\bl32r\s+a\d+, ([0-9a-f]+)\b")
TASK = "TaskStorage<"
PROLOGUE_LINES = 24


def parse(lines):
    """Returns ({function: frame bytes}, {function: callees})."""
    functions, current = {}, None
    for line in lines:
        header = HEADER.match(line)
        if header:
            current = header.group(2)
            functions[current] = (int(header.group(1), 16), [])
        elif current is not None:
            functions[current][1].append(line)
    names = {address: name for name, (address, _) in functions.items()}
    slots = literal_slots(functions.values())
    frames, calls = {}, {}
    for name, (_, body) in functions.items():
        frames[name] = frame(body)
        calls[name] = callees(body, names, slots)
    return frames, calls


def literal_slots(functions):
    """Literal pool slots: those an `l32r` loads from just before its function.

    `l32r` reaches back only, and the linker puts a function's pool between
    the previous function's start and its own. An `l32r` objdump decodes from
    data (Slint tables) can name any address: trusting it hid a real
    `Store::store` -> `request_boxed` call, 1,984 B of the network chain (t-342).
    """
    starts = sorted(address for address, _ in functions)
    previous = dict(zip(starts[1:], starts))
    slots = set()
    for address, body in functions:
        floor = previous.get(address, address)
        for text in body:
            slot = SLOT.search(text)
            if slot and floor <= int(slot.group(1), 16) < address:
                slots.add(int(slot.group(1), 16))
    return slots


def in_literal(text, slots):
    """Whether the instruction starts inside a literal slot (data, not code)."""
    address = ADDRESS.match(text)
    if not address:
        return False
    start = int(address.group(1), 16)
    return any(start - offset in slots for offset in range(4))


def frame(body):
    """Frame bytes from a function prologue."""
    size, literals, moved = 0, {}, {}
    for text in body[:PROLOGUE_LINES]:
        entry = ENTRY.search(text)
        if entry and not size:
            size = int(entry.group(1), 0)
        literal = LITERAL.search(text)
        if literal:
            literals[literal.group(1)] = int(literal.group(2), 16)
        sub = SUB_SP.search(text)
        if sub and sub.group(2) in literals:
            moved[sub.group(1)] = literals[sub.group(2)]
        movsp = MOVSP.search(text)
        if movsp:
            # The frame is the literal subtracted from a1 into this register.
            size = max(size, moved.get(movsp.group(1), 0))
            break
    return size


def callees(body, names, slots):
    """Functions called directly, or through a literal loaded address.

    A function's literal pool precedes it, so objdump decodes the pool as
    the previous function's code: a slot read as `call8` once linked the SD
    owner to the network's request frame, 44,160 B on 43,008 B (t-342).
    """
    found, literals = set(), {}
    for text in body:
        if in_literal(text, slots):
            continue
        literal = LITERAL.search(text)
        if literal:
            literals[literal.group(1)] = int(literal.group(2), 16)
            continue
        call = CALL.search(text)
        if call and int(call.group(1), 16) in names:
            found.add(names[int(call.group(1), 16)])
        callx = CALLX.search(text)
        if callx and literals.get(callx.group(1)) in names:
            found.add(names[literals[callx.group(1)]])
    return found


def components(root, calls):
    """Call cycles reachable from root: ({function: cycle id}, [members]).

    Tarjan's strongly connected components, iterative: a call chain can be
    deeper than Python's recursion limit. A function in no cycle is a
    component of its own.
    """
    index, low, stack, on_stack = {root: 0}, {root: 0}, [root], {root}
    component, members = {}, []
    work = [(root, iter(sorted(calls.get(root, ()))))]
    while work:
        name, children = work[-1]
        for child in children:
            if child not in index:
                index[child] = low[child] = len(index)
                stack.append(child)
                on_stack.add(child)
                work.append((child, iter(sorted(calls.get(child, ())))))
                break
            if child in on_stack:
                low[name] = min(low[name], index[child])
        else:
            work.pop()
            if work:
                parent = work[-1][0]
                low[parent] = min(low[parent], low[name])
            if low[name] == index[name]:
                group = []
                while True:
                    member = stack.pop()
                    on_stack.discard(member)
                    component[member] = len(members)
                    group.append(member)
                    if member == name:
                        break
                members.append(group)
    return component, members


# Chain extensions searched inside one call cycle before settling for an
# upper bound. The t-342 image's largest cycle (34 redb functions) needs far
# fewer.
CYCLE_STEPS = 1_000_000


def deeper(chain, best):
    """Whether chain beats best: deeper, or as deep and exact where best is not.

    An exact chain as deep as a bound one makes the maximum exact.
    """
    return chain[0] > best[0] or (chain[0] == best[0] and chain[2] and not best[2])


class CycleTooLarge(Exception):
    """A cycle's simple chains exceed CYCLE_STEPS."""


def deepest(root, frames, calls):
    """(bytes, chain, exact) of the deepest simple call chain from root.

    A chain never repeats a function: recursion counts once. Exact and
    independent of set order: the call graph is condensed into its cycles
    (strongly connected components); inside a cycle every simple chain is
    searched, and the deepest chain from a function outside the current
    cycle, which no chain can come back from, is memoised. A cycle whose
    chains exceed CYCLE_STEPS reads the sum of its frames plus its deepest
    exit: an upper bound (exact False), never an under-report.
    """
    component, members = components(root, calls)
    ordered = {}
    memo, exits = {}, {}

    def callees(name):
        if name not in ordered:
            ordered[name] = sorted(calls.get(name, ()))
        return ordered[name]

    def leave(name):
        """Deepest chain from a callee of name outside name's cycle."""
        if name not in exits:
            best = (0, [], True)
            for callee in callees(name):
                if component[callee] != component[name]:
                    below = walk(callee)
                    if deeper(below, best):
                        best = below
            exits[name] = best
        return exits[name]

    def search(name):
        """Every simple chain from name inside its cycle, then out of it."""
        group = component[name]
        best = None
        path, on_path, steps = [], set(), [0]

        def extend(member, depth):
            nonlocal best
            steps[0] += 1
            if steps[0] > CYCLE_STEPS:
                raise CycleTooLarge
            depth += frames.get(member, 0)
            path.append(member)
            on_path.add(member)
            below = leave(member)
            chain = (depth + below[0], path + below[1], below[2])
            if best is None or deeper(chain, best):
                best = chain
            for callee in callees(member):
                if component[callee] == group and callee not in on_path:
                    extend(callee, depth)
            path.pop()
            on_path.discard(member)

        extend(name, 0)
        return best

    def walk(name):
        if name not in memo:
            try:
                memo[name] = search(name)
            except CycleTooLarge:
                group = members[component[name]]
                below = max(leave(member)[0] for member in group)
                cycle = sum(frames.get(m, 0) for m in group)
                memo[name] = (cycle + below, [name], False)
        return memo[name]

    sys.setrecursionlimit(max(sys.getrecursionlimit(), 8 * len(frames) + 1000))
    return walk(root)


def main():
    if len(sys.argv) < 3 or any("=" not in arg for arg in sys.argv[2:]):
        sys.exit(__doc__)
    bounds = []
    for arg in sys.argv[2:]:
        pattern, limit = arg.rsplit("=", 1)
        bounds.append((pattern, int(limit)))
    with open(sys.argv[1], errors="replace") as dump:
        frames, calls = parse(dump)
    tasks = [name for name in frames if TASK in name and name.endswith(">::poll")]
    failed, used = [], set()
    for task in sorted(tasks):
        bound = next(((p, limit) for p, limit in bounds if p in task), None)
        if bound is None:
            continue
        used.add(bound[0])
        if not frames.get(task):
            # Regression (t-200): GCC objects' `.xt.prop` tables made objdump
            # print the Rust code as data, so every task read 0 bytes.
            sys.exit(f"frame-check: no frame in {task[:140]}: unreadable disassembly")
        size, chain, exact = deepest(task, frames, calls)
        over = size > bound[1]
        kind = "" if exact else " (upper bound: a call cycle too large to search)"
        print(f"{'OVER' if over else 'ok  '} {size:6} / {bound[1]:6} {task[:140]}{kind}")
        if over:
            failed.append(task)
            for name in chain[:16]:
                print(f"         {frames.get(name, 0):6} {name[:140]}")
    missing = [pattern for pattern, _ in bounds if pattern not in used]
    if missing:
        sys.exit(f"frame-check: no task matches {', '.join(missing)}")
    if failed:
        sys.exit(f"frame-check: {len(failed)} task stack(s) over their bound")


if __name__ == "__main__":
    main()
