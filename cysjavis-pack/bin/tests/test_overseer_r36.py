"""R-36 (defects 729b212a + a1c3b66d049d; CEO A4731, head order ORDER-OV-0156-W693-684.md OV1): while the overseer seat has an
open STOPPED episode, the twin wakes that seat itself when it can be reached (not head office), counts the overdue time from the
FIRST unanswered rows wake, and keeps one stop one episode until the seat's own ledger line.

The 19 tests of the hand-over HANDOVER-0156.md (head office evidence a4146-worker3), unchanged in what they assert:
test_round.py (Round, 6), cadence.py (Test, 4), extra.py (Edge, 2), owed.py (Owed, 4), cutover.py (Cutover, 3). Changes, paths
only: the twin and its siblings are this tree's bin/ (not the live pack), the thresholds file is this tree's resources/, the
fixtures are fixtures/overseer_r36/ (the hand-over's dept-2 and dept-3 records, scrubbed and cut by rule: free text neutral, home
folders and ids made up, only the rows the twin's State needs - the same State for both versions), the version before R-36
(v0.15.5's file, what Cutover starts on) is fixtures/overseer_r36/javis_overseer-f6f12f4e.py.txt, used only after its sha256
matches, and the scratch lanes are made
in the system temp folder, by its resolved path (on macOS /var is a link to /private/var, and the twin's safe-io writer refuses a
path outside the resolved pack folder). As in the hand-over runner (all3.sh), each class runs only its own tests. No live send: every round
writes its queue to a file of the scratch lane.
2026-12-22 (CEO A6742): the tests follow the R-36 that was signed in the end (b0e81495af1c264e, hand-over A6661/bundle-0156/suite).
Changed: test_queue_or_duplicate (two living seats of the role), test_cadence (one retry after 30 min), test_eligibility (seats_due;
only a known bad value blocks), test_busy_redirect_keeps_stop (the first free round wakes the seat).
"""
import hashlib
import importlib.machinery
import importlib.util
import json
import os
import shutil
import sys
import tempfile
import unittest
from pathlib import Path

e = Path(__file__).resolve().parent / "fixtures" / "overseer_r36"
p = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(p / "bin"))
os.environ["CYS_NO_AUTOSTART"] = "1"
os.environ["OVERSEER_THRESHOLDS"] = str(p / "resources/overseer_thresholds.json")


def _load(name, path):
    spec = importlib.util.spec_from_loader(name, importlib.machinery.SourceFileLoader(name, str(path)))
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    mod.CFG = mod.load_cfg()
    mod.CFG['transcript_globs'] = []
    return mod


source = p / "bin" / "javis_overseer.py"
m = _load('twin', source)
# The version before R-36 is v0.15.5's file: nobody may change it unseen, so the tests start only on these exact bytes.
OLD_SHA256 = 'f6f12f4e4c0fd841085fc4f8b61852d2e0046a75e926f2af4d8221e5f94e40ce'
old_path = e / 'javis_overseer-f6f12f4e.py.txt'
if hashlib.sha256(old_path.read_bytes()).hexdigest() != OLD_SHA256:
    raise RuntimeError('%s is not v0.15.5 javis_overseer.py (sha256 %s): Cutover would start on another version' % (old_path, OLD_SHA256))
old = _load('old', old_path)
print('source', source, hashlib.sha256(source.read_bytes()).hexdigest(), flush=True)


