Fixtures for the 0156 codex-channel tests (slice 1). Provenance:
 lsof-Fn-1lock.txt   = round/_evidence/0156-channel/code/check0/lsof-Fn-sample.txt (`lsof -p <pid> -Fn`, codex 0.174.0 seat on the rig). Byte-exact except the rig folder prefix (/RIG) and the synthetic account home for the seat executable on line 5.
 lsof-Fn-2locks.txt  = lsof-Fn-1lock.txt plus ONE added lock line (a second thread lock, the "after /new" shape of rig section 3). Synthetic: the added line is not a measurement.
 cli-queued.stdout   = round/_evidence/0156-channel/raw/a1-q0.out byte for byte (rc 0).
 cli-norollout.stderr= round/_evidence/0156-channel/raw/J-q-foreign.err byte for byte (rc 1, nothing queued).
 version.stdout      = the stdout block of code/check0/version-sandboxed.txt (`codex --version`, rc 0).
 0.175.0 fixtures = round/_evidence/0156-channel/code/w1-probe-0175-3. The lsof capture normalizes the private rig root to /RIG/0175 and uses the same synthetic account home. Version and acceptance stdout are verbatim.
