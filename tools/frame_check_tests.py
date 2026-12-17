#!/usr/bin/env python3
"""Tests frame-check.py's call edges and deepest chains (t-318, t-342).

Usage: python3 -I tools/frame_check_tests.py
"""

import importlib.util
import pathlib
import unittest

SPEC = importlib.util.spec_from_file_location(
    "frame_check", pathlib.Path(__file__).with_name("frame-check.py")
)
frame_check = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(frame_check)


def calls_of(dump):
    """Callees per function of a disassembly fixture."""
    return frame_check.parse(dump.splitlines())[1]


class CallTests(unittest.TestCase):
    DUMP = """\
00006000 <R>:
    6000:\tentry\ta1, 32
    6003:\tcall8\t7000 <D>
    6006:\tl32r\ta8, 5ffc (8000 <I>)
    6009:\tcallx8\ta8
    600c:\tcall4\t9000 <J>
    600f:\tcall12\t9000 <J>
    6012:\tretw.n
00007000 <D>:
    7000:\tentry\ta1, 64
    7003:\tretw.n
00008000 <I>:
    8000:\tentry\ta1, 128
    8003:\tretw.n
00009000 <J>:
    9000:\tentry\ta1, 4096
    9003:\tretw.n
"""

    def calls(self):
        # objdump prints the address the `l32r` loads (I's) in parentheses.
        return calls_of(self.DUMP)["R"]

    def test_call8_is_followed(self):
        self.assertIn("D", self.calls())

    def test_l32r_loaded_callx8_is_followed(self):
        self.assertIn("I", self.calls())

    def test_jump_table_call4_and_call12_are_ignored(self):
        # Regression (t-314): call4/call12 in Rust and C bodies are inline
        # data (jump tables), not calls.
        self.assertNotIn("J", self.calls())


class LiteralPoolTests(unittest.TestCase):
    def test_pool_before_its_user_read_as_call8_is_skipped(self):
        # Regression (t-342): C's pool slot at 1004, decoded as A's code,
        # read as `call8` linked the SD owner to the network request frame.
        dump = """\
00001000 <A>:
    1000:\tentry\ta1, 32
    1003:\tretw.n
    1006:\tcall8\t2000 <B>
00001008 <C>:
    1008:\tentry\ta1, 32
    100b:\tl32r\ta8, 1004 <A+0x4>
    100e:\tretw.n
00002000 <B>:
    2000:\tentry\ta1, 4096
    2003:\tretw.n
"""
        self.assertNotIn("B", calls_of(dump)["A"])

    def test_data_decoded_l32r_into_real_code_keeps_its_call(self):
        # Regression (t-342): an `l32r` decoded from a Slint table named a
        # slot inside `Store::store`, which hid its `request_boxed` call.
        dump = """\
00003000 <E>:
    3000:\tentry\ta1, 32
    3004:\tcall8\t4000 <F>
    3007:\tretw.n
00004000 <F>:
    4000:\tentry\ta1, 4096
    4003:\tretw.n
00005000 <D>:
    5000:\tentry\ta1, 32
    5003:\tl32r\ta3, 3004 <E+0x4>
    5006:\tretw.n
"""
        self.assertIn("F", calls_of(dump)["E"])


class DeepestTests(unittest.TestCase):
    # R calls A and B; A and B call each other; only B reaches X. The
    # deepest simple chain is R, A, B, X whichever callee is walked first.
    FRAMES = {"R": 1, "A": 10, "B": 20, "X": 1000}
    EXACT = 1 + 10 + 20 + 1000

    def deepest(self, order):
        calls = {"R": order, "A": ["B"], "B": ["A", "X"]}
        return frame_check.deepest("R", self.FRAMES, calls)

    def test_cycle_entered_from_either_side_reads_the_longest_chain(self):
        # Regression (t-342): a cycle cut at the first node walked, memoised,
        # made the result depend on set order (`python3 -I` randomises the
        # hash seed): the SD owner read 33,584 to 40,048 B on one image.
        for order in (["A", "B"], ["B", "A"]):
            size, chain, exact = self.deepest(order)
            self.assertEqual(size, self.EXACT, order)
            self.assertEqual(chain, ["R", "A", "B", "X"], order)
            self.assertTrue(exact, order)

    def test_cycle_too_large_to_search_reads_an_upper_bound(self):
        steps = frame_check.CYCLE_STEPS
        frame_check.CYCLE_STEPS = 1
        try:
            size, _, exact = self.deepest(["B", "A"])
        finally:
            frame_check.CYCLE_STEPS = steps
        self.assertGreaterEqual(size, self.EXACT)
        self.assertFalse(exact)

    def test_self_call_counts_its_frame_once(self):
        calls = {"R": ["A"], "A": ["A", "X"]}
        size, chain, _ = frame_check.deepest("R", self.FRAMES, calls)
        self.assertEqual(size, 1 + 10 + 1000)
        self.assertEqual(chain, ["R", "A", "X"])


if __name__ == "__main__":
    unittest.main()