# ---- test_round.py
class Round(unittest.TestCase):
    def setup_lane(self, n=2):
        tmp = tempfile.TemporaryDirectory(); self.addCleanup(tmp.cleanup)
        self.d = Path(tmp.name).resolve(); d = self.d / 'round/overseer'
        shutil.copytree(e / f'fixture-{n}', d)
        os.environ.update(CYS_PACK_DIR=str(self.d), CYS_SOCKET=str(self.d / f'cys-dept-dept-{n}/cys.sock'),
                          OVERSEER_STATE_DIR=str(self.d / f'cys-dept-dept-{n}'))
        self.s = next(x for x in json.loads((e / f'lane-{n}-before.json').read_bytes())['surfaces'] if x.get('role') == 'overseer')
        self.s['usage'] = None; self.s['created_at'] = m.State().last_twin_t + 599
        self.t = m.State().last_twin_t + 600
        self.rec = m.Records(self.t - 600, self.t)
        self.rec.act = {'master': [self.t - 2]}
        self.assertEqual(m.State().open['overseer']['origin'], 'rows')

    def tick(self, status, age=0, queue=None):
        st = m.State(); t = self.t + age; q = self.d / ('queue-%d' % t)
        m.run_round(self.rec, t, t - 600, True, queue or [], status, st, str(q), None)
        self.sent = m.read_jsonl(str(q)); self.w = [x for x in self.sent if x['class'] == 'WAKE']
        print('round', st.r, [(x['to'], x['class'], x['line'][:105]) for x in self.sent], flush=True)
        return st

    def test_real_copies(self):
        for n in [2, 3]:
            with self.subTest(lane=n):
                self.setup_lane(n); st = self.tick([self.s])
                self.assertEqual([x['to'] for x in self.w], ['overseer'])
                self.assertIn('round %s,' % st.r, self.w[0]['line'])
                self.assertIn('overseer', st.open)
                self.s['created_at'] += 600
                self.tick([self.s], 600); self.assertFalse(self.w)

    def test_new_row_route(self):
        self.setup_lane(); self.s['created_at'] -= 10000
        st = self.tick([self.s]); self.assertEqual([x['to'] for x in self.w], ['overseer'])
        self.assertIn('overseer', st.open)

    def test_unsafe(self):
        for change in [dict(agent_alive=False), dict(exited=True), dict(agent_alive=None), dict(role='overseer-2'),
                       dict(queue_depth=1), dict(queue_paused=True), dict(queue_blocked_by='modal_pending'),
                       dict(pending_input_bytes=10), dict(turn_running=True)]:
            with self.subTest(change=change):
                self.setup_lane(); self.s.update(change); self.s['created_at'] -= 10000
                st = self.tick([self.s]); self.assertIn('overseer', st.open)
                self.assertFalse(any(x['to'] == 'overseer' for x in self.sent))

    def test_queue_or_duplicate(self):
        self.setup_lane(); self.tick([self.s], queue=[{'role': 'overseer', 'text': 'pending'}])
        self.assertFalse(any(x['to'] == 'overseer' for x in self.sent))
        # CEO A6668: two living seats of the role (dept-9, dept-10) get the wake when both are idle
        other = dict(self.s, surface_ref='surface:999')
        self.setup_lane(); self.tick([self.s, other])
        self.assertEqual(len([x for x in self.sent if x['to'] == 'overseer']), 2)
        self.setup_lane(); self.tick([self.s, dict(other, turn_running=True)])
        self.assertEqual([x.get('surface') for x in self.sent if x['to'] == 'overseer'], [self.s['surface_ref']])

    def test_missing(self):
        for status in [None, []]:
            self.setup_lane(); st = self.tick(status); self.assertIn('overseer', st.open)
            self.assertFalse(any(x['to'] == 'overseer' for x in self.sent))

    def test_close(self):
        self.setup_lane()
        m.append_jsonl(str(self.d / 'round/overseer/ledger.jsonl'), {'t': m.iso(self.t - 1), 'by': 'seat', 'r': m.State().r, 'checkin': True})
        self.assertNotIn('overseer', self.tick([self.s]).open)


# ---- cadence.py
class Test(Round):
    def test_cadence(self):
        self.setup_lane(3)
        self.s['created_at'] = self.t + 99999
        # CEO A6690: no delivered wake on record = first wake now, one retry after 30 min, then the slow gap
        for seconds in [0, 600, 1200, 1800, 3600, 21600, 23399, 23400]:
            st = self.tick([self.s], seconds)
            self.assertEqual([x['to'] for x in self.w], ['overseer'] if seconds in (0, 1800, 23400) else [])
            self.assertIn('overseer', st.open)

    def test_status_only(self):
        self.setup_lane()
        st = m.State()
        self.assertTrue(m.recovered(self.rec, self.t, [], [self.s], 'overseer', dict(st.open['overseer'], origin='status'), st.seat_lines))
        self.assertFalse(m.recovered(self.rec, self.t, [], [self.s], 'overseer', st.open['overseer'], st.seat_lines))

    def test_eligibility(self):
        self.setup_lane()
        # CEO A6690: seats_due; only a KNOWN bad value blocks (a missing field must not put a seat to sleep)
        st = m.State(); due = lambda s: m.seats_due([s], [], st, self.t, [{'row': 1}], 0)
        self.assertTrue(due(self.s))
        self.assertTrue(due({i: v for i, v in self.s.items() if i != 'exited'}))   # A6661 codex r3: a live seat with no exited field is woken
        for k in ('agent_alive',):
            self.assertFalse(due({i: v for i, v in self.s.items() if i != k}))
        for k, v in (('turn_running', True), ('queue_depth', 1), ('queue_paused', True), ('queue_blocked_by', 'x'), ('pending_input_bytes', 3),
                     ('gate_pending', True), ('input_paste_open', True), ('pending_input_human_bytes', 1), ('needs_owner', True), ('exited', True),
                     ('agent_alive', False)):
            self.assertFalse(due(dict(self.s, **{k: v})), k)

    def test_live_answer(self):
        self.setup_lane(2)
        st = self.tick([self.s])
        self.assertEqual(len(self.w), 1)
        m.append_jsonl(str(self.d / 'round/overseer/ledger.jsonl'), {'t': m.iso(self.t + 30), 'by': 'seat', 'r': st.r, 'graded': 1})
        self.s['created_at'] += 600
        self.assertNotIn('overseer', self.tick([self.s], 600).open)


# ---- extra.py
class Edge(Round):
    def test_status_then_missed_rows(self):
        self.setup_lane()
        st = m.State()
        key = 'overseer'
        o = st.open[key]
        # Replay an earlier status-origin stop with a later, still-unanswered set of rows.
        st.emit(dict(o, ev='open', origin='status'))
        st = self.tick([self.s])
        self.assertEqual([x['to'] for x in self.w], ['overseer'])
        self.assertIn(key, st.open)
        self.s['created_at'] += 600
        st = self.tick([self.s], 600)
        self.assertIn(key, st.open)
        m.append_jsonl(str(self.d / 'round/overseer/ledger.jsonl'), {'t': m.iso(self.t + 620), 'by': 'seat', 'r': st.r, 'graded': 1})
        self.s['created_at'] += 600
        self.assertNotIn(key, self.tick([self.s], 1200).open)

    def test_no_pending_rows(self):
        self.setup_lane()
        st = m.State()
        for k, row in st.rows.items():
            if not any(g.get('row') == k for g in st.grades):
                m.append_jsonl(str(self.d / 'round/overseer/seat-grades.jsonl'),
                               {'t': m.iso(self.t - 1), 'r': row['r'], 'row': k, 'seat': row['seat'], 'check': row['check'],
                                'grade': 'CLEAN', 'why': 'test interrupted after grade'})
        st = self.tick([self.s])
        self.assertIn('overseer', st.open)
        self.assertEqual([x['to'] for x in self.w], ['master'])
        self.assertIn('proof-of-life', self.w[0]['line'])


# ---- owed.py: R-36 round 2 (codex r1 major): a status-origin stop whose rows went overdue waits for the seat's own line,
# also when the next wake is redirected from a busy seat; same episode, same alert budget.
class Owed(Round):
    def events(self, ev): return [x for x in m.read_jsonl(str(self.d / 'round/overseer/findings.jsonl')) if x.get('ev') == ev and x.get('key') == 'overseer']

    def status_stop(self):
        self.setup_lane(); st = m.State(); o = st.open['overseer']
        st.emit(dict(o, ev='open', origin='status')); self.fid = o['id']; self.opened = len(self.events('open'))

    def test_busy_redirect_keeps_stop(self):
        self.status_stop(); self.s['created_at'] -= 10000          # an old seat with no model: one new row
        self.s['turn_running'] = True
        st = self.tick([self.s])                                   # the wake goes up, merged with the stop's own NOW line
        self.assertEqual({x['to'] for x in self.sent}, {'master'}); self.assertEqual(st.last_wake, self.t)
        self.s['turn_running'] = False
        woke = []
        for age in (600, 1200):
            st = self.tick([self.s], age); woke += [x['to'] for x in self.w]
            self.assertIn('overseer', st.open, 'closed with no seat line at +%d' % age); self.assertEqual(st.open['overseer']['id'], self.fid)
        # A6661 r2: the redirected wake never reached the seat, so the first free round wakes it; once, not again
        st = self.tick([self.s], 1800); self.assertEqual(woke + [x['to'] for x in self.w], ['overseer']); self.assertEqual(st.open['overseer']['id'], self.fid)
        m.append_jsonl(str(self.d / 'round/overseer/ledger.jsonl'), {'t': m.iso(self.t + 1900), 'by': 'seat', 'r': st.r, 'graded': 1})
        self.assertNotIn('overseer', self.tick([self.s], 2400).open)

    def test_one_budget_over_21_ticks(self):
        self.status_stop(); self.s['created_at'] -= 10000
        for i in range(21):
            self.s['turn_running'] = i == 0
            st = self.tick([self.s], 600 * i); self.assertEqual(st.open.get('overseer', {}).get('id'), self.fid, 'tick %d' % i)
        self.assertEqual(len(self.events('open')), self.opened); self.assertFalse([x for x in self.events('close') if x['id'] == self.fid])
        new = [x for x in self.events('msg') if m.parse_ts(x['t']) >= int(self.t)]
        self.assertEqual({x['id'] for x in new}, {self.fid}); n = [x['n'] for x in new]; self.assertEqual(n, list(range(1, len(n) + 1))); self.assertLessEqual(len(n), 3)   # one budget, never restarted

    def test_dead_then_alive_keeps_stop(self):
        self.status_stop(); self.s.update(agent_alive=False); self.tick([self.s])
        self.s.update(agent_alive=True, turn_running=True)
        for age in (600, 1200): self.assertIn('overseer', self.tick([self.s], age).open)

    def test_status_only_stop_still_closes(self):
        self.status_stop(); m.append_jsonl(str(self.d / 'round/overseer/ledger.jsonl'), {'t': m.iso(self.t - 1), 'by': 'seat', 'r': m.State().r, 'checkin': True})
        self.assertNotIn('overseer', self.tick([self.s]).open); self.assertFalse(self.events('owes'))


# ---- cutover.py: R-36 round 3 (codex r2 major): the live version ran until the redirected wake, then the candidate takes over.
class Cutover(Owed):
    def old_tick(self, *a):
        global m
        saved, m = m, old
        try: return self.tick(*a)
        finally: m = saved

    def check(self, first):
        for i in range(first, 21):
            st = self.tick([self.s], 600 * i); self.assertEqual(st.open.get('overseer', {}).get('id'), self.fid, 'tick %d' % i)
        self.assertEqual(len(self.events('open')), self.opened)
        n = [x['n'] for x in self.events('msg') if m.parse_ts(x['t']) >= int(self.t)]; self.assertEqual(n, list(range(1, len(n) + 1))); self.assertLessEqual(len(n), 3)
        m.append_jsonl(str(self.d / 'round/overseer/ledger.jsonl'), {'t': m.iso(self.t + 12100), 'by': 'seat', 'r': st.r, 'graded': 1})
        self.assertNotIn('overseer', self.tick([self.s], 12600).open)

    def test_busy_then_switch(self):
        self.status_stop(); self.s['created_at'] -= 10000; self.s['turn_running'] = True
        self.old_tick([self.s]); self.s['turn_running'] = False; self.check(1)

    def test_dead_then_switch(self):
        self.status_stop(); self.s['created_at'] -= 10000; self.s['turn_running'] = True; self.old_tick([self.s])
        self.s['agent_alive'] = False; self.old_tick([self.s], 600); self.s.update(agent_alive=True, turn_running=False); self.check(2)

    def test_status_only_switch(self):
        self.status_stop(); m.append_jsonl(str(self.d / 'round/overseer/ledger.jsonl'), {'t': m.iso(self.t - 1), 'by': 'seat', 'r': m.State().r, 'checkin': True})
        self.s['agent_alive'] = False; self.old_tick([self.s]); self.s['agent_alive'] = True
        self.assertNotIn('overseer', self.tick([self.s], 600).open)


def load_tests(loader, tests, pattern):
    """As the hand-over runner all3.sh: each class runs only the tests it defines itself (19 in all)."""
    suite = unittest.TestSuite()
    for cls in [Round, Test, Edge, Owed, Cutover]:
        for name in vars(cls):
            if name.startswith('test_'):
                suite.addTest(cls(name))
    return suite


if __name__ == '__main__':
    unittest.main(verbosity=2)
